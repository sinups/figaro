//! Who is in control, and how the person takes it back. One place for every
//! source of work: a pilot's task, a direct `engine run`, a planner that thinks.
//!
//! - One Esc of the person, the Stop button or `engine stop` ends it at any
//!   moment. The agent's own Esc carries our mark and does not count.
//! - The person's click, scroll or key ends a pilot's task, also while the model
//!   thinks. Moving the mouse does not: the hand often rests on it.
//!   Nor does the press that sent the task, in its first second (`SENT_GRACE`).
//! - What was stopped stays stopped: nobody looks or acts until the person gives a
//!   new command (a new task) or a direct client is told to go on (`engine resume`).

use std::time::{Duration, Instant};

/// A client that looked at the screen is planning; it counts as in control this long.
pub const PLANNING: Duration = crate::activity::THINKING_MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Esc,
    Button,
    UserInput,
    /// `engine stop`.
    Command,
}

impl Why {
    pub fn name(self) -> &'static str {
        match self {
            Why::Esc => "esc",
            Why::Button => "button",
            Why::UserInput => "user_input",
            Why::Command => "stop",
        }
    }
}

#[derive(Default)]
pub struct Guard {
    /// Open `task` connections.
    tasks: u32,
    running: bool,
    /// A client outside a task observed and now plans.
    planning: Option<Instant>,
    /// The task waits for the person's answer: their hands are free, Esc still counts.
    hands_free: bool,
    /// The question is yes or no: the first Esc is the no, the next one stops.
    asking: bool,
    /// When that no came: the same press must not be taken for the second one.
    declined: Option<Instant>,
    stopped: Option<(Why, Instant)>,
}

/// One press of Esc may be seen twice this close together.
const SAME_PRESS: Duration = Duration::from_millis(120);

/// The person's input since the last poll.
#[derive(Clone, Copy, Default)]
pub struct Input {
    pub esc: bool,
    /// A click, a scroll or a key other than Esc.
    pub touched: bool,
}

impl Guard {
    pub fn begin_task(&mut self) {
        self.tasks += 1;
        self.stopped = None;
        self.hands_free = false;
    }

    pub fn end_task(&mut self) {
        self.tasks = self.tasks.saturating_sub(1);
        self.hands_free = false;
    }

    /// The person asked a direct client to go on after a stop.
    pub fn resume(&mut self) {
        self.stopped = None;
    }

    pub fn hands_free(&mut self, yes: bool) {
        self.hands_free = yes;
        self.asking = false;
    }

    /// A question that Esc answers with no.
    pub fn ask(&mut self) {
        self.hands_free = true;
        self.asking = true;
    }

    /// May an `observe` or a `run` start? The reason when it may not.
    pub fn begin(&mut self, run: bool, _now: Instant) -> Result<(), Why> {
        if let Some((why, _)) = self.stopped {
            return Err(why);
        }
        self.running = run;
        self.planning = None;
        Ok(())
    }

    /// An `observe` (the client plans now) or a `run` ended.
    pub fn end(&mut self, observed: bool, now: Instant) {
        self.running = false;
        self.planning = (observed && self.stopped.is_none()).then_some(now);
    }

    pub fn in_control(&self, now: Instant) -> bool {
        let planning = self.planning.is_some_and(|t| now.duration_since(t) < PLANNING);
        self.stopped.is_none() && (self.tasks > 0 || self.running || planning)
    }

    /// True when there was something to stop.
    pub fn stop(&mut self, why: Why, now: Instant) -> bool {
        if !self.in_control(now) {
            return false;
        }
        self.stopped = Some((why, now));
        self.planning = None;
        true
    }

    /// A drawing for the person is an answer: whoever made it plans nothing more.
    pub fn answered(&mut self) {
        self.planning = None;
    }

    /// One Esc does one thing: while there is work to stop or a question to decline, it is
    /// for that; only otherwise it wipes the drawing. Asked before `poll`.
    pub fn esc_is_free(&self, now: Instant) -> bool {
        let same_press = |t: Instant| now.duration_since(t) < SAME_PRESS;
        !self.in_control(now) && !self.stopped.is_some_and(|(_, t)| same_press(t)) && !self.declined.is_some_and(same_press)
    }

