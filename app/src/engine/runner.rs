//! The step runner: one ordered queue of inbound events, executed strictly one
//! step at a time. Cancels act on queued steps at once; everything else in order.

use super::frames::{Frame, FrameHub, FrameMeta};
use super::fresh::{self, Check, FreshConfig, OwnRegion, StaleHit, Verdict, Zone};
use super::probes::{has_text, Actuator, AxProbe, AxQuery, AxSnapshot, Expect, Found, OcrProbe};
use super::speech::{Speech, SPEAKS};
use super::protocol::{CheckOutcome, CheckVerdict, Confirmed, ElementPx, How, Inbound, Metrics, Outbound, ShowAct, Status, StepResult, StepSpec, Words};
use super::{Clock, Rect};
use crate::dsl::{self, Button, Command, Coord};
use crate::exec::ExecError;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Duration;

const ONE_LINE: &str = "This field cannot take several lines in one step: click it and use text.";

/// How long after a click typing is still meant for the place clicked.
const CLICK_COUNTS: Duration = Duration::from_secs(30);

/// Text, or a key that would change a field; not Escape, nor a shortcut, which may be meant for
/// any program.
fn types_into_field(cmd: &Command) -> bool {
    match cmd {
        Command::Text(_) => true,
        Command::Key(k) => !k.iter().any(|n| matches!(n.to_ascii_lowercase().as_str(), "escape" | "esc" | "cmd" | "command" | "ctrl" | "control" | "alt" | "option" | "opt" | "fn")),
        _ => false,
    }
}

/// A short rest between landing on the target and the press.
const LANDED: Duration = Duration::from_millis(40);
/// A click that changes this many tiles has opened something.
const OPENED_TILES: usize = 40;
/// The screen counts as the same with no more changes than this: a button's highlight.
const CLOSED_TILES: usize = 3;
/// How long what a menu item makes may take to show.
const ITEM_WAIT_MS: u64 = 500;
/// A step waits no longer than this, whatever it asks for.
const LONGEST_WAIT_MS: u64 = 30_000;
/// The keys that save or open: a dialog with a field for the name is what they bring up.
fn asks_for_name(cmd: &Command) -> bool {
    let Command::Key(keys) = cmd else { return false };
    let keys: Vec<String> = keys.iter().map(|k| k.to_lowercase()).collect();
    let Some((last, mods)) = keys.split_last() else { return false };
    matches!(last.as_str(), "s" | "o") && mods.iter().any(|m| matches!(m.as_str(), "cmd" | "command" | "ctrl" | "control")) && mods.iter().all(|m| matches!(m.as_str(), "cmd" | "command" | "ctrl" | "control" | "shift"))
}

/// How far a `scroll` to some words goes between two looks, and how long the view may take to
/// start moving and to come to rest.
const SCROLL_PART: i32 = 360;
const SCROLL_STARTS_MS: u64 = 60;
const SCROLL_REST_MS: u64 = 600;
/// The screen counts as settled once nothing moved on it for this long: shorter than this is
/// the pause between a window and what is drawn into it.
const STILL_MS: u64 = 250;
/// One tile in so many has to change for a page to count as come.
const PAGE_PART: usize = 100;
/// Less than that changed: it may be only the button pressed, with the page still to come.
const PART_STILL_MS: u64 = 500;
/// How old the frame before a step into a named field may be, µs.
const LAST_FRAME_US: u64 = 300_000;
/// Between two looks for the words a `sleep` waits for: recognition is not free.
const LOOK_EVERY_MS: u64 = 500;
/// Between two looks at whether the screen is still during a `sleep`.
const STILL_LOOK_MS: u64 = 100;
/// So few tiles are a blinking caret, not a page that loads.
const CARET_TILES: usize = 2;
/// Screenshots kept in `frames`: enough for the rounds still being looked at.
const FRAMES_KEPT: usize = 20;
/// `journal.jsonl` past this is cut to its newest half when the engine starts.
const JOURNAL_MOST: u64 = 8 << 20;

/// How long a step may wait: as asked, within [`LONGEST_WAIT_MS`].
fn wait_ms(asked: Option<u64>, default: u64) -> u64 {
    asked.unwrap_or(default).min(LONGEST_WAIT_MS)
}

#[derive(Clone, Debug)]
pub struct EngineConfig {
    pub fresh: FreshConfig,
    /// Consecutive calm frames that end a barrier.
    pub stable_frames: u32,
    /// "Calm": less than this share of tiles changed between two frames.
    pub stable_fraction: f64,
    pub barrier_min_ms: u64,
    pub barrier_timeout_ms: u64,
    pub expect_timeout_ms: u64,
    pub expect_poll_ms: u64,
    /// Pause between frames while waiting on a barrier.
    pub frame_interval_ms: u64,
    pub max_queue: usize,
    /// Pointer movement between two frames, not ours, that counts as the person's input.
    pub user_move_pt: f64,
    /// Journal (`journal.jsonl`) and escalation frames go here.
    pub out_dir: Option<PathBuf>,
    /// After a click or Return, how long (from the end of the action) to wait for
    /// any visible or AX change before the step is `no_effect`.
    pub no_effect_grace_ms: u64,
    /// The same step that changed nothing this many times in a row is refused.
    pub no_effect_repeat_limit: u32,
    /// Input is refused when the frontmost app cannot be told. Off only in dry
    /// runs, where nothing is sent and AX may be unavailable.
    pub require_known_app: bool,
    /// Press native buttons through Accessibility instead of moving the pointer.
    pub ax_press: bool,
    /// When it shows what it is doing: how long the agent's cursor flies to a control before it
    /// is pressed; 0 shows nothing. Shared: the daemon sets it before every run.
    pub show_ms: Arc<AtomicU64>,
    /// Tell the log when each step begins and how it ends: its number, kind and time, never
    /// its text or target. Where the engine hung is seen there.
    pub log_steps: bool,
    /// The person said stop: no further step, and no waiting for this one's result.
    pub stop: Arc<AtomicBool>,
    /// The person speaks to the task under way.
    pub speech: Arc<Speech>,
}

impl Default for EngineConfig {
    fn default() -> Self {
        EngineConfig {
            fresh: FreshConfig::default(),
            stable_frames: 2,
            stable_fraction: 0.005,
            barrier_min_ms: 80,
            barrier_timeout_ms: 3000,
            expect_timeout_ms: 3000,
            expect_poll_ms: 100,
            frame_interval_ms: 50,
            max_queue: 256,
            user_move_pt: 2.0,
            out_dir: None,
            no_effect_grace_ms: 1500,
            no_effect_repeat_limit: 2,
            require_known_app: true,
            ax_press: true,
            show_ms: Arc::new(AtomicU64::new(0)),
            log_steps: false,
            stop: Arc::new(AtomicBool::new(false)),
            speech: Arc::default(),
        }
    }
}

fn spoke() -> Failure {
    Failure { status: Status::Skipped, code: "person_spoke", reason: None, message: "The person has just said something new to the task, so this step was not done, or a pause was cut short. Go by their words.".into() }
}

/// What a `sleep` has seen of the screen so far.
struct Stillness {
    since: u64,
    moved: bool,
    last: Option<Frame>,
}

/// Does a step the person's presence stopped leave nothing half done? A text may be in part typed.
fn untouched(cmd: &Command) -> bool {
    !matches!(cmd, Command::Text(_) | Command::Set { .. })
}

/// The kind of a step for the log: its first word when it is a command, never what it types.
fn kind(cmd: Option<&str>) -> &str {
    const KINDS: [&str; 17] = ["move", "click", "doubleclick", "tripleclick", "set", "menu", "down", "up", "drag", "text", "key", "hold", "release", "scroll", "sleep", "wait", "stop"];
    let first = cmd.unwrap_or("text").split_whitespace().next().unwrap_or("");
    KINDS.into_iter().find(|k| *k == first).unwrap_or("a step")
}

struct Begun {
    kind: Option<String>,
    text: String,
}

pub struct Engine {
    pub cfg: EngineConfig,
    hub: Arc<FrameHub>,
    clock: Clock,
    act: Box<dyn Actuator>,
    ax: Box<dyn AxProbe>,
    ocr: Box<dyn OcrProbe>,
    sink: Box<dyn FnMut(&Outbound) + Send>,
    journal: Option<std::fs::File>,
    queue: VecDeque<Inbound>,
    scenario: String,
    next_seq: u64,
    aborted: bool,
    begun: BTreeMap<u64, Begun>,
    terminal: HashSet<u64>,
    confirmed: Vec<Confirmed>,
    own: Vec<OwnRegion>,
    /// What Accessibility said at each recent `observe`: the context a step was decided in.
    seen: VecDeque<(u64, AxSnapshot)>,
    zones: Vec<Zone>,
    action_spans: Vec<(u64, u64)>,
    /// How long the last `settle` took, told with the frame after it.
    settled_ms: Option<u64>,
    /// The field of a page filled last: the browser may still hang its own list under it.
    filled: Option<Rect>,
    /// The screen right before the last step acted.
    before_act: Option<Arc<FrameMeta>>,
    aim_pt: Option<(f64, f64)>,
    /// The last click, when nothing was typed since: where, when, and the field that
    /// had the keys before it.
    clicked: Option<((f64, f64), std::time::Instant, Option<Rect>)>,
    /// The screen before the last click, if that click opened something (a menu, a
    /// list), and where it was made.
    opened: Option<(Arc<FrameMeta>, (f64, f64))>,
    /// The app in front before a click opened a menu: coming back to it is no surprise.
    menu_from: Option<String>,
    /// The person's input after a moment, from the event tap (scope name). Without
    /// it the pointer track in the frames is used.
    input_watch: Option<Box<dyn Fn(std::time::Instant) -> Option<&'static str> + Send>>,
    /// Model-free check outcomes of the step being run; go into its result.
    checks: Vec<CheckOutcome>,
    /// Signature of the last step that changed nothing, and how many times in a row.
    no_effect: Option<(String, u32)>,
    /// The mouse button is down: what moves under the pointer is our own drag.
    dragging: bool,
}

/// What a failure looks like before it is reported.
struct Failure {
    status: Status,
    code: &'static str,
    reason: Option<String>,
    message: String,
}

fn refused(reason: &str, message: String) -> Failure {
    Failure { status: Status::Failed, code: "forbidden_app", reason: Some(reason.into()), message }
}

impl Engine {
    pub fn new(
        cfg: EngineConfig,
        hub: Arc<FrameHub>,
        act: Box<dyn Actuator>,
        ax: Box<dyn AxProbe>,
        ocr: Box<dyn OcrProbe>,
        sink: Box<dyn FnMut(&Outbound) + Send>,
    ) -> Self {
        let journal = cfg.out_dir.as_ref().and_then(|d| {
            let _ = std::fs::create_dir_all(d);
            crate::datadir::trim_log(&d.join("journal.jsonl"), JOURNAL_MOST);
            std::fs::OpenOptions::new().create(true).append(true).open(d.join("journal.jsonl")).ok()
        });
        let clock = hub.clock();
        Engine {
            cfg,
            hub,
            clock,
            act,
            ax,
            ocr,
            sink,
            journal,
            queue: VecDeque::new(),
            scenario: "default".into(),
            next_seq: 1,
            aborted: false,
            begun: BTreeMap::new(),
            terminal: HashSet::new(),
            confirmed: Vec::new(),
            own: Vec::new(),
            seen: VecDeque::new(),
            zones: Vec::new(),
            action_spans: Vec::new(),
            settled_ms: None,
            before_act: None,
            filled: None,
            opened: None,
            aim_pt: None,
            clicked: None,
            menu_from: None,
            input_watch: None,
            checks: Vec::new(),
            no_effect: None,
            dragging: false,
        }
    }

