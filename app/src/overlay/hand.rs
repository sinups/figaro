//! What Figaro's face at hand is on every system: its forms, its place, and how spoken words
//! join a command being typed. The windows are in `pet` (macOS) and `pet_win` (Windows).
//! Lengths are in points; the second axis may run either way, as the system has it.

use super::dots::Dots;
use crate::tr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The line with one row of text: as tall as this and no narrower than `SHORT`. It grows with
/// the text to `WIDE`, and then down.
pub const HIGH: f64 = 36.0;
pub const SHORT: f64 = 240.0;
pub const WIDE: f64 = 430.0;
/// The most its text may take in height.
pub const TALL: f64 = 168.0;
/// How far the glow round the line goes out when it gets the keyboard, and the ring it leaves.
const GLOW: f64 = 8.0;
pub const RING: f64 = 2.0;
const PILL: f64 = 28.0;
/// Round the plate: room for the cross on its corner and for the shadow.
pub const MARGIN: f64 = 29.0;
pub const ROUND: f64 = 18.0;
/// The one button: in the line and on the pill; and the cross.
pub const KNOB: f64 = 24.0;
pub const DOT: f64 = 20.0;
pub const CROSS: f64 = 20.0;
/// From the edge of the line to its text, and from its button to the edge.
pub const PAD: f64 = 15.0;
pub const REAR: f64 = 6.0;
/// How loud it is, in bars: the room they take.
pub const BARS: (f64, f64) = (17.0, 14.0);

/// The colours of the plate, as the system has them now: the plate, the words and signs on it,
/// and quiet places.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub paper: u32,
    pub ink: u32,
    pub quiet: u32,
    /// How strong the edge is: it is seen on a page of the same colour too.
    pub edge: f64,
    /// How solid the plate is over the blurred picture of what is behind it.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub glass: f64,
}

pub fn tint(dark: bool) -> Tint {
    if dark { Tint { paper: 0x1e1e1f, ink: 0xf4f4f5, quiet: 0x38383a, edge: 0.18, glass: 0.94 } } else { Tint { paper: 0xffffff, ink: 0x1b1b1e, quiet: 0xededf0, edge: 0.12, glass: 0.92 } }
}

/// A card with a question or an answer.
pub const CARD: f64 = 340.0;
/// The most the words of the pill may take in width: it is no wider than the card.
pub const WORDS: f64 = CARD - 28.0;
/// The same beside a stop button. The task is only a reminder: the pill is as short as the line.
const TASK: f64 = SHORT - 14.0 - 9.0 - DOT - 4.0;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const READ_WIDE: f64 = WORDS;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const READ_TALL: f64 = 323.0;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const READ: Duration = Duration::from_secs(4);
/// It comes no nearer to the edges of the screen.
pub const EDGE: f64 = 16.0;
/// With the pointer still for this long it goes out of sight: a film, a talk.
pub const AWAY: Duration = Duration::from_secs(30);
/// How long the pill says what was heard or what is being done.
pub const TOLD: Duration = Duration::from_millis(2500);

/// What stands on the pill while nothing goes on; the open line says the rest.
pub fn at_rest() -> &'static str {
    tr!("Task")
}

/// The line is unfolded.
pub static OPEN: AtomicBool = AtomicBool::new(false);
/// The face is on the screen: it alone shows the voice, whatever the recording was begun with.
pub static HERE: AtomicBool = AtomicBool::new(false);
/// It is called to the screen though it does not live there: until it is folded up.
pub static GUEST: AtomicBool = AtomicBool::new(false);
/// It lives on the screen and is closed with the cross until it is called again.
pub static SHUT: AtomicBool = AtomicBool::new(false);
/// The voice is being taken or recognized now, or its words are being told.
pub static VOICE: AtomicBool = AtomicBool::new(false);
/// The voice is being taken now: the key is held. Not while it is recognized or told.
pub static RECORDING: AtomicBool = AtomicBool::new(false);

/// The agent's work, as the ear follows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Work {
    /// The agent is in control.
    pub busy: bool,
    /// The agent's cursor is out: the plate is out of its way.
    pub out: bool,
    /// It waits for the person's answer.
    pub asks: bool,
    /// Where the cursor is, desktop points from the top left; None: with the system pointer.
    pub at: Option<(f64, f64)>,
    /// How it has just ended: trouble (true) or not, and in words.
    pub end: Option<(bool, String)>,
    /// Since when it is over.
    pub since: Option<Instant>,
    /// It ended well.
    pub done: bool,
    /// It works, or has just worked, without the mouse and the keys; on files (true) or not.
    pub does: Option<bool>,
    pub fulfilled: Option<Instant>,
}

pub static WORK: Mutex<Work> = Mutex::new(Work { busy: false, out: false, asks: false, at: None, end: None, since: None, done: false, does: None, fulfilled: None });

