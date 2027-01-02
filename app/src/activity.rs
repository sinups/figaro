//! What the engine is doing, worked out from its `watch` events: the phase the
//! window and the agent's cursor show, and the runs with their steps. Shared by
//! the window (`src/win/`) and the agent's cursor (`src/overlay/`).

use crate::{tr, trf};
use serde_json::Value;
use crate::engine::protocol::{How, ShowAct};
use crate::engine::Rect;
use std::time::{Duration, Instant};

/// A plan that takes longer than this is no longer "thinking": the agent went away.
pub const THINKING_MAX: Duration = Duration::from_secs(120);
const RUNS_KEPT: usize = 30;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// No engine process.
    Offline,
    Idle,
    /// The agent asked for a fresh frame.
    Looking,
    /// The frame went to the agent; it plans the next steps.
    Thinking,
    Working,
    /// The person took the mouse or pressed Esc: the run stopped.
    Paused,
    Error,
    Done,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Phase::Offline => tr!("Asleep"),
            Phase::Idle => tr!("Ready for a task"),
            Phase::Looking => tr!("Looking at the screen"),
            Phase::Thinking => tr!("Thinking"),
            Phase::Working => tr!("Working"),
            Phase::Paused => tr!("Paused"),
            Phase::Error => tr!("Error"),
            Phase::Done => tr!("Done"),
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Phase::Offline => tr!("Wakes by itself when you give a command by voice or from a chat"),
            Phase::Idle => tr!("Say what to do or write it in a chat"),
            Phase::Looking => tr!("Capturing the screen to see what is on it"),
            Phase::Thinking => tr!("Deciding what to press next"),
            Phase::Working => tr!("Clicking, typing and checking the result"),
            Phase::Paused => tr!("You stopped it. Give a new command to go on"),
            Phase::Error => tr!("The step did not finish as expected. Review the result before trying again"),
            Phase::Done => tr!("The steps finished. Review the observed result in Workspace"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Step {
    pub n: u64,
    pub cmd: String,
    /// What it does in words, with the control's name, when the engine said so (`show`).
    pub words: String,
    pub status: Option<String>,
    pub code: Option<String>,
    pub reason: Option<String>,
    pub message: String,
    pub checks: Vec<(String, String, String)>,
    pub exec_ms: f64,
    pub wait_ms: f64,
}

impl Step {
    /// Keep the same evidence and timings in live activity and the pilot history.
    fn finish(&mut self, v: &Value) {
        self.status = v.get("status").and_then(|x| x.as_str()).map(String::from);
        self.code = v.get("code").and_then(|x| x.as_str()).map(String::from);
        self.reason = v.get("reason").and_then(|x| x.as_str()).map(String::from);
        self.message = v.get("message").and_then(|x| x.as_str()).unwrap_or_default().to_string();
        let m = &v["metrics"];
        let f = |k: &str| m.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
        self.exec_ms = f("execution_ms");
        self.wait_ms = f("readiness_wait_ms") + f("barrier_wait_ms") + f("expect_ms") + f("effect_wait_ms");
        self.checks = v
            .get("checks")
            .and_then(|c| c.as_array())
            .map(|a| {
                a.iter()
                    .map(|c| {
                        let g = |k: &str| c.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
                        (g("kind"), g("verdict"), g("detail"))
                    })
                    .collect()
            })
            .unwrap_or_default();
    }
}

#[derive(Clone, Debug)]
pub struct Run {
    pub scenario: String,
    pub clock: String,
    pub steps: Vec<Step>,
    /// code, reason, note
    pub escalation: Option<(String, String, String)>,
    pub finished: bool,
    pub protocol_errors: Vec<String>,
}

impl Run {
    pub fn succeeded(&self) -> bool {
        self.escalation.is_none()
            && self.protocol_errors.is_empty()
            && !self.steps.is_empty()
            && self.steps.iter().all(|s| s.status.as_deref() == Some("succeeded"))
    }
    /// The person took over: Esc, `stop`, their mouse, or a screen gone stale because of it.
    pub fn stopped_by_person(&self) -> bool {
        self.escalation.as_ref().is_some_and(|e| matches!(e.0.as_str(), "user_input" | "stop") || e.1 == "user_input")
    }
}

/// What the agent's cursor shows when it shows what it is doing: the last `show` event.
#[derive(Clone, Debug)]
pub struct Shown {
    pub step: u64,
    pub act: ShowAct,
    pub how: Option<How>,
    /// Every step shown has its own, the same step again too.
    pub nth: u32,
    /// The page is scrolled up.
    pub up: bool,
    /// Desktop points; None while the system pointer does the moving.
    pub at: Option<(f64, f64)>,
    pub frame: Option<Rect>,
    pub words: String,
    pub since: Instant,
    /// When the step was carried out (a click made, the text typed).
    pub acted: Option<Instant>,
    /// While typing the cursor goes this far to the right, in this time.
    pub along: (f64, Duration),
    /// The person is asked about this very thing: the frame stays on it.
    pub asking: bool,
}

impl Shown {
    /// Where the cursor is now: with the text, as it goes in.
    pub fn place(&self) -> Option<(f64, f64)> {
        let (far, time) = self.along;
        let k = if time.is_zero() { 0.0 } else { (self.since.elapsed().as_secs_f64() / time.as_secs_f64()).min(1.0) };
        self.at.map(|(x, y)| (x + far * k, y))
    }
}

/// How far and how long the cursor goes with `text` typed at `at` in `frame`.
fn typing(text: &str, at: Option<(f64, f64)>, frame: Option<Rect>) -> (f64, Duration) {
    let n = text.lines().next().unwrap_or("").chars().count() as f64;
    let room = match (at, frame) {
        (Some((x, _)), Some(f)) => (f.x1 - x - 10.0).max(0.0),
        _ => 260.0,
    };
    ((n * 8.0).min(room), Duration::from_secs_f64((n * 0.022).min(1.0)))
}

/// Plain words for a `show` event.
fn show_words(act: ShowAct, how: Option<How>, text: &str) -> String {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match act {
        ShowAct::Aim if how == Some(How::Right) && t.is_empty() => tr!("Right-clicking").into(),
        ShowAct::Aim if how == Some(How::Right) => trf!("Right-clicking “{}”", t),
        ShowAct::Aim if how == Some(How::Double) && t.is_empty() => tr!("Double-clicking").into(),
        ShowAct::Aim if how == Some(How::Double) => trf!("Double-clicking “{}”", t),
        ShowAct::Drag | ShowAct::Drop => tr!("Dragging").into(),
        ShowAct::Move => tr!("Moving the pointer").into(),
        ShowAct::Aim | ShowAct::Press if t.is_empty() => tr!("Pressing").into(),
        ShowAct::Aim | ShowAct::Press => trf!("Pressing “{}”", t),
        ShowAct::Type | ShowAct::Typed => trf!("Typing “{}”", t),
        ShowAct::Key => trf!("Pressing {}", key_words(&t)),
        ShowAct::Scroll => tr!("Scrolling").into(),
    }
}

/// A step's command in words, for the window.
pub fn step_words(cmd: &str) -> String {
    use crate::dsl::Command;
    let cmd = crate::secret::dots(cmd);
    match crate::dsl::parse_line(&cmd) {
        Ok(Command::Click { count, button, .. }) => match (button, count) {
            (crate::dsl::Button::Right, _) => tr!("Right-clicking").into(),
            (_, 2) => tr!("Double-clicking").into(),
            _ => tr!("Pressing").into(),
        },
        Ok(Command::Set { to, .. }) => set_words(to),
        Ok(Command::Text(t)) => show_words(ShowAct::Type, None, &t),
        Ok(Command::Key(k)) => show_words(ShowAct::Key, None, &k.join("+")),
        Ok(Command::Hold(k)) => trf!("Holding {}", key_words(&k.join("+"))),
        Ok(Command::Release) => tr!("Releasing the keys").into(),
        Ok(Command::Scroll { .. }) => show_words(ShowAct::Scroll, None, ""),
        Ok(Command::Move { .. }) => tr!("Moving the pointer").into(),
        Ok(Command::Down(_)) => tr!("Holding the mouse button").into(),
        Ok(Command::Up { .. }) => tr!("Releasing the mouse button").into(),
        Ok(Command::Sleep(_) | Command::Wait(_)) => tr!("Waiting").into(),
        _ => cmd.to_string(),
    }
}

fn set_words(to: crate::dsl::To) -> String {
    use crate::dsl::To;
    match to {
        To::Value(v) => trf!("Setting to {}", v),
        To::On(true) => tr!("Switching on").into(),
        To::On(false) => tr!("Switching off").into(),
        To::Open(true) => tr!("Opening a section").into(),
        To::Open(false) => tr!("Closing a section").into(),
        To::Selected => tr!("Selecting").into(),
        To::Text(t) if t.is_empty() => tr!("Clearing a field").into(),
        To::Text(t) => trf!("Entering “{}”", t.split_whitespace().collect::<Vec<_>>().join(" ")),
    }
}

/// `cmd+shift+n` → `⇧⌘N`.
fn key_words(keys: &str) -> String {
    let (mut mods, mut rest) = (Vec::new(), Vec::new());
    for k in keys.split('+').map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty()) {
        match k.as_str() {
            "ctrl" | "control" => mods.push((0, "⌃")),
            "alt" | "option" | "opt" => mods.push((1, "⌥")),
            "shift" => mods.push((2, "⇧")),
            "cmd" | "command" | "meta" => mods.push((3, "⌘")),
            "return" | "enter" => rest.push("Return".to_string()),
            "escape" | "esc" => rest.push("Esc".into()),
            "tab" => rest.push("Tab".into()),
            "space" => rest.push(tr!("space").into()),
            "backspace" | "delete" => rest.push("⌫".into()),
            "up" => rest.push("↑".into()),
            "down" => rest.push("↓".into()),
            "left" => rest.push("←".into()),
            "right" => rest.push("→".into()),
            _ => rest.push(k.to_uppercase()),
        }
    }
    mods.sort();
    mods.iter().map(|m| m.1).collect::<String>() + &rest.join("+")
}

