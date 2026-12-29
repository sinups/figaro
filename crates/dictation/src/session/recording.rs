//! The life of one recording: the start, the showing, the end with its "tail", and cancellation. Any recording that did not
//! get to recognition is dropped in one way, so that what was typed while speaking is not lost sight of.
use super::cancel::Ticket;
use super::controller::Controller;
use super::early::Verdict;
use super::worker::{Job, Work};
use super::Phase;
use crate::audio;
use crate::mac::paste;
use crate::timing::*;
use crate::tones::Tone;
use lang::tr;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// What to say when the recording has hit the length limit.
fn limit_reached_text() -> &'static str {
    tr!(
        "A dictation cannot be longer than 10 minutes: the recording is stopped, recognizing what was recorded"
    )
}

pub(super) struct Capture {
    /// The number of the recording.
    pub session: u64,
    pub ticket: Ticket,
    pub target: Option<paste::Target>,
    pub revealed: bool,
    pub test: bool,
    /// When the key was let go.
    pub released: Instant,
}

/// Whether enough (and not too much) is recorded to recognize while speaking.
fn worth_a_partial(seconds: f32) -> bool {
    (LIVE_SHORTEST_S..=LIVE_LONGEST_S).contains(&seconds)
}

impl Controller {
    pub fn begin(&mut self, test: bool) {
        // The previous recording is still writing its tail: we take it at once.
        self.flush_tail();
        self.drop_stale_mic();
        // Otherwise, after a test from the window, the indicator would keep silent about an error in a real dictation.
        self.status.test = test;
        self.mic_restarted = false;
        if let Err(why) = self.open_mic() {
            self.gesture.reset();
            self.fail(why);
            return;
        }
        if let Some(mic) = &self.mic {
            mic.begin();
        }
        // Where the caret was at the moment of the press; asked after the recording starts, so as not to lose the first word.
        let target = if test || self.settings.hand_over { None } else { paste::front() };
        self.sessions += 1;
        self.partial_at = Instant::now();
        self.by_button = false;
        self.status.so_far.clear();
        self.capture = Some(Capture { session: self.sessions, ticket: self.tickets.issue(), target, revealed: false, test, released: Instant::now() });
        self.start_listening();
        self.sync_rules();
    }

    pub fn reveal(&mut self) {
        let Some(capture) = self.capture.as_mut() else { return };
        if capture.revealed {
            return;
        }
        capture.revealed = true;
        self.status.test = capture.test;
        if capture.test {
            self.status.test_text.clear();
        }
        self.status.phase = Phase::Listening;
        self.status.message.clear();
        self.clear_at = None;
        self.play(Tone::Start);
        if self.settings.mute_other_audio {
            self.silence_at = Some(Instant::now() + Duration::from_millis(SILENCE_OTHERS_DELAY_MS));
        }
    }

    pub fn finish(&mut self) {
        let Some(mut capture) = self.capture.take() else { return };
        capture.released = Instant::now();
        // nothing to be shown stands in the way of the final text
        if let Some(shown) = self.shown.take() {
            shown.cancel();
        }
        self.silence_at = None;
        self.play(Tone::Stop);
        self.tail = Some((Instant::now() + Duration::from_millis(TAIL_MS), capture));
        self.status.phase = Phase::Transcribing;
        self.status.locked = false;
        self.sync_rules();
    }

    /// Sound beyond the limit is not recorded, so the dictation ends by itself and says so instead of
    /// listening in vain.
    pub fn stop_at_limit(&mut self) {
        if !self.mic.as_ref().is_some_and(|m| m.limit_reached()) {
            return;
        }
        let Some(session) = self.capture.as_ref().map(|c| c.session) else { return };
        self.cut_short = Some(session);
        self.gesture.reset();
        self.finish();
        self.status.message = limit_reached_text().into();
        self.warn(limit_reached_text().into());
    }

    pub fn flush_tail(&mut self) {
        let Some((_, capture)) = self.tail.take() else { return };
        self.release_sound();
        let Some(mic) = &self.mic else {
            self.drop_recording(capture);
            self.status.phase = self.resting_phase();
            return;
        };
        let (samples, rate) = (mic.take(), mic.rate);
        if audio::loudest_window_db(&samples, rate) < SILENCE_DB {
            self.drop_recording(capture);
            self.fail(tr!("No words were heard. Try speaking a little louder").into());
            return;
        }
        let session = capture.session;
        let early = self.early_verdict(&samples);
        let job = Job {
            session,
            ticket: capture.ticket,
            samples,
            rate,
            settings: self.settings.clone(),
            target: capture.target,
            test: capture.test,
            stopped: Instant::now(),
            released: capture.released,
            early,
        };
        if self.jobs.send(Work::Final(Box::new(job))).is_ok() {
            self.pending.insert(session);
        }
    }