/// The task that goes on, as the pilot tells of it.
static GOING: Mutex<Option<crate::pilot::Going>> = Mutex::new(None);

pub fn set_going(g: Option<crate::pilot::Going>) {
    *GOING.lock().unwrap() = g;
}

pub fn going() -> crate::pilot::Going {
    GOING.lock().unwrap().clone().unwrap_or_default()
}

/// What the plate says while the agent works: the task in the person's own words, on one line.
pub fn doing() -> String {
    let task = going().task;
    if task.trim().is_empty() { tr!("Working…").into() } else { task.split_whitespace().collect::<Vec<_>>().join(" ") }
}

pub fn work() -> Work {
    WORK.lock().unwrap().clone()
}

/// The agent's own cursor is an octopus and is out: it is a figure of its own, and says itself
/// what it does.
pub fn away_at_work(cursor_is_octopus: bool, work: &Work) -> bool {
    cursor_is_octopus && work.busy && work.out && !work.asks
}

/// The end of the work is told by the agent's cursor, where the line does not live on the
/// screen: a line called for one command goes then, or both would say it.
pub fn told_by_cursor(stays: bool, cursor_shown: bool, work: &Work) -> bool {
    work.done && !stays && cursor_shown
}

/// How long the octopus needs to leave the screen after its work: the plate waits for that.
const LEAVES: Duration = Duration::from_millis(450);

/// The whole plate is out of sight while the octopus works as the cursor: it is one figure, and
/// says itself what it does and how to stop it. `wanted`: the person speaks, writes or holds the
/// plate, or is asked something. `since` keeps when the octopus was last at work.
pub fn steps_aside(since: &mut Option<Instant>, at_work: bool, wanted: bool) -> bool {
    if at_work {
        *since = Some(Instant::now());
    } else if since.is_some_and(|t| t.elapsed() > LEAVES) {
        *since = None;
    }
    since.is_some() && !wanted
}

/// What the face looks like: what is heard comes first, then the work, then its end.
pub fn look(heard: Dots, voice: bool, bad: bool, work: &Work) -> Dots {
    match &work.end {
        _ if bad => Dots::Problem,
        _ if heard == Dots::Listening => heard,
        _ if voice => Dots::Thinking,
        _ if work.asks => Dots::Question,
        // the same on its way into the cursor: from violet to orange it would pass through red
        _ if work.busy => Dots::Thinking,
        Some((true, _)) => Dots::Problem,
        Some(_) if work.done => Dots::Done,
        Some(_) => Dots::Ready,
        None => heard,
    }
}

/// How long it takes to go out of sight and to come back. The agent never waits for it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const FLIGHT: f64 = 0.25;

/// `gone` is 0 on the screen and 1 out of sight.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn fly(gone: f64, out: bool, dt: f64, calm: bool) -> f64 {
    let to = if out { 1.0 } else { 0.0 };
    if calm { to } else if out { (gone + dt / FLIGHT).min(1.0) } else { (gone - dt / FLIGHT).max(0.0) }
}

/// On its way into the icon in the menu bar: where it is and how solid it is.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn on_the_way(home: (f64, f64), door: (f64, f64), gone: f64) -> ((f64, f64), f64) {
    let k = gone * gone * (3.0 - 2.0 * gone);
    ((home.0 + (door.0 - home.0) * k, home.1 + (door.1 - home.1) * k), ((1.0 - gone) / 0.3).min(1.0))
}

/// Where it lives when it is not on the screen: in the panel under the icon of the program,
/// or in the icon itself.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Den {
    /// The icon on the screen; nothing is known of it yet when it has no width.
    pub icon: (f64, f64, f64, f64),
    /// The middle of the face on the panel while that is open.
    pub panel: Option<(f64, f64)>,
    /// The face is held over the icon: let go now, it hides there.
    pub over: bool,
    /// How much of it is inside, 0..1.
    pub inside: f64,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