    /// See `EngineConfig::stop`.
    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        self.cfg.stop.clone()
    }

    /// See `EngineConfig::speech`.
    pub fn speech(&self) -> Arc<Speech> {
        self.cfg.speech.clone()
    }

    /// See `EngineConfig::show_ms`.
    pub fn show_ms(&self) -> Arc<AtomicU64> {
        self.cfg.show_ms.clone()
    }

    pub fn set_input_watch(&mut self, w: Box<dyn Fn(std::time::Instant) -> Option<&'static str> + Send>) {
        self.input_watch = Some(w);
    }

    fn emit(&mut self, mut o: Outbound) {
        if let Outbound::Result(r) = &mut o {
            (r.command, r.message) = (crate::secret::mask(&r.command), crate::secret::mask(&r.message));
        }
        if let Outbound::Stale { command, .. } = &mut o {
            *command = crate::secret::mask(command);
        }
        if let (true, Outbound::Result(r)) = (self.cfg.log_steps, &o) {
            let code = r.code.as_deref().map(|c| format!("/{}", c)).unwrap_or_default();
            eprintln!("{} step {}: {:?}{}", crate::activity::clock_now(), r.step, r.status, code);
        }
        // only for the eyes: names and text on the screen do not belong in the journal
        if matches!(o, Outbound::Show { .. }) {
            return (self.sink)(&o);
        }
        if let Some(j) = self.journal.as_mut() {
            let mut event = serde_json::to_value(&o).unwrap_or_default();
            // names of the window's controls (cells, rows) and its words can be private: only
            // their count is kept
            for list in ["elements", "text"] {
                if let Some(els) = event.get_mut(list) {
                    *els = serde_json::json!(els.as_array().map(|a| a.len()).unwrap_or(0));
                }
            }
            if let Ok(line) = serde_json::to_string(&serde_json::json!({"t_us": self.clock.now_us(), "event": event})) {
                let _ = writeln!(j, "{}", line);
            }
        }
        (self.sink)(&o);
    }

    /// Streaming mode: events arrive on `rx` while steps run.
    pub fn run(&mut self, rx: Receiver<Inbound>) {
        loop {
            if self.queue.is_empty() {
                match rx.recv() {
                    Ok(ev) => self.queue.push_back(ev),
                    Err(_) => break,
                }
            }
            while let Ok(ev) = rx.try_recv() {
                self.queue.push_back(ev);
            }
            if !self.step_queue() {
                break;
            }
        }
    }

    /// Batch mode (tests, scripts): process these events to the end.
    pub fn feed(&mut self, evs: Vec<Inbound>) {
        self.queue.extend(evs);
        while !self.queue.is_empty() {
            self.step_queue();
        }
    }

    fn step_queue(&mut self) -> bool {
        self.apply_cancels();
        if self.queue.len() > self.cfg.max_queue {
            let msg = format!("Queue full: {} events waiting (limit {}).", self.queue.len(), self.cfg.max_queue);
            let step = self.next_seq;
            self.fail_scenario(step, "", Failure { status: Status::Failed, code: "queue_full", reason: None, message: msg }, None, Metrics::default());
        }
        match self.queue.pop_front() {
            Some(ev) => {
                self.handle(ev);
                true
            }
            None => true,
        }
    }

    /// A `cancelled` removes a queued `ready` of the same scenario right away.
    fn apply_cancels(&mut self) {
        let mut i = 0;
        while i < self.queue.len() {
            if let Inbound::Cancelled { step } = self.queue[i] {
                let mut j = i;
                let mut found = None;
                while j > 0 {
                    j -= 1;
                    match &self.queue[j] {
                        Inbound::Start { .. } => break,
                        Inbound::Ready(s) if s.step == step => {
                            found = Some(j);
                            break;
                        }
                        _ => {}
                    }
                }
                if let Some(j) = found {
                    self.queue.remove(i);
                    self.queue.remove(j);
                    // the step keeps its number: a begin for it may still be ahead
                    self.queue.insert(j, Inbound::Cancelled { step });
                    i = j + 1;
                    continue;
                }
            }
            i += 1;
        }
    }

    fn handle(&mut self, ev: Inbound) {
        match ev {
            Inbound::Start { scenario, ignore } => {
                self.scenario = scenario;
                self.next_seq = 1;
                self.aborted = false;
                self.begun.clear();
                self.terminal.clear();
                self.confirmed.clear();
                self.aim_pt = None;
                self.zones.clear();
                if !ignore.is_empty() {
                    if let Some(f) = self.hub.latest().or_else(|| self.hub.grab_now().ok()) {
                        for r in ignore {
                            self.zones.push(Zone { rect: f.meta.px_rect_to_points(r), label: "declared".into() });
                        }
                    }
                }
            }
            Inbound::Observe { text } => self.observe(text),
            Inbound::Settle { ms, changed } => self.settle(ms, changed),
            Inbound::Reveal { name } => self.reveal(&name),
            Inbound::Zoom { area } => self.zoom(area),
            Inbound::Release => {
                let _ = self.act.release_all();
            }
            Inbound::Sync { token } => self.emit(Outbound::Synced { token }),
            Inbound::Begin { step, kind } => {
                if self.aborted {
                    self.skip(step, "", "after_failure");
                } else if step != self.next_seq {
                    self.protocol_error(step, format!("Expected step {}, received begin {}.", self.next_seq, step));
                } else {
                    self.next_seq += 1;
                    self.begun.insert(step, Begun { kind, text: String::new() });
                }
            }
            Inbound::Delta { step, append } => {
                if let Some(b) = self.begun.get_mut(&step) {
                    b.text.push_str(&append);
                } else if !self.aborted && !self.terminal.contains(&step) {
                    self.protocol_error(step, format!("Delta for step {} that has not begun.", step));
                }
            }
            Inbound::Ready(spec) => {
                let step = spec.step;
                if self.terminal.contains(&step) {
                    return; // late update to a finished or cancelled step
                }
                if self.aborted {
                    self.skip(step, spec.cmd.as_deref().unwrap_or(""), "after_failure");
                    return;
                }
                let begun = if let Some(b) = self.begun.remove(&step) {
                    Some(b)
                } else if step == self.next_seq {
                    self.next_seq += 1;
                    None
                } else {
                    self.protocol_error(step, format!("Expected step {}, received ready {}.", self.next_seq, step));
                    return;
                };
                if self.cfg.log_steps {
                    eprintln!("{} step {}: {} begins", crate::activity::clock_now(), step, kind(spec.cmd.as_deref()));
                }
                self.execute(spec, begun);
            }
            Inbound::Cancelled { step } => {
                if self.terminal.contains(&step) || self.aborted {
                    return;
                }
                // begun but not ready, or ready still queued (removed by apply_cancels)
                self.begun.remove(&step);
                if step == self.next_seq {
                    self.next_seq += 1;
                }
                self.skip(step, "", "cancelled");
            }
        }
    }

    fn skip(&mut self, step: u64, cmd: &str, code: &str) {
        self.terminal.insert(step);
        let r = StepResult {
            scenario: self.scenario.clone(),
            step,
            command: cmd.to_string(),
            status: Status::Skipped,
            code: Some(code.to_string()),
            reason: None,
            message: String::new(),
            decision_frame: None,
            after_frame: None,
            started_us: None,
            ended_us: None,
            held: self.act.held(),
            metrics: Metrics::default(),
            checks: Vec::new(),
        };
        self.emit(Outbound::Result(r));
    }

    fn protocol_error(&mut self, step: u64, message: String) {
        self.emit(Outbound::ProtocolError { scenario: self.scenario.clone(), message: message.clone() });
        self.fail_scenario(step, "", Failure { status: Status::Failed, code: "protocol_error", reason: None, message }, None, Metrics::default());
    }

    fn save_png(out_dir: Option<&std::path::Path>, f: &Frame, name: &str) -> Option<String> {
        let dir = out_dir?.join("frames");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join(format!("{}-f{}.png", name, f.meta.id));
        f.rgb.save(&p).ok()?;
        crate::datadir::keep_newest(&dir, FRAMES_KEPT);
        Some(p.display().to_string())
    }

    /// The words of this frame, read from the screen at its full size: the frame is too small.
    fn words(&mut self, f: &Frame) -> Result<(Vec<String>, bool), String> {
        let picture = self.hub.part(&f.meta.display_rect()).unwrap_or_else(|_| (*f.rgb).clone());
        let (kx, ky) = (f.rgb.width() as f64 / picture.width().max(1) as f64, f.rgb.height() as f64 / picture.height().max(1) as f64);
        let mut lines = self.ocr.places(picture)?;
        for (_, b) in &mut lines {
            *b = [b[0] * kx, b[1] * ky, b[2] * kx, b[3] * ky];
        }
        let window = self.ocr.window().map(|w| f.meta.points_to_px(&w));
        Ok(super::print::told(lines, window))
    }

    /// Wait until nothing has moved on the screen for [`STILL_MS`], at most `ms`.
    fn settle(&mut self, ms: u64, changed: bool) {
        let ms = ms.min(LONGEST_WAIT_MS);
        let t0 = self.clock.now_us();
        let mut moved = t0;
        let mut prev: Option<Frame> = None;
        while !self.stopping() {
            let now = self.clock.now_us();
            let still_for = match (&self.before_act, &prev) {
                (Some(b), Some(p)) if changed => match self.visible_change(b, &p.meta) {
                    n if n >= (b.tiles.len() / PAGE_PART).max(CARET_TILES + 1) => STILL_MS,
                    n if n > CARET_TILES => PART_STILL_MS,
                    _ => u64::MAX / 1000,
                },
                _ => STILL_MS,
            };
            // up to the last frame, not to now: with frames that come late nobody has seen that it is still
            let still = prev.as_ref().is_some_and(|p| p.meta.captured_us.saturating_sub(moved) >= still_for * 1000);
            if still || now.saturating_sub(t0) >= ms * 1000 {
                break;
            }
            let left = ms.saturating_sub((now - t0) / 1000);
            if let Ok(f) = self.hub.fresh(prev.as_ref().map_or(now, |p| p.meta.captured_us + 1), Duration::from_millis(left.min(250))) {
                if prev.as_ref().is_some_and(|p| self.visible_change(&p.meta, &f.meta) > 0) {
                    moved = f.meta.captured_us;
                }
                prev = Some(f);
            }
            std::thread::sleep(Duration::from_millis(self.cfg.frame_interval_ms.min(left)));
        }
        self.settled_ms = Some((self.clock.now_us() - t0) / 1000);
    }

    /// How long the screen has been still, ms, and whether it moved at all since the first
    /// look. A caret that blinks is not the page: so few tiles do not count.
    fn stillness(&self, seen: &mut Stillness) -> u64 {
        let now = self.clock.now_us();
        if let Ok(f) = self.hub.fresh(now, Duration::from_millis(250)) {
            if seen.last.as_ref().is_some_and(|p| self.visible_change(&p.meta, &f.meta) > CARET_TILES) {
                (seen.since, seen.moved) = (f.meta.captured_us, true);
            }
            seen.last = Some(f);
        }
        self.clock.now_us().saturating_sub(seen.since) / 1000
    }

    /// A plain `sleep`: over when the time is, or when the person has said something.
    fn sleep(&mut self, ms: u64, dec: &FrameMeta) -> Result<(), ExecError> {
        let end = self.clock.now_us() + ms * 1000;
        loop {
            let left = end.saturating_sub(self.clock.now_us()) / 1000;
            if left == 0 {
                return Ok(());
            }
            self.nap(left.min(LOOK_EVERY_MS), dec)?;
        }
    }

    /// A part of a `sleep`. A stop, the person's own input and their words end it.
    fn nap(&mut self, ms: u64, dec: &FrameMeta) -> Result<(), ExecError> {
        if self.cfg.speech.cuts() {
            return Err(ExecError::Spoke);
        }
        self.act.run(&Command::Sleep(ms), &dec.map)
    }

    /// A `sleep` for a page on its way: over once the screen has moved and then been still
    /// for `still` ms, or has not moved for twice as long.
    fn sleep_still(&mut self, still: u64, ms: u64, dec: &FrameMeta) -> Result<(), ExecError> {
        let began = self.clock.now_us();
        let mut seen = Stillness { since: began, moved: false, last: None };
        loop {
            let calm = self.stillness(&mut seen);
            let left = ms.saturating_sub(self.clock.now_us().saturating_sub(began) / 1000);
            if left == 0 || calm >= if seen.moved { still } else { still * 2 } {
                return Ok(());
            }
            self.nap(left.min(STILL_LOOK_MS), dec)?;
        }
    }

    /// A `sleep` that ends as soon as `words` are on the screen. With `still`, for a page on
    /// its way, it gives up once the screen has been still that long without them.
    fn sleep_until(&mut self, words: &str, ms: u64, still: Option<u64>, dec: &FrameMeta) -> Result<(), ExecError> {
        let began = self.clock.now_us();
        let end = began + ms * 1000;
        let mut seen = Stillness { since: began, moved: false, last: None };
        loop {
            let unread = match self.shows(words, dec.display_rect()) {
                Ok(true) => return Ok(()),
                Ok(false) => None,
                Err(e) => Some(e),
            };
            let left = end.saturating_sub(self.clock.now_us()) / 1000;
            if left == 0 {
                let why = unread.map(|e| format!(" (the screen could not be read: {})", e)).unwrap_or_default();
                return Err(ExecError::Failed(format!("«{}» did not appear in {} s{}. Look at the screen.", words, ms / 1000, why)));
            }
            if let Some(most) = still {
                let calm = self.stillness(&mut seen);
                // it cannot be told whether they are there, but the page is ready
                if calm >= most && unread.is_some() {
                    return Ok(());
                }
                if calm >= most {
                    let s = (self.clock.now_us().saturating_sub(began) / 1000).div_ceil(1000);
                    return Err(ExecError::Failed(format!("«{}» did not appear in {} s, and the screen no longer changes. Look at the screen; if the page is still loading, wait again.", words, s)));
                }
            }
            self.nap(left.min(LOOK_EVERY_MS), dec)?;
        }
    }

    /// A `scroll` that stops where `words` come into view: in parts, with a look after each.
    fn scroll_until(&mut self, words: &str, dy: i32, dx: i32, dec: &FrameMeta) -> Result<(), ExecError> {
        let (mut dy, mut dx) = (dy, dx);
        // the wheel turns what is under the pointer: it may still be outside a window just opened
        let at = self.act.cursor_pt();
        if let Some(w) = self.ocr.window().filter(|w| !w.contains(at.0, at.1)) {
            let [x0, y0, x1, y1] = dec.points_to_px(&w);
            self.act.run(&Command::Move { x: dsl::Coord::Abs((x0 + x1) / 2.0), y: dsl::Coord::Abs((y0 + y1) / 2.0), speed: None }, &dec.map)?;
        }
        loop {
            if self.in_view(words, dec.display_rect()).map_err(ExecError::Failed)? {
                return Ok(());
            }
            if (dy, dx) == (0, 0) {
                return Err(ExecError::Failed(format!("«{}» did not come into view on the way. Look at the screen.", words)));
            }
            let part = (dy.clamp(-SCROLL_PART, SCROLL_PART), dx.clamp(-SCROLL_PART, SCROLL_PART));
            (dy, dx) = (dy - part.0, dx - part.1);
            let was = self.hub.fresh(self.clock.now_us(), Duration::from_millis(250)).ok();
            self.act.run(&Command::Scroll { dy: part.0, dx: part.1 }, &dec.map)?;
            // a page glides after the wheel, and starts a moment later
            self.act.run(&Command::Sleep(SCROLL_STARTS_MS), &dec.map)?;
            self.settle(SCROLL_REST_MS, false);
            self.settled_ms = None;
            let now = self.hub.fresh(self.clock.now_us(), Duration::from_millis(250)).ok();
            if let (Some(a), Some(b)) = (&was, &now) {
                if self.visible_change(&a.meta, &b.meta) <= CARET_TILES && !self.in_view(words, dec.display_rect()).map_err(ExecError::Failed)? {
                    return Err(ExecError::Failed(format!("the end was reached, and «{}» did not come into view. Look at the screen.", words)));
                }
            }
        }
    }

    fn in_view(&mut self, words: &str, screen: Rect) -> Result<bool, String> {
        match self.ax.in_view(words) {
            Some(true) => Ok(true),
            // what is only drawn is in no list
            _ => Ok(self.ocr.read(screen)?.iter().any(|l| has_text(l, words))),
        }
    }

    /// A control further along the page, brought into view for the look that follows.
    fn reveal(&mut self, name: &str) {
        let ours = self.ax.snapshot().is_ok_and(|s| crate::forbidden::name(&s.bundle).is_none());
        if ours && self.ax.reveal(name) == Ok(true) {
            std::thread::sleep(Duration::from_millis(SCROLL_STARTS_MS));
            self.settle(SCROLL_REST_MS, false);
            self.settled_ms = None;
        }
    }

    /// Are the words in the window's title, on one of its controls or drawn on the screen?
    fn shows(&mut self, words: &str, screen: Rect) -> Result<bool, String> {
        if self.ax.snapshot().is_ok_and(|s| has_text(&s.window_title, words)) {
            return Ok(true);
        }
        let named = AxQuery { role: None, title: Some(words.into()), ..Default::default() };
        if self.ax.has_element(&named) == Ok(Found::Yes) {
            return Ok(true);
        }
        Ok(self.ocr.read(screen)?.iter().any(|l| has_text(l, words)))
    }

    fn observe(&mut self, words: Words) {
        // first: an app may take its time to describe its page, and the picture is of after that
        let ax = self.ax.snapshot().ok();
        let now = self.clock.now_us();
        let f = match self.hub.fresh(now, Duration::from_millis(500)) {
            Ok(f) => f,
            Err(e) => {
                self.emit(Outbound::ProtocolError { scenario: self.scenario.clone(), message: format!("No frame: {}", e) });
                return;
            }
        };
        if let Some(a) = &ax {
            self.seen.push_back((f.meta.id, a.clone()));
            if self.seen.len() > 32 {
                self.seen.pop_front();
            }
        }
        let (w, h) = (f.rgb.width() as f64, f.rgb.height() as f64);
        // a forbidden app's controls (logins in a password manager, terminal text) never leave the engine
        let forbidden_front = ax.as_ref().is_some_and(|a| crate::forbidden::name(&a.bundle).is_some());
        let out_dir = self.cfg.out_dir.as_deref();
        // Encode this immutable frame while the engine thread reads accessibility controls.
        let (png, found) = if out_dir.is_some() && !forbidden_front {
            std::thread::scope(|scope| {
                let png = scope.spawn(|| Self::save_png(out_dir, &f, "observe"));
                let found = self.ax.elements(150).unwrap_or_default();
                (png.join().unwrap_or(None), found)
            })
        } else {
            let found = if forbidden_front { Default::default() } else { self.ax.elements(150).unwrap_or_default() };
            (Self::save_png(out_dir, &f, "observe"), found)
        };
        let more_elements = found.more;
        let beyond = found.beyond;
        let bare = super::print::bare(found.items.iter().map(|e| e.title.as_str()));
        let elements = found
            .items
            .into_iter()
            .map(|e| (f.meta.points_to_px(&e.frame), e))
            // only what is on this frame
            .filter(|(b, _)| b[2] > 0.0 && b[3] > 0.0 && b[0] < w && b[1] < h)
            .enumerate()
            .map(|(i, (b, e))| {
                let b = [b[0].max(0.0), b[1].max(0.0), b[2].min(w), b[3].min(h)];
                ElementPx { n: i + 1, role: e.role, title: e.title, state: e.state, inside: e.inside, id: e.id, box_px: b, center_px: [((b[0] + b[2]) / 2.0).round(), ((b[1] + b[3]) / 2.0).round()] }
            })
            .collect();
        let wanted = !forbidden_front && (words == Words::Yes || words == Words::IfBare && bare);
        let (text, more_text, text_error) = match wanted.then(|| self.words(&f)) {
            None => (None, false, None),
            Some(Ok((text, more))) => (Some(text), more, None),
            Some(Err(e)) => (None, false, Some(e)),
        };
        let settled_ms = self.settled_ms.take();
        self.emit(Outbound::Frame {
            frame_id: f.meta.id,
            captured_us: f.meta.captured_us,
            size_px: [f.rgb.width(), f.rgb.height()],
            display: f.meta.display_rect(),
            displays: crate::desktop::displays(),
            cursor_pt: f.meta.cursor_pt,
            ax,
            png,
            elements,
            more_elements,
            beyond,
            text,
            more_text,
            text_error,
            settled_ms,
        });
    }

    /// The frames are reduced, so small print is lost in them: this one is not.
    fn zoom(&mut self, area: [f64; 4]) {
        let picture = || -> Result<Outbound, String> {
            let f = self.hub.latest().ok_or("look first: there is no frame yet")?;
            let (w, h) = (f.rgb.width() as f64, f.rgb.height() as f64);
            let area_px = super::frames::part_of(area, w, h).ok_or_else(|| format!("no such part: give x0,y0,x1,y1 inside the {}×{} screenshot, at least 16 px a side", w, h))?;
            let img = super::frames::fit_part(self.hub.part(&f.meta.px_rect_to_points(area_px))?);
            let dir = self.cfg.out_dir.as_ref().ok_or("no folder for pictures")?.join("frames");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let p = dir.join(format!("zoom-f{}.png", f.meta.id));
            img.save(&p).map_err(|e| e.to_string())?;
            crate::datadir::keep_newest(&dir, FRAMES_KEPT);
            Ok(Outbound::Zoom { area_px, size_px: [img.width(), img.height()], png: p.display().to_string() })
        };
        let out = picture().unwrap_or_else(|e| Outbound::ProtocolError { scenario: self.scenario.clone(), message: format!("No closer look: {}", e) });
        self.emit(out);
    }

    /// Text with tabs fills cells or fields one after another: a tab is the key, not a
    /// character. The focus moves on it, so the new place is looked at before typing there.
    fn type_cells(&mut self, text: &str, dec: &FrameMeta) -> Result<(), ExecError> {
        for (i, cell) in text.split('\t').enumerate() {
            if i > 0 {
                self.act.run(&Command::Key(vec!["tab".into()]), &dec.map)?;
                std::thread::sleep(Duration::from_millis(30));
                if !cell.is_empty() && self.ax.snapshot().is_ok_and(|s| s.secure_field) {
                    if !crate::secret::may_type(cell) {
                        return Err(ExecError::Failed("Stopped: the tab led to a password field; the engine never types into it.".into()));
                    }
                    crate::secret::met(cell);
                }
            }
            if !cell.is_empty() {
                self.act.run(&Command::Text(cell.into()), &dec.map)?;
            }
        }
        Ok(())
    }

    /// A field Accessibility cannot fill so that its program knows: clicked and typed into,
    /// in one step all the same. Only after looking at what the click led to.
    fn fill_by_hand(&mut self, x: f64, y: f64, text: &str, dec: &FrameMeta) -> Result<String, ExecError> {
        let no = |m: &str| Err(ExecError::Failed(m.into()));
        if text.contains('\n') && !cfg!(target_os = "windows") {
            return no(ONE_LINE);
        }
        self.act.run(&Command::Click { button: Button::Left, count: 1, at: Some((x, y)) }, &dec.map)?;
        let pt = dec.map.to_points(x, y);
        let t0 = std::time::Instant::now();
        let s = loop {
            std::thread::sleep(Duration::from_millis(30));
            let s = self.ax.snapshot().map_err(ExecError::Failed)?;
            if s.secure_field && !crate::secret::may_type(text) {
                return no("Refused: a password field; the engine fills in only a made-up password for a new account (<password>new</password>). Ask the person for theirs.");
            }
            if s.secure_field {
                crate::secret::met(text);
            }
            if s.text_role() && s.focused_frame.is_some_and(|f| f.inflate(4.0).contains(pt.0, pt.1)) {
                break s;
            }
            if t0.elapsed() > Duration::from_millis(600) {
                return no("The click did not put the caret into a text field there; look again.");
            }
        };
        let before = s.focused_value.clone().unwrap_or_default();
        // a password field does not tell what it holds
        let holds = !before.is_empty() || s.secure_field;
        let lines = text.contains('\n');
        if lines && !s.several_lines {
            return no(ONE_LINE);
        }
        super::probes::may_fill(if lines { "AXTextArea" } else { &s.focused_role }, &before, text).map_err(ExecError::Failed)?;
        // a field that tells nothing of its text may hold a whole document: nothing is selected there
        if holds {
            self.act.run(&Command::Key(vec!["cmd".into(), "a".into()]), &dec.map)?;
        }
        if !text.is_empty() {
            self.type_lines(text, dec)?;
        } else if holds {
            self.act.run(&Command::Key(vec!["delete".into()]), &dec.map)?;
        }
        let mut now = self.typed(text);
        // a page that redraws its field at the first letter may lose it: typed once more
        if now.as_ref().is_some_and(|v| super::probes::lost_letters(v, text)) {
            self.act.run(&Command::Key(vec!["cmd".into(), "a".into()]), &dec.map)?;
            std::thread::sleep(Duration::from_millis(60));
            self.type_lines(text, dec)?;
            now = self.typed(text);
        }
        if let Some(field) = s.focused_frame {
            // one that comes later is closed by the next step, if it lies over its target
            self.close_list(&field, Duration::ZERO, dec);
            self.filled = Some(field);
        }
        match now {
            Some(v) if super::probes::same_text(&v, text) => Ok("the field has the text".into()),
            Some(v) if super::probes::lost_letters(&v, text) => Err(ExecError::Failed(format!("The field took only a part of the text: it holds «{}». Fill it again.", v))),
            Some(v) if v == before && !before.is_empty() => no("The text did not go into the field; look again."),
            _ => Ok("typed into the field; it does not tell what it holds, so look".into()),
        }
    }

    /// Between lines goes Shift with Return: in many pages Return alone sends what is written.
    fn type_lines(&mut self, text: &str, dec: &FrameMeta) -> Result<(), ExecError> {
        for (k, line) in text.split('\n').enumerate() {
            if k > 0 {
                self.act.run(&Command::Key(vec!["shift".into(), "return".into()]), &dec.map)?;
            }
            if !line.is_empty() {
                self.act.run(&Command::Text(line.into()), &dec.map)?;
            }
        }
        Ok(())
    }

    /// The browser's own list of what was typed in other forms, closed: it lies over the
    /// next fields. Escape goes out only while the list is seen, a page may close on it too.
    fn close_list(&mut self, field: &Rect, wait: Duration, dec: &FrameMeta) -> bool {
        let t0 = std::time::Instant::now();
        while !self.ax.list_under(field) {
            if t0.elapsed() >= wait || !cfg!(target_os = "windows") {
                return false;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if self.act.run(&Command::Key(vec!["escape".into()]), &dec.map).is_err() {
            return false;
        }
        let t0 = std::time::Instant::now();
        while self.ax.list_under(field) && t0.elapsed() < Duration::from_millis(300) {
            std::thread::sleep(Duration::from_millis(30));
        }
        true
    }

    /// What the field with the keys holds: as soon as it is `text`, or after 600 ms.
    fn typed(&mut self, text: &str) -> Option<String> {
        let t0 = std::time::Instant::now();
        loop {
            let now = self.ax.snapshot().ok().and_then(|s| s.focused_value);
            if now.as_ref().is_some_and(|v| super::probes::same_text(v, text)) || t0.elapsed() > Duration::from_millis(600) {
                return now;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    /// The failure path: report this step, release every hold, skip the rest of
    /// the scenario (queued steps now, later ones as they arrive) and escalate with
    /// a fresh frame. The session itself keeps running.
    fn fail_scenario(&mut self, step: u64, cmd: &str, f: Failure, frames: Option<(u64, Option<u64>, Option<u64>)>, metrics: Metrics) {
        self.terminal.insert(step);
        let held_before = self.act.held();
        let _ = self.act.release_all();
        let (decision, after, started) = frames.unwrap_or((0, None, None));
        let r = StepResult {
            scenario: self.scenario.clone(),
            step,
            command: cmd.to_string(),
            status: f.status,
            code: Some(f.code.to_string()),
            reason: f.reason.clone(),
            message: f.message.clone(),
            decision_frame: if decision > 0 { Some(decision) } else { None },
            after_frame: after,
            started_us: started,
            ended_us: None,
            held: held_before.clone(),
            metrics,
            checks: std::mem::take(&mut self.checks),
        };
        self.emit(Outbound::Result(r));
        self.abort_rest(step, f.status, f.code, f.reason, held_before);
    }

    /// Stop the scenario after `step`: skip what is queued and what comes later,
    /// and escalate with a fresh frame.
    fn abort_rest(&mut self, step: u64, status: Status, code: &str, reason: Option<String>, held_before: Vec<String>) {
        self.dragging = false;
        self.aborted = true;
        // skip the rest of this scenario that is already queued
        let mut skipped = Vec::new();
        let mut keep = VecDeque::new();
        let mut in_scenario = true;
        while let Some(ev) = self.queue.pop_front() {
            if matches!(ev, Inbound::Start { .. }) {
                in_scenario = false;
            }
            if in_scenario {
                match ev {
                    Inbound::Ready(s) if !self.terminal.contains(&s.step) => {
                        self.skip(s.step, s.cmd.as_deref().unwrap_or(""), "after_failure");
                        skipped.push(s.step);
                    }
                    Inbound::Begin { step, .. } if !self.terminal.contains(&step) => {
                        self.skip(step, "", "after_failure");
                        skipped.push(step);
                    }
                    ev @ (Inbound::Observe { .. } | Inbound::Settle { .. } | Inbound::Reveal { .. } | Inbound::Zoom { .. }) => keep.push_back(ev),
                    Inbound::Release => keep.push_back(Inbound::Release),
                    Inbound::Sync { token } => keep.push_back(Inbound::Sync { token }),
                    _ => {}
                }
            } else {
                keep.push_back(ev);
            }
        }
        self.queue = keep;
        let pending: Vec<u64> = self.begun.keys().copied().collect();
        for s in pending {
            self.skip(s, "", "after_failure");
            skipped.push(s);
        }
        self.begun.clear();
        let now = self.clock.now_us();
        let fresh = self.hub.fresh(now, Duration::from_millis(500)).ok();
        let png = fresh.as_ref().and_then(|fr| Self::save_png(self.cfg.out_dir.as_deref(), fr, &format!("escalate-{}-step{}", self.scenario, step)));
        let ax = self.ax.snapshot().ok();
        self.emit(Outbound::Escalate {
            scenario: self.scenario.clone(),
            step,
            status,
            code: code.to_string(),
            reason: reason.unwrap_or_default(),
            confirmed: self.confirmed.clone(),
            skipped,
            released: held_before,
            frame_id: fresh.as_ref().map(|f| f.meta.id).unwrap_or(0),
            frame_png: png,
            ax,
            note: "Earlier steps may already have taken effect; do not repeat them blindly. Decide the next steps on frame_id.".into(),
        });
    }

    /// When it shows what it is doing: show where the step acts before it does. For a control
    /// pressed through Accessibility the agent's cursor flies there by itself, so
    /// this waits for it; otherwise the system pointer does the moving. Runs
    /// before the freshness check, so whatever happens meanwhile still counts.
    ///
    /// Returns when the cursor lands, if the checks of the step may go on during the flight:
    /// a named control is known by what Accessibility says of it, not by a frame.
    fn show_aim(&mut self, step: u64, cmd: &Command, spec: &StepSpec, dec: &FrameMeta, ms: u64) -> Option<std::time::Instant> {
        if !matches!(cmd, Command::Click { .. } | Command::Set { .. }) {
            return None;
        }
        let pt = self.pointer_target(cmd, dec)?;
        let hit = self.ax.element_at(pt).ok().flatten();
        let text = hit.as_ref().filter(|h| h.native_button() || spec.element.is_some()).map(|h| h.title.clone()).unwrap_or_default();
        let one = !self.goes_itself();
        self.emit(Outbound::Show { step, act: ShowAct::Aim, at: (!one).then_some(pt), frame: hit.and_then(|h| h.frame), text, how: how(cmd) });
        if one {
            let t0 = self.clock.now_us();
            // a stop on the way is seen before the press, like one while waiting
            let _ = self.act.glide(pt);
            // our own movement, not the person's
            self.action_spans.push((t0, self.clock.now_us()));
        } else {
            let time = crate::overlay::flight::time_to(pt).unwrap_or(Duration::from_millis(ms)) + LANDED;
            self.act.flown(cfg!(target_os = "macos") || crate::overlay::flight::drawn());
            let lands = std::time::Instant::now() + time;
            if spec.element.is_some() {
                return Some(lands);
            }
            self.landed(lands);
        }
        None
    }

    /// Does the agent's cursor go to the place itself? The octopus does; the drop of macOS stays
    /// at the pointer, which glides there.
    fn goes_itself(&self) -> bool {
        !self.act.one_cursor() || crate::overlay::flight::character()
    }

    /// Waits for the agent's cursor to come to its place.
    fn landed(&self, lands: std::time::Instant) {
        while std::time::Instant::now() < lands && !self.stopping() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn stopping(&self) -> bool {
        self.cfg.stop.load(Ordering::Relaxed)
    }

    /// A plain left click may go through Accessibility.
    fn may_press(&self, cmd: &Command, spec: &StepSpec) -> bool {
        let plain = matches!(cmd, Command::Click { button: Button::Left, count: 1, .. }) && self.act.held().is_empty();
        self.cfg.ax_press && !spec.pointer && plain
    }

    fn pointer_target(&self, cmd: &Command, dec: &FrameMeta) -> Option<(f64, f64)> {
        match cmd {
            Command::Move { x, y, .. } => {
                let cur = self.act.cursor_pt();
                let (cx, cy) = dec.map.to_picture(cur.0, cur.1);
                let px = match x {
                    Coord::Abs(v) => *v,
                    Coord::Rel(d) => cx + d,
                };
                let py = match y {
                    Coord::Abs(v) => *v,
                    Coord::Rel(d) => cy + d,
                };
                Some(dec.map.to_points(px, py))
            }
            Command::Click { at: Some((x, y)), .. } | Command::Set { x, y, .. } => Some(dec.map.to_points(*x, *y)),
            Command::Click { .. } | Command::Down(_) | Command::Up { .. } | Command::Scroll { .. } => {
                Some(self.aim_pt.unwrap_or_else(|| self.act.cursor_pt()))
            }
            _ => None,
        }
    }

    fn target_for(&mut self, cmd: &Command, spec: &StepSpec, dec: &FrameMeta) -> Option<Rect> {
        if let Some(t) = spec.target {
            return Some(dec.px_rect_to_points(t));
        }
        match cmd {
            Command::Scroll { .. } => self.pointer_target(cmd, dec).map(|p| Rect::around(p.0, p.1, 200.0)),
            Command::Text(_) | Command::Key(_) => self.ax.snapshot().ok().and_then(|s| s.focused_frame),
            _ => self.pointer_target(cmd, dec).map(|p| Rect::around(p.0, p.1, self.cfg.fresh.point_radius_pt)),
        }
    }

    /// Pixels near a target change for reasons that do not matter to a key or a
    /// named button: an app's window opening, a page loading, a button's own
    /// highlight after our previous click. For these Accessibility decides:
    /// - a click that names its element: that element is still under the point;
    /// - a key or text: the same app is in front as when the step was decided,
    ///   with the same focused element, or the focus moved by our own action
    ///   since then (⌘N then typing). A dialog that came up by itself is not ok.
    ///
    /// - a click, or the pointer brought to a drag, at a point of an editor's own drawing (a slide, a canvas): only our
    ///   steps since the decision changed it, in the same window, and no button has
    ///   come up under the point. The planner meant the steps to follow each other.
    ///
    /// The person's own input is checked before this and always makes a step stale.
    fn same_context(&mut self, cmd: &Command, spec: &StepSpec, dec: &FrameMeta) -> Option<&'static str> {
        match cmd {
            Command::Click { at: Some((x, y)), .. } | Command::Set { x, y, .. } | Command::Move { x: Coord::Abs(x), y: Coord::Abs(y), .. } => {
                let pt = dec.map.to_points(*x, *y);
                let hit = self.ax.element_at(pt).ok().flatten()?;
                if let Some(q) = &spec.element {
                    return (q.fits(&hit) || self.ax.is_under(q, pt)).then_some("element");
                }
                let first = self.action_spans.iter().map(|(a, _)| *a).find(|a| *a >= dec.captured_us)?;
                if hit.acts() || !hit.in_web {
                    return None;
                }
                let then = self.seen.iter().rev().find(|(id, _)| *id == dec.id).map(|(_, a)| a.clone())?;
                let now = self.ax.snapshot().ok()?;
                if then.bundle.is_empty() || now.bundle != then.bundle || now.window_title != then.window_title || (now.modal() && !then.modal()) {
                    return None;
                }
                // it was still as decided when our first step began
                let target = Rect::around(pt.0, pt.1, self.cfg.fresh.point_radius_pt);
                let before = self.hub.metas_between(dec.captured_us, first);
                let moved = before.last().is_some_and(|m| match dec.tiles.diff(&m.tiles, self.cfg.fresh.tile_threshold) {
                    Some(ch) => ch.iter().enumerate().filter(|(i, c)| **c && target.contains(m.tile_rect(*i).center().0, m.tile_rect(*i).center().1)).count() > 1,
                    None => true,
                });
                (!moved).then_some("own_steps")
            }
            Command::Text(_) | Command::Key(_) => {
                let then = self.seen.iter().rev().find(|(id, _)| *id == dec.id).map(|(_, a)| a.clone())?;
                let now = self.ax.snapshot().ok()?;
                if then.bundle.is_empty() || now.bundle != then.bundle {
                    return None;
                }
                let ours_since = self.action_spans.iter().any(|(a, _)| *a >= dec.captured_us);
                if now.modal() && !then.modal() && !ours_since {
                    return None;
                }
                // two windows of one app can have the same field in the same place
                let same_focus = now.focused_role == then.focused_role && now.focused_frame == then.focused_frame && now.window_title == then.window_title;
                (same_focus || ours_since).then_some("same_app")
            }
            _ => None,
        }
    }

    /// The step acts wherever the pointer happens to be.
    fn needs_pointer(&self, cmd: &Command) -> bool {
        match cmd {
            Command::Click { at, .. } | Command::Up { at, .. } => at.is_none(),
            Command::Move { x, y, .. } => matches!(x, Coord::Rel(_)) || matches!(y, Coord::Rel(_)),
            Command::Down(_) | Command::Scroll { .. } => true,
            _ => false,
        }
    }

    /// The person's input between the decision frame and now, while we were not
    /// acting. Their moving the mouse matters only to a step that needs the pointer
    /// where it was.
    fn user_moved(&self, cmd: &Command, dec: &FrameMeta, cur: &FrameMeta) -> Option<StaleHit> {
        let pointer = self.needs_pointer(cmd);
        if let Some(w) = &self.input_watch {
            let scope = w(self.clock.instant_at(dec.captured_us)).filter(|s| pointer || *s != "pointer")?;
            let p = cur.cursor_pt;
            let r = Rect::around(p.0, p.1, self.cfg.fresh.cursor_radius_pt);
            return Some(StaleHit {
                reason: "user_input".into(),
                scope: Some(scope.to_string()),
                region: r,
                region_px: dec.points_to_px(&r),
                tiles: 0,
                changed_total: 0,
                masked: Default::default(),
                target: None,
                decision_frame: dec.id,
                current_frame: cur.id,
                age_ms: cur.captured_us.saturating_sub(dec.captured_us) as f64 / 1000.0,
            });
        }
        if !pointer {
            return None;
        }
        let mut metas = vec![];
        metas.extend(self.hub.metas_between(dec.captured_us, cur.captured_us));
        let mut prev_pt = dec.cursor_pt;
        let mut prev_us = dec.captured_us;
        for m in metas {
            let d = ((m.cursor_pt.0 - prev_pt.0).powi(2) + (m.cursor_pt.1 - prev_pt.1).powi(2)).sqrt();
            if d > self.cfg.user_move_pt {
                let ours = self.action_spans.iter().any(|(a, b)| *a <= m.captured_us + 20_000 && *b + 20_000 >= prev_us);
                if !ours {
                    let r = Rect::around(m.cursor_pt.0, m.cursor_pt.1, self.cfg.fresh.cursor_radius_pt);
                    return Some(StaleHit {
                        reason: "user_input".into(),
                        scope: Some("pointer".into()),
                        region: r,
                        region_px: dec.points_to_px(&r),
                        tiles: 0,
                        changed_total: 0,
                        masked: Default::default(),
                        target: None,
                        decision_frame: dec.id,
                        current_frame: cur.id,
                        age_ms: cur.captured_us.saturating_sub(dec.captured_us) as f64 / 1000.0,
                    });
                }
            }
            prev_pt = m.cursor_pt;
            prev_us = m.captured_us;
        }
        None
    }

    fn needs_barrier(cmd: &Command, force: Option<bool>) -> bool {
        if let Some(f) = force {
            return f;
        }
        match cmd {
            Command::Click { .. } | Command::Set { .. } | Command::Up { .. } => true,
            // selecting, copying and text styles open nothing: the next key may follow at once
            Command::Key(names) if names.len() == 2 && matches!(names[0].to_ascii_lowercase().as_str(), "cmd" | "command") && matches!(names[1].to_ascii_lowercase().as_str(), "a" | "b" | "c" | "i" | "u") => false,
            Command::Key(names) => names.iter().any(|n| {
                matches!(n.to_ascii_lowercase().as_str(), "return" | "enter" | "escape" | "esc" | "tab" | "cmd" | "command" | "right_command")
            }),
            Command::Text(t) => t.contains('\n'),
            Command::Scroll { dy, dx } => dy.abs() >= 120 || dx.abs() >= 120,
            _ => false,
        }
    }

    fn calm_fraction(&self, a: &FrameMeta, b: &FrameMeta) -> f64 {
        let ch = match a.tiles.diff(&b.tiles, self.cfg.fresh.tile_threshold) {
            Some(c) => c,
            None => return 1.0,
        };
        let noise = self.hub.noise.lock().unwrap();
        let mut n = 0usize;
        for (i, c) in ch.iter().enumerate() {
            if !*c || noise.masked(i, b.captured_us) {
                continue;
            }
            let (x, y) = b.tile_rect(i).center();
            let near = |p: (f64, f64)| ((x - p.0).powi(2) + (y - p.1).powi(2)).sqrt() <= self.cfg.fresh.cursor_radius_pt;
            if near(a.cursor_pt) || near(b.cursor_pt) {
                continue;
            }
            n += 1;
        }
        n as f64 / ch.len().max(1) as f64
    }

    /// Wait until the screen settles (N calm frames) or AX reports a change, or the
    /// timeout. Returns (how it ended, frames looked at, last frame).
    fn barrier(&mut self, pre: &Frame, pre_ax: Option<AxSnapshot>, timeout_ms: u64) -> (String, u32, Frame) {
        let t0 = self.clock.now_us();
        let mut prev = pre.clone();
        let mut calm = 0u32;
        let mut frames = 0u32;
        loop {
            std::thread::sleep(Duration::from_millis(self.cfg.frame_interval_ms));
            let f = match self.hub.fresh(prev.meta.captured_us + 1, Duration::from_millis(250)) {
                Ok(f) => f,
                Err(_) => return ("timeout".into(), frames, prev),
            };
            frames += 1;
            let elapsed_ms = (self.clock.now_us() - t0) / 1000;
            if self.calm_fraction(&prev.meta, &f.meta) < self.cfg.stable_fraction {
                calm += 1;
            } else {
                calm = 0;
            }
            if let Some(before) = &pre_ax {
                if let Ok(now) = self.ax.snapshot() {
                    let changed = now.app != before.app
                        || now.window_title != before.window_title
                        || now.focused_role != before.focused_role
                        || now.focused_title != before.focused_title;
                    if changed && elapsed_ms >= self.cfg.barrier_min_ms {
                        return ("ax".into(), frames, f);
                    }
                }
            }
            if calm >= self.cfg.stable_frames && elapsed_ms >= self.cfg.barrier_min_ms {
                return ("stable".into(), frames, f);
            }
            if self.stopping() {
                return ("stop".into(), frames, f);
            }
            if elapsed_ms >= timeout_ms {
                return ("timeout".into(), frames, f);
            }
            prev = f;
        }
    }

    /// Tiles that changed between two frames and are not explained by learned
    /// noise, the menu bar or a declared zone. The cursor is not masked: screen
    /// captures leave it out, and a toggled checkbox sits right under it.
    fn visible_change(&self, a: &FrameMeta, b: &FrameMeta) -> usize {
        // another display, even one of the same size, is another picture
        if !a.same_display(b) {
            return usize::MAX;
        }
        let ch = match a.tiles.diff(&b.tiles, self.cfg.fresh.tile_threshold) {
            Some(c) => c,
            None => return usize::MAX, // the display itself changed
        };
        let top = b.display_rect().y0 + self.cfg.fresh.menu_bar_pt;
        let noise = self.hub.noise.lock().unwrap();
        ch.iter()
            .enumerate()
            .filter(|(i, c)| {
                if !**c || noise.masked(*i, b.captured_us) {
                    return false;
                }
                let (x, y) = b.tile_rect(*i).center();
                y >= top && !self.zones.iter().any(|z| z.rect.contains(x, y))
            })
            .count()
    }

    fn ax_differs(a: &AxSnapshot, b: &AxSnapshot) -> Option<String> {
        let pairs = [
            ("app", &a.app, &b.app),
            ("window", &a.window_title, &b.window_title),
            ("window kind", &a.window_kind, &b.window_kind),
            ("focused role", &a.focused_role, &b.focused_role),
            ("focused title", &a.focused_title, &b.focused_title),
        ];
        for (what, x, y) in pairs {
            if x != y {
                return Some(format!("{} «{}» → «{}»", what, x, y));
            }
        }
        if a.focused_value != b.focused_value {
            return Some("focused value".into());
        }
        None
    }

    /// Commands that must change something: a click and Return.
    fn must_change(cmd: &Command) -> bool {
        match cmd {
            Command::Click { .. } => true,
            Command::Key(names) => names.iter().any(|n| matches!(n.to_ascii_lowercase().as_str(), "return" | "enter")),
            Command::Text(t) => t.ends_with('\n'),
            _ => false,
        }
    }

    /// The same command at the same place in the same window.
    fn signature(&self, text: &str, ax: Option<&AxSnapshot>) -> String {
        let aim = self.aim_pt.map(|p| ((p.0 / 8.0).round() as i64, (p.1 / 8.0).round() as i64));
        let (app, win, foc) = ax.map(|s| (s.app.as_str(), s.window_title.as_str(), s.focused_title.as_str())).unwrap_or(("", "", ""));
        format!("{}|{}|{}|{}|{:?}", text, app, win, foc, aim)
    }

    /// A menu or a list came up: a solid block of changes, not the outline of a selection.
    fn opens(&self, a: &FrameMeta, b: &FrameMeta) -> bool {
        if self.visible_change(a, b) < OPENED_TILES {
            return false;
        }
        let Some(ch) = a.tiles.diff(&b.tiles, self.cfg.fresh.tile_threshold) else { return false };
        let top = b.display_rect().y0 + self.cfg.fresh.menu_bar_pt;
        let rects: Vec<Rect> = ch.iter().enumerate().filter(|(_, c)| **c).map(|(i, _)| b.tile_rect(i)).filter(|r| r.center().1 >= top).collect();
        let Some(all) = rects.iter().copied().reduce(|x, y| x.union(&y)) else { return false };
        let filled: f64 = rects.iter().map(|r| r.width() * r.height()).sum();
        filled >= all.width() * all.height() * 0.5
    }

    /// A click that followed one that opened a menu, and left the screen as it was
    /// before both: the menu went away with nothing chosen. Waits a little, as what an
    /// item makes (a slide, a window) may come late. Returns the frame it was seen on.
    fn only_closed(&mut self, here: (f64, f64), last: &Frame) -> Option<u64> {
        let (before, at) = self.opened.clone()?;
        // the same place again: closing it was the point
        if (at.0 - here.0).hypot(at.1 - here.1) < 8.0 {
            return None;
        }
        let mut f = last.clone();
        let until = self.clock.now_us() + ITEM_WAIT_MS * 1000;
        loop {
            if self.visible_change(&before, &f.meta) > CLOSED_TILES {
                return None;
            }
            if self.clock.now_us() >= until || self.stopping() {
                return Some(f.meta.id);
            }
            f = self.hub.fresh(self.clock.now_us(), Duration::from_millis(300)).ok()?;
        }
    }

    /// Did the action change anything? Looks at the barrier's last frame first, then
    /// keeps watching until `no_effect_grace_ms` after the action for a late change
    /// (a page that loads, a status that appears). Returns (changed, detail, waited ms).
    fn wait_effect(&mut self, before: &Frame, after: &Frame, pre_ax: Option<&AxSnapshot>, action_end_us: u64) -> (bool, String, f64) {
        let w0 = self.clock.now_us();
        let mut last = after.clone();
        let deadline = action_end_us + self.cfg.no_effect_grace_ms * 1000;
        loop {
            let n = self.visible_change(&before.meta, &last.meta);
            if n > 0 {
                let what = if n == usize::MAX { "display changed".to_string() } else { format!("{} tiles changed", n) };
                return (true, what, (self.clock.now_us() - w0) as f64 / 1000.0);
            }
            if let (Some(pre), Ok(now)) = (pre_ax, self.ax.snapshot()) {
                if let Some(d) = Self::ax_differs(pre, &now) {
                    return (true, format!("AX: {}", d), (self.clock.now_us() - w0) as f64 / 1000.0);
                }
            }
            if self.stopping() {
                return (true, "stopped".into(), (self.clock.now_us() - w0) as f64 / 1000.0);
            }
            if self.clock.now_us() >= deadline {
                let waited = (self.clock.now_us() - w0) as f64 / 1000.0;
                return (false, format!("no tile and no AX change for {} ms after the action", self.cfg.no_effect_grace_ms), waited);
            }
            std::thread::sleep(Duration::from_millis(self.cfg.frame_interval_ms));
            if let Ok(f) = self.hub.fresh(last.meta.captured_us + 1, Duration::from_millis(250)) {
                last = f;
            }
        }
    }

    /// Typed text against the focused field's AX value. An editor that draws its text
    /// itself (slides, spreadsheets, web documents) keeps the focus in a hidden field
    /// that stays empty: there the screen tells whether the text went in.
    fn check_text(&mut self, typed: &str, pre: Option<&AxSnapshot>, before_typing: &FrameMeta) -> CheckOutcome {
        let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        let out = |verdict, detail: &str| CheckOutcome { kind: "text_value".into(), verdict, detail: detail.into() };
        let Some(pre) = pre.filter(|p| p.text_role()) else {
            return out(CheckVerdict::Uncertain, "the focused element is not a text field");
        };
        let Some(before) = pre.focused_value.clone() else {
            return out(CheckVerdict::Uncertain, "the field's value is not readable");
        };
        let want = norm(typed);
        let mut post = None;
        for k in 0..4 {
            post = self.ax.snapshot().ok();
            if post.as_ref().and_then(|p| p.focused_value.as_ref()).map(|v| norm(v).contains(&want)).unwrap_or(false) {
                return out(CheckVerdict::Confirmed, "");
            }
            // a hidden field that stays empty while the text is on the screen says no more later
            let same = post.as_ref().is_some_and(|p| p.focused_frame == pre.focused_frame && p.focused_value.as_deref() == Some(before.as_str()));
            if k > 0 && same && self.hub.fresh(self.clock.now_us(), Duration::from_millis(300)).is_ok_and(|f| self.visible_change(before_typing, &f.meta) >= 2 + (typed.chars().count() / 4).min(10)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(self.cfg.expect_poll_ms));
        }
        match post {
            Some(p) if p.focused_frame != pre.focused_frame || !p.text_role() => out(CheckVerdict::Uncertain, "focus moved while typing"),
            // an unchanged value with a changed screen is uncertain (Windows: the
            // taskbar search box keeps its value while the Start menu shows the text);
            // with nothing changed on screen either, the text went nowhere
            Some(p) if p.focused_value.as_deref() == Some(before.as_str()) => {
                let changed = self.hub.fresh(self.clock.now_us(), Duration::from_millis(300)).map(|f| self.visible_change(before_typing, &f.meta)).unwrap_or(0);
                // more than a blinking caret
                if changed >= 2 + (typed.chars().count() / 4).min(10) {
                    out(CheckVerdict::Uncertain, "the field reports no new value, but the screen changed")
                } else {
                    out(CheckVerdict::Contradicted, "the field did not change")
                }
            }
            Some(p) if p.focused_value.is_none() => out(CheckVerdict::Uncertain, "the field's value is not readable"),
            Some(_) => out(CheckVerdict::Uncertain, "the field changed but does not contain the typed text (autocorrect or formatting)"),
            None => out(CheckVerdict::Uncertain, "no AX snapshot"),
        }
    }

    fn add_own(&mut self, rect: Rect, from_us: u64, until_us: u64, step: u64, what: &str, barrier: bool) {
        let o = OwnRegion { rect, from_us, until_us, step, what: what.into(), barrier };
        self.own.push(o.clone());
        let horizon = self.clock.now_us().saturating_sub(120_000_000);
        self.own.retain(|o| o.until_us >= horizon);
        self.emit(Outbound::Own { region: o });
    }

    /// Input into a forbidden app (`crate::forbidden`) or a password field is
    /// refused before anything is sent. Moving the pointer, releasing and waiting
    /// stay allowed: they put nothing into the app.
    fn forbidden_target(&mut self, cmd: &Command, dec: &FrameMeta) -> Option<Failure> {
        let input = matches!(
            cmd,
            Command::Click { .. } | Command::Set { .. } | Command::Down(_) | Command::Up { .. } | Command::Text(_) | Command::Key(_) | Command::Hold(_) | Command::Scroll { .. }
        );
        if !input || crate::forbidden::open() {
            return None;
        }
        let fail = refused;
        let snap = match self.ax.snapshot() {
            Ok(s) if !s.bundle.is_empty() => s,
            other => {
                if !self.cfg.require_known_app {
                    return None;
                }
                let why = match other {
                    Ok(s) => format!("no bundle id for «{}»", s.app),
                    Err(e) => e,
                };
                return Some(fail("front_app_unknown", format!("Refused: cannot tell which app is in front ({}), so no input is sent.", why)));
            }
        };
        if let Some(name) = crate::forbidden::name(&snap.bundle) {
            return Some(fail(
                "forbidden_app",
                format!(
                    "Refused: «{}» ({}) is a password manager, terminal or sign-in prompt; the engine never drives it. Ask the person to switch apps.",
                    name, snap.bundle
                ),
            ));
        }
        // a pointer command lands on whatever window is under the point, which may be
        // a forbidden app behind the front one: the click would bring it forward
        let pointer = matches!(cmd, Command::Click { .. } | Command::Set { .. } | Command::Down(_) | Command::Up { .. } | Command::Scroll { .. });
        if pointer {
            if let Some(f) = self.forbidden_under(cmd, dec) {
                return Some(f);
            }
        }
        // in a password field only leaving it (Tab, Esc) is allowed
        let leaves = |k: &Vec<String>| {
            let k: Vec<String> = k.iter().map(|s| s.to_lowercase()).collect();
            let k: Vec<&str> = k.iter().map(String::as_str).collect();
            matches!(k.as_slice(), ["tab"] | ["escape"] | ["esc"] | ["shift", "tab"])
        };
        let types = match cmd {
            Command::Text(t) => !crate::secret::may_type(t),
            Command::Key(k) => !leaves(k),
            _ => false,
        };
        if snap.secure_field && types {
            return Some(fail("secure_field", "Refused: the focused field is a password field; the engine types only a made-up password for a new account there (<password>new</password>). Ask the person for theirs.".into()));
        }
        None
    }

    /// The window under the point of a pointer command, whichever is in front. One quick question,
    /// so it is asked again after the flight.
    fn forbidden_under(&mut self, cmd: &Command, dec: &FrameMeta) -> Option<Failure> {
        if crate::forbidden::open() {
            return None;
        }
        let pt = self.pointer_target(cmd, dec)?;
        let h = self.ax.element_at(pt).ok().flatten()?;
        let name = crate::forbidden::name(&h.bundle)?;
        Some(refused(
            "forbidden_app",
            format!("Refused: the pointer is over «{}» ({}), a password manager, terminal or sign-in prompt; the engine never drives it.", name, h.bundle),
        ))
    }

    /// A click into a panel that floats over the other programs may leave the keys where they
    /// were: what is typed next would go into the wrong program, and be found there. The bundle
    /// id of the clicked program, when that is so.
    fn keys_stayed(&mut self, cmd: &Command) -> Option<String> {
        // on Windows a program's window has other names than its process
        if !cfg!(target_os = "macos") || !types_into_field(cmd) {
            return None;
        }
        let (pt, _, had) = self.clicked.filter(|c| c.1.elapsed() < CLICK_COUNTS)?;
        let now = self.ax.snapshot().ok()?;
        let field = now.focused_frame.filter(|_| now.text_role())?;
        if had != Some(field) || field.contains(pt.0, pt.1) {
            return None;
        }
        // asked now, not at the click: a list that closed since is not in the way
        let under = self.ax.element_at(pt).ok().flatten()?.bundle;
        super::probes::other_program(&under, &now.bundle).then_some(under)
    }

    /// Read-only predicate polling shared by preconditions and postconditions.
    /// Unknown observations remain uncertain; they are never proof of absence.
    fn wait_checks(&mut self, conditions: &[Expect], dec: &FrameMeta, display: Rect, timeout_ms: u64, before: bool) -> Result<(), Failure> {
        let deadline = self.clock.now_us().saturating_add(timeout_ms.saturating_mul(1000));
        loop {
            if before && self.cfg.speech.cuts() {
                return Err(spoke());
            }
            if self.stopping() {
                return Err(Failure { status: Status::Interrupted, code: "stop", reason: None, message: "The person stopped the run. Do not go on unless they ask.".into() });
            }
            let observed: Vec<CheckOutcome> = conditions.iter().map(|condition| {
                let result = match condition {
                    Expect::Ax(p) => p.eval(self.ax.as_mut()),
                    Expect::Ocr(p) => {
                        let field = if p.region.is_none() && !p.absent { self.ax.snapshot().ok().and_then(|a| a.focused_frame) } else { None };
                        let in_field = field.and_then(|f| self.ocr.read(f).ok()).filter(|lines| lines.iter().any(|l| has_text(l, &p.text)));
                        let region = match (in_field.is_some(), field) {
                            (true, Some(f)) => f,
                            _ => p.region.map(|r| dec.px_rect_to_points(r)).unwrap_or(display),
                        };
                        in_field.map(Ok).unwrap_or_else(|| self.ocr.read(region)).map(|lines| {
                            let found = lines.iter().any(|l| has_text(l, &p.text));
                            (if found != p.absent { Found::Yes } else { Found::No }, format!("OCR «{}» {} in {:?}", p.text, if found { "found" } else { "not found" }, region.rounded()))
                        })
                    }
                };
                let (verdict, detail) = match result {
                    Ok((Found::Yes, detail)) => (CheckVerdict::Confirmed, detail),
                    Ok((Found::No, detail)) => (CheckVerdict::Contradicted, detail),
                    Ok((Found::Unsure, detail)) | Err(detail) => (CheckVerdict::Uncertain, detail),
                };
                CheckOutcome { kind: if before { "readiness" } else { "expect" }.into(), verdict, detail }
            }).collect();
            let all = observed.iter().all(|c| c.verdict == CheckVerdict::Confirmed);
            let now = self.clock.now_us();
            if all || now >= deadline {
                let unavailable = observed.iter().any(|c| c.verdict == CheckVerdict::Uncertain);
                let detail = observed.iter().map(|c| c.detail.as_str()).collect::<Vec<_>>().join("; ");
                self.checks.extend(observed);
                if all { return Ok(()) }
                let code = match (before, unavailable) {
                    (true, false) => "readiness_timeout",
                    (true, true) => "readiness_unavailable",
                    (false, false) => "expect_failed",
                    (false, true) => "expect_unavailable",
                };
                return Err(Failure { status: Status::Failed, code, reason: None, message: detail });
            }
            // Bound every pause by the remaining deadline and keep stop responsive.
            let left_us = deadline.saturating_sub(now);
            let poll_us = self.cfg.expect_poll_ms.clamp(1, 100).saturating_mul(1000);
            std::thread::sleep(Duration::from_micros(left_us.min(poll_us)));
        }
    }

    fn execute(&mut self, spec: StepSpec, begun: Option<Begun>) {
        let step = spec.step;
        let ready_us = self.clock.now_us();
        let mut m = Metrics { barrier_end: "none".into(), ..Default::default() };
        let text = match (&spec.cmd, &begun) {
            (Some(c), _) => c.clone(),
            (None, Some(b)) if b.kind.as_deref() == Some("text") || !b.text.is_empty() => format!("text {}", b.text),
            _ => String::new(),
        };
        let invalid = |msg: String| Failure { status: Status::Failed, code: "invalid_command", reason: None, message: msg };
        let cmd = match lang::with(false, || dsl::parse_line(&text)) {
            Ok(c) => c,
            Err(e) => return self.fail_scenario(step, &text, invalid(e), None, m),
        };
        let password = crate::secret::has_marks(&text) && (crate::forbidden::open() || crate::secret::only_new(&text));
        let cmd = if password {
            match crate::secret::reveal(cmd) {
                Ok(c) => c,
                Err(e) => return self.fail_scenario(step, &text, invalid(e), None, m),
            }
        } else {
            cmd
        };
        let allowed = matches!(
            cmd,
            Command::Move { .. }
                | Command::Click { .. }
                | Command::Set { .. }
                | Command::Menu(_)
                | Command::Down(_)
                | Command::Up { .. }
                | Command::Text(_)
                | Command::Key(_)
                | Command::Hold(_)
                | Command::Release
                | Command::Scroll { .. }
                | Command::Sleep(_)
        );
        if !allowed {
            return self.fail_scenario(step, &text, invalid(format!("«{}» is not part of engine v0.", text)), None, m);
        }
        if let Command::Key(k) = &cmd {
            if hides_window(k) {
                let f = Failure { status: Status::Failed, code: "hides_app", reason: None, message: format!("Refused: «{}» hides or minimizes the app on a Mac, and the window is gone. To find or replace, use the app's menu (menu Edit > Find > Find and Replace…) or its own button.", text) };
                return self.fail_scenario(step, &text, f, None, m);
            }
        }
        let halt = || Failure { status: Status::Interrupted, code: "stop", reason: None, message: "The person stopped the run. Do not go on unless they ask.".into() };
        if self.stopping() && !matches!(cmd, Command::Release) {
            return self.fail_scenario(step, &text, halt(), None, m);
        }
        // what is held down is let go of first
        if !self.dragging && !matches!(cmd, Command::Release) {
            let began = std::time::Instant::now();
            while self.cfg.speech.holds() && !self.stopping() && began.elapsed() < SPEAKS {
                std::thread::sleep(Duration::from_millis(10));
            }
            if self.stopping() {
                return self.fail_scenario(step, &text, halt(), None, m);
            }
            if self.cfg.speech.cuts() {
                return self.fail_scenario(step, &text, spoke(), None, m);
            }
        }
        // decision frame
        let dec: Arc<FrameMeta> = match spec.frame_id {
            Some(id) => match self.hub.meta(id) {
                Some(meta) => meta,
                None => {
                    let f = Failure { status: Status::Skipped, code: "stale_context", reason: Some("frame_unknown".into()), message: format!("Frame {} is unknown or too old.", id) };
                    return self.fail_scenario(step, &text, f, None, m);
                }
            },
            // no frame given: the step is decided now (cached, already verified runs)
            None => match self.hub.fresh(ready_us, Duration::from_millis(300)) {
                Ok(f) => f.meta,
                Err(e) => return self.fail_scenario(step, &text, Failure { status: Status::Failed, code: "execution_failed", reason: None, message: e }, None, m),
            },
        };
        m.capture_to_ready_ms = ready_us.saturating_sub(dec.captured_us) as f64 / 1000.0;
        if !spec.wait_for.is_empty() && !matches!(cmd, Command::Release) {
            let began = self.clock.now_us();
            let outcome = self.wait_checks(&spec.wait_for, &dec, dec.display_rect(), wait_ms(spec.timeout_ms, self.cfg.expect_timeout_ms), true);
            m.readiness_wait_ms = (self.clock.now_us() - began) as f64 / 1000.0;
            if let Err(f) = outcome {
                return self.fail_scenario(step, &text, f, Some((dec.id, None, None)), m);
            }
        }
        let show_ms = self.cfg.show_ms.load(Ordering::Relaxed);
        self.act.visible(show_ms > 0);
        self.act.flown(false);
        let lands = if show_ms > 0 { self.show_aim(step, &cmd, &spec, &dec, show_ms) } else { None };
        if self.stopping() && !matches!(cmd, Command::Release) {
            return self.fail_scenario(step, &text, halt(), Some((dec.id, None, None)), m);
        }
        // a named field is checked by what Accessibility says of it, before and after: the last
        // frame will do, and a new one takes a fifth of a second on a large screen
        let named_field = matches!(cmd, Command::Set { .. }) && spec.element.is_some();
        let since = self.clock.now_us().saturating_sub(if named_field { LAST_FRAME_US } else { 0 });
        let cur = match self.hub.fresh(since, Duration::from_millis(300)) {
            Ok(f) => f,
            Err(e) => return self.fail_scenario(step, &text, Failure { status: Status::Failed, code: "execution_failed", reason: None, message: e }, Some((dec.id, None, None)), m),
        };
        // freshness: the person's input, then the screen near the target
        if !matches!(cmd, Command::Release | Command::Sleep(_)) {
            let target = self.target_for(&cmd, &spec, &dec);
            let mut hit = self.user_moved(&cmd, &dec, &cur.meta);
            let our_drag = self.dragging && matches!(cmd, Command::Move { .. } | Command::Up { .. });
            // the context still holds by what Accessibility says, whatever moved on screen. Not asked
            // in a drag: nothing hangs on it there, and a page that is busy with the drag takes up to
            // a second to answer
            let same = if hit.is_none() && !our_drag { self.same_context(&cmd, &spec, &dec) } else { None };
            if same.is_some() {
                self.emit(Outbound::Fresh { scenario: self.scenario.clone(), step, decision_frame: dec.id, current_frame: cur.meta.id, changed: 0, significant: 0, masked: Default::default() });
            }
            // a scroll presses nothing: one over a list that moved did no harm, and stopping
            // there cut long runs of steps short (the click after it is checked). So is a
            // move right before one; any other stays checked: a drag or a hover menu starts with it
            let before_a_scroll = || self.queue.iter().find_map(|q| if let Inbound::Ready(s) = q { dsl::parse_line(s.cmd.as_deref().unwrap_or("")).ok() } else { None }).is_some_and(|c| matches!(c, Command::Scroll { .. }));
            let harmless = matches!(cmd, Command::Scroll { .. }) || (matches!(cmd, Command::Move { .. }) && self.act.held().is_empty() && before_a_scroll());
            if hit.is_none() && same.is_none() && !our_drag && !harmless {
                let history = self.hub.metas_between(dec.captured_us, cur.meta.captured_us);
                let noise = self.hub.noise.lock().unwrap();
                let verdict = fresh::check(
                    &Check { decision: &dec, current: &cur.meta, history: &history, target, own: &self.own, zones: &self.zones, noise: &noise },
                    &self.cfg.fresh,
                );
                drop(noise);
                match verdict {
                    Verdict::Stale(h) => hit = Some(h),
                    Verdict::Fresh { changed, significant, masked } => self.emit(Outbound::Fresh {
                        scenario: self.scenario.clone(),
                        step,
                        decision_frame: dec.id,
                        current_frame: cur.meta.id,
                        changed,
                        significant,
                        masked,
                    }),
                }
            }
            if let Some(h) = hit {
                let reason = h.reason.clone();
                let mut msg = format!(
                    "Screen changed near the target since frame {} ({} tiles, region {:?} px); decide again on a fresh frame.",
                    h.decision_frame,
                    h.tiles,
                    h.region_px
                );
                if !spec.wait_for.is_empty() && spec.element.is_none() {
                    msg.push_str(" What `wait_for` waited for may be that change: name the target in `element`, then it is checked instead of the picture.");
                }
                self.emit(Outbound::Stale { scenario: self.scenario.clone(), step, command: text.clone(), hit: h });
                let f = Failure { status: Status::Skipped, code: "stale_context", reason: Some(reason), message: msg };
                return self.fail_scenario(step, &text, f, Some((dec.id, Some(cur.meta.id), None)), m);
            }
        }
        // act
        match &cmd {
            Command::Down(_) => self.dragging = true,
            Command::Up { .. } | Command::Release => self.dragging = false,
            _ => {}
        }
        let barrier = Self::needs_barrier(&cmd, spec.barrier);
        let typed = match &cmd {
            Command::Text(t) if !t.contains('\n') => Some(t.clone()),
            _ => None,
        };
        let pre_ax = if barrier || typed.is_some() { self.ax.snapshot().ok() } else { None };
        // typed without the marks: known by the field it goes into
        let password = password || (matches!(cmd, Command::Text(_)) && pre_ax.as_ref().is_some_and(|s| s.secure_field));
        if let (true, Command::Text(t)) = (password, &cmd) {
            t.split(['\t', '\n']).filter(|_| !crate::secret::has_marks(&text)).for_each(crate::secret::met);
        }
        // a click or Return must change something, unless the step says otherwise
        // or its own `expect` decides
        let check_effect = barrier && Self::must_change(&cmd) && spec.expect.is_empty() && !spec.allow_no_effect;
        let sig = check_effect.then(|| self.signature(&text, pre_ax.as_ref()));
        if let (Some(s), Some((last, n))) = (&sig, &self.no_effect) {
            if s == last && *n >= self.cfg.no_effect_repeat_limit {
                let msg = format!(
                    "Refused: «{}» at the same place changed nothing {} times in a row. Look at a fresh frame and choose a different target or action.",
                    text, n
                );
                let f = Failure { status: Status::Failed, code: "repeated_no_effect", reason: None, message: msg };
                return self.fail_scenario(step, &text, f, Some((dec.id, Some(cur.meta.id), None)), m);
            }
        }
        // never drive password managers, terminals or sign-in prompts
        if let Some(f) = self.forbidden_target(&cmd, &dec) {
            return self.fail_scenario(step, &text, f, Some((dec.id, Some(cur.meta.id), None)), m);
        }
        if let Some(app) = self.keys_stayed(&cmd) {
            let to = pre_ax.as_ref().map(|s| s.app.clone()).unwrap_or_default();
            let msg = format!("Nothing was typed: the last click was in a window of {}, but the keys still go to a field of «{}». Click right into the field and look whether it took the caret, or open that window another way.", app, to);
            let f = Failure { status: Status::Failed, code: "no_effect", reason: Some("text_not_entered".into()), message: msg };
            return self.fail_scenario(step, &text, f, Some((dec.id, Some(cur.meta.id), None)), m);
        }
        // a click: what is under the point, and whether Accessibility can press it
        let mut press: Option<((f64, f64), String)> = None;
        let mut opens_menu = false;
        let aimed = match &cmd {
            Command::Click { at: None, .. } => Some(self.act.cursor_pt()),
            Command::Click { at: Some((x, y)), .. } | Command::Set { x, y, .. } => Some(dec.map.to_points(*x, *y)),
            _ => None,
        };
        if let Some(pt) = aimed {
            let probed = self.ax.element_at(pt);
            // Strong selectors must not silently become unchecked pointer input.
            if probed.is_err() && spec.element.as_ref().is_some_and(|q| q.id.is_some() || q.inside.is_some() || q.exact) {
                let message = format!("The intended element cannot be revalidated: {}. Observe again; no input was sent.", probed.as_ref().err().unwrap());
                self.checks.push(CheckOutcome { kind: "target".into(), verdict: CheckVerdict::Uncertain, detail: message.clone() });
                let f = Failure { status: Status::Skipped, code: "stale_context", reason: Some("target_unavailable".into()), message };
                return self.fail_scenario(step, &text, f, Some((dec.id, Some(cur.meta.id), None)), m);
            }
            // Preserve the legacy coordinate/role/title fallback on probes without a hit test.
            let can_check = probed.is_ok();
            let mut hit = probed.ok().flatten();
            if let Some(q) = spec.element.as_ref().filter(|_| can_check) {
                let mut matched = hit.as_ref().is_some_and(|h| q.fits(h)) || self.ax.is_under(q, pt);
                // the browser's list of the field filled last came late and lies over this one
                if !matched && self.filled.take().is_some_and(|field| self.close_list(&field, Duration::ZERO, &dec)) {
                    hit = self.ax.element_at(pt).ok().flatten();
                    matched = hit.as_ref().is_some_and(|h| q.fits(h)) || self.ax.is_under(q, pt);
                }
                self.checks.push(CheckOutcome { kind: "target".into(), verdict: if matched { CheckVerdict::Confirmed } else { CheckVerdict::Contradicted }, detail: if matched { "the intended element is under the point" } else { "the element under the point does not match the selector" }.into() });
                if !matched {
                    let found = hit.as_ref().map(|h| h.describe()).unwrap_or_else(|| "nothing Accessibility can see".into());
                    let msg = format!("Under {:.0},{:.0} is {}, not the element the step names. If that lies on top of it (a bubble, a dialog, a menu), close it first; decide again on a fresh frame.", pt.0, pt.1, found);
                    let f = Failure { status: Status::Skipped, code: "stale_context", reason: Some("stale_target".into()), message: msg };
                    return self.fail_scenario(step, &text, f, Some((dec.id, Some(cur.meta.id), None)), m);
                }
            }
            // Some apps (Telegram's stickers, Qt and Electron ones) call working controls disabled:
            // such a control gets a real click, not an Accessibility press, and the effect check
            // tells whether it did anything.
            let looks_disabled = hit.as_ref().is_some_and(|h| h.native_button() && !h.enabled);
            opens_menu = hit.as_ref().is_some_and(|h| h.opens_menu());
            if self.may_press(&cmd, &spec) && !looks_disabled {
                press = hit.filter(|h| h.native_button() && spec.element.as_ref().is_none_or(|q| q.fits(h))).map(|h| (pt, h.role));
            }
        }
        if show_ms > 0 {
            // only now: a refused step (a password field) must not show its text
            let shown = match &cmd {
                Command::Text(t) => Some((ShowAct::Type, if password { "••••••••".into() } else { t.clone() })),
                Command::Key(k) => Some((ShowAct::Key, k.join("+"))),
                Command::Scroll { .. } => Some((ShowAct::Scroll, way(&cmd))),
                _ => None,
            };
            if let Some((act, text)) = shown {
                // a hidden field of an editor that draws its text itself is not where the text goes
                let real = |f: &Rect| f.width() >= 24.0 && f.height() >= 10.0;
                let frame = if act == ShowAct::Type { pre_ax.as_ref().and_then(|s| s.focused_frame).filter(real) } else { None };
                // the cursor flies to the start of the field while the text goes in
                let at = frame.map(|f| (f.x0 + (f.width() / 2.0).min(14.0), f.y0 + (f.height() / 2.0).min(16.0)));
                let at = at.or(self.aim_pt.filter(|_| act == ShowAct::Type)).filter(|_| self.goes_itself());
                self.emit(Outbound::Show { step, act, at, frame, text, how: None });
            }
        }
        if self.stopping() && !matches!(cmd, Command::Release) {
            return self.fail_scenario(step, &text, halt(), Some((dec.id, Some(cur.meta.id), None)), m);
        }
        if let Some(lands) = lands {
            let left = lands.saturating_duration_since(std::time::Instant::now());
            self.landed(lands);
            // what was checked at the start of a long wait is checked again at its end
            if left > Duration::from_millis(60) {
                if let Some(f) = self.forbidden_under(&cmd, &dec) {
                    return self.fail_scenario(step, &text, f, Some((dec.id, Some(cur.meta.id), None)), m);
                }
                let moved = self.user_moved(&cmd, &dec, &cur.meta).is_some();
                if moved || self.same_context(&cmd, &spec, &dec).is_none() {
                    let (reason, message) = if moved { ("user_input", "The person used the mouse or keyboard; decide again on a fresh frame.") } else { ("stale_target", "The control is not there any more; decide again on a fresh frame.") };
                    let f = Failure { status: Status::Skipped, code: "stale_context", reason: Some(reason.into()), message: message.into() };
                    return self.fail_scenario(step, &text, f, Some((dec.id, Some(cur.meta.id), None)), m);
                }
            }
            if self.stopping() {
                return self.fail_scenario(step, &text, halt(), Some((dec.id, Some(cur.meta.id), None)), m);
            }
        }
        if show_ms > 0 && matches!(cmd, Command::Click { .. } | Command::Set { .. } | Command::Down(_)) {
            // told before it goes in: the page answers at once, and a ring after that looks late.
            // The cursor stays where the click was, also when the person moves the mouse away
            let at = press.as_ref().map(|(pt, _)| *pt).or_else(|| self.pointer_target(&cmd, &dec)).filter(|_| self.goes_itself());
            let act = if matches!(cmd, Command::Down(_)) { ShowAct::Drag } else { ShowAct::Press };
            self.emit(Outbound::Show { step, act, at, frame: None, text: String::new(), how: None });
        }
        if show_ms > 0 && matches!(cmd, Command::Move { .. }) && !self.dragging {
            // the agent's cursor goes there together with the pointer, nobody waits for it
            self.emit(Outbound::Show { step, act: ShowAct::Move, at: self.pointer_target(&cmd, &dec).filter(|_| self.goes_itself()), frame: None, text: String::new(), how: None });
        }
        self.hub.acting.store(true, Ordering::SeqCst);
        if !matches!(cmd, Command::Sleep(_) | Command::Move { .. }) {
            self.before_act = Some(cur.meta.clone());
        }
        let t0 = self.clock.now_us();
        m.ready_to_start_ms = t0.saturating_sub(ready_us) as f64 / 1000.0;
        let mut set_to = None;
        let mut by_hand = false;
        let mut res = match &press {
            Some((pt, role)) => self.act.press(*pt, role),
            None => match &cmd {
                Command::Set { x, y, to } => match (self.act.set(aimed.unwrap_or_default(), to.clone()), to) {
                    (Ok(None), dsl::To::Text(t)) => {
                        by_hand = true;
                        self.fill_by_hand(*x, *y, t, &dec).map(|now| set_to = Some(now))
                    }
                    (Ok(now), _) => {
                        set_to = now;
                        Ok(())
                    }
                    (Err(e), _) => Err(e),
                },
                Command::Menu(path) => self.act.menu(path).map(|now| set_to = Some(now)),
                Command::Text(t) if t.contains('\t') => self.type_cells(t, &dec),
                Command::Scroll { dy, dx } if spec.until.is_some() => self.scroll_until(spec.until.as_deref().unwrap_or_default(), *dy, *dx, &dec),
                Command::Sleep(ms) if spec.until.is_some() => self.sleep_until(spec.until.as_deref().unwrap_or_default(), *ms, spec.still_ms, &dec),
                Command::Sleep(ms) if spec.still_ms.is_some() => self.sleep_still(spec.still_ms.unwrap_or_default(), *ms, &dec),
                Command::Sleep(ms) => self.sleep(*ms, &dec),
                _ => self.act.run(&cmd, &dec.map),
            },
        };
        if press.is_some() && matches!(res, Err(ExecError::Failed(_))) {
            // the control refused AXPress: the pointer does it
            press = None;
            res = self.act.run(&cmd, &dec.map);
        }
        if matches!(cmd, Command::Click { .. }) {
            m.via = Some(if press.is_some() { "ax" } else { "pointer" }.into());
        }
        if matches!(cmd, Command::Set { .. }) {
            m.via = Some(if by_hand { "pointer" } else { "ax" }.into());
        }
        if matches!(cmd, Command::Menu(_)) {
            m.via = Some("ax".into());
        }
        let t1 = self.clock.now_us();
        m.execution_ms = t1.saturating_sub(t0) as f64 / 1000.0;
        self.action_spans.push((t0, t1));
        if self.action_spans.len() > 512 {
            self.action_spans.remove(0);
        }
        if let Err(e) = res {
            self.hub.acting.store(false, Ordering::SeqCst);
            let f = match e {
                ExecError::Interrupted => Failure { status: Status::Interrupted, code: "user_input", reason: None, message: "The person used the mouse or keyboard.".into() },
                ExecError::InFront => Failure { status: Status::Failed, code: "app_in_front", reason: untouched(&cmd).then(|| "nothing_done".into()), message: "The person is in this program themselves now, so the step did not go on (a text may be typed in part). Once they are in another program, look again and decide anew.".into() },
                ExecError::Stopped => Failure { status: Status::Interrupted, code: "stop", reason: None, message: "The person stopped the run. Do not go on unless they ask.".into() },
                ExecError::Spoke => spoke(),
                ExecError::Failed(msg) => Failure { status: Status::Failed, code: "execution_failed", reason: None, message: msg },
            };
            return self.fail_scenario(step, &text, f, Some((dec.id, Some(cur.meta.id), Some(t0))), m);
        }
        if let Some(now) = set_to.filter(|s| !s.is_empty()) {
            self.checks.push(CheckOutcome { kind: "control_state".into(), verdict: CheckVerdict::Confirmed, detail: now });
        }
        if show_ms > 0 && matches!(cmd, Command::Text(_)) {
            // the look at what has changed is still ahead, and nobody types any more
            self.emit(Outbound::Show { step, act: ShowAct::Typed, at: None, frame: None, text: String::new(), how: None });
        }
        if show_ms > 0 && matches!(cmd, Command::Up { .. }) {
            self.emit(Outbound::Show { step, act: ShowAct::Drop, at: None, frame: None, text: String::new(), how: None });
        }
        // attribution of our own changes
        let until = t1 + self.cfg.fresh.attribution_ms * 1000;
        let own_r = self.cfg.fresh.own_radius_pt;
        match &cmd {
            Command::Move { .. } => {
                let p = self.act.cursor_pt();
                self.aim_pt = Some(p);
                // hover effects stay under the pointer: half the click radius
                self.add_own(Rect::around(p.0, p.1, own_r / 2.0), t0, until, step, "hover", false);
            }
            Command::Click { .. } | Command::Set { .. } | Command::Down(_) | Command::Up { .. } => {
                let p = match &press {
                    Some((pt, _)) => *pt,
                    None => match &cmd {
                        Command::Click { at: Some((x, y)), .. } | Command::Set { x, y, .. } => dec.map.to_points(*x, *y),
                        _ => self.act.cursor_pt(),
                    },
                };
                if press.is_none() && matches!(cmd, Command::Click { at: Some(_), .. }) {
                    self.aim_pt = Some(p);
                }
                self.clicked = (press.is_none() && matches!(cmd, Command::Click { button: Button::Left, .. })).then(|| (p, std::time::Instant::now(), pre_ax.as_ref().and_then(|s| s.focused_frame)));
                self.add_own(Rect::around(p.0, p.1, own_r), t0, until, step, "click", false);
            }
            Command::Text(_) | Command::Key(_) => {
                if types_into_field(&cmd) {
                    self.clicked = None;
                }
                let r = self.ax.snapshot().ok().and_then(|s| s.focused_frame).map(|r| r.inflate(8.0));
                let r = r.or_else(|| self.aim_pt.map(|p| Rect::around(p.0, p.1, own_r * 2.0)));
                if let Some(r) = r {
                    self.add_own(r, t0, until, step, "typing", false);
                }
            }
            Command::Scroll { .. } => {
                let p = self.act.cursor_pt();
                self.add_own(Rect::around(p.0, p.1, 300.0), t0, until, step, "scroll", false);
            }
            _ => {}
        }
        let timeout = wait_ms(spec.timeout_ms, self.cfg.barrier_timeout_ms);
        let mut last = cur.clone();
        if barrier {
            let b0 = self.clock.now_us();
            let (end, frames, f) = self.barrier(&cur, pre_ax.clone(), timeout);
            m.barrier_wait_ms = (self.clock.now_us() - b0) as f64 / 1000.0;
            m.barrier_end = end;
            m.barrier_frames = frames;
            // what the action changed is ours, and marks earlier decisions there as void
            if let Some(ch) = cur.meta.tiles.diff(&f.meta.tiles, self.cfg.fresh.tile_threshold) {
                let mut bbox: Option<Rect> = None;
                for (i, c) in ch.iter().enumerate() {
                    if *c {
                        let r = f.meta.tile_rect(i);
                        bbox = Some(bbox.map(|b| b.union(&r)).unwrap_or(r));
                    }
                }
                if let Some(b) = bbox {
                    let end_us = self.clock.now_us();
                    self.add_own(b, t0, end_us + self.cfg.fresh.attribution_ms * 1000, step, "barrier", true);
                }
            }
            last = f;
        }
        if check_effect {
            let (changed, detail, waited) = self.wait_effect(&cur, &last, pre_ax.as_ref(), t1);
            m.effect_wait_ms = waited;
            if !changed {
                self.hub.acting.store(false, Ordering::SeqCst);
                self.checks.push(CheckOutcome { kind: "screen_change".into(), verdict: CheckVerdict::Contradicted, detail: detail.clone() });
                let s = sig.clone().unwrap_or_default();
                let n = match &self.no_effect {
                    Some((last_sig, n)) if *last_sig == s => n + 1,
                    _ => 1,
                };
                self.no_effect = Some((s, n));
                let msg = format!(
                    "Nothing changed after «{}» ({}): the click may have missed, or the app ignored it. Decide on a fresh frame; do not repeat the same step blindly.",
                    text, detail
                );
                let f = Failure { status: Status::Failed, code: "no_effect", reason: None, message: msg };
                let fresh = self.hub.fresh(self.clock.now_us(), Duration::from_millis(300)).map(|f| f.meta.id).ok();
                return self.fail_scenario(step, &text, f, Some((dec.id, fresh, Some(t0))), m);
            }
            if matches!(cmd, Command::Click { .. }) {
                let here = press.as_ref().map(|(pt, _)| *pt).or_else(|| self.pointer_target(&cmd, &dec)).or(self.aim_pt);
                if let Some(now) = here.and_then(|p| self.only_closed(p, &last)) {
                    self.hub.acting.store(false, Ordering::SeqCst);
                    self.opened = None;
                    self.checks.push(CheckOutcome { kind: "screen_change".into(), verdict: CheckVerdict::Contradicted, detail: "the screen is as it was before the previous click".into() });
                    let msg = format!("«{}» only closed what the previous click had opened: the screen is as it was before both. The item was not chosen, unless it is one that shows nothing (like Copy); if closing was the point, go on. Otherwise open it again and choose on a fresh frame, or take another way.", text);
                    let f = Failure { status: Status::Failed, code: "no_effect", reason: Some("only_closed".into()), message: msg };
                    return self.fail_scenario(step, &text, f, Some((dec.id, Some(now), Some(t0))), m);
                }
                let opens = self.opens(&cur.meta, &last.meta);
                self.opened = here.filter(|_| opens).map(|p| (cur.meta.clone(), p));
            }
            self.checks.push(CheckOutcome { kind: "screen_change".into(), verdict: CheckVerdict::Confirmed, detail });
        }
        if barrier && !matches!(cmd, Command::Click { .. }) {
            self.opened = None;
        }
        if self.stopping() {
            self.hub.acting.store(false, Ordering::SeqCst);
            return self.fail_scenario(step, &text, halt(), Some((dec.id, Some(last.meta.id), Some(t0))), m);
        }
        if barrier {
            self.no_effect = None;
        }
        if let Some(t) = &typed {
            let c = self.check_text(t, pre_ax.as_ref(), &cur.meta);
            let contradicted = c.verdict == CheckVerdict::Contradicted;
            self.checks.push(c);
            if contradicted {
                self.hub.acting.store(false, Ordering::SeqCst);
                let msg = format!("The typed text did not reach the focused field «{}»; it may have gone elsewhere.", pre_ax.as_ref().map(|s| s.focused_title.as_str()).unwrap_or(""));
                let f = Failure { status: Status::Failed, code: "no_effect", reason: Some("text_not_entered".into()), message: msg };
                return self.fail_scenario(step, &text, f, Some((dec.id, Some(last.meta.id), Some(t0))), m);
            }
        }
        self.hub.acting.store(false, Ordering::SeqCst);
        // Expectations carry their evidence even when unavailable or contradicted.
        if !spec.expect.is_empty() {
            let began = self.clock.now_us();
            let outcome = self.wait_checks(&spec.expect, &dec, last.meta.display_rect(), wait_ms(spec.timeout_ms, self.cfg.expect_timeout_ms), false);
            m.expect_ms = (self.clock.now_us() - began) as f64 / 1000.0;
            if let Err(f) = outcome {
                return self.fail_scenario(step, &text, f, Some((dec.id, Some(last.meta.id), Some(t0))), m);
            }
        }
        // a step that switched the app or opened a dialog without declaring it in
        // `expect`: the rest of the scenario was planned for another screen.
        // A click that opens a menu is expected to move focus to it.
        let now_ax = if barrier { self.ax.snapshot().ok() } else { None };
        let mut back_from_menu = false;
        if let (Some(pre), Some(now)) = (&pre_ax, &now_ax) {
            if opens_menu && now.app != pre.app {
                self.menu_from.get_or_insert_with(|| pre.app.clone());
            } else if self.menu_from.as_deref() == Some(now.app.as_str()) {
                // the menu closed and the app it was opened over is back
                self.menu_from = None;
                back_from_menu = now.app != pre.app;
                if back_from_menu {
                    self.checks.push(CheckOutcome { kind: "window".into(), verdict: CheckVerdict::Confirmed, detail: format!("menu closed, «{}» back in front", now.app) });
                }
            }
        }
        let surprise = if barrier && spec.expect.is_empty() && !opens_menu && !back_from_menu {
            match (&pre_ax, now_ax) {
                // «save» asks for a name: that is what the step was for, and the next one types it
                (Some(pre), Some(now)) if now.app == pre.app && now.text_role() && asks_for_name(&cmd) => None,
                (Some(pre), Some(now)) if now.app != pre.app => Some(("app_changed", format!("app «{}» → «{}»", pre.app, now.app))),
                (Some(pre), Some(now)) if now.modal() && !pre.modal() => Some(("dialog_appeared", format!("a {} appeared in «{}»", now.window_kind, now.app))),
                _ => None,
            }
        } else {
            None
        };
        if let Some((_, d)) = &surprise {
            self.checks.push(CheckOutcome { kind: "window".into(), verdict: CheckVerdict::Contradicted, detail: d.clone() });
        }
        let ended = self.clock.now_us();
        self.terminal.insert(step);
        self.confirmed.push(Confirmed { step, command: text.clone(), ended_us: ended });
        let r = StepResult {
            scenario: self.scenario.clone(),
            step,
            command: text,
            status: Status::Succeeded,
            code: None,
            reason: None,
            message: String::new(),
            decision_frame: Some(dec.id),
            after_frame: Some(last.meta.id),
            started_us: Some(t0),
            ended_us: Some(ended),
            held: self.act.held(),
            metrics: m,
            checks: std::mem::take(&mut self.checks),
        };
        self.emit(Outbound::Result(r));
        if let Some((reason, _)) = surprise {
            let held = self.act.held();
            let _ = self.act.release_all();
            self.abort_rest(step, Status::Skipped, "stale_context", Some(reason.into()), held);
        }
    }
}

/// What is special about a click, for a cursor that shows it.
fn how(cmd: &Command) -> Option<How> {
    match cmd {
        Command::Click { button: Button::Right, .. } => Some(How::Right),
        Command::Click { button: Button::Middle, .. } => Some(How::Middle),
        Command::Click { count: 2.., .. } => Some(How::Double),
        _ => None,
    }
}

/// Which way a page is scrolled, for a cursor that shows it.
fn way(cmd: &Command) -> String {
    match cmd {
        Command::Scroll { dy, .. } => if *dy < 0 { "up" } else { "down" }.into(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn keys_that_hide_the_app_are_known() {
        let k = |s: &str| s.split('+').map(String::from).collect::<Vec<_>>();
        assert!(super::hides_window(&k("cmd+h")) && super::hides_window(&k("Cmd+M")) && super::hides_window(&k("cmd+alt+h")));
        assert!(!super::hides_window(&k("cmd+shift+h")) && !super::hides_window(&k("ctrl+h")) && !super::hides_window(&k("cmd+n")) && !super::hides_window(&k("h")));
    }

    use super::*;

    #[test]
    fn the_log_names_a_step_without_its_text() {
        assert_eq!((kind(Some("text my secret")), kind(Some("click 10,20")), kind(None)), ("text", "click", "text"));
        assert_eq!(kind(Some("secret words")), "a step");
    }

    #[test]
    fn only_saving_and_opening_ask_for_a_name() {
        let key = |k: &str| asks_for_name(&Command::Key(k.split('+').map(String::from).collect()));
        for k in ["cmd+s", "ctrl+s", "Ctrl+Shift+S", "cmd+o"] {
            assert!(key(k), "{k}");
        }
        for k in ["s", "alt+s", "shift+s", "ctrl+alt+s", "cmd+w", "return"] {
            assert!(!key(k), "{k}");
        }
        assert!(!asks_for_name(&Command::Text("cmd+s".into())));
    }

    #[test]
    fn a_step_never_waits_past_the_longest_wait() {
        assert_eq!(wait_ms(None, 3000), 3000);
        assert_eq!(wait_ms(Some(4000), 3000), 4000);
        assert_eq!(wait_ms(Some(u64::MAX), 3000), LONGEST_WAIT_MS);
        // in microseconds it still fits
        assert!(wait_ms(Some(u64::MAX), 0).checked_mul(1000).is_some());
    }
}

/// Cmd+H hides the front app and Cmd+M minimizes its window (Win+H and Win+M on Windows
/// start dictation and minimize every window): planners used to Windows press Cmd+H for
/// «Replace» and lose the window they work in.
fn hides_window(keys: &[String]) -> bool {
    let k: Vec<String> = keys.iter().map(|s| s.to_lowercase()).collect();
    let cmd = k.iter().any(|n| matches!(n.as_str(), "cmd" | "command" | "meta" | "super"));
    let shift = k.iter().any(|n| n == "shift");
    let last = k.last().map(String::as_str).unwrap_or("");
    cmd && !shift && matches!(last, "h" | "m")
}