/// The phase and the runs, updated event by event.
/// How far the person's words to it are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hears {
    Listening,
    Recognizing,
    Heard,
    /// Nothing was caught.
    Missed,
    /// They are pleased with it: no command, a kind word.
    Praised,
}

impl Hears {
    /// How long it is shown; None: for as long as it lasts.
    fn hold(self) -> Option<Duration> {
        match self {
            Hears::Listening | Hears::Recognizing => None,
            Hears::Heard | Hears::Missed => Some(Duration::from_millis(800)),
            Hears::Praised => Some(PRAISED),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Speech {
    pub hears: Hears,
    /// How loud, from 0 to 1.
    pub level: f32,
    pub since: Instant,
}

/// It is glad for this long.
pub const PRAISED: Duration = Duration::from_millis(3000);

pub struct Activity {
    pub phase: Phase,
    pub phase_since: Instant,
    pub runs: Vec<Run>,
    /// When the last click of a run was made (the cursor draws a ring there).
    pub last_click: Option<Instant>,
    pub shown: Option<Shown>,
    /// It has done something since the task began, not only thought about it.
    pub acted: bool,
    /// It has asked the person something and waits for the answer.
    pub waits: bool,
    /// It waits until the person leaves this program, to press or type in it.
    pub leaves: Option<String>,
    /// Open tasks (the pilot's), the model's thinking included.
    pub tasks: u32,
    /// The person speaks to it, as the ear tells.
    pub speech: Option<Speech>,
    /// The person said stop: why and when. Until the next task or run.
    pub stopped: Option<(String, Instant)>,
    /// What it does, or has just done, without the mouse and the keys.
    pub does: Option<Does>,
    pub ended: Option<Instant>,
}

/// Work that leaves no trace of a hand on the screen: files put in order, a program opened.
#[derive(Clone, Debug)]
pub struct Does {
    pub files: bool,
    pub words: String,
    pub since: Instant,
    pub over: bool,
}

/// It is over in a blink, so it is shown for this long; the work itself does not wait.
const DOES: Duration = Duration::from_millis(1500);

impl Default for Activity {
    fn default() -> Self {
        Activity { phase: Phase::Offline, phase_since: Instant::now(), runs: Vec::new(), last_click: None, shown: None, acted: false, waits: false, leaves: None, tasks: 0, speech: None, stopped: None, does: None, ended: None }
    }
}

impl Activity {
    pub fn set_phase(&mut self, p: Phase) {
        if self.phase != p {
            self.phase = p;
            self.phase_since = Instant::now();
        }
    }

    /// The engine process appeared or went away.
    pub fn connected(&mut self, yes: bool) {
        if !yes {
            if let Some(r) = self.runs.last_mut() {
                r.finished = true;
            }
            // its tasks went with it
            self.tasks = 0;
            self.speech = None;
            self.set_phase(Phase::Offline);
        } else if self.phase == Phase::Offline {
            self.set_phase(Phase::Idle);
        }
    }

    /// The agent has the screen: the menu bar says “Esc to stop”.
    pub fn fulfilled(&self) -> Option<Instant> {
        self.ended.filter(|t| self.phase == Phase::Done && *t == self.phase_since && !self.in_control())
    }

    pub fn in_control(&self) -> bool {
        self.phase != Phase::Offline && self.stopped.is_none() && (self.tasks > 0 || matches!(self.phase, Phase::Looking | Phase::Thinking | Phase::Working))
    }

    /// The button is down on something it carries.
    pub fn drags(&self) -> bool {
        self.in_control() && self.shown.as_ref().is_some_and(|s| s.act == ShowAct::Drag && s.acted.is_none())
    }

    /// The work without a hand to show now. A step of the mouse or the keys comes before it.
    pub fn doing(&self) -> Option<&Does> {
        self.does.as_ref().filter(|d| (d.since.elapsed() < DOES || !d.over && self.tasks > 0) && self.stopped.is_none() && self.shown.as_ref().is_none_or(|n| n.since < d.since))
    }

    /// What it shows of the person's words now.
    pub fn hearing(&self) -> Option<Speech> {
        self.speech.filter(|s| s.hears.hold().is_none_or(|h| s.since.elapsed() < h))
    }

    /// Time passing: a plan that never came is no longer thinking.
    pub fn tick(&mut self) {
        if self.phase == Phase::Thinking && self.phase_since.elapsed() > THINKING_MAX {
            self.set_phase(Phase::Idle);
        }
    }

    /// The plain words for why the last run stopped, for the cursor's label.
    pub fn problem(&self) -> Option<String> {
        let r = self.runs.last()?;
        let (code, _, _) = r.escalation.as_ref()?;
        let plain = explain(code);
        Some(if plain.is_empty() { code.clone() } else { plain.to_string() })
    }

    fn request(&mut self, cmd: &str) {
        if cmd == "observe" {
            return self.set_phase(Phase::Looking);
        }
        if cmd != "run" {
            return;
        }
        self.acted = true;
        self.runs.push(Run {
            scenario: String::new(),
            clock: clock_now(),
            steps: Vec::new(),
            escalation: None,
            finished: false,
            protocol_errors: Vec::new(),
        });
        if self.runs.len() > RUNS_KEPT {
            self.runs.remove(0);
        }
        self.set_phase(Phase::Working);
    }

    pub fn apply(&mut self, v: &Value) {
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let n = |k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
        match s("type").as_str() {
            "shutdown" => self.set_phase(Phase::Offline),
            "task" if v.get("on").and_then(|o| o.as_bool()) == Some(true) => {
                self.tasks += 1;
                self.shown = None;
                self.acted = false;
                self.waits = false;
                self.leaves = None;
                self.stopped = None;
                self.set_phase(Phase::Thinking);
            }
            "speech" => {
                let level = v["level"].as_f64().unwrap_or(0.0) as f32;
                let was = self.speech.take();
                self.speech = match serde_json::from_value(v["look"].clone()) {
                    Ok(hears) => Some(Speech { hears, level, since: was.filter(|w| w.hears == hears).map_or_else(Instant::now, |w| w.since) }),
                    // it is over: whether it was heard stays for a moment
                    Err(_) => was.filter(|w| w.hears.hold().is_some()),
                };
            }
            "does" => match v["act"].as_str() {
                Some(act) => {
                    self.acted = true;
                    self.does = Some(Does { files: act == "files", words: s("text"), since: Instant::now(), over: false });
                }
                None => {
                    if let Some(d) = &mut self.does {
                        d.over = true;
                    }
                }
            },
            "leaving" => self.leaves = v["app"].as_str().map(str::to_string),
            "task" => {
                self.leaves = None;
                self.tasks = self.tasks.saturating_sub(1);
                if self.tasks == 0 && self.stopped.is_none() && v["well"] == true {
                    // “Done” is news now: after the last step the model looked and thought on
                    (self.phase, self.phase_since) = (Phase::Done, Instant::now());
                    self.ended = Some(self.phase_since);
                }
                // a task that ended without a run (no steps) leaves nothing to think about
                if self.tasks == 0 && matches!(self.phase, Phase::Looking | Phase::Thinking) {
                    self.set_phase(Phase::Idle);
                }
            }
            "stopped" => {
                self.leaves = None;
                self.stopped = Some((s("why"), Instant::now()));
                self.set_phase(Phase::Paused);
            }
            // an agent outside a task drew its answer: nobody is at work
            "answered" => self.set_phase(Phase::Idle),
            // it was on its way when the person said stop
            "request_done" if self.stopped.is_some() => {
                if let Some(r) = self.runs.last_mut() {
                    r.finished = true;
                }
                self.set_phase(Phase::Paused);
            }
            // while a question is open the pilot looks whether the person has done what it asks:
            // that is waiting, not work
            "request" | "request_done" if self.waits && s("cmd") == "observe" => {}
            "request" => {
                self.stopped = None;
                self.waits = false;
                self.request(&s("cmd"));
            }
            "request_done" if s("cmd") == "observe" => self.set_phase(Phase::Thinking),
            "show" => {
                let get = |k: &str| v.get(k).cloned().unwrap_or(Value::Null);
                let Ok(act) = serde_json::from_value::<ShowAct>(get("act")) else { return };
                let now = Instant::now();
                if matches!(act, ShowAct::Typed | ShowAct::Drop) {
                    if let Some(sh) = self.shown.as_mut().filter(|sh| sh.step == n("step") || act == ShowAct::Drop) {
                        sh.acted = Some(now);
                    }
                } else if act == ShowAct::Press {
                    self.last_click = Some(now);
                    if let Some(sh) = self.shown.as_mut() {
                        sh.acted = Some(now);
                        // the control refused Accessibility: the pointer did it after all
                        sh.at = serde_json::from_value(get("at")).unwrap_or(None);
                    }
                } else {
                    if act == ShowAct::Drag {
                        self.last_click = Some(now);
                    }
                    // keys, and text with no field to see, go where the last step was: the cursor
                    // stays there, also from one run of a task to the next
                    let last = self.shown.as_ref().filter(|_| self.tasks > 0 || self.runs.last().is_some_and(|r| r.steps.len() > 1)).and_then(|p| p.place());
                    let at = serde_json::from_value(get("at")).unwrap_or(None).or(last.filter(|_| matches!(act, ShowAct::Key | ShowAct::Type)));
                    // what is dragged goes with the pointer
                    let at = at.filter(|_| act != ShowAct::Drag);
                    let frame = serde_json::from_value(get("frame")).unwrap_or(None);
                    let how = serde_json::from_value(get("how")).unwrap_or(None);
                    let words = show_words(act, how, &s("text"));
                    if let Some(st) = self.runs.last_mut().and_then(|r| r.steps.iter_mut().find(|x| x.n == n("step"))) {
                        st.words = words.clone();
                    }
                    let nth = self.shown.as_ref().map_or(0, |s| s.nth.wrapping_add(1));
                    self.shown = Some(Shown {
                        step: n("step"),
                        act,
                        how,
                        nth,
                        up: act == ShowAct::Scroll && s("text") == "up",
                        at,
                        frame,
                        along: if act == ShowAct::Type { typing(&s("text"), at, frame) } else { Default::default() },
                        words,
                        since: now,
                        acted: None,
                        asking: false,
                    });
                }
            }
            "asking" => {
                self.waits = v.get("on").and_then(|o| o.as_bool()) == Some(true);
                let frame: Option<Rect> = serde_json::from_value(v.get("frame").cloned().unwrap_or(Value::Null)).unwrap_or(None);
                if let (Some(true), Some(f)) = (v.get("on").and_then(|o| o.as_bool()), frame) {
                    // a character waits at what the question is about, the drop stays at the pointer
                    let at = crate::overlay::flight::character().then(|| f.center());
                    self.shown = Some(Shown { step: 0, act: ShowAct::Aim, how: None, nth: 0, up: false, at, frame, words: tr!("Waiting for your answer").into(), since: Instant::now(), acted: None, along: Default::default(), asking: true });
                } else if let Some(sh) = self.shown.as_mut() {
                    sh.asking = false;
                }
            }
            "request_done" if s("cmd") == "run" => {
                if let Some(r) = self.runs.last_mut() {
                    r.finished = true;
                    let ok = r.succeeded();
                    let paused = r.stopped_by_person();
                    self.set_phase(if ok {
                        Phase::Done
                    } else if paused {
                        Phase::Paused
                    } else {
                        Phase::Error
                    });
                }
            }
            "queued" => {
                if let Some(r) = self.runs.last_mut() {
                    if let Some(sc) = v.get("start").and_then(|x| x.as_str()) {
                        r.scenario = sc.to_string();
                    } else {
                        r.steps.push(Step { n: n("step"), cmd: s("cmd"), ..Default::default() });
                    }
                }
            }
            "result" => {
                let cmd = s("command");
                // a step that failed lets go of everything
                if let Some(sh) = self.shown.as_mut().filter(|sh| sh.act == ShowAct::Drag && s("status") != "succeeded") {
                    sh.acted.get_or_insert_with(Instant::now);
                }
                // a step shown while it shows what it is doing had its click marked as it happened
                let mut marked = false;
                if let Some(sh) = self.shown.as_mut().filter(|sh| sh.step == n("step") && self.phase == Phase::Working) {
                    marked = true;
                    // what it drags it holds until the button is up
                    if sh.act != ShowAct::Drag {
                        sh.acted.get_or_insert_with(Instant::now);
                    }
                }
                if !marked && s("status") == "succeeded" && (cmd.starts_with("click") || cmd.starts_with("set ") || cmd.starts_with("doubleclick") || cmd.starts_with("tripleclick")) {
                    self.last_click = Some(Instant::now());
                }
                if let Some(r) = self.runs.last_mut() {
                    let step = n("step");
                    let i = match r.steps.iter().position(|x| x.n == step) {
                        Some(i) => i,
                        None => {
                            r.steps.push(Step { n: step, cmd, ..Default::default() });
                            r.steps.len() - 1
                        }
                    };
                    let st = &mut r.steps[i];
                    st.finish(v);
                }
            }
            "escalate" => {
                if let Some(r) = self.runs.last_mut() {
                    r.escalation = Some((s("code"), s("reason"), s("note")));
                }
            }
            "protocol_error" => {
                if let Some(r) = self.runs.last_mut() {
                    r.protocol_errors.push(s("message"));
                }
            }
            _ => {}
        }
    }
}

#[cfg(windows)]
pub fn clock_now() -> String {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}

#[cfg(unix)]
pub fn clock_now() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// A command the person gave the pilot, as its log tells it: one entry, however many runs it took.
#[derive(Clone, Debug, Default)]
pub struct Told {
    pub text: String,
    pub clock: String,
    pub went_on: bool,
    pub steps: Vec<Step>,
    /// Worked, what came of it or why not, and whether it can be gone on with.
    pub end: Option<(bool, String, bool)>,
    /// It was stopped, by the person or by a limit; else a task that did not work failed by itself.
    pub stopped: bool,
    /// The question it waits with, until it is answered.
    pub asks: Option<String>,
}

/// The commands in the pilot's log, the first first.
pub fn told(log: &str) -> Vec<Told> {
    let mut all: Vec<Told> = Vec::new();
    // the steps of the reply being carried out: its words come after them
    let mut round: Vec<usize> = Vec::new();
    for v in log.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let open = all.last_mut().filter(|t| t.end.is_none());
        match s("type").as_str() {
            "task" => {
                round.clear();
                all.push(Told { text: s("text"), clock: s("clock"), went_on: v["went_on"] == true, ..Told::default() });
            }
            "engine" if v["event"]["type"] == "result" => {
                if let Some(t) = open {
                    let e = &v["event"];
                    let g = |k: &str| e[k].as_str().map(String::from);
                    round.push(t.steps.len());
                    let mut step = Step { n: e["step"].as_u64().unwrap_or(0), cmd: g("command").unwrap_or_default(), ..Step::default() };
                    step.finish(e);
                    t.steps.push(step);
                }
            }
            "plan" => {
                let words: Vec<&str> = v["do"].as_array().map(|a| a.iter().filter_map(|w| w.as_str()).collect()).unwrap_or_default();
                let ran = std::mem::take(&mut round);
                if let Some(t) = open.filter(|_| ran.len() <= words.len()) {
                    for (k, w) in ran.into_iter().zip(words) {
                        t.steps[k].words = w.to_string();
                    }
                }
            }
            "ask" | "confirm" => {
                if let Some(t) = open {
                    t.asks = Some(s("question"));
                }
            }
            "ask_answer" | "confirm_answer" => {
                if let Some(t) = open {
                    t.asks = None;
                }
            }
            "task_done" => {
                if let Some(t) = open {
                    t.asks = None;
                    t.stopped = v["state"] == "canceled" || crate::pilot::says_stopped(&s("summary"));
                    t.end = Some((v["ok"] == true, s("summary"), v["left"] == true));
                }
            }
            _ => {}
        }
    }
    all
}

/// Plain words for the codes an agent gets back.
pub fn explain(code: &str) -> &'static str {
    match code {
        "no_effect" => tr!("Nothing changed on the screen"),
        "repeated_no_effect" => tr!("The same step changed nothing again, repeat refused"),
        "user_input" => tr!("You took over with the mouse or keyboard"),
        "stop" => tr!("You stopped the task"),
        "person_spoke" => tr!("You said something new"),
        "app_in_front" => tr!("You were in this program yourself"),
        "stale_context" => tr!("The screen changed since the agent saw it"),
        "expect_failed" => tr!("The expected result did not appear"),
        "expect_unavailable" => tr!("No way to check the expected result"),
        "readiness_timeout" => tr!("What the step waited for did not come, nothing was pressed"),
        "readiness_unavailable" => tr!("Could not tell whether the app was ready, nothing was pressed"),
        "execution_failed" => tr!("The action failed"),
        "invalid_command" => tr!("The command could not be understood"),
        "queue_full" => tr!("Too many steps in the queue"),
        "protocol_error" => tr!("Protocol error"),
        "app_changed" => tr!("The app changed unexpectedly"),
        "dialog_appeared" => tr!("A dialog appeared unexpectedly"),
        "text_not_entered" => tr!("The text did not reach the field"),
        "after_failure" => tr!("Skipped after a failed step"),
        "frame_unknown" => tr!("The agent refers to an unknown frame"),
        "forbidden_app" => tr!("The agent may not touch this app: passwords, a terminal or a sign-in window"),
        "secure_field" => tr!("The agent does not type into password fields"),
        "front_app_unknown" => tr!("Could not tell which app is in front, nothing was sent"),
        "hides_app" => tr!("The key would hide the app's window, it was not pressed"),
        _ => "",
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_figaro_gave_up_is_not_told_as_stopped() {
        let log = r#"{"type":"task","text":"Make a link to a call","clock":"09:44:03"}
{"type":"task_done","ok":false,"left":true,"state":"failed","summary":"It needs an account"}
{"type":"task","text":"Good","clock":"09:45:03"}
{"type":"task_done","ok":false,"left":true,"state":"canceled","summary":"You pressed a key"}
"#;
        let all = told(log);
        // both can be gone on with, only one was stopped
        assert!(all.iter().all(|t| t.end.as_ref().is_some_and(|e| !e.0 && e.2)));
        assert_eq!(all.iter().map(|t| t.stopped).collect::<Vec<_>>(), [false, true]);
    }

    #[test]
    fn saved_task_history_keeps_the_live_result_evidence() {
        let result = serde_json::json!({
            "type": "result", "step": 1, "command": "text Summary", "status": "succeeded",
            "metrics": {"execution_ms": 80, "readiness_wait_ms": 30, "barrier_wait_ms": 120, "expect_ms": 40, "effect_wait_ms": 10},
            "checks": [
                {"kind": "screen_change", "verdict": "confirmed", "detail": "The view changed."},
                {"kind": "text_value", "verdict": "uncertain", "detail": "The field cannot be read."}
            ]
        });
        let mut live = Activity::default();
        live.apply(&serde_json::json!({"type": "request", "cmd": "run"}));
        live.apply(&result);
        let log = format!("{}\n{}\n{}", serde_json::json!({"type": "task", "text": "Write Summary"}),
            serde_json::json!({"type": "engine", "event": result}),
            serde_json::json!({"type": "task_done", "ok": true, "summary": "The action finished."}));
        let saved = told(&log);
        let step = &saved[0].steps[0];
        assert_eq!(step.checks, live.runs[0].steps[0].checks);
        assert_eq!(step.checks[1].1, "uncertain", "a successful dispatch must not erase uncertainty");
        assert_eq!((step.exec_ms, step.wait_ms), (80.0, 200.0));
        let legacy = told("{\"type\":\"task\",\"text\":\"Open Notes\"}\n{\"type\":\"engine\",\"event\":{\"type\":\"result\",\"status\":\"succeeded\"}}");
        assert!(legacy[0].steps[0].checks.is_empty(), "old history must not acquire invented evidence");
    }

    #[test]
    fn a_command_is_one_entry_with_its_steps_in_words_and_its_end() {
        let log = r#"{"type":"task","text":"Посчитай 12 × 7","clock":"09:44:03","went_on":false}
{"type":"engine","event":{"type":"result","step":1,"command":"click 238,349","status":"succeeded"}}
{"type":"engine","event":{"type":"result","step":2,"command":"click 254,349","status":"interrupted","code":"stop","message":"Do not go on unless they ask."}}
{"type":"early","round":1}
{"type":"plan","do":["click «1»","click «2»"]}
{"type":"task_done","ok":false,"left":true,"summary":"Остановлено"}
{"type":"task","text":"Посчитай 12 × 7","clock":"09:44:20","went_on":true}
{"type":"engine","event":{"type":"result","step":1,"command":"open Calculator","status":"succeeded"}}
{"type":"engine","event":{"type":"result","step":1,"command":"click 1,1","status":"succeeded"}}
{"type":"plan","do":["open Calculator"]}
{"type":"task_done","ok":true,"left":false,"summary":"12 × 7 = 84"}
"#;
        let all = told(log);
        assert_eq!(all.len(), 2, "two commands, however many runs");
        assert_eq!((all[0].steps[0].words.as_str(), all[0].steps[1].code.as_deref()), ("click «1»", Some("stop")));
        assert_eq!(all[0].end, Some((false, "Остановлено".into(), true)));
        assert!(all[0].stopped && !all[1].stopped);
        assert!(all[1].went_on && all[1].end.as_ref().is_some_and(|e| e.1 == "12 × 7 = 84"));
        assert!(all[1].steps.iter().all(|s| s.words.is_empty()), "words that do not fit the steps are not given to them");
    }

    #[test]
    fn shown_steps_read_as_words() {
        assert_eq!(key_words("cmd+shift+n"), "⇧⌘N");
        assert_eq!(key_words("return"), "Return");
        assert_eq!(show_words(ShowAct::Type, None, "hello\nworld"), "Typing “hello world”");
        assert_eq!(lang::with(true, || show_words(ShowAct::Type, None, "hello\nworld")), "Печатает «hello world»");
        assert_eq!(show_words(ShowAct::Aim, None, ""), "Pressing");
        assert_eq!(step_words("click 640,380"), "Pressing");
        assert_eq!(step_words("text weather\\n"), "Typing “weather”");
        assert_eq!(step_words("key cmd+,"), "Pressing ⌘,");
        assert_eq!(step_words("scroll 300"), "Scrolling");
        assert_eq!(step_words("nonsense"), "nonsense");
    }

    #[test]
    fn the_agent_is_in_control_from_the_task_to_the_stop() {
        let mut a = Activity::default();
        a.connected(true);
        let mut go = |l: &str| {
            a.apply(&serde_json::from_str(l).unwrap());
            (a.in_control(), a.phase)
        };
        assert_eq!(go(r#"{"type":"task","on":true}"#), (true, Phase::Thinking));
        go(r#"{"type":"request","cmd":"run","token":1}"#);
        go(r#"{"type":"result","step":1,"command":"key a","status":"succeeded","metrics":{}}"#);
        assert_eq!(go(r#"{"type":"request_done","cmd":"run","token":1}"#), (true, Phase::Done), "the model thinks on");
        assert_eq!(go(r#"{"type":"request","cmd":"observe","token":2}"#), (true, Phase::Looking));
        assert_eq!(go(r#"{"type":"stopped","why":"esc"}"#), (false, Phase::Paused));
        // the frame that was on its way does not bring it back
        assert_eq!(go(r#"{"type":"request_done","cmd":"observe","token":2}"#), (false, Phase::Paused));
        assert_eq!(go(r#"{"type":"task","on":false}"#), (false, Phase::Paused));
        // a direct run counts too
        assert_eq!(go(r#"{"type":"request","cmd":"run","token":3}"#), (true, Phase::Working));
        // an engine that went away in the middle of a task leaves nothing behind
        go(r#"{"type":"task","on":true}"#);
        a.connected(false);
        a.connected(true);
        assert!(!a.in_control());
    }

    #[test]
    fn done_is_told_when_the_task_is_over() {
        let over = |looks: bool, end: &str| {
            let mut a = Activity::default();
            a.connected(true);
            let mut go = |l: &str| a.apply(&serde_json::from_str(l).unwrap());
            go(r#"{"type":"task","on":true}"#);
            go(r#"{"type":"request","cmd":"run","token":1}"#);
            go(r#"{"type":"result","step":1,"command":"key a","status":"succeeded","metrics":{}}"#);
            go(r#"{"type":"request_done","cmd":"run","token":1}"#);
            if looks {
                go(r#"{"type":"request","cmd":"observe","token":2}"#);
                go(r#"{"type":"request_done","cmd":"observe","token":2}"#);
            }
            // the model thinks about the result for a while
            a.phase_since = Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
            a.apply(&serde_json::from_str(end).unwrap());
            (a.phase, a.phase_since.elapsed() < Duration::from_secs(1))
        };
        for looks in [false, true] {
            assert_eq!(over(looks, r#"{"type":"task","on":false,"well":true}"#), (Phase::Done, true));
            assert_ne!(over(looks, r#"{"type":"task","on":false,"well":false}"#), (Phase::Done, true));
        }
    }

    #[test]
    fn the_cursor_goes_along_with_the_text_and_stays() {
        let mut a = Activity::default();
        a.connected(true);
        let mut go = |l: &str| {
            a.apply(&serde_json::from_str(l).unwrap());
            a.shown.as_ref().and_then(|s| s.at)
        };
        go(r#"{"type":"task","on":true}"#);
        go(r#"{"type":"request","cmd":"run","token":1}"#);
        go(r#"{"type":"show","step":1,"act":"aim"}"#);
        assert_eq!(go(r#"{"type":"show","step":1,"act":"press","at":[300.0,200.0]}"#), Some((300.0, 200.0)));
        // the next run of the task types into an editor whose field cannot be seen
        go(r#"{"type":"request","cmd":"run","token":2}"#);
        assert_eq!(go(r#"{"type":"show","step":1,"act":"type","text":"Basics"}"#), Some((300.0, 200.0)));
        std::thread::sleep(Duration::from_millis(200));
        let x = a.shown.as_ref().unwrap().place().unwrap().0;
        assert!((x - 348.0).abs() < 0.01, "{}", x);
    }

    #[test]
    fn the_frame_waits_on_what_the_question_is_about() {
        let mut a = Activity::default();
        a.connected(true);
        let mut go = |l: &str| a.apply(&serde_json::from_str(l).unwrap());
        go(r#"{"type":"task","on":true}"#);
        go(r#"{"type":"asking","on":true,"frame":{"x0":10.0,"y0":10.0,"x1":30.0,"y1":20.0}}"#);
        // the frame is on it; the drop stays at the pointer
        assert!(a.shown.as_ref().is_some_and(|s| s.frame.is_some() && s.place().is_none()));
        assert!(a.shown.as_ref().unwrap().asking);
        a.apply(&serde_json::from_str(r#"{"type":"asking","on":false}"#).unwrap());
        assert!(!a.shown.unwrap().asking);
    }

    #[test]
    fn looking_whether_the_person_has_signed_in_is_waiting_not_work() {
        let mut a = Activity::default();
        a.connected(true);
        let mut go = |l: &str| {
            a.apply(&serde_json::from_str(l).unwrap());
            (a.waits, a.phase)
        };
        go(r#"{"type":"task","on":true}"#);
        go(r#"{"type":"asking","on":true,"frame":null}"#);
        for _ in 0..3 {
            assert_eq!(go(r#"{"type":"request","cmd":"observe","token":1}"#), (true, Phase::Thinking));
            assert_eq!(go(r#"{"type":"request_done","cmd":"observe","token":1}"#), (true, Phase::Thinking));
        }
        // answered: the next look is work again
        go(r#"{"type":"asking","on":false}"#);
        assert_eq!(go(r#"{"type":"request","cmd":"observe","token":2}"#), (false, Phase::Looking));
    }

    #[test]
    fn a_task_says_what_it_waits_for_until_it_is_answered() {
        let mut log = String::from("{\"type\":\"task\",\"text\":\"Sign up\",\"clock\":\"09:44:03\"}\n{\"type\":\"ask\",\"question\":\"Type a password\"}\n");
        assert_eq!(told(&log)[0].asks.as_deref(), Some("Type a password"));
        log.push_str("{\"type\":\"ask_answer\",\"heard\":\"\"}\n");
        assert_eq!(told(&log)[0].asks, None);
    }

    #[test]
    fn a_press_marks_the_click_once() {
        let mut a = Activity::default();
        a.connected(true);
        let mut go = |l: &str| a.apply(&serde_json::from_str(l).unwrap());
        go(r#"{"type":"request","cmd":"run","token":1}"#);
        go(r#"{"type":"show","step":1,"act":"aim","at":[10.0,20.0],"frame":{"x0":0.0,"y0":0.0,"x1":30.0,"y1":30.0},"text":"Open"}"#);
        go(r#"{"type":"show","step":1,"act":"press","at":[10.0,20.0]}"#);
        let clicked = a.last_click;
        assert!(clicked.is_some());
        let sh = a.shown.clone().unwrap();
        assert_eq!((sh.at, sh.words.as_str(), sh.acted), (Some((10.0, 20.0)), "Pressing “Open”", clicked));
        assert!(sh.frame.is_some());
        a.apply(&serde_json::from_str(r#"{"type":"result","step":1,"command":"click 1,2","status":"succeeded","metrics":{}}"#).unwrap());
        assert_eq!(a.last_click, clicked, "no second ring when the result comes");
    }
}