static DEN: Mutex<Den> = Mutex::new(Den { icon: (0.0, 0.0, 0.0, 0.0), panel: None, over: false, inside: 1.0 });

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn den() -> Den {
    *DEN.lock().unwrap()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn set_den(f: impl FnOnce(&mut Den)) {
    f(&mut DEN.lock().unwrap());
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl Den {
    /// Its door: where the face flies in and out.
    pub fn door(&self) -> Option<(f64, f64)> {
        let (x, y, w, h) = self.icon;
        self.panel.or((w > 0.0).then_some((x + w / 2.0, y + h / 2.0)))
    }

    /// Whether a face held by the pointer at `p` would go into the icon.
    pub fn takes(&self, p: (f64, f64)) -> bool {
        const NEAR: f64 = 10.0;
        let (x, y, w, h) = self.icon;
        w > 0.0 && (x - NEAR..=x + w + NEAR).contains(&p.0) && (y - NEAR..=y + h + NEAR).contains(&p.1)
    }
}

/// How it is called from the panel.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    /// To type to, with what is typed already.
    Line(String),
    /// Pulled out with the mouse, which still holds it: it stays where it is let go.
    Held,
}

static CALL: Mutex<Option<Call>> = Mutex::new(None);

pub fn call(c: Call) {
    let mut now = CALL.lock().unwrap();
    // keys pressed before the line is there follow each other
    *now = Some(match (now.take(), c) {
        (Some(Call::Line(a)), Call::Line(b)) => Call::Line(a + &b),
        (_, c) => c,
    });
}

/// Somebody calls it, and it has not yet heard.
pub fn calling() -> bool {
    CALL.lock().unwrap().is_some()
}

pub fn called() -> Option<Call> {
    CALL.lock().unwrap().take()
}

/// Where a face let go at `at` comes to rest: thrown, it flies on a little. Slow hands put it
/// exactly where they want it.
pub fn thrown(at: (f64, f64), speed: (f64, f64)) -> (f64, f64) {
    let fast = speed.0.hypot(speed.1);
    if fast < 400.0 { at } else { (at.0 + speed.0 * 0.12, at.1 + speed.1 * 0.12) }
}

/// Whether the one that lives on the screen (`stays`, by the settings) is to be there now. The
/// keys, the voice and any work bring it back after it was closed.
pub fn lives(stays: bool) -> bool {
    let w = work();
    if !stays || VOICE.load(Ordering::Relaxed) || GUEST.load(Ordering::Relaxed) || calling() || w.busy || w.asks {
        SHUT.store(false, Ordering::Relaxed);
    }
    stays && !SHUT.load(Ordering::Relaxed)
}

/// Something is typed already: what is said joins it instead of being carried out.
pub static DRAFT: AtomicBool = AtomicBool::new(false);
static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// What is heard of the phrase that is being said, as far as it is recognized: the plate shows
/// it, so that the person sees their words.
static SO_FAR: Mutex<String> = Mutex::new(String::new());

pub fn hearing(text: &str) {
    let mut now = SO_FAR.lock().unwrap();
    if *now != text.trim() {
        *now = text.trim().to_string();
    }
}

/// The words of the running phrase after what stands in the line already; None: there are none.
pub fn heard(draft: &str) -> Option<String> {
    let now = SO_FAR.lock().unwrap();
    let draft = draft.trim_end();
    (!now.is_empty()).then(|| if draft.is_empty() { now.clone() } else { format!("{} {}", draft, now) })
}

/// The phrase as it was understood in the end, until the one who shows it takes it.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
static UNDERSTOOD: Mutex<Option<String>> = Mutex::new(None);

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn understand(text: &str) {
    *UNDERSTOOD.lock().unwrap() = Some(text.trim().to_string());
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn understood() -> Option<String> {
    UNDERSTOOD.lock().unwrap().take()
}

/// Takes `text` into the line if a command is being written there now. Called by the ear.
pub fn takes(text: &str) -> bool {
    let takes = OPEN.load(Ordering::Relaxed) && DRAFT.load(Ordering::Relaxed);
    if takes {
        SAID.lock().unwrap().push(text.trim().to_string());
    }
    takes
}

/// What was said since the last question, to be put at the end of `draft`.
pub fn said(draft: &str) -> Option<String> {
    let mut out = String::new();
    for s in SAID.lock().unwrap().drain(..) {
        let before = if out.is_empty() { draft } else { &out };
        if !before.ends_with(char::is_whitespace) {
            out.push(' ');
        }
        out.push_str(&s);
    }
    (!out.is_empty()).then_some(out)
}

/// Whose the pointer on the plate is while the agent works: its own clicks go through the plate
/// to what is behind, and only a hand that has come to rest there presses the stop button.
#[derive(Default)]
pub struct Rests {
    at: Option<(f64, f64)>,
    hand: bool,
    since: Option<Instant>,
}

impl Rests {
    /// Asked at every frame: the pointer, whether it is on the plate, and where the agent's
    /// cursor is, all in the same points.
    pub fn now(&mut self, p: (f64, f64), over: bool, agent: Option<(f64, f64)>) -> bool {
        const NEAR: f64 = 6.0;
        let by_agent = agent.is_some_and(|a| (a.0 - p.0).hypot(a.1 - p.1) < NEAR);
        if self.at != Some(p) {
            // where it was found is nobody's yet
            self.hand = self.at.is_some();
            self.at = Some(p);
        }
        // left there by the agent, it stays the agent's until somebody moves it
        self.hand &= !by_agent;
        self.since = if over && self.hand { self.since.or(Some(Instant::now())) } else { None };
        self.since.is_some_and(|t| t.elapsed() > Duration::from_millis(250))
    }
}

/// A recording begun with the button of the face, until all is recognized: it needs a button
/// to end it, and the key held does not.
#[derive(Default)]
pub struct Turn {
    pressed: Option<Instant>,
    begun: bool,
}

impl Turn {
    pub fn press(&mut self) {
        (self.pressed, self.begun) = (Some(Instant::now()), false);
    }

    /// The button was pressed and the recording is not over.
    pub fn pending(&self) -> bool {
        self.pressed.is_some()
    }

    /// Asked at every frame.
    pub fn by_button(&mut self, voice: bool) -> bool {
        // a microphone that did not start must not leave its button to the next word
        let late = self.pressed.is_some_and(|t| t.elapsed() > Duration::from_secs(3));
        if !voice && (self.begun || late) {
            (self.pressed, self.begun) = (None, false);
        }
        self.begun |= voice && self.pressed.is_some();
        self.pressed.is_some()
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Default)]
pub struct Reading {
    text: Option<String>,
    whole: bool,
    left: Option<Instant>,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl Reading {
    pub fn click(&mut self) -> bool {
        if self.text.is_none() {
            return false;
        }
        if self.whole {
            *self = Reading::default();
        } else {
            (self.whole, self.left) = (true, None);
        }
        true
    }

    pub fn whole(&self) -> bool {
        self.whole
    }

    pub fn holds(&self) -> bool {
        self.text.is_some()
    }

    pub fn says(&mut self, now: Option<&str>, cut: impl Fn(&str) -> bool, over: bool, elsewhere: bool) -> Option<String> {
        if elsewhere {
            *self = Reading::default();
            return now.map(String::from);
        }
        if over {
            self.left = None;
        }
        if self.whole {
            if over || self.left.get_or_insert_with(Instant::now).elapsed() < READ {
                return self.text.clone();
            }
            *self = Reading::default();
        }
        match now {
            Some(t) => self.text = cut(t).then(|| t.to_string()),
            None if over => {}
            None => self.text = None,
        }
        now.map(String::from).or_else(|| self.text.clone())
    }
}

/// The bar beside a text that is longer than its place: where it begins and how long it is, both
/// as parts of that place. `seen` of `all` is in sight, from `from` on. None: all of it is.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn slider(from: f64, seen: f64, all: f64) -> Option<(f64, f64)> {
    let long = (seen / all).max(0.15);
    (all > seen + 1.0).then(|| ((from / (all - seen)).clamp(0.0, 1.0) * (1.0 - long), long))
}

/// What the person wants, after a click or a key.
#[derive(Debug, PartialEq)]
pub enum Wish {
    Say(String),
    /// Start or end a recording.
    Mic(bool),
    /// Forget what the key has begun to record: it was a part of the keys that call the line.
    Forget,
    /// Stop the agent.
    Stop,
}

/// A part of the screen: its corner with the least coordinates, its width and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The second axis runs up on macOS and down on Windows.
const UP: bool = cfg!(target_os = "macos");
/// This near to a place it sticks to it.
const PULL: f64 = 40.0;

/// A place it can be sent to from the settings, and that it sticks to when dragged near.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Spot {
    /// In the middle above: under the camera of a Mac that has one there.
    Top,
    TopRight,
    Right,
    BottomRight,
    BottomLeft,
    Left,
    TopLeft,
}

impl Spot {
    pub const ALL: [Spot; 7] = [Spot::Top, Spot::TopRight, Spot::Right, Spot::BottomRight, Spot::BottomLeft, Spot::Left, Spot::TopLeft];

    pub fn title(self) -> &'static str {
        match self {
            Spot::Top => tr!("Above, in the middle"),
            Spot::TopRight => tr!("Upper right corner"),
            Spot::Right => tr!("At the right edge"),
            Spot::BottomRight => tr!("Lower right corner"),
            Spot::BottomLeft => tr!("Lower left corner"),
            Spot::Left => tr!("At the left edge"),
            Spot::TopLeft => tr!("Upper left corner"),
        }
    }

    /// Across from the left and down from the top, as parts of the screen.
    fn part(self) -> (f64, f64) {
        match self {
            Spot::Top => (0.5, 0.0),
            Spot::TopRight => (1.0, 0.0),
            Spot::Right => (1.0, 0.5),
            Spot::BottomRight => (1.0, 1.0),
            Spot::BottomLeft => (0.0, 1.0),
            Spot::Left => (0.0, 0.5),
            Spot::TopLeft => (0.0, 0.0),
        }
    }
}