    /// Whether it is time to recognize what has been said and type more.
    pub fn send_partial(&mut self) {
        if !self.settings.type_while_speaking || self.settings.copy_only || self.settings.hand_over || self.partial_busy.load(Ordering::SeqCst) {
            return;
        }
        if self.partial_at.elapsed() < Duration::from_millis(LIVE_INTERVAL_MS) {
            return;
        }
        let Some(capture) = self.capture.as_ref().filter(|c| c.revealed && !c.test) else { return };
        let Some(mic) = &self.mic else { return };
        // The length is checked before the recording is copied.
        if !worth_a_partial(mic.recorded_s()) {
            return;
        }
        let job = Job {
            session: capture.session,
            ticket: capture.ticket.clone(),
            samples: mic.peek(),
            rate: mic.rate,
            settings: self.settings.clone(),
            target: capture.target.clone(),
            test: false,
            stopped: Instant::now(),
            released: Instant::now(),
            early: Verdict::None,
        };
        self.partial_at = Instant::now();
        self.partial_busy.store(true, Ordering::SeqCst);
        if self.jobs.send(Work::Partial(Box::new(job))).is_err() {
            self.partial_busy.store(false, Ordering::SeqCst);
        }
    }

    /// Whether it is time to recognize what has been said and show it. A long recording is not recognized over and
    /// over again; a pause is the business of [`Controller::listen_for_pauses`].
    pub fn send_shown(&mut self) {
        if !self.settings.show_while_speaking || self.partial_busy.load(Ordering::SeqCst) || self.early_busy.load(Ordering::SeqCst) {
            return;
        }
        if self.partial_at.elapsed() < Duration::from_millis(crate::quick::shown_interval_ms(self.shown_took.load(Ordering::SeqCst))) {
            return;
        }
        let (Some(capture), Some(mic)) = (self.capture.as_ref().filter(|c| c.revealed && !c.test), &self.mic) else { return };
        if !crate::quick::SHOWN_S.contains(&mic.recorded_s()) || self.listening.as_ref().is_none_or(|l| !l.speaks(mic.rate)) {
            return;
        }
        let ticket = self.tickets.issue();
        let job = Job {
            session: capture.session,
            ticket: ticket.clone(),
            samples: mic.peek(),
            rate: mic.rate,
            settings: self.settings.clone(),
            target: None,
            test: false,
            stopped: Instant::now(),
            released: Instant::now(),
            early: Verdict::None,
        };
        self.partial_at = Instant::now();
        self.partial_busy.store(true, Ordering::SeqCst);
        if self.jobs.send(Work::Show(Box::new(job))).is_ok() {
            self.shown = Some(ticket);
        } else {
            self.partial_busy.store(false, Ordering::SeqCst);
        }
    }

    /// Something was recognized of the recording with this number while it went on.
    pub fn so_far(&mut self, session: u64, text: String) {
        let running = self.capture.as_ref().or(self.tail.as_ref().map(|(_, c)| c));
        if running.is_some_and(|c| c.session == session) {
            self.status.so_far = text;
        }
    }

    /// Drops a recording: it will not be recognized, and what was typed while speaking will be removed.
    pub fn drop_recording(&mut self, capture: Capture) {
        capture.ticket.cancel();
        if let Some(shown) = self.shown.take() {
            shown.cancel();
        }
        self.status.so_far.clear();
        self.stop_listening();
        // The recognition thread does not answer only when the dictation is ending.
        let _ = self.jobs.send(Work::Abort(capture.session));
        if let Some(mic) = &self.mic {
            drop(mic.take());
        }
    }

    /// Drops the running recording together with its sound.
    pub fn discard(&mut self, tone: bool) {
        let Some(capture) = self.capture.take() else { return };
        self.drop_recording(capture);
        self.release_sound();
        if tone {
            self.play(Tone::Cancel);
        }
        self.status.locked = false;
        self.status.phase = self.resting_phase();
        self.sync_rules();
    }

    /// "Cancel": the running recording, the "tail" still being written and everything already being recognized.
    pub fn cancel_all(&mut self) {
        let active = self.capture.is_some() || self.tail.is_some() || !self.pending.is_empty();
        self.tickets.cancel_all();
        if !active {
            return;
        }
        if self.capture.is_some() {
            self.gesture.reset();
        }
        let tail = self.tail.take().map(|(_, capture)| capture);
        for capture in self.capture.take().into_iter().chain(tail) {
            self.drop_recording(capture);
        }
        self.pending.clear();
        self.release_sound();
        self.play(Tone::Cancel);
        self.status.locked = false;
        self.status.phase = Phase::Idle;
        self.status.message.clear();
        self.clear_at = None;
        self.sync_rules();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_middle_length_is_recognised_on_the_way() {
        assert!(!worth_a_partial(0.5));
        assert!(worth_a_partial(LIVE_SHORTEST_S) && worth_a_partial(LIVE_LONGEST_S));
        assert!(!worth_a_partial(LIVE_LONGEST_S + 0.1));
    }
}
