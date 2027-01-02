//! The octopus: another look of the agent's cursor, which the person may choose instead of the
//! usual one. It sits beside the place and an arm of it reaches for the button; it types with
//! two arms, rolls while a page is scrolled, waves when it waits for the person.
//!
//! `sim` moves it and is tested without a screen, `paint` says what is to be drawn, `metal` and
//! `dx` draw it, `sound` is what is heard, `mac` and `win` put it on the screen. Another
//! character is another `sim` and `paint`: what the agent does comes to it as an `Act`, the
//! same for all.

#[cfg(target_os = "windows")]
mod dx;
#[cfg(target_os = "macos")]
pub mod mac;
#[cfg(target_os = "macos")]
mod metal;
pub mod hat;
pub mod paint;
pub mod sim;
pub mod snow;
mod sound;
pub mod think;
#[cfg(target_os = "windows")]
pub mod win;

#[cfg(target_os = "macos")]
use super::dots::Dots;
use crate::activity::{Activity, Hears, Phase};
use crate::tr;
use crate::engine::prefs::EnginePrefs;
use crate::engine::protocol::{How, ShowAct};
use crate::engine::Rect;
#[cfg(target_os = "windows")]
use dx::Painter;
#[cfg(target_os = "macos")]
pub use metal::drawable;
#[cfg(target_os = "macos")]
use metal::Painter;
use paint::{Paint, View};
use sim::{Act, Input, Octopus, Point};
use think::{Thought, THOUGHTS};
use sound::Sounds;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How wide it sits in the pictures, in points.
const SIZE: f64 = 92.0;
/// A scroll and a key are over at once, so it plays them for this long from their beginning. It
/// does not wait for the engine's report: that comes after a look at what has changed.
const SHORT: Duration = Duration::from_millis(400);
/// An arm lets go this long after the press, and stops typing this long after the text.
const LINGER: Duration = Duration::from_millis(220);
/// A place it went to and nothing came of it.
const HOLD: Duration = Duration::from_millis(900);
/// A press nobody told the place of was at the pointer: an arm goes there for this long.
const PRESSED: Duration = Duration::from_millis(700);

/// The colours offered; the first is its own.
pub const COLORS: [u32; 6] = [0x5FD9B6, 0xFF7F62, 0x8F7BFF, 0x4AA8FF, 0xFFC145, 0x00873B];

pub const SNOW: Duration = Duration::from_millis((snow::LASTS * 1000.0) as u64);
static SNOWS: AtomicBool = AtomicBool::new(false);

pub fn festive((day, month): (i32, usize)) -> bool {
    month == 11 && day >= 15 || month == 0 && day <= 14
}

pub fn snows() -> bool {
    SNOWS.load(Ordering::Relaxed)
}

pub fn no_snow() {
    SNOWS.store(false, Ordering::Relaxed);
}

/// What the agent does, for a character to play.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub act: Act,
    /// Changes when the same is done anew.
    pub nth: u32,
    /// Where, desktop points; None: at the pointer.
    pub at: Option<Point>,
    pub click: Option<Instant>,
    /// What is special about the click.
    /// It is about to carry something, or carries it.
    pub side: bool,
    pub how: Option<How>,
    /// How loud the person speaks, from 0 to 1; when it tells something, whether it is said aloud.
    pub voice: f32,
    /// It is called for: nobody sees it between tasks.
    pub called: bool,
    /// Its words are to be read whatever it does.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub says: bool,
    pub snow: Option<Instant>,
}

/// It thinks this long, in seconds, before it says so.
const LONG_THOUGHT: f32 = 4.0;

/// The words beside it: what it hears and what is wrong always, what it does if the person wants
/// that, and that it thinks only when it is long.
pub fn words(step: &Step, v: &super::Visual, does: bool, toots: bool) -> Option<String> {
    if step.act == Act::Praise {
        // over an open note one bubble is enough
        return step.says.then(|| if toots { tr!("TOOT-TOOT!") } else { tr!("Glad to help!") }.to_string());
    }
    let shows = v.doing || step.act == Act::Done || step.act == Act::Think && v.phase_t > LONG_THOUGHT;
    v.label.clone().filter(|_| step.says || matches!(step.act, Act::Wait | Act::Error) || does && shows)
}

/// An agent of another program that has acted and gone quiet may still go on for this long.
const QUIET: Duration = Duration::from_secs(8);

impl Step {
    /// While the key is held, and until the words are understood. The one at work hears for
    /// itself: two would be one too many.
    pub fn hears(look: super::draw::Look, praised: bool, voice: f32, work: super::hand::Work) -> Step {
        use super::draw::Look;
        let act = match look {
            Look::Done if praised => Act::Praise,
            Look::Listening => Act::Listen,
            Look::Thinking => Act::Think,
            Look::Error => Act::Error,
            Look::Paused => Act::Halt,
            _ => Act::Rest,
        };
        // the same as `Yields`: the one at work comes out only to act
        let other = work.out;
        Step { act, nth: 0, at: None, click: None, side: false, how: None, voice, called: if act == Act::Praise { !work.out } else { !other && (!work.busy || matches!(act, Act::Listen | Act::Think)) }, says: true, snow: None }
    }

    /// Is there work to show? A look at the screen alone, with no task and nothing done, is none.
    fn wanted(a: &Activity) -> bool {
        let just = |hold| a.phase_since.elapsed() < hold;
        match a.phase {
            Phase::Offline | Phase::Idle => false,
            // its work is over, and a new command is being said: the ear's own hears it
            _ if !a.in_control() && a.hearing().is_some() => false,
            _ if a.tasks > 0 || a.leaves.is_some() => true,
            Phase::Working => true,
            Phase::Looking | Phase::Thinking => a.acted && just(QUIET),
            Phase::Done => just(super::done_hold(a)),
            Phase::Error => just(super::ERROR_HOLD),
            Phase::Paused => just(super::STOPPED_HOLD),
        }
    }