    /// Called many times a second. The reason when the person has just taken over.
    /// `touch_too`: the setting that the person's clicks and keys stop the work.
    pub fn poll(&mut self, i: Input, touch_too: bool, now: Instant) -> Option<Why> {
        if !self.in_control(now) {
            return None;
        }
        let why = if i.esc {
            if std::mem::take(&mut self.asking) {
                self.declined = Some(now);
                return None;
            }
            if self.declined.is_some_and(|t| now.duration_since(t) < SAME_PRESS) {
                return None;
            }
            Why::Esc
        } else if touch_too && self.tasks > 0 && !self.hands_free && i.touched {
            Why::UserInput
        } else {
            return None;
        };
        self.stop(why, now).then_some(why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_esc_stops_and_the_next_one_wipes() {
        let t = Instant::now();
        let mut g = Guard::default();
        assert!(g.esc_is_free(t), "nothing to stop");
        g.begin_task();
        assert!(!g.esc_is_free(t), "this one stops the work");
        assert_eq!(g.poll(Input { esc: true, touched: false }, true, t), Some(Why::Esc));
        assert!(!g.esc_is_free(t + SAME_PRESS / 2), "still the same press");
        assert!(g.esc_is_free(t + SAME_PRESS * 2));
        // an agent that looked, then drew: its Esc is for the drawing, not a stop
        let mut g = Guard::default();
        g.end(true, t);
        assert!(!g.esc_is_free(t));
        g.answered();
        assert!(g.esc_is_free(t));
    }

    const HOLD: Duration = Duration::from_secs(10);

    /// Nothing but, perhaps, a moving mouse.
    const QUIET: Input = Input { esc: false, touched: false };
    const ESC: Input = Input { esc: true, touched: false };
    const KEY: Input = Input { esc: false, touched: true };

    #[test]
    fn esc_means_nothing_while_nobody_works() {
        let mut g = Guard::default();
        assert_eq!(g.poll(ESC, true, Instant::now()), None);
        assert_eq!(g.begin(true, Instant::now()), Ok(()));
    }

    #[test]
    fn one_esc_stops_a_direct_run_and_it_does_not_come_back() {
        let (mut g, t) = (Guard::default(), Instant::now());
        g.begin(true, t).unwrap();
        assert_eq!(g.poll(ESC, true, t), Some(Why::Esc));
        assert_eq!(g.poll(ESC, true, t), None, "one stop, not two");
        g.end(false, t);
        assert_eq!(g.begin(false, t), Err(Why::Esc));
        assert_eq!(g.begin(true, t + HOLD / 2), Err(Why::Esc));
        assert_eq!(g.begin(true, t + HOLD), Err(Why::Esc));
    }

    #[test]
    fn nothing_runs_after_a_stop_until_the_person_gives_a_new_command() {
        let t = Instant::now();
        for why in [Why::Esc, Why::Button, Why::Command, Why::UserInput] {
            let mut g = Guard::default();
            g.begin_task();
            g.begin(true, t).unwrap();
            assert!(g.stop(why, t));
            g.end(false, t);
            g.end_task();
            for later in [t, t + HOLD, t + HOLD * 100] {
                assert_eq!(g.begin(true, later), Err(why), "{:?} at {:?}", why, later - t);
                assert_eq!(g.begin(false, later), Err(why), "{:?}: not even a look", why);
            }
            g.begin_task();
            assert_eq!(g.begin(true, t), Ok(()), "{:?}: a new command goes", why);
        }
    }

    #[test]
    fn a_direct_client_goes_on_only_when_the_person_says_so() {
        let (mut g, t) = (Guard::default(), Instant::now());
        g.begin(true, t).unwrap();
        assert_eq!(g.poll(ESC, true, t), Some(Why::Esc));
        g.end(false, t);
        assert_eq!(g.begin(true, t + HOLD * 100), Err(Why::Esc));
        g.resume();
        assert_eq!(g.begin(true, t), Ok(()));
    }

    #[test]
    fn esc_counts_while_a_client_plans() {
        let (mut g, t) = (Guard::default(), Instant::now());
        g.begin(false, t).unwrap();
        g.end(true, t);
        assert!(g.in_control(t));
        assert!(!g.in_control(t + PLANNING));
        assert_eq!(g.poll(ESC, true, t), Some(Why::Esc));
    }

    #[test]
    fn a_click_or_a_key_ends_a_task_while_the_model_thinks() {
        let (mut g, t) = (Guard::default(), Instant::now());
        g.begin_task();
        g.begin(false, t).unwrap();
        g.end(true, t);
        assert_eq!(g.poll(QUIET, true, t), None);
        assert_eq!(g.poll(KEY, true, t), Some(Why::UserInput));
        // the halted task gets nothing more, however long it waits
        assert_eq!(g.begin(true, t + HOLD * 2), Err(Why::UserInput));
        // the next one does
        g.end_task();
        g.begin_task();
        assert_eq!(g.begin(false, t), Ok(()));
    }

    #[test]
    fn a_question_frees_the_hands_but_not_esc() {
        let (mut g, t) = (Guard::default(), Instant::now());
        g.begin_task();
        g.hands_free(true);
        assert_eq!(g.poll(KEY, true, t), None);
        assert_eq!(g.poll(ESC, true, t), Some(Why::Esc));
    }

    #[test]
    fn esc_answers_no_and_twice_stops() {
        let (mut g, t) = (Guard::default(), Instant::now());
        g.begin_task();
        g.ask();
        assert_eq!(g.poll(ESC, true, t), None);
        assert_eq!(g.poll(ESC, true, t + SAME_PRESS / 2), None, "the same press");
        g.hands_free(false);
        assert_eq!(g.poll(ESC, true, t + SAME_PRESS * 2), Some(Why::Esc));
    }

    #[test]
    fn the_setting_leaves_esc_alone() {
        let (mut g, t) = (Guard::default(), Instant::now());
        g.begin_task();
        assert_eq!(g.poll(KEY, false, t), None);
        assert_eq!(g.poll(ESC, false, t), Some(Why::Esc));
    }
}
