//! Hearing early. While the key is still held and the person has stopped speaking for a moment, what was said by then
//! is recognized in the background. When the key is let go and only the room was heard after that moment, the early
//! text is the answer and nothing is left to wait for; if any speech came after it, the early text is thrown away and
//! the whole recording is recognized as before.
//!
//! Only engines on this Mac do it: an early recognition that is thrown away costs only the processor's time. It never
//! corrects the text with a model: that is done once, on the text that is kept. One early recognition at a time: if the
//! person speaks again, it is stopped, and the next pause starts another once the stopped one has left the queue. A
//! recording longer than half a minute is not recognized early at all.
use super::cancel::Ticket;
use super::controller::Controller;
use super::delivery::recognize;
use super::worker::{Job, Work};
use crate::audio::{self, Pauses};
use crate::engine::{self, Plan, Recognizer};
use crate::text;
use crate::timing::{EARLY_LONGEST_S, EARLY_PAUSE_MS};
use std::sync::atomic::Ordering;
use std::time::Instant;

/// What became of the early text when the key was let go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Verdict {
    /// There was none: no pause, or it is not done for these settings.
    None,
    /// Only the room after the pause: the early text with this number answers.
    Offered(u64),
    /// Speech after the pause: the early text missed it.
    Dropped,
}

/// The early recognition asked for in the running recording.
struct Asked {
    number: u64,
    /// Where the speech before the pause ended and where the sound given away ends, in samples from the start.
    speech_end: usize,
    cut: usize,
    ticket: Ticket,
}

/// Listening for pauses in one recording.
pub(super) struct Listening {
    pauses: Pauses,
    asked: Option<Asked>,
    /// The engine for these settings is not on this Mac or not ready: no early recognition in this recording.
    refused: bool,
}

impl Listening {
    /// The person is speaking now; at a pause the early text comes by itself.
    pub fn speaks(&self, rate: u32) -> bool {
        self.pauses.speech_end().is_some() && self.pauses.paused(rate as usize * EARLY_PAUSE_MS as usize / 1000).is_none()
    }
}

/// The early text the recognition thread keeps until the key is let go.
pub(super) struct Heard {
    session: u64,
    number: u64,
    pub plan: Plan,
    pub text: String,
}

impl Heard {
    /// Whether this text answers the final job: the same recording and the early recognition the controller offered.
    pub fn answers(&self, job: &Job) -> bool {
        job.session == self.session && job.early == Verdict::Offered(self.number)
    }

    pub fn of_session(&self, session: u64) -> bool {
        self.session == session
    }
}

/// Recognizes the sound of an early job, without correcting it. Nothing if it was stopped, failed or heard nothing:
/// then the whole recording is recognized after the key is let go.
pub(super) fn hear(recognizer: &mut Recognizer, job: &Job, number: u64) -> Option<Heard> {
    said(recognizer, job).map(|(plan, text)| Heard { session: job.session, number, plan, text })
}

/// The words of a recording that still goes on, and what recognized them.
pub(super) fn said(recognizer: &mut Recognizer, job: &Job) -> Option<(Plan, String)> {
    let wanted = || !job.ticket.is_cancelled();
    let plan = engine::plan(&job.settings).ok().filter(Plan::on_device)?;
    if !wanted() {
        return None;
    }
    let said = recognize(recognizer, &plan, &audio::to_engine_rate(&job.samples, job.rate), job.ticket.flag()).ok()?;
    let text = text::speech_only(&said);
    (wanted() && !text.trim().is_empty()).then_some((plan, text))
}

/// Live typing recognizes what is said on its own and takes the recognition thread often: then there is no early text.
fn wanted(settings: &crate::settings::Settings) -> bool {
    !settings.type_while_speaking || settings.copy_only || settings.hand_over
}

impl Controller {
    pub fn start_listening(&mut self) {
        self.listening = match (&self.mic, wanted(&self.settings)) {
            (Some(mic), true) => Some(Listening { pauses: Pauses::new(mic.rate), asked: None, refused: false }),
            _ => None,
        };
    }