/// Where it lives: a place with a name, or where it was dragged to, as parts of the
/// screen's width and height.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Home {
    Spot(Spot),
    At(f64, f64),
}

impl Default for Home {
    /// Where the eye finds it at once, whatever the size of the screen.
    fn default() -> Home {
        Home::Spot(Spot::Top)
    }
}

impl Home {
    /// The middle of the line's nearer end there on the screen `a`.
    pub fn middle(self, a: Area) -> (f64, f64) {
        let (x, y) = match self {
            Home::Spot(s) => {
                let (x, y) = s.part();
                (x, if UP { 1.0 - y } else { y })
            }
            Home::At(x, y) => (x, y),
        };
        let edge = EDGE + HIGH / 2.0;
        let on = |part: f64, from: f64, len: f64| from + (part * len).clamp(edge, (len - edge).max(edge));
        (on(x, a.x, a.w), on(y, a.y, a.h))
    }

    fn file() -> std::path::PathBuf {
        crate::datadir::dir().join("pet.json")
    }

    pub fn load() -> Home {
        std::fs::read_to_string(Self::file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// Kept for the next start; the face on the screen goes there in a second.
    pub fn keep(self) -> Result<(), String> {
        let text = serde_json::to_string(&self).map_err(|e| e.to_string())?;
        crate::datadir::write_whole(&Self::file(), text.as_bytes(), false).map_err(|e| e.to_string())
    }
}

/// What a face held at `at` would have for its home if it were let go now: the place with a
/// name if one is near, or else right there.
pub fn near(at: (f64, f64), a: Area) -> Home {
    let far = |s: &Spot| {
        let m = Home::Spot(*s).middle(a);
        (m.0 - at.0).hypot(m.1 - at.1)
    };
    match Spot::ALL.into_iter().min_by(|p, q| far(p).total_cmp(&far(q))) {
        Some(s) if far(&s) < PULL => Home::Spot(s),
        _ => Home::At((at.0 - a.x) / a.w, (at.1 - a.y) / a.h),
    }
}

/// How the plate unfolds from its place: which part of its growth goes to the left (0, a half or
/// all of it), and whether it grows towards the beginning of the second axis.
pub type Far = (f64, bool);

/// The plate unfolds away from the edges that are nearer to `at`, and to both sides in the
/// middle of the screen.
pub fn sides(at: (f64, f64), a: Area) -> Far {
    let off = at.0 - (a.x + a.w / 2.0);
    let left = if off.abs() < PULL { 0.5 } else if off > 0.0 { 1.0 } else { 0.0 };
    (left, at.1 > a.y + a.h / 2.0)
}

/// Where all of it, of size `w` × `h`, lies with its place at `c`: it unfolds away from the
/// edges that are near (`far`, as `sides` gives them) and never leaves `area`.
pub fn plate_at(c: (f64, f64), (w, h): (f64, f64), far: Far, area: Area) -> (f64, f64) {
    let half = HIGH / 2.0;
    let from = |c: f64, own: f64, part: f64| c - half - part * (own - HIGH);
    let keep = |v: f64, from: f64, len: f64, own: f64| v.min(from + len - own).max(from);
    (keep(from(c.0, w, far.0), area.x, area.w, w), keep(from(c.1, h, if far.1 { 1.0 } else { 0.0 }), area.y, area.h, h))
}

/// The size of the plate and how far the line and the pill are there, 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Form {
    pub w: f64,
    pub h: f64,
    pub line: f64,
    pub pill: f64,
}

/// Whether text of this width takes more than one row; the button is then under it.
pub fn many(words: f64, text: &str) -> bool {
    text.contains('\n') || words + PAD + 10.0 + KNOB + REAR > WIDE
}

/// The ring round the line that has the keyboard, `k` of the way there: how wide it is and how
/// solid. It comes out of a wide soft glow.
pub fn ring(k: f64) -> (f64, f64) {
    (GLOW + (RING - GLOW) * k, k * (0.3 + 0.7 * k))
}

/// Where the cross is, at the corner of the plate: how far from its left edge and over its top.
pub const CORNER: (f64, f64) = (-5.0, 5.0);

impl Form {
    /// The line with a text of this width in it, and of this height if it takes many rows.
    pub fn open(words: f64, tall: f64, many: bool, hears: bool) -> Form {
        let tail = 10.0 + KNOB + REAR + if hears { BARS.0 + 8.0 } else { 0.0 };
        let (w, h) = if many { (WIDE, tall + HIGH - 18.0 + KNOB) } else { ((PAD + words + tail).clamp(SHORT, WIDE), HIGH) };
        Form { w, h, line: 1.0, pill: 0.0 }
    }