    pub fn of(a: &Activity) -> Step {
        let busy = a.in_control();
        let of = |s: &crate::activity::Shown| match s.act {
            ShowAct::Aim | ShowAct::Press | ShowAct::Move => Act::Aim,
            ShowAct::Type | ShowAct::Typed => Act::Type,
            ShowAct::Key => Act::Key,
            ShowAct::Scroll => Act::Scroll(!s.up),
            ShowAct::Drag | ShowAct::Drop => Act::Drag,
        };
        // it ends together with what it shows, or it looks late
        let shown = a.shown.as_ref().filter(|s| match (s.act, s.acted) {
            (ShowAct::Scroll | ShowAct::Key, _) => s.since.elapsed() < SHORT,
            // the press that follows is on its way
            (ShowAct::Move, _) => s.since.elapsed() < HOLD,
            (_, Some(t)) => t.elapsed() < LINGER,
            (ShowAct::Drag, None) => true,
            _ => a.phase == Phase::Working || s.since.elapsed() < HOLD,
        });
        let speech = a.hearing().filter(|_| busy);
        // glad as it is, a new step comes first: an arm has to be there
        let speech = speech.filter(|s| s.hears != Hears::Praised || shown.is_none_or(|n| n.since <= s.since));
        let act = match a.phase {
            Phase::Offline => Act::Rest,
            _ if speech.is_some() => match speech.map(|s| s.hears) {
                Some(Hears::Listening) => Act::Listen,
                Some(Hears::Heard) => Act::Heard,
                Some(Hears::Missed) => Act::Missed,
                Some(Hears::Praised) => Act::Praise,
                _ => Act::Think,
            },
            _ if busy && (a.waits || a.leaves.is_some()) => Act::Wait,
            Phase::Working | Phase::Looking | Phase::Thinking | Phase::Done if busy => match a.doing() {
                Some(d) => Act::Work(d.files),
                None => shown.map_or(Act::Think, of),
            },
            Phase::Done if a.phase_since.elapsed() < super::done_hold(a) => Act::Done,
            Phase::Error if a.phase_since.elapsed() < super::ERROR_HOLD => Act::Error,
            Phase::Paused => Act::Pause,
            _ => Act::Rest,
        };
        Step { act, nth: a.shown.as_ref().map_or(0, |s| s.nth), at: super::away(a), click: a.last_click, voice: speech.map_or(0.0, |s| s.level), side: a.shown.as_ref().is_some_and(|s| matches!(s.act, ShowAct::Move | ShowAct::Drag)), how: a.shown.as_ref().and_then(|s| s.how), called: Step::wanted(a), says: act == Act::Praise, snow: a.fulfilled() }
    }
}

/// The octopus of the ear stays after the work while something is told to the person, and the
/// bubble with the words comes out of it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Default)]
pub struct Teller {
    /// The bubble was answered (true) or sent away, and when.
    closed: Option<(bool, Instant)>,
    /// What is said aloud now, and since when.
    says: Option<(usize, Instant)>,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl Teller {
    /// It nods at an answer; sent away, it falls asleep.
    const NOD: Duration = Duration::from_secs(3);
    const SLEEP: Duration = Duration::from_millis(1800);

    pub fn closed(&mut self, answered: bool) {
        self.closed = Some((answered, Instant::now()));
    }

    /// Is the note being said aloud? `aloud`: the person asked for answers in words.
    pub fn talks(&mut self, note: Option<&super::Note>, aloud: bool) -> bool {
        let Some(n) = note.filter(|_| aloud) else {
            self.says = None;
            return false;
        };
        if self.says.is_none_or(|(k, _)| k != n.n) {
            self.says = Some((n.n, Instant::now()));
        }
        // the voice is in another process: so long it takes to say this
        let long = Duration::from_millis((600 + 65 * n.text.chars().count() as u64).min(30_000));
        self.says.is_some_and(|(_, t)| t.elapsed() < long)
    }

    /// `note`: what is told now. None: there is nothing for it to do, or the one at work is out.
    pub fn step(&self, note: Option<&super::Note>, talks: bool, work: &super::hand::Work) -> Option<Step> {
        if work.busy && !work.asks {
            return None;
        }
        let (act, at) = match (note, self.closed, &work.end) {
            (Some(n), ..) if n.question => (Act::Wait, n.about.map(|r| r.center())),
            (Some(n), ..) if n.go_on => (Act::Halt, None),
            (Some(n), ..) if n.trouble => (Act::Error, None),
            // the words are there at once; it finishes its juggling beside them
            (Some(_), ..) if work.does.is_some() => (Act::Work(work.does == Some(true)), None),
            (Some(_), ..) => (Act::Tell, None),
            (_, Some((true, t)), _) if t.elapsed() < Teller::NOD => (Act::Heard, None),
            (_, Some((false, t)), _) if t.elapsed() < Teller::SLEEP => (Act::Pause, None),
            // the words come in a moment
            (_, _, Some((trouble, _))) if !work.done => (if *trouble { Act::Error } else { Act::Halt }, None),
            _ => return None,
        };
        Some(Step { act, nth: 0, at, click: None, side: false, how: None, voice: f32::from(u8::from(talks)), called: true, says: false, snow: work.fulfilled })
    }

    /// The same one hears the person, where it is.
    pub fn hears(told: Step, heard: Step) -> Step {
        let act = match heard.act {
            Act::Rest => Act::Heard,
            Act::Error => Act::Missed,
            a => a,
        };
        Step { act, voice: heard.voice, says: heard.says, ..told }
    }
}

/// What the frame is about.
struct Now {
    step: Step,
    /// Where the octopus of the other process sat a moment ago: this one goes on from there.
    from: Option<Point>,
    pointer: Point,
    /// The screen the agent works on.
    screen: Rect,
    calm: bool,
}

/// The person strokes it: the pointer goes to and fro over its head.
#[derive(Default)]
struct Stroke {
    x: f64,
    /// Which way it goes, and how far it went that way.
    way: f64,
    far: f64,
    turns: Vec<Instant>,
    until: Option<Instant>,
}

impl Stroke {
    fn next(&mut self, p: Point, body: Point, unit: f64, now: Instant) -> bool {
        let over = (p.0 - body.0).abs() < 1.7 * unit && (-2.8 * unit..0.8 * unit).contains(&(p.1 - body.1));
        let d = p.0 - self.x;
        self.x = p.0;
        if !over {
            self.turns.clear();
            (self.way, self.far) = (0.0, 0.0);
        } else if d != 0.0 {
            if d.signum() != self.way {
                if self.far > 0.3 * unit {
                    self.turns.push(now);
                }
                (self.way, self.far) = (d.signum(), 0.0);
            }
            self.far += d.abs();
        }
        self.turns.retain(|t| now.saturating_duration_since(*t) < Duration::from_millis(1500));
        if self.turns.len() >= 5 {
            self.until = Some(now + Duration::from_millis(1100));
        }
        self.until.is_some_and(|t| now < t)
    }
}

/// The octopus from frame to frame, before anybody draws it.
struct Play {
    size: f64,
    paint: Paint,
    sounds: Option<Sounds>,
    winter: bool,
    body: Option<Octopus>,
    click: Option<Instant>,
    presses: u32,
    before: Instant,
    fade: f32,
    stroke: Stroke,
    /// How far from the place an arm was at each press (`--cursor-demo octopus`).
    misses: Vec<f64>,
}

impl Play {
    fn new(size: f64) -> Play {
        Play { size, paint: Paint::of(COLORS[0]), sounds: None, winter: false, body: None, click: None, presses: 0, before: Instant::now(), fade: 0.0, stroke: Stroke::default(), misses: Vec::new() }
    }

