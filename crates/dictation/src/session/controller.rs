//! The dictation thread: takes commands and the key, watches the time and publishes the state.
use super::cancel::{Ticket, Tickets};
use super::early::Listening;
use super::quiet::Quiet;
use super::recording::Capture;
use super::worker::{Work, Worker};
use super::{Command, Done, Outcome, Phase, Status, Wake};
use crate::audio::Mic;
use crate::gesture::{Action, Gesture, Input};
use crate::mac::{hotkey, permissions};
use crate::settings::Settings;
use crate::shortcut::{Matcher, RawEvent};
use crate::timing::*;
use crate::tones::{Player, Tone};
use lang::{tr, trf};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// What connects the dictation thread with the rest of the world.
pub(super) struct Links {
    pub shared: Arc<Mutex<Status>>,
    pub wake: Wake,
    pub commands: Sender<Command>,
    pub events: Sender<RawEvent>,
    pub tickets: Arc<Tickets>,
}

pub(super) struct Controller {
    pub settings: Settings,
    shared: Arc<Mutex<Status>>,
    pub status: Status,
    wake: Wake,
    pub jobs: Sender<Work>,
    worker: JoinHandle<()>,
    pub tickets: Arc<Tickets>,
    /// The previous recognition while speaking is not finished yet.
    pub partial_busy: Arc<AtomicBool>,
    pub partial_at: Instant,
    /// The recognition asked for only to show the words.
    pub shown: Option<Ticket>,
    /// How long the last one took, in milliseconds.
    pub shown_took: Arc<AtomicU64>,
    /// An early recognition is in the recognition thread's queue or running.
    pub early_busy: Arc<AtomicBool>,
    /// The number of the last early recognition, to tell its text from older ones.
    pub early_numbers: u64,
    /// The pauses of the running recording and its early recognition.
    pub listening: Option<Listening>,
    pub sessions: u64,
    events: Sender<RawEvent>,
    /// The number of the person's last input; it grows in the key tap.
    revision: Arc<AtomicU64>,
    started: Instant,
    pub gesture: Gesture,
    matcher: Matcher,
    rules: Arc<Mutex<hotkey::Rules>>,
    hotkey_alive: Arc<AtomicBool>,
    hotkey_tried: Option<Instant>,
    paused: bool,
    /// Since when the key has really been released although there was no event about it.
    released_since: Option<Instant>,
    pub mic: Option<Mic>,
    pub mic_tried: Option<Instant>,
    pub mic_restarted: bool,
    /// The microphone was changed in the settings during a recording: the open one must be opened anew after it.
    pub mic_stale: bool,
    pub capture: Option<Capture>,
    /// The last recording was started by a button and not by the key.
    pub by_button: bool,
    /// The dictation is stopped, but its "tail" is still being recorded.
    pub tail: Option<(Instant, Capture)>,
    /// Recordings given to recognition whose outcome has not been reported yet.
    pub pending: HashSet<u64>,
    /// The recording that was stopped because of the length limit.
    pub cut_short: Option<u64>,
    player: Option<Player>,
    pub silence_at: Option<Instant>,
    pub quiet: Quiet,
    /// When to remove the message from the indicator.
    pub clear_at: Option<Instant>,
}

/// This many warnings are kept in the state.
const WARNINGS_KEPT: usize = 16;