    /// Follows the running recording: stops the early recognition if the person speaks again, and asks for one
    /// after a pause.
    pub fn listen_for_pauses(&mut self) {
        let (Some(mic), Some(capture), Some(listening)) = (&self.mic, self.capture.as_ref().filter(|c| c.revealed), self.listening.as_mut()) else { return };
        listening.pauses.feed(&mic.since(listening.pauses.heard()));
        if listening.asked.as_ref().is_some_and(|a| listening.pauses.spoke_after(a.cut)) {
            if let Some(stale) = listening.asked.take() {
                stale.ticket.cancel();
            }
        }
        let quiet = mic.rate as usize * EARLY_PAUSE_MS as usize / 1000;
        let Some(speech_end) = listening.pauses.paused(quiet) else { return };
        let done_for_it = listening.asked.as_ref().is_some_and(|a| a.speech_end == speech_end);
        let long = mic.recorded_s() > EARLY_LONGEST_S;
        if done_for_it || long || listening.refused || self.early_busy.load(Ordering::SeqCst) {
            return;
        }
        // the text of the pause is shown too, and must not wait for the one asked for a moment before
        if let Some(shown) = self.shown.take() {
            shown.cancel();
        }
        // asked once per pause and only here: finding the engine asks the system about languages and models
        if !engine::plan(&self.settings).is_ok_and(|p| p.on_device()) {
            listening.refused = true;
            return;
        }
        let samples = mic.peek();
        let cut = samples.len();
        self.early_numbers += 1;
        let number = self.early_numbers;
        let ticket = self.tickets.issue();
        let job = Job {
            session: capture.session,
            ticket: ticket.clone(),
            samples,
            rate: mic.rate,
            settings: self.settings.clone(),
            target: None,
            test: capture.test,
            stopped: Instant::now(),
            released: Instant::now(),
            early: Verdict::None,
        };
        self.early_busy.store(true, Ordering::SeqCst);
        if self.jobs.send(Work::Early(number, Box::new(job))).is_err() {
            self.early_busy.store(false, Ordering::SeqCst);
            return;
        }
        listening.asked = Some(Asked { number, speech_end, cut, ticket });
    }

    /// The key is let go and `samples` is the whole recording: whether the early text may answer.
    pub fn early_verdict(&mut self, samples: &[f32]) -> Verdict {
        let Some(mut listening) = self.listening.take() else { return Verdict::None };
        let Some(asked) = listening.asked.take() else { return Verdict::None };
        let heard = listening.pauses.heard().min(samples.len());
        listening.pauses.feed(&samples[heard..]);
        if samples.len() < asked.cut || listening.pauses.spoke_after(asked.cut) {
            asked.ticket.cancel();
            return Verdict::Dropped;
        }
        Verdict::Offered(asked.number)
    }

    /// The recording is dropped: so is its early recognition.
    pub fn stop_listening(&mut self) {
        if let Some(asked) = self.listening.take().and_then(|l| l.asked) {
            asked.ticket.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_typing_leaves_no_room_for_an_early_text() {
        let mut settings = crate::settings::Settings { type_while_speaking: true, hand_over: false, copy_only: false, ..Default::default() };
        assert!(!wanted(&settings));
        settings.hand_over = true;
        assert!(wanted(&settings));
        settings.type_while_speaking = false;
        settings.hand_over = false;
        assert!(wanted(&settings));
    }

    #[test]
    fn an_early_text_answers_only_its_own_recording_and_number() {
        let plan = Plan::Apple { locale: "en-US".into(), vocabulary: Vec::new() };
        let heard = Heard { session: 4, number: 9, plan, text: "open the mail".into() };
        let job = |session, early| Job {
            session,
            ticket: Ticket::default(),
            samples: Vec::new(),
            rate: 16_000,
            settings: Default::default(),
            target: None,
            test: false,
            stopped: Instant::now(),
            released: Instant::now(),
            early,
        };
        assert!(heard.answers(&job(4, Verdict::Offered(9))));
        // an older early text of the same recording, dropped by the controller
        assert!(!heard.answers(&job(4, Verdict::Offered(10))));
        // the next utterance never gets it
        assert!(!heard.answers(&job(5, Verdict::Offered(9))));
        assert!(!heard.answers(&job(4, Verdict::Dropped)));
        assert!(!heard.answers(&job(4, Verdict::None)));
    }
}