    /// How wide the window is: an arm at its longest is inside.
    fn side(&self) -> f64 {
        (2.0 * sim::ROOM * self.size / 4.4).ceil()
    }

    fn set(&mut self, prefs: &EnginePrefs) {
        let sounds = prefs.cursor_sounds;
        self.paint = Paint::of(prefs.color());
        self.winter = prefs.winter();
        if sounds != self.sounds.is_some() {
            self.sounds = sounds.then(Sounds::new);
        }
    }

    /// Nobody calls for it, and it has faded away.
    fn gone(&self, step: &Step) -> bool {
        !step.called && (self.body.is_none() || self.fade <= 0.0)
    }

    fn quick(&self) -> bool {
        self.body.as_ref().is_some_and(Octopus::quick)
    }

    /// The next moment of it, and where the window's left top corner is.
    fn next(&mut self, n: Now) -> (&Octopus, Point) {
        let now = Instant::now();
        let new = self.body.is_none();
        let dt = if new { 0.0 } else { now.saturating_duration_since(self.before).as_secs_f32() };
        self.before = now;
        let Step { act, nth, at, click, side, how, voice, called, .. } = n.step;
        let just = click.is_some_and(|t| t.elapsed() < PRESSED);
        // an old press is not played again when it appears
        let pressed = self.click != click && just;
        self.click = click;
        self.presses += u32::from(pressed);
        let goal = match act {
            Act::Aim | Act::Type => at.or(just.then_some(n.pointer)),
            Act::Wait => at,
            // what it holds is under the pointer
            Act::Drag => Some(n.pointer),
            Act::Think if at.is_none() && just => Some(n.pointer),
            _ => None,
        };
        let act = if goal.is_some() && act == Act::Think { Act::Aim } else { act };
        let (s, size) = (n.screen, self.size);
        // only when it has nothing in its arms; when the work is done the person's pointer goes
        // off to the next thing, and that is no stroking
        let free = goal.is_none() && called && matches!(act, Act::Rest | Act::Think | Act::Wait | Act::Pause | Act::Halt | Act::Tell);
        if !free {
            // at work the pointer moves by the agent's hand, not the person's
            self.stroke = Stroke { x: n.pointer.0, ..Stroke::default() };
        }
        let petted = free && self.body.as_ref().is_some_and(|b| self.stroke.next(n.pointer, b.pos, size / 4.4, now));
        let act = if petted { Act::Pet } else { act };
        let input = Input { act, goal, near: at, nth, side, presses: self.presses, how, screen: (s.x0, s.y0, s.x1, s.y1), voice, calm: n.calm, snow: n.step.snow.map(|t| t.elapsed().as_secs_f32()) };
        let body = self.body.get_or_insert_with(|| {
            if let Some(p) = n.from {
                return Octopus::new(p, size);
            }
            let u = size / 4.4;
            // it comes in where the person looks, whole on the screen
            let keep = |v: f64, a: f64, b: f64| v.min(b).max(a);
            let beside = if n.pointer.0 + 6.0 * u < s.x1 { 3.0 * u } else { -3.0 * u };
            Octopus::new((keep(n.pointer.0 + beside, s.x0 + 2.3 * u, s.x1 - 2.3 * u), keep(n.pointer.1 + 0.5 * u, s.y0 + 2.9 * u, s.y1 - 1.3 * u)), size)
        });
        if new {
            body.vary(chance());
        }
        if body.hat.is_some() != self.winter {
            body.hat = self.winter.then(hat::Hat::new);
        }
        if self.winter {
            SNOWS.store(!n.calm, Ordering::Relaxed);
        } else {
            no_snow();
        }
        body.step(dt, &input);
        if let Some(g) = goal.filter(|_| pressed && self.misses.len() < 100) {
            self.misses.push(body.miss(g));
        }
        if let Some(own) = &mut self.sounds {
            body.sounds.drain(..).for_each(|s| own.play(s));
        } else {
            body.sounds.clear();
        }
        self.fade = if new { f32::from(u8::from(n.from.is_some())) } else { (self.fade + (if called { dt } else { -dt }) / 0.18).clamp(0.0, 1.0) };
        let side = (2.0 * sim::ROOM * size / 4.4).ceil();
        (body, ((body.pos.0 - side / 2.0).floor(), (body.pos.1 - side / 2.0).floor()))
    }
}

fn chance() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| t.subsec_nanos())
}

/// `--cursor-demo octopus`: what the agent would do, with nothing pressed: it goes from target
/// to target, and between them it types, presses keys and scrolls.
pub struct Demo {
    act: Activity,
    pub spots: Vec<Point>,
    since: Instant,
    told: usize,
}

impl Demo {
    pub fn new((x, y, w, h): (f64, f64, f64, f64)) -> Demo {
        let mut act = Activity::default();
        act.connected(true);
        let all = [(0.5, 0.5), (0.2, 0.3), (0.995, 0.6), (0.98, 0.985), (0.4, 0.985), (0.29, 0.62), (0.8, 0.25), (0.5, 0.5)];
        Demo { act, spots: all.iter().map(|(a, b)| (x + w * a, y + h * b)).collect(), since: Instant::now(), told: 0 }
    }

    /// The time counts from now.
    pub fn start(&mut self) {
        self.since = Instant::now();
    }

