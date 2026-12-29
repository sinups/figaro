//! The course of a dictation. Everything runs on its own threads and does not depend on the window: key → recording →
//! recognition → insertion. The program only reads [`Status`] and sends settings.
//!
//! - [`controller`]: the dictation thread: commands, the key and the clock;
//! - [`recording`]: the life of one recording: start, end, cancellation;
//! - [`microphone`]: when the microphone is open;
//! - [`quiet`]: the muted system sound;
//! - [`worker`]: the recognition thread and the queue to it;
//! - [`delivery`]: the final text: where and how to hand it over;
//! - [`early`]: recognizing at a pause while the key is still held;
//! - [`live`]: typing while speaking, and rolling it back;
//! - [`cancel`]: cancellation that both threads see.
mod cancel;
mod controller;
mod delivery;
mod early;
mod live;
mod microphone;
mod quiet;
mod recording;
mod rehearse;
mod report;
mod worker;

pub use rehearse::rehearse;

use crate::settings::Settings;
use crate::shortcut::RawEvent;
use cancel::Tickets;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Listening,
    Transcribing,
    Pasted,
    Copied,
    Failed,
}

/// What flies and where: this text is being inserted now.
#[derive(Clone, Debug)]
pub struct Flight {
    /// The number of the flight, to notice new ones.
    pub number: u64,
    pub text: String,
    /// The caret and the field in Accessibility coordinates.
    pub caret: crate::flight::Rect,
    pub field: Option<crate::flight::Rect>,
    pub intensity: f64,
    /// The window marks here when the words took off, and the insertion waits for them to land.
    pub clock: Arc<crate::flight::Clock>,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub flight: Option<Arc<Flight>>,
    pub phase: Phase,
    /// What to tell the person: why it was copied or what failed.
    pub message: String,
    /// The last warnings with their numbers: while the interface is busy, several may come.
    pub recent_warnings: Vec<(u64, String)>,
    /// How many warnings there have been in all: the number of the last one.
    pub warnings: u64,
    pub level_db: f32,
    /// Dictation is going on without holding the key.
    pub locked: bool,
    /// A test from the window is going on: the text is not inserted anywhere.
    pub test: bool,
    pub test_text: String,
    pub last_text: String,
    /// What is recognized of the running recording by now (`show_while_speaking`); the final text may differ.
    pub so_far: String,
    /// The key tap is working.
    pub hotkey_active: bool,
    pub microphone: String,
    /// How many dictations have finished, to notice new ones.
    pub finished: u64,
    /// The last text handed to the program in `hand_over` mode, with the number of the dictation (`finished`).
    pub handed: Option<(u64, String)>,
    /// About the last dictation for the log: length, loudness, how long recognition took and where the text
    /// went. The words themselves are not here.
    pub report: String,
}

pub type Wake = Arc<dyn Fn() + Send + Sync>;

enum Command {
    Event(RawEvent),
    Settings(Box<Settings>),
    PauseHotkey(bool),
    TestStart,
    TestStop,
    /// A button starts or ends a dictation, without the key.
    Record(bool),
    Cancel,
    Done(Box<Done>),
    Fly(Box<Flight>),
    /// What was said by now in the recording with this number.
    SoFar(u64, String),
    Warn(String),
    Quit,
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Pasted,
    Copied(String),
    Failed(String),
    /// The person changed their mind: there is nothing to insert or report.
    Cancelled,
}

struct Done {
    /// The number of the recording.
    session: u64,
    outcome: Outcome,
    text: String,
    test: bool,
    stopped: Instant,
    report: String,
}

/// The handle of the dictation. When it is dropped, the dictation ends: after that it types and inserts
/// nothing, and its threads are stopped.
pub struct Dictation {
    commands: Sender<Command>,
    status: Arc<Mutex<Status>>,
    tickets: Arc<Tickets>,
    thread: Option<JoinHandle<()>>,
}

impl Dictation {
    pub fn spawn(settings: Settings, wake: Wake) -> Dictation {
        let (commands, inbox) = std::sync::mpsc::channel();
        let status = Arc::new(Mutex::new(Status { level_db: -120.0, ..Default::default() }));
        let tickets = Arc::new(Tickets::default());

        let (events, raw) = std::sync::mpsc::channel::<RawEvent>();
        let forward = commands.clone();
        std::thread::spawn(move || {
            while let Ok(e) = raw.recv() {
                if forward.send(Command::Event(e)).is_err() {
                    break;
                }
            }
        });

        let links = controller::Links { shared: status.clone(), wake, commands: commands.clone(), events, tickets: tickets.clone() };
        let thread = std::thread::Builder::new()
            .name("dictation".into())
            .spawn(move || controller::Controller::new(settings, links).run(inbox))
            .expect("the dictation thread");
        Dictation { commands, status, tickets, thread: Some(thread) }
    }

    pub fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Reading the state from anywhere, for example from the indicator's timer.
    pub fn watcher(&self) -> impl Fn() -> Status + Send + 'static {
        let status = self.status.clone();
        move || status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Cancellation from anywhere: before quitting, to bring back the muted sound. What is already being recognized
    /// is cancelled too: after the call returns, those dictations will not insert anything.
    pub fn canceller(&self) -> impl Fn() + Send + 'static {
        let (commands, tickets) = (self.commands.clone(), self.tickets.clone());
        move || cancel_now(&commands, &tickets)
    }

    pub fn update(&self, settings: Settings) {
        let _ = self.commands.send(Command::Settings(Box::new(settings)));
    }

    /// While a new shortcut is being recorded, the key must not start dictation.
    pub fn pause_hotkey(&self, paused: bool) {
        let _ = self.commands.send(Command::PauseHotkey(paused));
    }

    /// Starts (true) or ends a dictation from anywhere, without the key.
    pub fn recorder(&self) -> impl Fn(bool) + Send + Sync + 'static {
        let commands = self.commands.clone();
        move |on| drop(commands.send(Command::Record(on)))
    }

    pub fn test_start(&self) {
        let _ = self.commands.send(Command::TestStart);
    }

    pub fn test_stop(&self) {
        let _ = self.commands.send(Command::TestStop);
    }

    pub fn cancel(&self) {
        cancel_now(&self.commands, &self.tickets);
    }
}

/// The ban on inserting works at once, and the dictation thread will do the rest (sound, signal, state).
/// If it is already gone, there is nothing to cancel.
fn cancel_now(commands: &Sender<Command>, tickets: &Tickets) {
    tickets.cancel_all();
    let _ = commands.send(Command::Cancel);
}

impl Drop for Dictation {
    fn drop(&mut self) {
        // First the ban on any input, then the wait until the threads see it and finish.
        self.tickets.shut_down();
        let _ = self.commands.send(Command::Quit);
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the dictation thread crashed");
        }
    }
}