    /// The pill with `words` of this width, and with a stop button or not.
    pub fn pill(words: f64, stop: bool) -> Form {
        let tail = if stop { 9.0 + DOT + 4.0 } else { 14.0 };
        Form { w: 14.0 + words.min(if stop { TASK } else { WORDS }) + tail, h: PILL, line: 0.0, pill: 1.0 }
    }

    /// The pill at rest: one short word and the microphone, no wider than it has to be.
    pub fn rest(word: f64) -> Form {
        Form::pill(word, true)
    }

    /// The pill with all of the words, on as many lines as they take.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn whole(words: f64, tall: f64) -> Form {
        Form { w: 14.0 + words + 14.0, h: tall.clamp(18.0, READ_TALL) + PILL - 18.0, line: 0.0, pill: 1.0 }
    }

    /// How solid the plate is.
    pub fn plate(self) -> f64 {
        (self.line + self.pill).min(1.0)
    }

    /// How solid what is in the line is: it comes when there is room for it.
    pub fn inside(self) -> f64 {
        ((self.line - 0.4) / 0.6).max(0.0)
    }

    pub fn size(self) -> (f64, f64) {
        (self.w, self.h)
    }

    pub fn round(self) -> f64 {
        (self.h / 2.0).min(ROUND)
    }

    /// A step of the way to `to`, `k` of what is left.
    pub fn toward(self, to: Form, k: f64) -> Form {
        Form { w: go(self.w, to.w, k, 0.5), h: go(self.h, to.h, k, 0.5), line: go(self.line, to.line, k, 0.02), pill: go(self.pill, to.pill, k, 0.02) }
    }
}