    /// The agent as it is now; None: it is over.
    pub fn now(&mut self) -> Option<&Activity> {
        const TURN: f64 = 2.4;
        const GLAD: f64 = 2.9;
        let t = self.since.elapsed().as_secs_f64();
        let n = self.spots.len();
        // of each turn: the way there, the press, something between, a thought
        // at the end a kind word, and it is glad
        while self.told < n * 4 + 2 && t >= (self.told / 4) as f64 * TURN + if self.told > n * 4 { GLAD } else { [0.0, 0.45, 0.95, 1.95][self.told % 4] } {
            let (turn, part) = (self.told / 4, self.told % 4);
            let at = self.spots.get(turn);
            let how = [None, Some("right"), Some("double")][turn % 3];
            let (what, text) = [("type", "Hello there"), ("key", "ctrl+s"), ("scroll", "down"), ("scroll", "up")][turn % 4];
            let all = match part {
                0 if turn == n => vec![
                    serde_json::json!({"type": "task", "on": true}),
                    serde_json::json!({"type": "speech", "look": "praised", "level": 0.0}),
                    serde_json::json!({"type": "speech", "look": ""}),
                ],
                _ if turn == n => vec![serde_json::json!({"type": "task", "on": false})],
                0 => vec![
                    serde_json::json!({"type": "task", "on": true}),
                    serde_json::json!({"type": "request", "cmd": "run", "token": turn}),
                    serde_json::json!({"type": "show", "step": 1, "act": "aim", "at": at, "text": "Send", "how": how}),
                ],
                1 => vec![serde_json::json!({"type": "show", "step": 1, "act": "press", "at": at})],
                2 => vec![serde_json::json!({"type": "show", "step": 2, "act": what, "text": text, "at": at})],
                _ => vec![serde_json::json!({"type": "request_done", "cmd": "run", "token": turn}), serde_json::json!({"type": "task", "on": false})],
            };
            all.iter().for_each(|e| self.act.apply(e));
            self.told += 1;
        }
        (t < n as f64 * TURN + GLAD + 0.3).then_some(&self.act)
    }

    pub fn report(misses: &[f64]) {
        println!("presses {}: an arm was off by {} pt", misses.len(), misses.iter().map(|v| format!("{v:.2}")).collect::<Vec<_>>().join(", "));
    }

    /// A target `side` pixels wide, red and white, to see how exactly it is reached.
    pub fn target(side: usize) -> (usize, usize, Vec<u8>) {
        let mid = side as f32 / 2.0;
        let px = (0..side * side).flat_map(|k| {
            let r = ((k % side) as f32 + 0.5 - mid).hypot((k / side) as f32 + 0.5 - mid) / mid;
            let a = ((1.0 - r) * mid).clamp(0.0, 1.0);
            let [red, rest] = if (0.42..0.72).contains(&r) || r < 0.14 { [255.0, 255.0] } else { [217.0, 38.0] };
            [red, rest, rest, 255.0].map(|v: f32| (v * a) as u8)
        });
        (side, side, px.collect())
    }
}

/// It reaches for a button `at` in a picture of `size` points: for the settings and for looking
/// at it without a window.
pub fn picture(color: u32, before: Act, act: Act, at: Point, body: Point, size: (f64, f64), scale: f64, after: f32) -> Option<(usize, usize, Vec<u8>)> {
    pose(color, None, None, before, act, at, body, size, scale, after)
}

#[allow(clippy::too_many_arguments)]
fn pose(color: u32, how: Option<How>, thought: Option<Thought>, before: Act, act: Act, at: Point, body: Point, size: (f64, f64), scale: f64, after: f32) -> Option<(usize, usize, Vec<u8>)> {
    #[cfg_attr(target_os = "macos", allow(unused_mut))]
    let mut painter = Painter::new().map_err(|e| eprintln!("The octopus cannot be drawn: {}", e)).ok()?;
    let mut o = Octopus::new(body, SIZE);
    let aims = matches!(act, Act::Aim | Act::Type | Act::Drag | Act::Wait) && at != (0.0, 0.0);
    let wide = (-1e4, -1e4, 1e4, 1e4);
    let mut i = Input { act: before, goal: None, near: None, nth: 0, side: false, presses: 0, how: None, screen: wide, voice: 0.0, calm: false, snow: None };
    (0..60).for_each(|_| o.step(1.0 / 60.0, &i));
    (i.act, i.goal, i.voice) = (act, aims.then_some(at), 0.5);
    if let Some(thought) = thought {
        o.step(1.0 / 60.0, &i);
        o.think_of(thought);
    }
    (0..(after * 60.0) as usize).for_each(|_| o.step(1.0 / 60.0, &i));
    if act == Act::Aim {
        (i.presses, i.how) = (1, how);
        (0..6).for_each(|_| o.step(1.0 / 60.0, &i));
    }
    painter.picture(&o, &Paint::of(color), View { left: 0.0, top: 0.0, scale }, size.0, size.1)
}

/// It in the panel under the icon in the menu bar: small, in a square picture of its own, it
/// shows how things are.
#[cfg(target_os = "macos")]
pub struct Small {
    painter: Painter,
    body: Octopus,
    color: u32,
    was: Option<Instant>,
}

#[cfg(target_os = "macos")]
impl Small {
    /// The side of the picture, and the place in it where the octopus sits.
    pub const SIDE: f64 = 88.0;
    pub const SEAT: Point = (44.0, 66.0);
    /// How wide it sits.
    const WIDE: f64 = 44.0;

    /// None: this computer cannot draw it, and the words are there alone.
    pub fn new(color: u32, winter: bool) -> Option<Small> {
        let painter = Painter::new().map_err(|e| eprintln!("The octopus cannot be drawn: {}", e)).ok()?;
        // its arms lie a little lower than its middle
        let mut body = Octopus::new((Small::SEAT.0, Small::SEAT.1 - 0.7 * Small::WIDE / 4.4), Small::WIDE);
        body.hat = winter.then(hat::Hat::new);
        Some(Small { painter, body, color, was: None })
    }

    /// The next picture, `scale` pixels a point: its size and the pixels, red first, multiplied
    /// by their opacity.
    pub fn next(&mut self, look: Dots, voice: f32, calm: bool, scale: f64) -> Option<(usize, usize, Vec<u8>)> {
        if self.was.is_none() {
            self.body.vary(chance());
        }
        let dt = self.was.replace(Instant::now()).map_or(0.0, |t| t.elapsed().as_secs_f32()).min(0.1);
        self.step(look, voice, calm, dt);
        self.picture(scale)
    }

    fn step(&mut self, look: Dots, voice: f32, calm: bool, dt: f32) {
        let act = match look {
            Dots::Ready | Dots::Off => Act::Rest,
            Dots::Listening => Act::Listen,
            Dots::Thinking => Act::Think,
            Dots::Working => Act::Work(false),
            Dots::Question => Act::Wait,
            Dots::Done => Act::Done,
            Dots::Problem => Act::Missed,
        };
        let far = (-1e4, -1e4, 1e4, 1e4);
        self.body.step(dt, &Input { act, goal: None, near: None, nth: 0, side: false, presses: 0, how: None, screen: far, voice, calm, snow: None });
        // it is not heard here
        self.body.sounds.clear();
    }