impl Controller {
    pub fn new(settings: Settings, links: Links) -> Controller {
        let Links { shared, wake, commands, events, tickets } = links;
        let revision = Arc::new(AtomicU64::new(0));
        let partial_busy = Arc::new(AtomicBool::new(false));
        let early_busy = Arc::new(AtomicBool::new(false));
        let shown_took = Arc::new(AtomicU64::new(0));
        let worker = Worker {
            results: commands.clone(),
            revision: revision.clone(),
            partial_busy: partial_busy.clone(),
            early_busy: early_busy.clone(),
            shown_took: shown_took.clone(),
            tickets: tickets.clone(),
        };
        let (jobs, worker) = worker.spawn();
        let sound_failed = commands.clone();
        // Dictation works without sounds, but the reason must be told.
        let player = Player::new(
            std::env::temp_dir().join("figaro-tones"),
            Arc::new(move |why| {
                let _ = sound_failed.send(Command::Warn(why));
            }),
        );
        let mut controller = Controller {
            gesture: Gesture::new(settings.mode),
            matcher: Matcher::default(),
            rules: Arc::new(Mutex::new(hotkey::Rules::default())),
            hotkey_alive: Arc::new(AtomicBool::new(false)),
            hotkey_tried: None,
            paused: false,
            released_since: None,
            mic: None,
            mic_tried: None,
            mic_restarted: false,
            mic_stale: false,
            capture: None,
            by_button: false,
            tail: None,
            partial_busy,
            partial_at: Instant::now(),
            shown: None,
            shown_took,
            early_busy,
            early_numbers: 0,
            listening: None,
            sessions: 0,
            pending: HashSet::new(),
            cut_short: None,
            player: None,
            silence_at: None,
            quiet: Quiet::default(),
            clear_at: None,
            status: Status { level_db: -120.0, ..Default::default() },
            started: Instant::now(),
            settings,
            shared,
            wake,
            jobs,
            worker,
            tickets,
            events,
            revision,
        };
        match player {
            Ok(player) => controller.player = Some(player),
            Err(why) => controller.warn(why),
        }
        controller
    }

    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    pub fn run(mut self, inbox: Receiver<Command>) {
        self.sync_rules();
        loop {
            let busy = self.capture.is_some() || self.tail.is_some() || self.gesture.is_recording();
            let wait = Duration::from_millis(if busy { 10 } else { 150 });
            match inbox.recv_timeout(wait) {
                Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(command) => self.handle(command),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.tick();
            self.publish();
        }
        self.shut_down();
    }

    /// Returns everything taken from the system and waits for the recognition thread: after leaving this function
    /// the dictation will not do anything more.
    fn shut_down(mut self) {
        self.tickets.shut_down();
        // The tap stays in the system but no longer holds back keys.
        if let Ok(mut rules) = self.rules.lock() {
            rules.paused = true;
        }
        self.release_sound();
        let Controller { jobs, worker, .. } = self;
        drop(jobs);
        if worker.join().is_err() {
            eprintln!("the recognition thread crashed");
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Event(event) => self.event(event),
            Command::Settings(settings) => self.apply(*settings),
            Command::PauseHotkey(paused) => {
                self.paused = paused;
                if paused {
                    self.forbid_live_edits();
                }
                self.matcher.reset();
                self.sync_rules();
            }
            Command::TestStart => {
                if self.capture.is_none() {
                    self.begin(true);
                    self.reveal();
                }
            }
            Command::TestStop => {
                if self.capture.as_ref().is_some_and(|c| c.test) {
                    self.finish();
                }
            }
            Command::Record(true) => {
                if self.capture.is_none() {
                    self.begin(false);
                    self.reveal();
                    self.by_button = self.capture.is_some();
                }
            }
            Command::Record(false) => {
                self.gesture.reset();
                self.finish();
            }
            Command::Cancel => self.cancel_all(),
            Command::Done(done) => self.done(*done),
            Command::Fly(flight) => self.status.flight = Some(Arc::new(*flight)),
            Command::SoFar(session, text) => self.so_far(session, text),
            Command::Warn(why) => self.warn(why),
            Command::Quit => {}
        }
    }

    fn event(&mut self, event: RawEvent) {
        if !self.settings.enabled || self.paused {
            return;
        }
        let Some(input) = self.matcher.feed(event, &self.settings.shortcut, &self.settings.cancel) else { return };
        // While a test from the window is going on, the key does not interfere, except to cancel.
        if self.capture.as_ref().is_some_and(|c| c.test) {
            if input == Input::Cancel {
                self.discard(true);
            }
            return;
        }
        // started by a button, it ends by the next press of the key or of the button
        if self.by_button && self.capture.is_some() {
            match input {
                Input::Cancel => self.discard(true),
                Input::TriggerDown => self.finish(),
                _ => {}
            }
            return;
        }
        let now = self.now_ms();
        let actions = self.gesture.input(input, now);
        self.act(actions);
    }

    fn act(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Begin => self.begin(false),
                Action::Reveal => self.reveal(),
                Action::Finish => self.finish(),
                Action::Discard => self.discard(false),
                Action::Cancel => self.discard(true),
            }
        }
        self.status.locked = self.gesture.is_locked();
    }

    /// From this second, what was typed while speaking is neither erased nor corrected.
    fn forbid_live_edits(&self) {
        self.revision.fetch_add(1, Ordering::SeqCst);
    }

    fn apply(&mut self, settings: Settings) {
        let old = std::mem::replace(&mut self.settings, settings);
        let new = &self.settings;
        if old.microphone != new.microphone || old.avoid_bluetooth_microphone != new.avoid_bluetooth_microphone {
            // A running recording is not interrupted: the microphone will be opened anew after it.
            self.mic_stale = true;
            self.mic_tried = None;
        }
        if old.enabled && !new.enabled {
            self.forbid_live_edits();
        }
        if old.mode != new.mode || old.shortcut != new.shortcut || old.enabled != new.enabled {
            if self.capture.as_ref().is_some_and(|c| !c.test) {
                self.discard(false);
            }
            self.gesture = Gesture::new(self.settings.mode);
            self.matcher.reset();
        }
        self.sync_rules();
    }

    pub fn sync_rules(&mut self) {
        if let Ok(mut rules) = self.rules.lock() {
            rules.trigger = self.settings.shortcut.clone();
            rules.cancel = self.settings.cancel.clone();
            rules.recording = self.capture.is_some();
            rules.paused = self.paused || !self.settings.enabled;
        }
    }

    pub fn resting_phase(&self) -> Phase {
        if self.pending.is_empty() {
            Phase::Idle
        } else {
            Phase::Transcribing
        }
    }

    pub fn fail(&mut self, why: String) {
        self.play(Tone::Error);
        self.status.phase = Phase::Failed;
        self.status.message = why;
        self.clear_at = Some(Instant::now() + Duration::from_millis(3200));
    }

    pub fn warn(&mut self, why: String) {
        eprintln!("dictation: {why}");
        self.status.warnings += 1;
        self.status.recent_warnings.push((self.status.warnings, why));
        let extra = self.status.recent_warnings.len().saturating_sub(WARNINGS_KEPT);
        self.status.recent_warnings.drain(..extra);
    }

    /// Brings back the muted sound.
    pub fn release_sound(&mut self) {
        self.silence_at = None;
        if let Some(why) = self.quiet.release() {
            self.warn(why);
        }
    }

    fn done(&mut self, done: Done) {
        let waited = self.pending.remove(&done.session);
        if done.outcome == Outcome::Cancelled {
            if waited && self.capture.is_none() && self.tail.is_none() {
                self.status.phase = self.resting_phase();
                self.status.message.clear();
            }
            return;
        }
        self.status.finished += 1;
        self.status.report = done.report;
        if !done.text.is_empty() {
            if done.test {
                self.status.test_text = done.text.clone();
            }
            if !done.test && self.settings.hand_over && done.outcome == Outcome::Pasted {
                self.status.handed = Some((self.status.finished, done.text.clone()));
            }
            self.status.last_text = done.text;
        }
        // The next recording is already running: its indicator is not interrupted.
        if self.capture.is_some() {
            return;
        }
        let cut = if self.cut_short == Some(done.session) { tr!(" · only the first 10 minutes were recorded") } else { "" };
        let late = done.stopped.elapsed() > Duration::from_millis(DONE_TONE_AFTER_STOP_MS);
        match done.outcome {
            Outcome::Cancelled => {}
            Outcome::Failed(why) => self.fail(why),
            Outcome::Pasted => {
                if late {
                    self.play(Tone::Done);
                }
                self.status.phase = Phase::Pasted;
                let what = if done.test {
                    tr!("Done")
                } else if self.settings.hand_over {
                    tr!("Passed to the agent")
                } else {
                    tr!("Inserted")
                };
                self.status.message = format!("{what}{cut}");
                self.clear_at = Some(Instant::now() + Duration::from_millis(if cut.is_empty() { 900 } else { 3200 }));
            }
            Outcome::Copied(why) => {
                if late {
                    self.play(Tone::Done);
                }
                self.status.phase = Phase::Copied;
                self.status.message = format!("{why}{cut}");
                self.clear_at = Some(Instant::now() + Duration::from_millis(2600));
            }
        }
    }

    pub fn play(&self, tone: Tone) {
        if let Some(player) = self.player.as_ref().filter(|_| self.settings.sounds) {
            player.play(tone, self.settings.sound_volume);
        }
    }

    /// Sometimes macOS does not report a release (a password field, a pause of the tap): the recording must not go on
    /// forever then.
    fn recover_lost_release(&mut self) {
        let lost = self.matcher.is_active()
            && self.settings.shortcut.is_modifier_only()
            && !self.settings.shortcut.still_held(crate::mac::modifier_flags());
        if !lost {
            self.released_since = None;
            return;
        }
        let since = *self.released_since.get_or_insert_with(Instant::now);
        if since.elapsed() >= Duration::from_millis(STALE_KEY_MS) {
            self.released_since = None;
            self.matcher.reset();
            let now = self.now_ms();
            let actions = self.gesture.input(Input::TriggerUp, now);
            self.act(actions);
        }
    }

    fn tick(&mut self) {
        self.recover_lost_release();
        let now = self.now_ms();
        let actions = self.gesture.tick(now);
        if !actions.is_empty() {
            self.act(actions);
        }
        self.stop_at_limit();
        if self.tail.as_ref().is_some_and(|(at, _)| Instant::now() >= *at) {
            self.flush_tail();
        }
        self.send_partial();
        self.listen_for_pauses();
        self.send_shown();
        if self.silence_at.is_some_and(|at| Instant::now() >= at) {
            self.silence_at = None;
            if self.capture.is_some() {
                if let Err(why) = self.quiet.silence() {
                    self.warn(trf!("Could not mute other sounds: {why}", why = why));
                }
            }
        }
        if let Some(why) = self.quiet.tick() {
            self.warn(why);
        }
        if self.clear_at.is_some_and(|at| Instant::now() >= at) {
            self.clear_at = None;
            self.status.phase = self.resting_phase();
            self.status.message.clear();
        }
        self.keep_hotkey();
        self.keep_mic();
    }

    /// Starts the tap as soon as the permission appears.
    fn keep_hotkey(&mut self) {
        let alive = self.hotkey_alive.load(Ordering::SeqCst);
        let due = self.hotkey_tried.is_none_or(|t| t.elapsed() > Duration::from_secs(2));
        if self.settings.enabled && !alive && due {
            self.hotkey_tried = Some(Instant::now());
            if permissions::accessibility() {
                hotkey::start(self.rules.clone(), self.events.clone(), self.revision.clone(), self.hotkey_alive.clone());
            }
        }
        self.status.hotkey_active = self.settings.enabled && self.hotkey_alive.load(Ordering::SeqCst);
    }

    fn publish(&mut self) {
        let changed = match self.shared.lock() {
            Ok(mut shared) => {
                let changed = shared.phase != self.status.phase
                    || shared.message != self.status.message
                    || shared.warnings != self.status.warnings
                    || shared.hotkey_active != self.status.hotkey_active
                    || shared.finished != self.status.finished
                    || shared.so_far != self.status.so_far
                    || shared.flight.as_ref().map(|f| f.number) != self.status.flight.as_ref().map(|f| f.number)
                    || shared.locked != self.status.locked;
                shared.clone_from(&self.status);
                changed
            }
            Err(_) => false,
        };
        if changed {
            (self.wake)();
        }
    }
}