/// A step from `a` to `b`, `k` of what is left; from closer than `near` right to the end.
pub fn go(a: f64, b: f64, k: f64, near: f64) -> f64 {
    if (b - a).abs() < near { b } else { a + (b - a) * k }
}

/// How high the bar number `k` is for a loudness of 0..1; `t` keeps the bars from standing
/// like a fence.
pub fn bar(k: usize, level: f64, t: f64) -> f64 {
    let own = 0.65 + 0.35 * (t * 9.0 + k as f64 * 1.9).sin();
    3.0 + (BARS.1 - 3.0) * level.clamp(0.0, 1.0) * own
}

/// The same bars while the words are recognized: a wave runs through them.
pub fn wave(k: usize, t: f64) -> f64 {
    3.0 + 5.0 * (t * 7.0 - k as f64 * 1.1).sin().max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area { x: 0.0, y: 0.0, w: 1440.0, h: 860.0 };

    #[test]
    fn long_words_open_at_a_click_and_wait_for_the_reader() {
        let cut = |t: &str| t.len() > 5;
        let mut r = Reading::default();
        assert_eq!(r.says(Some("short"), cut, true, false).as_deref(), Some("short"));
        assert!(!r.click(), "all of it is seen already");
        assert_eq!(r.says(None, cut, true, false), None);

        r.says(Some("long words"), cut, false, false);
        assert_eq!(r.says(None, cut, false, false), None, "nobody reads them");

        r.says(Some("long words"), cut, true, false);
        assert_eq!(r.says(None, cut, true, false).as_deref(), Some("long words"), "the pointer holds them");
        assert!(r.click() && r.whole());
        assert_eq!(r.says(None, cut, false, false).as_deref(), Some("long words"));
        r.left = Instant::now().checked_sub(READ);
        assert_eq!(r.says(None, cut, false, false), None, "the reader has gone");
        assert!(!r.whole());

        r.says(Some("long words"), cut, true, false);
        assert!(r.click() && r.click() && !r.holds(), "the second click folds them up");

        r.says(Some("long words"), cut, true, false);
        r.click();
        assert_eq!(r.says(None, cut, true, true), None, "a new command is heard");
        assert!(!r.holds());
    }

    #[test]
    fn the_plate_grows_with_the_words_up_to_a_bound() {
        assert_eq!(Form::pill(5000.0, false).w, Form::pill(WORDS, false).w);
        assert_eq!(Form::pill(5000.0, true).w, SHORT, "a long task does not make it wider than the line");
        assert_eq!(Form::whole(READ_WIDE, 18.0).h, PILL);
        assert_eq!(Form::whole(READ_WIDE, 5000.0).h, READ_TALL + PILL - 18.0);
        assert!(Form::whole(READ_WIDE, 90.0).w <= CARD);
    }

    #[test]
    fn the_line_grows_first_to_the_sides_and_then_down() {
        let empty = Form::open(0.0, 18.0, many(0.0, ""), false);
        assert_eq!((empty.w, empty.h), (SHORT, HIGH));
        let some = Form::open(300.0, 18.0, many(300.0, "words"), false);
        assert!(some.w > SHORT && some.w < WIDE && some.h == HIGH, "{some:?}");
        let more = Form::open(700.0, 36.0, many(700.0, "words"), false);
        assert!(more.w == WIDE && more.h > HIGH + 18.0, "{more:?}");
        assert!(many(10.0, "a\nb"), "a new line is one more row, however short");
    }

    #[test]
    fn it_stays_where_it_is_let_go_and_sticks_to_the_places_nearby() {
        let (x, y) = Home::Spot(Spot::Top).middle(AREA);
        assert_eq!(near((x + 20.0, y - 15.0), AREA), Home::Spot(Spot::Top));
        assert_eq!(near((0.0, 5.0), AREA).middle(AREA).0, EDGE + HIGH / 2.0, "not over the edge");
        let free = (500.0, 400.0);
        let (x, y) = near(free, AREA).middle(AREA);
        assert!((x - free.0).hypot(y - free.1) < 0.001, "{x} {y}");
        // whatever is kept comes back the same, and the old files still say where it was
        for h in Spot::ALL.map(Home::Spot).into_iter().chain([Home::At(0.25, 0.5)]) {
            assert_eq!(serde_json::from_str::<Home>(&serde_json::to_string(&h).unwrap()).unwrap(), h);
        }
        assert_eq!(serde_json::from_str::<Home>("[0.25,0.5]").unwrap(), Home::At(0.25, 0.5));
    }

    #[test]
    fn the_agent_never_presses_its_own_stop_button() {
        let long_ago = Instant::now().checked_sub(Duration::from_secs(1));
        let mut r = Rests::default();
        assert!(!r.now((5.0, 5.0), true, None), "found there");
        r.now((700.0, 30.0), true, None);
        r.since = long_ago;
        assert!(r.now((700.0, 30.0), true, None), "a hand rests on it");
        assert!(!r.now((700.0, 30.0), true, Some((701.0, 30.0))), "the agent has come to the same place");
        r.since = long_ago;
        assert!(!r.now((700.0, 30.0), true, None), "and has left the pointer there");
        r.now((702.0, 31.0), true, None);
        r.since = long_ago;
        assert!(r.now((702.0, 31.0), true, None), "the hand has moved it");
        assert!(!r.now((9.0, 9.0), false, None));
    }

    #[test]
    fn the_button_has_its_own_recording() {
        let mut t = Turn::default();
        assert!(!t.by_button(true), "the key");
        assert!(!t.by_button(false));
        t.press();
        assert!(t.by_button(false), "the microphone is about to start");
        assert!(t.by_button(true));
        assert!(!t.by_button(false), "over");
        assert!(!t.by_button(true), "the next word is the key's again");
    }

    #[test]
    fn it_listens_first_and_then_shows_the_work() {
        let busy = Work { busy: true, out: true, ..Work::default() };
        assert_eq!(look(Dots::Listening, true, false, &busy), Dots::Listening, "also in the middle of a task");
        assert_eq!(look(Dots::Ready, true, true, &busy), Dots::Problem);
        assert_eq!(look(Dots::Ready, false, false, &busy), Dots::Thinking);
        assert_eq!(look(Dots::Ready, false, false, &Work { busy: true, ..Work::default() }), Dots::Thinking);
        assert_eq!(look(Dots::Ready, false, false, &Work { busy: true, asks: true, ..Work::default() }), Dots::Question);
        // one octopus at a time: the agent's own does the work
        assert!(away_at_work(true, &busy));
        assert!(!away_at_work(false, &busy), "the cursor is an arrow");
        assert!(!away_at_work(true, &Work { asks: true, ..busy.clone() }) && !away_at_work(true, &Work::default()));
        let over = Work { end: Some((false, String::new())), done: true, ..Work::default() };
        assert!(told_by_cursor(false, true, &over));
        assert!(!told_by_cursor(true, true, &over) && !told_by_cursor(false, false, &over) && !told_by_cursor(false, true, &busy));
        // and no plate beside it, unless the person needs the plate
        let mut since = None;
        assert!(!steps_aside(&mut since, false, false), "nothing works");
        assert!(steps_aside(&mut since, true, false) && !steps_aside(&mut since, true, true));
        assert!(steps_aside(&mut since, false, false), "the octopus is still leaving");
        since = Instant::now().checked_sub(LEAVES * 2);
        assert!(!steps_aside(&mut since, false, false) && since.is_none(), "it says how it ended");
        let end = |bad, done| Work { end: Some((bad, String::new())), done, ..Work::default() };
        assert_eq!(look(Dots::Ready, false, false, &end(false, true)), Dots::Done);
        assert_eq!(look(Dots::Ready, false, false, &end(true, false)), Dots::Problem);
        assert_eq!(look(Dots::Ready, false, false, &end(false, false)), Dots::Ready, "stopped by the person");
    }

    #[test]
    fn it_flies_into_the_icon_and_back() {
        let mut gone = 0.0;
        for _ in 0..30 {
            gone = fly(gone, true, 1.0 / 60.0, false);
        }
        assert_eq!(gone, 1.0);
        assert_eq!(on_the_way((10.0, 10.0), (90.0, 50.0), gone), ((90.0, 50.0), 0.0));
        for _ in 0..30 {
            gone = fly(gone, false, 1.0 / 60.0, false);
        }
        assert_eq!(on_the_way((10.0, 10.0), (90.0, 50.0), gone), ((10.0, 10.0), 1.0));
        assert_eq!(fly(0.0, true, 0.01, true), 1.0, "at once for who asked for less motion");
    }

    #[test]
    fn the_icon_takes_it_and_lets_it_out() {
        let mut den = Den::default();
        assert_eq!(den.door(), None);
        assert!(!den.takes((0.0, 0.0)), "no icon yet");
        den.icon = (1000.0, 876.0, 30.0, 24.0);
        assert_eq!(den.door(), Some((1015.0, 888.0)));
        assert!(den.takes((995.0, 880.0)) && !den.takes((960.0, 880.0)));
        den.panel = Some((1080.0, 800.0));
        assert_eq!(den.door(), Some((1080.0, 800.0)));
        call(Call::Line("о".into()));
        call(Call::Line("т".into()));
        assert_eq!(called(), Some(Call::Line("от".into())), "no letter is lost");
        assert_eq!(called(), None);
    }

    #[test]
    fn thrown_it_flies_on_and_put_down_it_stays() {
        assert_eq!(thrown((500.0, 400.0), (100.0, 50.0)), (500.0, 400.0));
        let (x, y) = thrown((500.0, 400.0), (2000.0, 0.0));
        assert_eq!((x, y), (740.0, 400.0));
    }

    #[test]
    fn it_unfolds_away_from_the_edges_and_stays_on_the_screen() {
        let c = Home::default().middle(AREA);
        let far = sides(c, AREA);
        assert_eq!(far, (0.5, UP), "above, in the middle");
        let (x, y) = plate_at(c, (WIDE, 120.0), far, AREA);
        assert_eq!(x + WIDE / 2.0, AREA.w / 2.0, "it grows to both sides alike");
        // and down: its upper edge stays, whichever way the axis runs
        assert_eq!(if UP { y + 120.0 } else { y }, if UP { c.1 + HIGH / 2.0 } else { c.1 - HIGH / 2.0 });
        let c = Home::Spot(Spot::BottomRight).middle(AREA);
        let far = sides(c, AREA);
        assert_eq!(far, (1.0, !UP));
        assert_eq!(plate_at(c, (WIDE, 120.0), far, AREA).0 + WIDE, c.0 + HIGH / 2.0, "the corner stays");
        for c in [(0.0, 0.0), (AREA.w, AREA.h), (700.0, 400.0)] {
            for far in [(1.0, true), (0.5, true), (0.0, false)] {
                let (x, y) = plate_at(c, (WIDE, 200.0), far, AREA);
                assert!(x >= 0.0 && y >= 0.0 && x + WIDE <= AREA.w && y + 200.0 <= AREA.h, "{c:?} {far:?}: {x} {y}");
            }
        }
    }

    #[test]
    fn it_keeps_its_place_on_a_screen_of_another_size() {
        let other = Area { x: 1440.0, y: 0.0, w: 1920.0, h: 1080.0 };
        assert_eq!(Home::At(0.5, 0.25).middle(other), (1440.0 + 960.0, 270.0));
    }

    #[test]
    fn every_change_of_form_comes_to_its_end() {
        let to = Form::open(700.0, 56.0, true, false);
        let mut f = Form::rest(40.0);
        for _ in 0..60 {
            f = f.toward(to, 0.25);
        }
        assert_eq!(f, to);
    }

    #[test]
    fn the_pill_grows_into_the_line_without_a_gap() {
        let (pill, line) = (Form::pill(80.0, true), Form::open(0.0, 18.0, false, true));
        for (from, to) in [(pill, line), (line, pill)] {
            let mut f = from;
            for _ in 0..80 {
                f = f.toward(to, 0.25);
                assert!(f.plate() > 0.95, "{f:?}");
            }
            assert_eq!(f, to);
        }
    }

    #[test]
    fn a_long_text_has_a_bar_beside_it() {
        assert_eq!(slider(0.0, 100.0, 100.0), None);
        assert_eq!(slider(0.0, 100.0, 200.0), Some((0.0, 0.5)));
        assert_eq!(slider(100.0, 100.0, 200.0), Some((0.5, 0.5)));
        assert_eq!(slider(9900.0, 100.0, 10_000.0), Some((0.85, 0.15)));
    }

    #[test]
    fn the_words_are_seen_while_they_are_said() {
        hearing("");
        assert_eq!(heard("draft"), None);
        hearing(" open Notes ");
        assert_eq!(heard("").as_deref(), Some("open Notes"));
        assert_eq!(heard("First ").as_deref(), Some("First open Notes"));
        hearing("");
        assert_eq!(heard(""), None);
    }

    #[test]
    fn words_join_only_what_is_being_typed() {
        OPEN.store(true, Ordering::Relaxed);
        DRAFT.store(false, Ordering::Relaxed);
        assert!(!takes("open Notes"), "an empty line: a command of its own");
        DRAFT.store(true, Ordering::Relaxed);
        assert!(takes(" and add milk "));
        assert!(takes("and bread"));
        OPEN.store(false, Ordering::Relaxed);
        assert!(!takes("open Notes"), "folded up");
        assert_eq!(said("open Notes").as_deref(), Some(" and add milk and bread"));
        assert_eq!(said("open Notes"), None);
    }
}