    fn picture(&mut self, scale: f64) -> Option<(usize, usize, Vec<u8>)> {
        self.painter.picture(&self.body, &Paint::of(self.color), View { left: 0.0, top: 0.0, scale }, Small::SIDE, Small::SIDE)
    }

    /// For the pictures: as it is after a while of the same.
    pub fn still(look: Dots, scale: f64) -> Option<(usize, usize, Vec<u8>)> {
        let mut s = Small::new(COLORS[0], false)?;
        (0..60).for_each(|_| s.step(Dots::Ready, 0.0, false, 1.0 / 60.0));
        (0..70).for_each(|_| s.step(look, 0.6, false, 1.0 / 60.0));
        s.picture(scale)
    }
}

/// Everything it can show, on light and on dark: `--overlay-snapshot OUT.png octopus`.
pub fn sheet(out: &str) -> i32 {
    const CELL: (f64, f64) = (230.0, 210.0);
    const WORDS: usize = 3;
    const PLAIN: usize = 35;
    let all: [(Act, Point, f32); PLAIN] = [
        (Act::Rest, (0.0, 0.0), 1.0),
        (Act::Think, (0.0, 0.0), 1.0),
        (Act::Listen, (0.0, 0.0), 1.0),
        // in the middle of the work: it starts, hears, has understood or not, is stopped
        (Act::Listen, (0.0, 0.0), 0.14),
        (Act::Listen, (0.0, 0.0), 1.2),
        (Act::Heard, (0.0, 0.0), 0.12),
        (Act::Missed, (0.0, 0.0), 0.35),
        (Act::Pause, (0.0, 0.0), 0.35),
        (Act::Aim, (195.0, 175.0), 0.6),
        (Act::Aim, (30.0, 40.0), 0.6),
        (Act::Type, (195.0, 60.0), 0.6),
        (Act::Key, (0.0, 0.0), 0.2),
        (Act::Scroll(true), (0.0, 0.0), 0.5),
        (Act::Wait, (0.0, 0.0), 1.0),
        (Act::Pause, (0.0, 0.0), 2.0),
        (Act::Done, (0.0, 0.0), 0.7),
        (Act::Error, (0.0, 0.0), 1.4),
        (Act::Aim, (200.0, 110.0), 0.6),
        (Act::Halt, (0.0, 0.0), 1.3),
        (Act::Wait, (195.0, 175.0), 0.8),
        (Act::Drag, (190.0, 165.0), 0.6),
        (Act::Tell, (0.0, 0.0), 0.2),
        (Act::Praise, (0.0, 0.0), 0.2),
        (Act::Aim, (190.0, 165.0), 0.6),
        (Act::Aim, (190.0, 165.0), 0.6),
        (Act::Praise, (0.0, 0.0), 1.2),
        (Act::Praise, (0.0, 0.0), 1.9),
        (Act::Praise, (0.0, 0.0), 2.6),
        (Act::Pet, (0.0, 0.0), 0.5),
        (Act::Pet, (0.0, 0.0), 1.2),
        (Act::Work(true), (0.0, 0.0), 0.5),
        (Act::Work(true), (0.0, 0.0), 0.8),
        (Act::Work(true), (0.0, 0.0), 1.1),
        (Act::Work(false), (0.0, 0.0), 0.5),
        (Act::Work(false), (0.0, 0.0), 0.8),
    ];
    let mut sheet = image::RgbImage::new(CELL.0 as u32 * 10, CELL.1 as u32 * 2 * (PLAIN + THOUGHTS.len()).div_ceil(5) as u32);
    let thoughts = THOUGHTS.map(|_| (Act::Think, (0.0, 0.0), 1.55));
    for (n, (act, at, after)) in all.into_iter().chain(thoughts).enumerate() {
        let thought = n.checked_sub(PLAIN).map(|k| THOUGHTS[k]);
        let before = if (WORDS..WORDS + 5).contains(&n) { Act::Think } else { Act::Rest };
        let how = [(23, How::Right), (24, How::Middle)].iter().find(|h| h.0 == n).map(|h| h.1);
        let Some((w, h, px)) = pose(COLORS[n % COLORS.len()], how, thought, before, act, at, (115.0, 130.0), CELL, 2.0, after) else {
            eprintln!("This computer cannot draw it");
            return 1;
        };
        let (col, row) = (n % 5, n / 5);
        let back = if (col + row) % 2 == 0 { [246u8, 246, 248] } else { [52, 54, 60] };
        for (k, p) in px.chunks_exact(4).enumerate() {
            let over = |c: usize| (u32::from(p[c]) + u32::from(back[c]) * (255 - u32::from(p[3])) / 255).min(255) as u8;
            sheet.put_pixel((col * w + k % w) as u32, (row * h + k / w) as u32, image::Rgb([over(0), over(1), over(2)]));
        }
    }
    match sheet.save(out) {
        Ok(()) => {
            println!("{}", out);
            0
        }
        Err(e) => {
            eprintln!("Cannot write {}: {}", out, e);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(lines: &[&str]) -> Activity {
        let mut a = Activity::default();
        a.connected(true);
        lines.iter().for_each(|l| a.apply(&serde_json::from_str(l).unwrap()));
        a
    }

    const TASK: &str = r#"{"type":"task","on":true}"#;
    const RUN: &str = r#"{"type":"request","cmd":"run","token":1}"#;

    #[test]
    fn it_plays_what_the_agent_does() {
        for (line, act) in [
            (r#"{"type":"show","step":1,"act":"aim","at":[10.0,20.0]}"#, Act::Aim),
            (r#"{"type":"show","step":1,"act":"type","text":"a"}"#, Act::Type),
            (r#"{"type":"show","step":1,"act":"key","text":"cmd+c"}"#, Act::Key),
            (r#"{"type":"show","step":1,"act":"scroll"}"#, Act::Scroll(true)),
            (r#"{"type":"show","step":1,"act":"scroll","text":"up"}"#, Act::Scroll(false)),
            (r#"{"type":"show","step":1,"act":"drag","at":[10.0,20.0]}"#, Act::Drag),
            (r#"{"type":"asking","on":true,"frame":null}"#, Act::Wait),
            (r#"{"type":"leaving","app":"Notes"}"#, Act::Wait),
        ] {
            assert_eq!(Step::of(&told(&[TASK, RUN, line])).act, act, "{}", line);
        }
        assert_eq!(Step::of(&told(&[TASK])).act, Act::Think);
        assert_eq!(Step::of(&told(&[])).act, Act::Rest);
    }

    #[test]
    fn the_same_keys_twice_are_played_twice() {
        let key = r#"{"type":"show","step":1,"act":"key","text":"tab"}"#;
        let (one, two) = (Step::of(&told(&[TASK, RUN, key])), Step::of(&told(&[TASK, RUN, key, key])));
        assert!(one.act == two.act && one.nth != two.nth);
    }

    #[test]
    fn it_comes_only_when_it_is_called_for() {
        let called = |lines: &[&str]| Step::of(&told(lines)).called;
        let look = r#"{"type":"request","cmd":"observe"}"#;
        let looked = r#"{"type":"request_done","cmd":"observe"}"#;
        assert!(!called(&[]));
        assert!(!called(&[look]) && !called(&[look, looked]), "a look at the screen is not work");
        assert!(called(&[TASK]) && called(&[RUN]) && called(&[RUN, look, looked]));
        let mut a = told(&[RUN, look, looked]);
        a.phase_since = Instant::now().checked_sub(QUIET).unwrap();
        assert!(!Step::of(&a).called, "the other program has finished");
    }

    #[test]
    fn it_listens_while_the_key_is_held() {
        use super::super::{draw::Look, hand::Work};
        let free = Work::default();
        let s = Step::hears(Look::Listening, false, 0.7, free.clone());
        assert!(s.act == Act::Listen && s.called);
        let busy = Work { busy: true, out: true, ..free.clone() };
        assert!(!Step::hears(Look::Listening, false, 0.7, busy.clone()).called, "the one at work hears for itself");
        assert!(Step::hears(Look::Listening, false, 0.7, Work { out: false, asks: true, ..busy.clone() }).called, "it is not there while a question is asked");
        assert!(Step::hears(Look::Done, false, 0.0, free).called && !Step::hears(Look::Done, false, 0.0, busy).called);
    }

    #[test]
    fn the_one_at_work_hears_where_it_is() {
        let say = |look: &str| format!(r#"{{"type":"speech","look":"{look}","level":0.6}}"#);
        let aim = r#"{"type":"show","step":1,"act":"aim","at":[10.0,20.0]}"#;
        let of = |look: &str| Step::of(&told(&[TASK, RUN, aim, &say(look)]));
        let s = of("listening");
        assert!(s.act == Act::Listen && s.at == Some((10.0, 20.0)) && s.called && s.voice > 0.5);
        assert!(of("recognizing").act == Act::Think && of("heard").act == Act::Heard && of("missed").act == Act::Missed);
        assert_eq!(of("").act, Act::Aim, "it goes on");
        let mut a = told(&[TASK, RUN, aim, &say("listening"), &say("heard"), &say("")]);
        assert_eq!(Step::of(&a).act, Act::Heard, "a nod is seen to its end");
        a.speech.as_mut().unwrap().since = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
        assert_eq!(Step::of(&a).act, Act::Aim);
        let done = r#"{"type":"task","on":false}"#;
        assert!(!Step::of(&told(&[TASK, done, &say("listening")])).called, "a new command is the ear's");
    }

    #[test]
    fn it_stays_while_something_is_told() {
        use super::super::{hand::Work, Note};
        let note = Note { n: 1, text: "Stopped".into(), question: false, confirm: false, go_on: true, put_back: false, trouble: false, about: None };
        let (mut t, free) = (Teller::default(), Work::default());
        let act = |t: &Teller, n: Option<&Note>, w: &Work| t.step(n, false, w).map(|s| s.act);
        assert_eq!(act(&t, None, &free), None, "nothing to tell: nobody is there");
        assert_eq!(act(&t, None, &Work { end: Some((false, "Stopped".into())), ..free.clone() }), Some(Act::Halt), "before the words come");
        assert_eq!(act(&t, Some(&note), &free), Some(Act::Halt));
        assert_eq!(act(&t, Some(&Note { go_on: false, ..note.clone() }), &free), Some(Act::Tell));
        assert_eq!(act(&t, Some(&Note { go_on: false, trouble: true, ..note.clone() }), &free), Some(Act::Error));
        let about = Rect::new(10.0, 10.0, 30.0, 20.0);
        let ask = Note { question: true, confirm: true, go_on: false, about: Some(about), ..note.clone() };
        let asks = Work { busy: true, asks: true, ..free.clone() };
        let s = t.step(Some(&ask), false, &asks).unwrap();
        assert!(s.act == Act::Wait && s.at == Some((20.0, 15.0)));
        assert_eq!(act(&t, Some(&note), &Work { busy: true, ..free.clone() }), None, "the one at work is out");
        t.closed(true);
        assert_eq!(act(&t, None, &free), Some(Act::Heard));
        t.closed(false);
        assert_eq!(act(&t, None, &free), Some(Act::Pause));
        let h = Teller::hears(s, Step { act: Act::Listen, voice: 0.6, at: None, ..s });
        assert!(h.act == Act::Listen && h.voice > 0.5 && h.at == s.at && !h.says);
    }

    #[test]
    fn it_is_glad_of_a_kind_word_and_works_on() {
        use super::super::{draw::Look, hand::Work};
        assert!(Step::hears(Look::Done, true, 0.0, Work::default()).act == Act::Praise);
        let aim = r#"{"type":"show","step":1,"act":"aim","at":[10.0,20.0]}"#;
        let mut a = told(&[TASK, RUN, aim, r#"{"type":"speech","look":"praised","level":0.0}"#, r#"{"type":"speech","look":""}"#]);
        assert_eq!(Step::of(&a).act, Act::Praise);
        a.speech.as_mut().unwrap().since = Instant::now().checked_sub(crate::activity::PRAISED).unwrap();
        assert_eq!(Step::of(&a).act, Act::Aim);
    }

    #[test]
    fn it_holds_what_it_drags_until_it_is_put_down() {
        let go = r#"{"type":"show","step":1,"act":"move","at":[10.0,20.0]}"#;
        let mut a = told(&[TASK, r#"{"type":"request","cmd":"run"}"#, go]);
        let s = Step::of(&a);
        assert!(s.act == Act::Aim && s.at == Some((10.0, 20.0)), "it goes there with the pointer");
        let mut say = |l: &str| a.apply(&serde_json::from_str(l).unwrap());
        say(r#"{"type":"show","step":2,"act":"drag","at":[10.0,20.0]}"#);
        say(r#"{"type":"result","step":2,"command":"down left","status":"succeeded","held":["mouse left"]}"#);
        say(r#"{"type":"result","step":3,"command":"move 10,90","status":"succeeded","held":["mouse left"]}"#);
        say(r#"{"type":"request_done","cmd":"run"}"#);
        let past = |a: &mut Activity, s: u64| a.shown.as_mut().unwrap().since = Instant::now().checked_sub(Duration::from_secs(s)).unwrap();
        past(&mut a, 5);
        let s = Step::of(&a);
        assert!(s.act == Act::Drag && s.at.is_none() && a.drags(), "it goes with the pointer: {:?}", s.act);
        assert_eq!(super::super::visual(&a).unwrap().label.as_deref(), Some("Dragging"));
        // put down, or let go of by a step that failed
        for end in [r#"{"type":"show","step":5,"act":"drop"}"#, r#"{"type":"result","step":4,"command":"up left","status":"interrupted"}"#] {
            a.shown.as_mut().unwrap().acted = None;
            assert!(a.drags());
            a.apply(&serde_json::from_str(end).unwrap());
            assert!(!a.drags(), "{end}");
        }
    }

    #[test]
    fn work_without_the_mouse_is_shown_and_holds_nothing_up() {
        let does = r#"{"type":"does","act":"files","text":"Moving files"}"#;
        let aim = r#"{"type":"show","step":1,"act":"aim","at":[10.0,20.0]}"#;
        let mut a = told(&[TASK, does, r#"{"type":"does"}"#]);
        assert_eq!(Step::of(&a).act, Act::Work(true));
        assert!(Step::of(&a).called && super::super::visual(&a).unwrap().label.as_deref() == Some("Moving files"));
        // the note is there at once, with the octopus at its work beside it
        let mut over = told(&[TASK, does, r#"{"type":"does"}"#, r#"{"type":"task","on":false}"#]);
        let note = super::super::Note { n: 4, text: "Done".into(), question: false, confirm: false, go_on: false, put_back: true, trouble: false, about: None };
        let tells = |a: &Activity| Teller::default().step(Some(&note), false, &super::super::work(a)).map(|s| s.act);
        assert_eq!(tells(&over), Some(Act::Work(true)));
        over.does.as_mut().unwrap().since = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
        assert_eq!(tells(&over), Some(Act::Tell));
        // the next step does not wait for it
        a.apply(&serde_json::from_str(aim).unwrap());
        assert_eq!(Step::of(&a).act, Act::Aim);
    }

    #[test]
    fn a_new_step_comes_before_the_joy() {
        let aim = r#"{"type":"show","step":1,"act":"aim","at":[10.0,20.0]}"#;
        let a = told(&[TASK, RUN, r#"{"type":"speech","look":"praised","level":0.0}"#, r#"{"type":"speech","look":""}"#, aim]);
        assert_eq!(Step::of(&a).act, Act::Aim);
    }

    #[test]
    fn stroking_is_to_and_fro_over_its_head() {
        let go = |f: &dyn Fn(u64) -> Point| {
            let (mut s, now) = (Stroke::default(), Instant::now());
            (0..90).any(|k| s.next(f(k), (500.0, 500.0), 20.0, now + Duration::from_millis(k * 16)))
        };
        let wave = |k: u64| (k as f64 * 0.25).sin() * 25.0;
        assert!(go(&|k| (500.0 + wave(k), 470.0)));
        assert!(!go(&|k| (700.0 + wave(k), 470.0)), "beside it");
        assert!(!go(&|k| (400.0 + 3.0 * k as f64, 470.0)), "on its way over it");
    }

    #[test]
    fn its_mouth_goes_while_the_words_are_said() {
        let note = super::super::Note { n: 4, text: "Two letters came".into(), question: false, confirm: false, go_on: false, put_back: false, trouble: false, about: None };
        let mut t = Teller::default();
        assert!(!t.talks(Some(&note), false) && t.talks(Some(&note), true));
        t.says.as_mut().unwrap().1 = Instant::now().checked_sub(Duration::from_secs(3)).unwrap();
        assert!(!t.talks(Some(&note), true));
    }

    #[test]
    fn a_drag_ends_with_the_button_up() {
        let drag = r#"{"type":"show","step":1,"act":"drag","at":[10.0,20.0]}"#;
        let mut a = told(&[TASK, RUN, drag, r#"{"type":"show","step":3,"act":"drop"}"#]);
        a.shown.as_mut().unwrap().acted = Some(Instant::now().checked_sub(LINGER).unwrap());
        assert_eq!(Step::of(&a).act, Act::Think);
    }

    #[test]
    fn it_goes_on_from_where_the_other_sat() {
        let mut p = Play::new(SIZE);
        let step = Step::of(&told(&[TASK]));
        p.next(Now { from: Some((900.0, 600.0)), ..at(step) });
        assert!(p.body.as_ref().unwrap().pos == (900.0, 600.0) && p.fade == 1.0, "it does not blink");
    }

    #[test]
    fn it_does_not_run_after_the_persons_pointer() {
        let mut p = Play::new(92.0);
        let step = Step::of(&told(&[TASK]));
        p.next(at(step));
        let was = p.body.as_ref().unwrap().pos;
        for x in 0..40 {
            p.next(Now { pointer: (f64::from(x) * 30.0, 100.0), ..at(step) });
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(p.body.as_ref().unwrap().pos, was);
    }

    #[test]
    fn it_ends_together_with_the_act() {
        let ago = |ms| Instant::now().checked_sub(Duration::from_millis(ms)).unwrap();
        // the engine still looks at what has changed and has not reported
        let mut a = told(&[TASK, RUN, r#"{"type":"show","step":1,"act":"scroll","text":"down"}"#]);
        a.shown.as_mut().unwrap().since = ago(450);
        assert_eq!(Step::of(&a).act, Act::Think);
        let mut a = told(&[TASK, RUN, r#"{"type":"show","step":1,"act":"aim","at":[10.0,20.0]}"#]);
        a.shown.as_mut().unwrap().since = ago(3000);
        assert_eq!(Step::of(&a).act, Act::Aim, "until the press it holds the place");
        a.apply(&serde_json::from_str(r#"{"type":"show","step":1,"act":"press","at":[10.0,20.0]}"#).unwrap());
        assert_eq!(Step::of(&a).act, Act::Aim);
        a.shown.as_mut().unwrap().acted = Some(ago(250));
        assert_eq!(Step::of(&a).act, Act::Think);
        let mut a = told(&[TASK, RUN, r#"{"type":"show","step":1,"act":"type","at":[10.0,20.0],"text":"hello"}"#]);
        a.shown.as_mut().unwrap().since = ago(3000);
        assert_eq!(Step::of(&a).act, Act::Type, "a long text is typed to its end");
        a.apply(&serde_json::from_str(r#"{"type":"show","step":1,"act":"typed"}"#).unwrap());
        a.shown.as_mut().unwrap().acted = Some(ago(250));
        assert_eq!(Step::of(&a).act, Act::Think);
        assert!(a.last_click.is_none(), "no ring where nobody pressed");
    }

    fn at(step: Step) -> Now {
        Now { step, from: None, pointer: (500.0, 400.0), screen: Rect::new(0.0, 0.0, 1440.0, 900.0), calm: false }
    }

    #[test]
    fn it_reaches_only_to_press_and_to_type() {
        let mut p = Play::new(SIZE);
        let step = |act| Step { act, nth: 0, at: Some((700.0, 300.0)), click: None, side: false, how: None, voice: 0.0, called: true, says: false, snow: None };
        let near = |p: &Play| p.body.as_ref().unwrap().miss((700.0, 300.0));
        for _ in 0..90 {
            p.next(at(step(Act::Aim)));
            std::thread::sleep(Duration::from_millis(8));
        }
        assert!(near(&p) < 0.5, "{}", near(&p));
        for _ in 0..60 {
            p.next(at(step(Act::Think)));
            std::thread::sleep(Duration::from_millis(8));
        }
        assert!(near(&p) > 5.0, "while it thinks the button is let go");
    }

    #[test]
    fn its_own_hand_does_not_stroke_it() {
        let step = |act| Step { act, nth: 0, at: None, click: None, side: false, how: None, voice: 0.0, called: true, says: false, snow: None };
        // the pointer goes to and fro over its head at `act`, then rests: is it glad?
        let glad = |act| {
            let mut p = Play::new(SIZE);
            p.next(at(step(Act::Think)));
            for k in 0..60 {
                let b = p.body.as_ref().unwrap().pos;
                p.next(Now { pointer: (b.0 + if k / 5 % 2 == 0 { 20.0 } else { -20.0 }, b.1 - 15.0), ..at(step(act)) });
            }
            p.next(at(step(Act::Think)));
            p.stroke.until.is_some()
        };
        assert!(glad(Act::Think) && !glad(Act::Drag) && !glad(Act::Done));
    }

    #[test]
    fn a_press_is_played_once_and_an_old_one_never() {
        let mut p = Play::new(SIZE);
        let step = |click| Step { act: Act::Think, nth: 0, at: None, click, side: false, how: None, voice: 0.0, called: true, says: false, snow: None };
        p.next(at(step(Instant::now().checked_sub(Duration::from_secs(5)))));
        assert_eq!(p.presses, 0);
        let click = Some(Instant::now());
        p.next(at(step(click)));
        p.next(at(step(click)));
        assert_eq!(p.presses, 1);
    }

    #[test]
    fn nothing_is_drawn_outside_of_its_bounds() {
        let mut o = Octopus::new((400.0, 400.0), SIZE);
        let mut i = Input { act: Act::Aim, goal: Some((520.0, 330.0)), near: None, nth: 0, side: false, presses: 0, how: None, screen: (0.0, 0.0, 800.0, 800.0), voice: 0.0, calm: false, snow: None };
        for act in [Act::Aim, Act::Type, Act::Scroll(true), Act::Wait, Act::Halt, Act::Error, Act::Pause] {
            i.act = act;
            (0..40).for_each(|_| o.step(1.0 / 60.0, &i));
            let (b, _) = paint::scene(&o, &Paint::of(COLORS[0]), View { left: 0.0, top: 0.0, scale: 1.0 }, 800.0, 800.0);
            let [x, y, w, h] = paint::bounds(&b).map(f64::from);
            for p in o.joints.iter().flatten().map(|j| o.on_screen(*j)) {
                assert!(p.0 > x + 8.0 && p.0 < x + w - 8.0 && p.1 > y + 8.0 && p.1 < y + h - 8.0, "{:?} {:?}", act, p);
            }
            assert!(w * h < 800.0 * 800.0 / 3.0, "{:?}: {} x {}", act, w, h);
        }
        o.hat = Some(hat::Hat::new());
        i.act = Act::Think;
        (0..40).for_each(|_| o.step(1.0 / 60.0, &i));
        o.think_of(Thought::Peel);
        for _ in 0..8 {
            (0..60).for_each(|_| o.step(1.0 / 60.0, &i));
            let (b, _) = paint::scene(&o, &Paint::of(COLORS[0]), View { left: 0.0, top: 0.0, scale: 1.0 }, 800.0, 800.0);
            let [x, y, w, h] = paint::bounds(&b).map(f64::from);
            for p in o.hat.unwrap().drawn().map(|l| (o.on_screen([l[0], l[1], l[2]]), f64::from(l[3]) * o.unit())) {
                assert!(p.0.0 - p.1 > x && p.0.0 + p.1 < x + w && p.0.1 - p.1 > y && p.0.1 + p.1 < y + h, "{p:?}");
            }
        }
    }

    #[test]
    fn it_is_festive_from_the_middle_of_december() {
        assert!([(15, 11), (31, 11), (1, 0), (14, 0)].into_iter().all(festive));
        assert!(![(14, 11), (15, 0), (20, 10), (1, 1), (20, 5)].into_iter().any(festive));
    }

    #[test]
    fn it_snows_after_a_task_and_not_after_a_step() {
        let ran = r#"{"type":"request_done","cmd":"run","token":1}"#;
        assert!(Step::of(&told(&[RUN, ran])).snow.is_none());
        assert!(Step::of(&told(&[TASK, RUN, ran])).snow.is_none());
        let over = told(&[TASK, RUN, ran, r#"{"type":"task","on":false,"well":true}"#]);
        assert!(Step::of(&over).snow.is_some() && super::super::work(&over).fulfilled.is_some());
        assert!(Step::of(&told(&[TASK, RUN, ran, r#"{"type":"task","on":false,"well":false}"#])).snow.is_none());
        let mut again = over;
        again.apply(&serde_json::from_str(TASK).unwrap());
        assert!(Step::of(&again).snow.is_none(), "a new task ends it");
    }

    #[test]
    fn the_demo_goes_through_all_and_ends() {
        let mut d = Demo::new((0.0, 0.0, 1000.0, 800.0));
        assert_eq!(Step::of(d.now().unwrap()).act, Act::Aim);
        d.since = Instant::now().checked_sub(Duration::from_secs(60)).unwrap();
        assert!(d.now().is_none() && d.told == d.spots.len() * 4 + 2);
        assert!(!d.act.in_control());
    }
}
