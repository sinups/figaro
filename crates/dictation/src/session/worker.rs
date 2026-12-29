//! The recognition thread: the jobs go one by one, so everything is also inserted in the order it was recorded.
use super::cancel::{Ticket, Tickets};
use super::early::{self, Heard, Verdict};
use super::live::{self, Live, Rollback};
use super::{delivery, report, Command, Done, Outcome};
use crate::engine::Recognizer;
use crate::mac::paste;
use crate::settings::Settings;
use lang::tr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

/// What to say if what was typed while speaking can no longer be removed.
fn left_behind_text() -> &'static str {
    tr!("Some of the words typed while you were speaking are still in the text")
}

pub(super) struct Job {
    /// The number of the recording.
    pub session: u64,
    pub ticket: Ticket,
    pub samples: Vec<f32>,
    pub rate: u32,
    pub settings: Settings,
    pub target: Option<paste::Target>,
    pub test: bool,
    pub stopped: Instant,
    /// When the key was let go: the log counts the wait for the text from here.
    pub released: Instant,
    /// Whether the early text of this recording may answer.
    pub early: Verdict,
}

/// What is given to the recognition thread.
pub(super) enum Work {
    /// What has been said in a recording still running, for typing while speaking.
    Partial(Box<Job>),
    /// What has been said in a recording still running, only to be shown.
    Show(Box<Job>),
    /// What was said by a pause in a recording still running, with the number of this early recognition.
    Early(u64, Box<Job>),
    Final(Box<Job>),
    /// The recording is dropped: remove what was typed.
    Abort(u64),
}

pub(super) struct Worker {
    pub results: Sender<Command>,
    pub revision: Arc<AtomicU64>,
    pub partial_busy: Arc<AtomicBool>,
    pub early_busy: Arc<AtomicBool>,
    pub shown_took: Arc<AtomicU64>,
    pub tickets: Arc<Tickets>,
}

impl Worker {
    pub fn spawn(self) -> (Sender<Work>, JoinHandle<()>) {
        let (jobs, queue) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("dictation-recognition".into())
            // whisper.cpp is deeply recursive.
            .stack_size(8 << 20)
            .spawn(move || self.run(queue))
            .expect("the recognition thread");
        (jobs, thread)
    }

    /// The dictation may no longer answer: it is ending and waits for this thread.
    fn tell(&self, command: Command) {
        let _ = self.results.send(command);
    }

    fn run(self, queue: Receiver<Work>) {
        let mut recognizer = Recognizer::default();
        // What was inserted last time: it decides the space before the next phrase.
        let mut memory = None;
        let mut live: Option<Live> = None;
        // The last early text; it waits for the final job of its recording and goes with any other job's end.
        let mut heard: Option<Heard> = None;
        while let Ok(work) = queue.recv() {
            // The queue is not thrown away by itself when the dictation is dropped: the rest is not done.
            if self.tickets.is_shut_down() {
                break;
            }
            match work {
                Work::Partial(job) => {
                    live::partial(&mut recognizer, &job, &self.revision, &mut live);
                    self.partial_busy.store(false, Ordering::SeqCst);
                }
                Work::Show(job) => {
                    let started = Instant::now();
                    if let Some(text) = early::said(&mut recognizer, &job).map(|(_, text)| text) {
                        self.tell(Command::SoFar(job.session, text));
                    }
                    self.shown_took.store(started.elapsed().as_millis() as u64, Ordering::SeqCst);
                    self.partial_busy.store(false, Ordering::SeqCst);
                }
                Work::Early(number, job) => {
                    heard = early::hear(&mut recognizer, &job, number);
                    if let Some(h) = heard.as_ref().filter(|_| job.settings.show_while_speaking) {
                        self.tell(Command::SoFar(job.session, h.text.clone()));
                    }
                    self.early_busy.store(false, Ordering::SeqCst);
                }
                Work::Abort(session) => {
                    heard.take_if(|h| h.of_session(session));
                    let dropped = live.take_if(|l| l.session == session);
                    if dropped.is_some_and(|l| l.roll_back(&self.revision, &self.tickets) == Rollback::Left) {
                        self.tell(Command::Warn(left_behind_text().into()));
                    }
                }
                Work::Final(job) => {
                    let mut typed = live.take_if(|l| l.session == job.session).filter(Live::has_text);
                    let early = heard.take().filter(|h| h.answers(&job));
                    let (started, was_typed) = (Instant::now(), typed.is_some());
                    let mut delivery = delivery::Delivery { revision: &self.revision, memory: &mut memory, tell: &|c| self.tell(c) };
                    let (mut outcome, text, used) = delivery.process(&mut recognizer, &job, &mut typed, early);
                    let waited = job.released.elapsed();
                    // What was typed and never got its turn is removed after any failure.
                    if typed.is_some_and(|l| l.roll_back(&self.revision, &self.tickets) == Rollback::Left) {
                        match &mut outcome {
                            Outcome::Failed(why) => *why = format!("{why}. {}", left_behind_text()),
                            _ => self.tell(Command::Warn(left_behind_text().into())),
                        }
                    }
                    let report = report::line(&job, &outcome, started.elapsed(), was_typed, (waited, used));
                    let done = Done { session: job.session, outcome, text, test: job.test, stopped: job.stopped, report };
                    self.tell(Command::Done(Box::new(done)));
                }
            }
        }
    }
}
