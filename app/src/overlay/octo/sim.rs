//! How the octopus moves: where it sits, what its eight arms do, what it shows at each act.
//! Nothing here draws or asks the system anything, so it is tested without a screen.
//!
//! The person's click never waits for it: an arm sets out together with the pointer and is on
//! the spot when the pointer is. Desktop points, the second axis down; the body has its own
//! space, in units of `unit()` points, with the second axis up and the third to the viewer.

use crate::engine::protocol::How;
use super::hat::{Hat, Head};
use super::snow::{self, Snow};
use super::think::{Muse, Thought, THOUGHTS};
use crate::overlay::flight;
use std::f32::consts::{PI, TAU};

pub const ARMS: usize = 8;
/// Points along an arm.
pub const JOINTS: usize = 9;
/// The camera looks down at it by this angle: its cosine and sine.
pub const CAM: (f32, f32) = (0.887_0, 0.461_8);
/// The middle the body turns round.
const PIVOT: f32 = 0.55;
/// The pointer this far from it, in units, has gone away.
const AWAY: f32 = 12.0;
/// An arm reaches this far, in units; what is farther makes it fly there.
pub const REACH: f32 = 6.2;
/// Between two steps it only sits: it begins to think after so many seconds.
const PAUSE: f32 = 0.6;
/// The arms come down on the keys after so many seconds: the key itself waits for nobody.
const STAMP: f32 = 0.05;
/// Spoken to at work it starts for so many seconds, and then listens; stopped, it holds its
/// arms up for longer, and then sleeps.
const START: f32 = 0.32;
const HALT: f32 = 0.8;

pub type Point = (f64, f64);
/// So far from its middle it may draw, in units: the reach of an arm and its shadow.
pub const ROOM: f64 = 9.0;
type V3 = [f32; 3];
type M3 = [V3; 3];

/// A sheet flies from arm to arm and back in this many seconds.
const THROW: f32 = 0.9;

/// It toots for joy so long, in seconds.
pub const TOOTS: f32 = 1.0;

/// What the agent does now, as far as the octopus shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Act {
    #[default]
    Rest,
    /// The person holds the key and speaks.
    Listen,
    /// It has understood them.
    Heard,
    /// It has caught nothing.
    Missed,
    Think,
    /// To a place, to press there or only to be there.
    Aim,
    Type,
    Key,
    /// The page goes down (true) or up.
    Scroll(bool),
    /// It works without the mouse and the keys; with files (true) it juggles sheets.
    Work(bool),
    /// It holds a thing with two arms and carries it.
    Drag,
    /// It waits for the person; with a place, it points there.
    Wait,
    /// Stopped by the person, it stays and is ready to go on.
    Halt,
    /// It has something to tell.
    Tell,
    Pause,
    Done,
    /// The person has said a kind word: it toots for joy, then it is as if stroked.
    Praise,
    /// The person strokes it with the pointer.
    Pet,
    Error,
}

/// What it is told before each frame.
#[derive(Clone, Copy, Debug)]
pub struct Input {
    pub act: Act,
    /// Where the pointer is going, or where the text is typed.
    pub goal: Option<Point>,
    /// The place it stays in sight of.
    pub near: Option<Point>,
    /// Changes when the same act begins anew.
    pub nth: u32,
    /// It is about to carry something from there, or carries it: it sits at the side, off the way.
    pub side: bool,
    /// How many presses there were so far.
    pub presses: u32,
    /// What is special about the press.
    pub how: Option<How>,
    /// The screen it is on: left, top, right, bottom.
    pub screen: (f64, f64, f64, f64),
    /// How loud the person speaks, from 0 to 1; when it tells something, whether it is said aloud.
    pub voice: f32,
    /// The person asked the system for less motion.
    pub calm: bool,
    pub snow: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Jet,
    Land,
    Click,
    Stomp,
    Tick,
    Tap,
    Bloop,
    Done,
    Dizzy,
    /// It is spoken to in the middle of its work.
    Oh,
    Yes,
    /// Look here: there is something to read or to answer.
    Toot,
    Purr,
}

/// A small sign that flies off and fades.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sign {
    Heart,
    Star,
    Sleep,
    /// A short line of a stamp; its angle.
    Dash(f32),
    /// The ring of a press.
    Ring,
}

#[derive(Clone, Copy, Debug)]
pub struct Spark {
    pub sign: Sign,
    pub at: Point,
    speed: (f32, f32),
    from: f32,
    life: f32,
    /// In points.
    pub size: f32,
}

impl Spark {
    /// 0 when it appears, 1 when it is gone.
    pub fn age(&self, t: f32) -> f32 {
        ((t - self.from) / self.life).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pose {
    Sit,
    Crawl,
    Jet,
    Thinks(Thought),
    Hail,
    Listen,
    /// Up with the arms: spoken to or stopped at work.
    Start,
    Shrug,
    Ball,
    Joy,
    Spin,
    Flop,
    Stretch,
    Sleep,
    /// Two arms throw and catch.
    Juggle,
}

struct Flight {
    from: Point,
    to: Point,
    since: f32,
    time: f32,
    far: bool,
}

/// A value that eases to its goal.
#[derive(Clone, Copy, Default)]
struct Ease {
    now: f32,
    to: f32,
}

impl Ease {
    fn step(&mut self, k: f32) {
        self.now += (self.to - self.now) * k;
    }
}

pub struct Octopus {
    pub pos: Point,
    size: f64,
    pub t: f32,
    act: Act,
    since: f32,
    goal: Option<Point>,
    /// How fast it goes with what it carries, in its own units a second.
    rush: f32,
    nth: u32,
    presses: u32,
    /// The second press of a double click, still to come.
    again: Option<f32>,
    /// Where it is from the thing it carries.
    carries: Option<Point>,
    /// It was in the middle of its work when this began.
    cut: bool,
    flight: Option<Flight>,
    pose: Pose,
    arms: [Option<Point>; ARMS],
    /// When it began to reach for the place it holds.
    reached: f32,
    pub joints: [[V3; JOINTS]; ARMS],
    /// Of each arm: how thick at the body and at the tip, whether it holds something, how long.
    pub thick: [[f32; 4]; ARMS],
    dir: (f32, f32),
    tilt: [Ease; 2],
    yaw: Ease,
    turn: f32,
    roll: f32,
    follow: bool,
    lid: Ease,
    mouth: Ease,
    ball: Ease,
    lift: Ease,
    look: [Ease; 2],
    squash: Ease,
    squash_v: f32,
    stamp: f32,
    blink: f32,
    beat: u32,
    thought: Thought,
    mused: Option<f32>,
    pub hat: Option<Hat>,
    snowed: Option<(f32, Point)>,
    clears: f32,
    pub sparks: Vec<Spark>,
    pub sounds: Vec<Sound>,
    seed: u32,
}

/// What is needed to draw it.
pub struct Look {
    pub turn: M3,
    pub lift: f32,
    pub squash: f32,
    pub lid: f32,
    pub mouth: f32,
    pub ball: f32,
    pub eyes: (f32, f32),
    pub busy: Option<Muse>,
    /// How many throws of the sheets there were.
    pub sheets: Option<f32>,
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let x = ((x - a) / (b - a)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn mul(m: &M3, v: V3) -> V3 {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

/// Leans by the angle and in the direction of (`tx`, `tz`), after a turn round itself.
fn lean(tx: f32, tz: f32, yaw: f32) -> M3 {
    let a = tx.hypot(tz);
    let (s, c) = a.sin_cos();
    let (x, z) = if a > 1e-6 { (tx / a, tz / a) } else { (1.0, 0.0) };
    let k = 1.0 - c;
    let r = [[c + x * x * k, -z * s, x * z * k], [z * s, c, -x * s], [x * z * k, x * s, c + z * z * k]];
    let (sy, cy) = yaw.sin_cos();
    let y = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let mut m = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = (0..3).map(|q| r[i][q] * y[q][j]).sum();
        }
    }
    m
}

/// A place on the screen `x` right and `y` up of the body, `d` nearer to the viewer.
pub fn plane(x: f32, y: f32, d: f32) -> V3 {
    [x, y * CAM.0 + d * CAM.1, -y * CAM.1 + d * CAM.0]
}

fn angle(arm: usize) -> f32 {
    (arm as f32 + 0.5) * TAU / ARMS as f32
}

/// The shorter way between two angles.
fn between(a: f32, b: f32) -> f32 {
    let d = a - b;
    d.sin().atan2(d.cos()).abs()
}

impl Octopus {
    /// `size`: how wide it sits, in points.
    pub fn new(pos: Point, size: f64) -> Octopus {
        let one = Ease { now: 1.0, to: 1.0 };
        let mut o = Octopus {
            pos,
            size,
            t: 0.0,
            act: Act::Rest,
            since: 0.0,
            goal: None,
            rush: 0.0,
            nth: 0,
            presses: 0,
            again: None,
            carries: None,
            cut: false,
            flight: None,
            pose: Pose::Sit,
            arms: [None; ARMS],
            reached: 0.0,
            joints: [[[0.0, 0.4, 0.0]; JOINTS]; ARMS],
            thick: [[0.3, 0.1, 0.0, 2.0]; ARMS],
            dir: (1.0, 0.0),
            tilt: Default::default(),
            yaw: Ease::default(),
            turn: 0.0,
            roll: 0.0,
            follow: false,
            lid: Ease::default(),
            mouth: Ease::default(),
            ball: Ease::default(),
            lift: Ease::default(),
            look: Default::default(),
            squash: one,
            squash_v: 0.0,
            stamp: 0.0,
            blink: 2.0,
            beat: 0,
            thought: Thought::Wiggle,
            mused: None,
            hat: None,
            snowed: None,
            clears: 1.0,
            sparks: Vec::new(),
            sounds: Vec::new(),
            seed: 0x9E37_79B9,
        };
        let m = lean(0.0, 0.0, 0.0);
        for i in 0..ARMS {
            for j in 0..JOINTS {
                o.joints[i][j] = o.joint(i, j as f32 / (JOINTS - 1) as f32, &m);
            }
        }
        o
    }

    /// Points in one unit of its own space.
    pub fn unit(&self) -> f64 {
        self.size / 4.4
    }

    pub fn look(&self) -> Look {
        Look {
            turn: self.turned(),
            lift: self.lift.now,
            squash: self.squash.now,
            lid: self.lid.now,
            mouth: self.mouth.now,
            ball: self.ball.now,
            eyes: (self.look[0].now, self.look[1].now),
            busy: self.muse().filter(|_| self.act == Act::Think && self.flight.is_none()),
            sheets: (self.act == Act::Work(true)).then_some((self.t - self.since) / THROW),
        }
    }

    pub fn vary(&mut self, by: u32) {
        self.seed = (self.seed ^ by).max(1);
    }

    pub fn think_of(&mut self, thought: Thought) {
        (self.thought, self.mused) = (thought, Some(self.t));
    }

    fn muse(&self) -> Option<Muse> {
        self.mused.map(|from| Muse { thought: self.thought, age: self.t - from, lift: self.lift.now })
    }

    /// Where it sits, or will once it has landed.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn seat(&self) -> Point {
        self.flight.as_ref().map_or(self.pos, |f| f.to)
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn flies(&self) -> bool {
        self.flight.is_some()
    }

    /// How far the nearest tip is from a place, in points.
    pub fn miss(&self, g: Point) -> f64 {
        self.joints.iter().map(|a| self.on_screen(a[JOINTS - 1])).map(|p| (p.0 - g.0).hypot(p.1 - g.1)).fold(f64::MAX, f64::min)
    }

    /// Where a joint is on the screen.
    pub fn on_screen(&self, j: V3) -> Point {
        let u = self.unit();
        (self.pos.0 + j[0] as f64 * u, self.pos.1 - (j[1] * CAM.0 - j[2] * CAM.1) as f64 * u)
    }

    /// Is it doing something, and not only sitting there?
    pub fn quick(&self) -> bool {
        self.flight.is_some() || self.snowed.is_some() || !matches!(self.act, Act::Rest | Act::Think | Act::Wait | Act::Halt | Act::Tell | Act::Pause)
    }

    fn rnd(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }

    /// A place as its own space has it: right and up of the body, in units.
    fn units(&self, p: Point) -> (f32, f32) {
        let u = self.unit();
        (((p.0 - self.pos.0) / u) as f32, (-(p.1 - self.pos.1) / u) as f32)
    }

    fn turned(&self) -> M3 {
        let (shake, rock) = self.shakes();
        lean(self.tilt[0].now + self.roll, self.tilt[1].now + rock, self.yaw.now + self.turn + shake)
    }

    /// Would it hide this place?
    fn covers(&self, p: Point) -> bool {
        let (x, y) = self.units(p);
        x.abs() < 1.45 && (-0.9..2.75).contains(&y)
    }

    /// Does it sit on what the person wants to see there: the button, or the whole line of the
    /// text being typed?
    fn crowds(&self, p: Point) -> bool {
        let (x, y) = self.units(p);
        (self.act == Act::Type || x.abs() < 3.2) && (-0.9..2.75).contains(&y)
    }

    fn far(&self, p: Point) -> f32 {
        let (x, y) = self.units(p);
        x.hypot(y - 0.6)
    }

    /// The nearest place where all of it is on the screen.
    fn kept(&self, p: Point, s: (f64, f64, f64, f64)) -> Point {
        let u = self.unit();
        let keep = |v: f64, a: f64, b: f64| if a > b { (a + b) / 2.0 } else { v.clamp(a, b) };
        (keep(p.0, s.0 + 2.3 * u, s.2 - 2.3 * u), keep(p.1, s.1 + 2.9 * u, s.3 - 1.3 * u))
    }

    /// Where to sit to do something at `goal`: under it or over it, off its line, all of it on the screen, and near.
    fn spot(&self, goal: Point, s: (f64, f64, f64, f64), side: bool) -> Point {
        let u = self.unit();
        let mut all = [(-2.2, 3.4), (2.2, 3.4), (-2.2, -1.7), (2.2, -1.7), (-3.6, 0.5), (3.6, 0.5)];
        if side {
            // on the left when it fits: a row's name is to the right of what it is dragged by
            all.rotate_right(2);
        }
        let order = if side { 1.5 } else { 0.35 };
        all.iter()
            .enumerate()
            .map(|(i, (x, y))| {
                let p = (goal.0 + x * u, goal.1 + y * u);
                let q = self.kept(p, s);
                let cost = (p.0 - q.0).hypot(p.1 - q.1) * 8.0 + (q.0 - self.pos.0).hypot(q.1 - self.pos.1) * 0.12 + i as f64 * u * order;
                (cost, q)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(goal, |b| b.1)
    }

    fn fly(&mut self, to: Point, calm: bool) {
        let u = self.unit();
        let (dx, dy) = (to.0 - self.pos.0, to.1 - self.pos.1);
        let d = dx.hypot(dy);
        if d < 2.0 {
            return;
        }
        if calm {
            self.pos = to;
            return;
        }
        let far = d > 3.2 * u;
        // as long as the pointer flies the same way: both are there at once
        let time = flight::swift(self.pos, to).as_secs_f32().max(0.1);
        self.dir = ((dx / d) as f32, (-dy / d) as f32);
        self.flight = Some(Flight { from: self.pos, to, since: self.t, time, far });
        self.pose = if far { Pose::Jet } else { Pose::Crawl };
        if far {
            self.lift.to = 0.7;
            self.squash_v += 1.6;
            self.sounds.push(Sound::Jet);
        }
    }

    /// How far aside of an arm the place is, seen from where the body sits or will sit: an arm
    /// taken on the way is the right one there too.
    fn aside(&self, arm: usize, p: Point) -> f32 {
        let from = self.flight.as_ref().map_or(self.pos, |f| f.to);
        let u = self.unit();
        let (x, y) = (((p.0 - from.0) / u) as f32, (-(p.1 - from.1) / u) as f32);
        let a = angle(arm);
        between(a.sin().atan2(a.cos() * 0.6), x.atan2(0.4 - y))
    }

    /// The arm that is on this side.
    fn arm_to(&self, p: Point, not: Option<usize>) -> usize {
        (0..ARMS).filter(|i| Some(*i) != not).min_by(|a, b| self.aside(*a, p).total_cmp(&self.aside(*b, p))).unwrap_or(0)
    }

    fn spark(&mut self, sign: Sign, at: Point, speed: (f32, f32), size: f32, life: f32) {
        if self.sparks.len() < 48 {
            self.sparks.push(Spark { sign, at, speed, from: self.t, life, size });
        }
    }

    fn burst(&mut self, sign: Sign, n: usize) {
        let u = self.unit() as f32;
        for _ in 0..n {
            let (a, b, c, d) = (self.rnd(), self.rnd(), self.rnd(), self.rnd());
            let at = (self.pos.0 + ((a - 0.5) * 3.0 * u) as f64, self.pos.1 - ((1.6 + b) * u) as f64);
            self.spark(sign, at, ((c - 0.5) * 1.6 * u, -u * (1.2 + d * 1.4)), u * (0.5 + 0.3 * a), 1.1);
        }
    }

    fn begin(&mut self, act: Act) {
        self.cut = !matches!(self.act, Act::Rest | Act::Wait | Act::Halt | Act::Tell | Act::Pause | Act::Done | Act::Praise | Act::Pet | Act::Error);
        self.act = act;
        self.since = self.t;
        self.beat = 0;
        self.mused = None;
        self.arms = [None; ARMS];
        self.follow = false;
        self.turn = 0.0;
        self.roll = 0.0;
        self.stamp = 0.0;
        self.ball.to = 0.0;
        self.mouth.to = 0.0;
        self.lid.to = 0.0;
        self.squash.to = 1.0;
        self.yaw.to = 0.0;
        self.tilt[0].to = 0.0;
        self.tilt[1].to = 0.0;
        if self.flight.is_none() {
            self.pose = Pose::Sit;
            self.lift.to = 0.0;
        }
    }

    /// Has the beat number `beat` come, one each `every` seconds?
    fn beats(&mut self, age: f32, every: f32) -> bool {
        let yes = age >= self.beat as f32 * every;
        self.beat += u32::from(yes);
        yes
    }

    pub fn step(&mut self, dt: f32, i: &Input) {
        // after a long gap it goes on, it does not catch up
        let dt = dt.clamp(0.0, 0.1);
        let n = (dt / 0.0085).ceil().max(1.0);
        for _ in 0..n as usize {
            self.tick(dt / n, i);
        }
    }

    fn tick(&mut self, dt: f32, i: &Input) {
        self.t += dt;
        if let Some(g) = self.goal.filter(|_| self.carries.is_some() && self.act == Act::Drag && i.act != Act::Drag) {
            // here it was put down
            let u = self.unit() as f32;
            self.spark(Sign::Ring, g, (0.0, 0.0), u * 1.2, 0.42);
            self.sounds.push(Sound::Land);
            self.squash_v -= 1.5;
            self.rest_after_way();
        }
        if i.act != self.act || i.act == Act::Key && i.nth != self.nth {
            self.begin(i.act);
        }
        self.nth = i.nth;
        let moved = match (i.goal, self.goal) {
            (Some(a), Some(b)) => (a.0 - b.0).hypot(a.1 - b.1) > 1.0,
            (a, b) => a.is_some() != b.is_some(),
        };
        // a place that creeps, as when text is typed, is not a new one
        if self.goal.is_none() || matches!((i.goal, self.goal), (Some(a), Some(b)) if (a.0 - b.0).hypot(a.1 - b.1) > 24.0) {
            self.reached = self.t;
        }
        self.goal = i.goal;
        if self.act != Act::Drag {
            self.carries = None;
        }
        if let Some(g) = i.goal.filter(|_| self.carries.is_some()) {
            self.carry(g, i, dt);
        } else if let Some(g) = i.goal {
            let near = !self.crowds(g) && self.far(g) < REACH;
            // while it flies the way is changed only for a new place
            if !near && (self.flight.is_none() || moved && self.flight.as_ref().is_some_and(|f| (f.to.0 - g.0).hypot(f.to.1 - g.1) > REACH as f64 * self.unit())) {
                let to = self.spot(g, i.screen, i.side);
                self.fly(to, i.calm);
            }
        } else if let Some(p) = i.near.filter(|_| self.flight.is_none()) {
            // it is too far from there, or sits on it
            if self.far(p) > AWAY || self.covers(p) {
                let to = self.spot(p, i.screen, false);
                self.fly(to, i.calm);
            }
        }
        self.play(dt, i);
        if i.presses != self.presses {
            self.presses = i.presses;
            self.press(i);
            self.again = (i.how == Some(How::Double)).then_some(self.t + 0.13);
        }
        if self.again.take_if(|t| self.t >= *t).is_some() {
            self.press(i);
        }
        let was = self.pos;
        self.go(i.screen);
        self.settle(dt, was, i);
        for s in &mut self.sparks {
            s.at = (s.at.0 + (s.speed.0 * dt) as f64, s.at.1 + (s.speed.1 * dt) as f64);
            s.speed.1 *= 1.0 - 0.9 * dt;
        }
        let t = self.t;
        self.sparks.retain(|s| t - s.from < s.life);
    }

    fn press(&mut self, i: &Input) {
        self.squash_v -= 1.5;
        self.sounds.push(if i.how == Some(How::Middle) { Sound::Stomp } else { Sound::Click });
        let Some(g) = i.goal else { return };
        let u = self.unit();
        self.spark(Sign::Ring, g, (0.0, 0.0), (u * 1.2) as f32, 0.42);
        let mut dash = |x: f64, y: f64, a: f32, speed: (f32, f32), long: f32| self.spark(Sign::Dash(a), (g.0 + x * u, g.1 + y * u), speed, long * u as f32, 0.5);
        match i.how {
            // the lines of the menu it opens
            Some(How::Right) => (0..3).for_each(|k| dash(1.0, 0.35 + 0.34 * f64::from(k), 0.0, (0.0, 0.0), 0.42)),
            Some(How::Middle) => (0..6).for_each(|k| {
                let a = k as f32 * TAU / 6.0;
                dash(f64::from(a.cos()) * 0.8, f64::from(a.sin()) * 0.8, a, (a.cos() * u as f32 * 1.4, a.sin() * u as f32 * 1.4), 0.24);
            }),
            _ => {}
        }
    }

    /// It goes along with what it holds, and off its way at the edge of the screen.
    fn carry(&mut self, g: Point, i: &Input, dt: f32) {
        let Some(by) = self.carries else { return };
        let was = self.pos;
        self.pos = self.kept((g.0 + by.0, g.1 + by.1), i.screen);
        // the faster it goes, the more it swims
        let u = self.unit();
        let (dx, dy) = (((self.pos.0 - was.0) / u) as f32, ((was.1 - self.pos.1) / u) as f32);
        let gone = dx.hypot(dy);
        let speed = if i.calm { 0.0 } else { gone / dt.max(0.004) };
        self.rush = mix(self.rush, speed, 1.0 - (-dt * 14.0).exp());
        if gone > 0.01 {
            self.dir = (mix(self.dir.0, dx / gone, 0.3), mix(self.dir.1, dy / gone, 0.3));
        }
        let w = ((self.rush - 2.0) / 14.0).clamp(0.0, 1.0);
        self.tilt[0].to = (0.12 - self.dir.1 * 0.75) * w;
        self.tilt[1].to = -self.dir.0 * w;
        self.lift.to = 0.35 * w;
        self.pose = if w > 0.4 { Pose::Jet } else if w > 0.05 { Pose::Crawl } else { Pose::Sit };
        if self.far(g) > REACH * 0.98 || self.covers(g) {
            self.carries = None;
            self.rest_after_way();
        }
    }

    fn rest_after_way(&mut self) {
        self.rush = 0.0;
        self.pose = Pose::Sit;
        self.lift.to = 0.0;
        self.tilt[0].to = 0.0;
        self.tilt[1].to = 0.0;
    }

    /// What it does at this act.
    fn play(&mut self, dt: f32, i: &Input) {
        let age = self.t - self.since;
        let u = self.unit();
        let flies = self.flight.is_some();
        if let Some(g) = i.goal.filter(|_| matches!(self.act, Act::Aim | Act::Type | Act::Drag | Act::Wait)) {
            let first = self.arms.iter().position(|a| a.is_some()).unwrap_or_else(|| self.arm_to(g, None));
            // another side now: another arm
            let first = if !flies && self.aside(first, g) > 1.4 { self.arm_to(g, None) } else { first };
            self.arms = [None; ARMS];
            self.arms[first] = Some(g);
            if self.act == Act::Drag {
                let second = self.arm_to(g, Some(first));
                self.arms[second] = Some((g.0 + 0.45 * u, g.1 + 0.2 * u));
                if !flies && self.carries.is_none() {
                    self.carries = Some((self.pos.0 - g.0, self.pos.1 - g.1));
                }
            }
            if self.act == Act::Type {
                let second = self.arm_to(g, Some(first));
                // the two strike in turn
                let tap = |k: f32| (g.0 + k as f64 * 0.32 * u, g.1 - 0.35 * u * ((age * 21.0 + k * PI / 2.0).sin().max(0.0)) as f64);
                self.arms[first] = Some(tap(-1.0));
                self.arms[second] = Some(tap(1.0));
                if !flies && self.beats(age, 0.15) {
                    self.sounds.push(Sound::Tap);
                }
            }
            if !flies {
                self.yaw.to = (self.units(g).0 * 0.14).clamp(-0.6, 0.6);
                if self.carries.is_none() || self.act != Act::Drag {
                    self.pose = Pose::Sit;
                }
            }
        }
        if flies {
            // it starts when it has landed
            if matches!(self.act, Act::Listen | Act::Heard | Act::Missed | Act::Pause | Act::Halt | Act::Tell) {
                self.since = self.t;
            }
            return;
        }
        match self.act {
            Act::Listen | Act::Pause if self.cut && !i.calm && age < if self.act == Act::Listen { START } else { HALT } => self.start(age),
            Act::Halt if !i.calm && age < HALT => self.start(age),
            // it is awake, and now and then waves: “shall we go on?”
            Act::Halt => {
                self.pose = if (age - HALT) % 4.0 < 1.2 { Pose::Hail } else { Pose::Sit };
                self.lift.to = 0.0;
                self.mouth.to = 0.0;
            }
            // aloud its mouth goes with the words; else it toots once: there is something to read
            Act::Tell | Act::Wait if i.voice > 0.0 => {
                self.pose = if self.act == Act::Wait { Pose::Hail } else { Pose::Sit };
                self.mouth.to = 0.12 + 0.5 * ((age * 17.0).sin() * (age * 6.1).cos()).abs();
            }
            Act::Tell => self.toot(age),
            Act::Rest | Act::Aim | Act::Type | Act::Drag => {}
            Act::Work(files) => {
                self.pose = Pose::Juggle;
                self.tilt[1].to = (age * 9.4).sin() * 0.1;
                if self.beats(age, THROW / 3.0) {
                    self.sounds.push(Sound::Tap);
                    if !files {
                        let u = self.unit();
                        for k in 0..3 {
                            let a = TAU / 4.0 + (k as f32 - 1.0) * 0.7;
                            let at = (self.pos.0 + f64::from(a.cos()) * u * 2.0, self.pos.1 - u * (1.4 + f64::from(a.sin()) * 1.6));
                            self.spark(Sign::Dash(-a), at, (a.cos() * u as f32 * 1.4, -a.sin() * u as f32 * 1.4), u as f32 * 0.24, 0.3);
                        }
                    }
                }
            }
            Act::Think if age < PAUSE => self.pose = Pose::Sit,
            Act::Think => {
                self.think(i.calm);
                if self.beats(age - PAUSE, 0.52) && self.beat <= 3 {
                    self.sounds.push(Sound::Bloop);
                }
            }
            Act::Key => {
                // up with all arms, and down on the keys
                self.stamp = if age < STAMP { smooth(0.0, STAMP, age) } else { 0.0 };
                if age >= STAMP && self.beat == 0 {
                    self.beat = 1;
                    self.squash_v -= 4.0;
                    self.sounds.push(Sound::Stomp);
                    for side in [-1.0f64, 1.0] {
                        for k in 0..7 {
                            let a = 0.25 + k as f32 * 0.44;
                            let at = (self.pos.0 + side * 1.25 * u + a.cos() as f64 * 0.7 * u, self.pos.1 + 0.45 * u + a.sin() as f64 * 0.42 * u);
                            self.spark(Sign::Dash(a), at, (a.cos() * u as f32 * 1.4, a.sin() * u as f32), u as f32 * 0.26, 0.35);
                        }
                    }
                }
            }
            Act::Scroll(down) => {
                self.pose = Pose::Ball;
                self.ball.to = 1.0;
                self.follow = true;
                self.roll += if down { 12.0 } else { -12.0 } * dt;
                if self.beats(age, 0.1) {
                    self.sounds.push(Sound::Tick);
                }
            }
            Act::Wait => {
                self.pose = Pose::Hail;
                self.toot(age);
            }
            Act::Listen => {
                self.pose = Pose::Listen;
                self.lift.to = 0.0;
                self.mouth.to = 0.0;
                self.tilt[0].to = 0.16;
                self.squash.to = 1.0 + 0.16 * i.voice.clamp(0.0, 1.0);
            }
            Act::Heard => {
                // two nods
                self.pose = Pose::Listen;
                self.tilt[0].to = if age < 0.5 { 0.42 * (age * TAU / 0.25).sin().max(0.0) } else { 0.0 };
                if self.beat == 0 {
                    self.beat = 1;
                    self.sounds.push(Sound::Yes);
                }
            }
            Act::Missed => {
                self.pose = if age < 0.6 { Pose::Shrug } else { Pose::Sit };
                self.tilt[1].to = if age < 0.6 { 0.3 } else { 0.0 };
            }
            Act::Pause => {
                self.pose = Pose::Sleep;
                self.lift.to = 0.0;
                self.mouth.to = 0.0;
                self.lid.to = 1.0;
                self.squash.to = 0.8 + 0.035 * (age * 2.6).sin();
                if self.beats(age, 0.6) {
                    let u = u as f32;
                    let big = if self.beat % 2 == 0 { 0.62 } else { 0.5 };
                    self.spark(Sign::Sleep, (self.pos.0 + 0.7 * u as f64, self.pos.1 - 2.1 * u as f64), (0.35 * u, -0.9 * u), u * big, 1.5);
                }
            }
            Act::Praise if age < TOOTS => {
                self.pose = Pose::Joy;
                self.mouth.to = if age % 0.5 < 0.36 { 1.9 } else { 0.0 };
                if self.beats(age, 0.25) {
                    if self.beat % 2 == 1 {
                        self.squash_v += 3.4;
                        self.sounds.push(Sound::Toot);
                    } else {
                        self.burst(Sign::Heart, 1);
                    }
                }
            }
            Act::Praise => self.purr(age - TOOTS, 4),
            Act::Pet => self.purr(age, 0),
            Act::Done => {
                // a short nod: hearts are the answer to a kind word, and nobody has said one
                self.pose = Pose::Sit;
                self.lid.to = 0.0;
                self.yaw.to = 0.0;
                if self.beat == 0 {
                    self.beat = 1;
                    self.squash_v -= 2.2;
                    self.sounds.push(Sound::Done);
                }
            }
            Act::Error => {
                self.follow = age < 2.0;
                if age < 0.6 && !i.calm {
                    self.pose = Pose::Spin;
                    self.turn = smooth(0.0, 0.6, age) * 6.0 * PI;
                } else if age < 2.0 {
                    self.turn = 0.0;
                    if self.pose != Pose::Flop {
                        self.pose = Pose::Flop;
                        self.beat = 0;
                        self.squash_v -= 3.0;
                        self.sounds.push(Sound::Dizzy);
                    }
                    self.tilt[0].to = 0.25;
                    self.tilt[1].to = -1.5;
                    self.lid.to = 0.55;
                    self.mouth.to = 0.45;
                    if self.beats(age - 0.6, 0.3) {
                        self.burst(Sign::Star, 1);
                    }
                } else {
                    self.pose = if age < 2.35 { Pose::Stretch } else { Pose::Sit };
                    self.tilt[0].to = 0.0;
                    self.tilt[1].to = 0.0;
                    self.lid.to = 0.0;
                    self.mouth.to = 0.0;
                }
            }
        }
    }

    fn think(&mut self, calm: bool) {
        if self.mused.is_none_or(|from| self.t - from >= self.thought.lasts()) {
            let others = THOUGHTS.into_iter().chain(self.hat.is_some().then_some(Thought::Peel)).filter(|t| *t != self.thought).collect::<Vec<_>>();
            let next = others[(self.rnd() * others.len() as f32) as usize % others.len()];
            self.think_of(if calm { Thought::Wiggle } else { next });
        }
        let Some(muse) = self.muse() else { return };
        let b = muse.bearing();
        self.pose = Pose::Thinks(muse.thought);
        (self.tilt[0].to, self.tilt[1].to) = (b.lean[0], b.lean[1]);
        (self.yaw.to, self.lift.to) = (b.yaw, b.lift);
        (self.mouth.to, self.lid.to) = (b.mouth, b.lid);
    }

    /// A horn of its own, once: the person looks elsewhere.
    fn toot(&mut self, age: f32) {
        self.mouth.to = if age < 0.34 { 1.9 } else { 0.0 };
        if self.beat == 0 {
            self.beat = 1;
            self.squash_v += 2.2;
            self.sounds.push(Sound::Toot);
        }
    }

    /// Stroked: its eyes half closed, it rocks, with hearts over it and the air trembling at its
    /// sides. `from`: how many beats there were before.
    fn purr(&mut self, age: f32, from: u32) {
        self.pose = Pose::Joy;
        self.mouth.to = 0.0;
        self.lid.to = 0.72;
        self.yaw.to = (age * 13.0).sin() * 0.3;
        if !self.beats(age + from as f32 * 0.25, 0.25) {
            return;
        }
        if self.beat == from + 1 {
            self.sounds.push(Sound::Purr);
        }
        self.burst(Sign::Heart, 2);
        let u = self.unit();
        for side in [-1.0, 1.0] {
            for k in [0.0, 1.0] {
                // three short lines make a bow
                for (x, y, a) in [(0.0, -0.98, 1.3), (0.045, -0.7, TAU / 4.0), (0.0, -0.42, TAU / 2.0 - 1.3)] {
                    let at = (self.pos.0 + side * u * (2.5 + 0.32 * k + x), self.pos.1 + u * y);
                    self.spark(Sign::Dash(if side > 0.0 { a } else { TAU / 2.0 - a }), at, (side as f32 * u as f32 * 0.25, 0.0), u as f32 * 0.24, 0.34);
                }
            }
        }
    }

    /// It hops up with its arms in the air: it was in the middle of something.
    fn start(&mut self, age: f32) {
        self.pose = Pose::Start;
        self.lift.to = if age < 0.12 { 0.55 } else { 0.0 };
        self.mouth.to = 0.55;
        if self.beat == 0 {
            self.beat = 1;
            self.squash_v += 3.0;
            self.sounds.push(Sound::Oh);
            let u = self.unit();
            for k in 0..5 {
                let a = -PI / 2.0 + (k as f32 - 2.0) * 0.42;
                let at = (self.pos.0 + a.cos() as f64 * 1.9 * u, self.pos.1 - 1.3 * u + a.sin() as f64 * 1.9 * u);
                self.spark(Sign::Dash(a), at, (a.cos() * u as f32 * 1.6, a.sin() * u as f32 * 1.6), u as f32 * 0.3, 0.4);
            }
        }
    }

    /// One moment of the flight.
    fn go(&mut self, s: (f64, f64, f64, f64)) {
        let Some(f) = &self.flight else { return };
        let k = ((self.t - f.since) / f.time).min(1.0);
        let (now, next) = (flight::place(f.from, f.to, k as f64), flight::place(f.from, f.to, (k + 0.02).min(1.0) as f64));
        let (dx, dy) = ((next.0 - now.0) as f32, (now.1 - next.1) as f32);
        let l = dx.hypot(dy);
        let (far, to) = (f.far, f.to);
        // the arc of the way must not take it off the screen
        self.pos = self.kept(now, s);
        if l > 0.2 {
            self.dir = (mix(self.dir.0, dx / l, 0.3), mix(self.dir.1, dy / l, 0.3));
        }
        if far {
            let w = (PI * k).sin();
            self.tilt[0].to = (0.12 - self.dir.1 * 0.75) * w;
            self.tilt[1].to = -self.dir.0 * w;
            self.yaw.to = (self.dir.0 * 0.7).clamp(-0.7, 0.7) * w;
        } else {
            self.yaw.to = self.dir.0 * 0.4;
        }
        if k > 0.8 {
            self.lift.to = 0.0;
        }
        if k >= 1.0 {
            self.pos = to;
            self.flight = None;
            self.pose = Pose::Sit;
            self.tilt[0].to = 0.0;
            self.tilt[1].to = 0.0;
            self.yaw.to = 0.0;
            if far {
                self.squash_v -= 3.2;
                self.sounds.push(Sound::Land);
            }
        }
    }

    /// Everything eases to where it should be.
    fn settle(&mut self, dt: f32, was: Point, i: &Input) {
        let e = |k: f32| 1.0 - (-dt * k).exp();
        self.tilt[0].step(e(16.0));
        self.tilt[1].step(e(16.0));
        self.yaw.step(e(12.0));
        self.lift.step(e(13.0));
        self.ball.step(e(34.0));
        self.mouth.step(e(30.0));
        self.squash_v += ((self.squash.to - self.squash.now) * 320.0 - self.squash_v * 17.0) * dt;
        self.squash.now = (self.squash.now + self.squash_v * dt).clamp(0.62, 1.35);
        self.blink -= dt;
        if self.blink < -0.13 {
            self.blink = 1.8 + 3.0 * self.rnd();
        }
        let shut = self.snowed.is_some_and(|(age, _)| snow::shake(age) > 0.05);
        let lid = if self.blink < 0.0 || shut { 1.0 } else { self.lid.to };
        self.lid.now += (lid - self.lid.now) * e(38.0);
        let at = match (i.goal, &self.flight) {
            (Some(g), _) => self.units(g),
            (None, Some(_)) => (self.dir.0 * 4.0, self.dir.1 * 3.0),
            // at the person
            _ if matches!(self.act, Act::Listen | Act::Heard | Act::Missed | Act::Halt | Act::Tell) => (0.0, 0.8),
            _ if self.act == Act::Think && self.mused.is_some() => self.muse().map_or((0.0, 0.0), |m| m.bearing().gaze),
            _ => ((self.t * 0.7).sin() * 0.8, -0.6),
        };
        self.look[0].to = (at.0 * 0.13).clamp(-0.55, 0.55) - self.yaw.now * 0.5;
        self.look[1].to = (at.1 * 0.12).clamp(-0.4, 0.45) + 0.12;
        self.look[0].step(e(14.0));
        self.look[1].step(e(14.0));

        let m = self.turned();
        let u = self.unit();
        let gone = (((self.pos.0 - was.0) / u) as f32, ((self.pos.1 - was.1) / u) as f32);
        for a in 0..ARMS {
            let holds = self.arms[a].is_some();
            let quick = match self.pose {
                // it sets out softly and is there in time
                _ if holds => 38.0 + (2500.0 * (self.t - self.reached).powi(2)).min(200.0),
                Pose::Jet => 22.0,
                Pose::Ball => 26.0,
                Pose::Spin => 60.0,
                _ => 20.0,
            };
            for j in 0..JOINTS {
                let s = j as f32 / (JOINTS - 1) as f32;
                let to = self.joint(a, s, &m);
                let p = &mut self.joints[a][j];
                if holds {
                    // what it holds stays on the screen while the body goes
                    p[0] -= gone.0 * s;
                    p[1] += gone.1 * s * CAM.0;
                    p[2] -= gone.1 * s * CAM.1;
                } else if self.pose != Pose::Jet {
                    p[0] -= gone.0 * s * 0.45;
                    p[1] += gone.1 * s * 0.3;
                }
                let k = 1.0 - (-dt * quick * (1.25 - 0.5 * s)).exp();
                for c in 0..3 {
                    p[c] = mix(p[c], to[c], k);
                }
            }
            let long: f32 = self.joints[a].windows(2).map(|w| (0..3).map(|c| (w[1][c] - w[0][c]).powi(2)).sum::<f32>().sqrt()).sum();
            // a stretched arm is thinner
            let thin = (2.6 / long.max(2.1)).clamp(0.55, 1.1);
            let t = &mut self.thick[a];
            t[0] = mix(t[0], if self.pose == Pose::Jet { 0.24 } else { 0.31 } * thin, e(20.0));
            t[1] = mix(t[1], if self.pose == Pose::Ball { 0.16 } else { 0.105 * thin.max(0.85) }, e(20.0));
            t[2] = mix(t[2], f32::from(u8::from(holds)), e(18.0));
            t[3] = long;
        }
        self.wear(dt, gone);
        self.weather(dt, i);
    }

    fn weather(&mut self, dt: f32, i: &Input) {
        match (i.snow.filter(|age| self.hat.is_some() && !i.calm && *age < snow::LASTS), self.snowed) {
            (Some(age), was) => (self.snowed, self.clears) = (Some((age, was.map_or(self.pos, |w| w.1))), 1.0),
            (None, Some((age, at))) => {
                self.clears -= dt * 3.0;
                self.snowed = (self.clears > 0.0).then_some((age + dt, at));
            }
            _ => {}
        }
    }

    fn shakes(&self) -> (f32, f32) {
        self.snowed.map_or((0.0, 0.0), |(t, _)| {
            let much = snow::shake(t) * self.clears;
            (0.62 * much * (t * 38.0).sin(), 0.16 * much * (t * 38.0 + 1.1).sin())
        })
    }

    pub fn snow(&self) -> Option<(Snow, Point)> {
        self.snowed.map(|(age, at)| (Snow { age, shown: self.clears * snow::fades(age) }, at))
    }

    pub fn white(&self) -> f32 {
        self.snowed.map_or(0.0, |(age, _)| snow::white(age) * self.clears)
    }

    fn wear(&mut self, dt: f32, gone: (f32, f32)) {
        let Some(mut hat) = self.hat.take() else { return };
        let (shake, rock) = self.shakes();
        let m = lean(self.tilt[0].now, self.tilt[1].now + rock, self.yaw.now + self.turn + shake);
        let (s, w) = (self.squash.now, self.squash.now.sqrt());
        let y = (mix(1.16, 0.45, self.ball.now) + 0.5) * s - 0.5;
        let d = mul(&m, [0.0, y, 0.0]);
        let head = Head {
            up: mul(&m, [0.0, 1.0, 0.0]),
            right: mul(&m, [1.0, 0.0, 0.0]),
            front: mul(&m, [0.0, 0.0, 1.0]),
            middle: [d[0], d[1] + PIVOT + self.lift.now, d[2]],
            wide: 1.0 / w,
            gone: [gone.0, -gone.1 * CAM.0, gone.1 * CAM.1],
        };
        let thought = self.muse().filter(|_| self.act == Act::Think && self.flight.is_none()).map(|m| (m.thought, m.age));
        hat.step(dt, thought, &head);
        self.hat = Some(hat);
    }

    /// Where the place `s` (0 at the body, 1 at the tip) of an arm should be.
    fn joint(&self, arm: usize, s: f32, m: &M3) -> V3 {
        let a0 = angle(arm);
        let (t, n, up) = (self.t, arm as f32, self.lift.now);
        if let Some(g) = self.arms[arm] {
            let p = self.units(g);
            let b = (a0.sin() * 0.35, 0.5 + up);
            // on the way it points there; when it is near it holds on
            let k = (REACH / (p.0 - b.0).hypot(p.1 - b.1).max(0.01)).min(1.0);
            let p = (mix(b.0, p.0, k), mix(b.1, p.1, k));
            let l = (p.0 - b.0).hypot(p.1 - b.1).max(0.01);
            let arc = (l * 0.05).min(0.3) * (PI * s).sin();
            // behind the head when it reaches over it
            let d = if p.1 > 1.5 { mix(0.0, -0.7, (s * 3.0).min(1.0)) } else { mix(0.35, 1.25, (s * 2.5).min(1.0)) };
            return plane(mix(b.0, p.0, s) - (p.1 - b.1) / l * arc, mix(b.1, p.1, s) + (p.0 - b.0) / l * arc, d);
        }
        if self.pose == Pose::Jet {
            let (dx, dy) = self.dir;
            let o = mul(m, [0.0, -0.42, 0.0]);
            let y = o[1] * CAM.0 - o[2] * CAM.1 + (PIVOT + up) * CAM.0;
            let q = (n - 3.5) / 3.5;
            let wide = (0.26 + 0.5 * s) * q + (t * 17.0 - s * 5.0 + n * 1.3).sin() * 0.09 * s;
            let l = 0.1 + 2.35 * s * (1.0 - 0.12 * q.abs());
            return plane(o[0] - dx * l - dy * wide, y - dy * l + dx * wide, 0.1 + (n * 2.4).cos() * 0.3);
        }
        let muse = self.muse().filter(|m| self.pose == Pose::Thinks(m.thought));
        if let Some([x, y, d]) = muse.and_then(|m| m.led(arm, s)) {
            return plane(x, y + up * 0.9 * CAM.0, d);
        }
        let place = |v: V3, turned: bool| {
            let z = if turned { mul(m, v) } else { v };
            [z[0], z[1] + PIVOT + up * 0.9, z[2]]
        };
        if self.pose == Pose::Ball {
            let p = 0.35 + 2.05 * s;
            return place([a0.sin() * p.sin(), 0.45 - p.cos(), a0.cos() * p.sin()], true);
        }
        // how long, how curled, how high it lies, how much it sways
        let (long, mut curl, lay, sway) = match self.pose {
            Pose::Crawl => (1.0, 0.6, 0.14, 0.32),
            Pose::Sleep => (1.02, 0.12, 0.14, 0.02),
            Pose::Stretch => (1.45, 0.0, 0.1, 0.015),
            Pose::Spin => (1.2, 0.1, 0.4, 0.07),
            Pose::Flop => (1.12, 0.25, 0.35, 0.12),
            Pose::Joy => (1.0, 1.05, 0.14, 0.12),
            _ => (1.0, 0.6, 0.14, 0.07),
        };
        // the two in front must not hide the face
        let front = arm == 0 || arm == ARMS - 1;
        if front {
            curl *= 0.6;
        }
        let slow = t * 1.7 + n * 1.9;
        let beat = match self.pose {
            Pose::Crawl => t * 13.0 + n * 2.4,
            Pose::Joy => t * 20.0 + n,
            _ => slow,
        };
        let mut a = a0 + (beat - s * 1.6).sin() * sway * s;
        let tip = ((s - 0.52) / 0.48).clamp(0.0, 1.0);
        let mut r = 0.36 + 1.78 * long * (s - 0.2 * s.powi(4) * if curl > 0.3 { 1.0 } else { 0.2 });
        let mut y = 0.3 * (1.0 - s).powi(2) + lay + curl * (0.85 + 0.25 * (slow * 0.8).sin()) * tip * tip;
        match self.pose {
            Pose::Crawl => y += (t * 13.0 + n * 2.4).sin().max(0.0) * 0.35 * s,
            Pose::Thinks(Thought::Wiggle) => y += (t * 3.4 + n * 2.355).sin().max(0.0).powi(2) * 1.25 * s * s,
            // one arm up, waving to the person
            Pose::Hail if arm == 5 => {
                y += 2.5 * s;
                r *= 1.0 - 0.45 * s;
                a += (t * 7.0).sin() * 0.5 * s * s;
            }
            // the ones at the sides
            Pose::Start if !front => {
                y += 2.3 * s;
                r *= 1.0 - 0.1 * s;
                a += (t * 26.0 + n).sin() * 0.08 * s;
            }
            Pose::Juggle if arm == 2 || arm == 5 => {
                y += (1.75 + 0.55 * (t * TAU / THROW * 1.5 + if arm == 2 { 0.0 } else { TAU / 2.0 }).sin()) * s;
                r *= 1.0 - 0.1 * s;
            }
            Pose::Shrug if arm == 2 || arm == 5 => {
                y += 1.3 * s;
                r *= 1.0 + 0.15 * s;
            }
            // an arm at the side of the head, like a hand behind an ear
            Pose::Listen if arm == 2 => {
                y += 2.7 * s;
                r *= 1.0 - 0.12 * s;
                a += (t * 2.2).sin() * 0.06 * s;
            }
            _ => {}
        }
        y += muse.map_or(0.0, |m| m.raised(arm, s));
        y += self.stamp * s * if front { 0.8 } else { 1.7 };
        r -= self.stamp * s * 0.25;
        place([a.sin() * r, y - PIVOT, a.cos() * r], self.follow)
    }
}

#[cfg(test)]
mod tests {
    use super::super::think::LASTS;
    use super::*;

    const SCREEN: (f64, f64, f64, f64) = (0.0, 25.0, 1440.0, 900.0);

    fn told(act: Act, goal: Option<Point>, presses: u32) -> Input {
        Input { act, goal, near: None, nth: 0, side: act == Act::Drag, presses, how: None, screen: SCREEN, voice: 0.0, calm: false, snow: None }
    }

    fn run(o: &mut Octopus, i: &Input, s: f32) {
        for _ in 0..(s * 60.0).round() as usize {
            o.step(1.0 / 60.0, i);
        }
    }

    #[test]
    fn an_arm_is_on_the_place_when_the_pointer_is() {
        for g in [(700.0, 300.0), (200.0, 700.0), (1430.0, 30.0), (3.0, 895.0), (3.0, 28.0), (1436.0, 896.0), (720.0, 28.0), (720.0, 897.0)] {
            let mut o = Octopus::new((800.0, 500.0), 92.0);
            run(&mut o, &told(Act::Think, None, 0), 1.0);
            let time = flight::swift((800.0, 500.0), g).as_secs_f32();
            let i = told(Act::Aim, Some(g), 0);
            run(&mut o, &i, time + 0.02);
            assert!(o.miss(g) < 6.0, "{:?}: {:.1} pt off when the press comes", g, o.miss(g));
            run(&mut o, &i, 0.2);
            assert!(o.miss(g) < 1.0, "{:?}: {:.1} pt off after it", g, o.miss(g));
            assert!(!o.covers(g), "{:?} is hidden", g);
        }
    }

    #[test]
    fn it_stays_on_the_screen_and_every_number_is_one() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        let acts = [Act::Think, Act::Listen, Act::Aim, Act::Listen, Act::Heard, Act::Missed, Act::Type, Act::Key, Act::Scroll(true), Act::Scroll(false), Act::Drag, Act::Wait, Act::Pause, Act::Halt, Act::Tell, Act::Done, Act::Praise, Act::Pet, Act::Work(true), Act::Work(false), Act::Error, Act::Rest];
        for n in 0..90u32 {
            let g = (f64::from(o.seed % 1440), 25.0 + f64::from(o.seed / 1440 % 875));
            o.rnd();
            let i = told(acts[n as usize % acts.len()], (n % 3 != 0).then_some(g), n / 2);
            for _ in 0..40 {
                o.step(1.0 / 60.0, &i);
                assert!(o.joints.iter().flatten().flatten().all(|v| v.is_finite() && v.abs() < 200.0), "{:?}", i);
                let u = o.unit();
                assert!(o.pos.0 >= SCREEN.0 + 2.0 * u && o.pos.0 <= SCREEN.2 - 2.0 * u && o.pos.1 <= SCREEN.3 - 1.2 * u && o.pos.1 >= SCREEN.1 + 2.8 * u, "{:?} at {:?}", i, o.pos);
            }
            assert!(o.sparks.len() <= 48);
        }
    }

    #[test]
    fn it_carries_what_it_holds() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        run(&mut o, &told(Act::Drag, Some((300.0, 300.0)), 1), 0.5);
        for k in 0..60 {
            let g = (300.0 + 17.0 * f64::from(k), 300.0 + 5.0 * f64::from(k));
            o.step(1.0 / 60.0, &told(Act::Drag, Some(g), 1));
            if k % 10 == 9 {
                assert!(o.flies() || o.miss(g) < 8.0, "{:.1} pt behind at {:?}", o.miss(g), g);
            }
        }
        let end = (1303.0, 595.0);
        run(&mut o, &told(Act::Drag, Some(end), 1), 0.4);
        assert!(o.miss(end) < 1.0 && !o.covers(end));
    }

    #[test]
    fn it_carries_from_the_side_and_marks_where_it_puts_it_down() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        let (from, to) = ((400.0, 400.0), (400.0, 560.0));
        run(&mut o, &Input { side: true, ..told(Act::Aim, Some(from), 0) }, 0.3);
        assert!(o.pos.0 < from.0 && !o.covers(from), "the name of the row is not hidden");
        run(&mut o, &told(Act::Drag, Some(from), 1), 0.3);
        for k in 0..=12 {
            o.step(1.0 / 60.0, &told(Act::Drag, Some((400.0, 400.0 + 160.0 * f64::from(k) / 12.0)), 1));
        }
        assert!(o.pose == Pose::Jet && o.miss(to) < 1.0, "it swims with it: {:?}, {:.1} pt off", o.pose, o.miss(to));
        run(&mut o, &told(Act::Drag, Some(to), 1), 0.6);
        assert!(o.pose == Pose::Sit && o.sparks.is_empty());
        o.step(1.0 / 60.0, &told(Act::Think, None, 1));
        assert!(o.sparks.iter().any(|s| s.sign == Sign::Ring && s.at == to));
    }

    #[test]
    fn each_click_has_its_look() {
        let clicks = |how| {
            let mut o = Octopus::new((800.0, 500.0), 92.0);
            let mut i = told(Act::Aim, Some((870.0, 520.0)), 0);
            run(&mut o, &i, 0.4);
            (i.presses, i.how) = (1, how);
            run(&mut o, &i, 0.25);
            let of = |ring: bool| o.sparks.iter().filter(|s| (s.sign == Sign::Ring) == ring).count();
            (of(true), of(false))
        };
        assert_eq!([None, Some(How::Double), Some(How::Right), Some(How::Middle)].map(clicks), [(1, 0), (2, 0), (1, 3), (1, 6)]);
    }

    #[test]
    fn what_is_near_is_reached_without_leaving() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        run(&mut o, &told(Act::Aim, Some((870.0, 520.0)), 0), 0.5);
        assert_eq!(o.pos, (800.0, 500.0));
        assert!(o.miss((870.0, 520.0)) < 1.0);
        assert!(!o.sounds.contains(&Sound::Jet));
    }

    #[test]
    fn a_press_is_heard_and_seen_once() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        let g = Some((870.0, 520.0));
        run(&mut o, &told(Act::Aim, g, 0), 0.4);
        run(&mut o, &told(Act::Aim, g, 1), 0.1);
        assert_eq!(o.sounds.iter().filter(|s| **s == Sound::Click).count(), 1);
        assert_eq!(o.sparks.iter().filter(|s| s.sign == Sign::Ring).count(), 1);
    }

    #[test]
    fn spoken_to_at_work_it_starts_and_then_listens() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        run(&mut o, &told(Act::Listen, None, 0), 0.1);
        assert!(o.pose == Pose::Listen && o.sounds.is_empty(), "it was called, not cut short");
        run(&mut o, &told(Act::Think, None, 0), 0.3);
        run(&mut o, &told(Act::Listen, None, 0), 0.1);
        assert!(o.pose == Pose::Start && o.sounds.contains(&Sound::Oh));
        run(&mut o, &told(Act::Listen, None, 0), 0.6);
        assert!(o.pose == Pose::Listen && o.pos == (800.0, 500.0) && o.lift.now < 0.05);
        // it was on its way
        run(&mut o, &told(Act::Aim, Some((100.0, 100.0)), 0), 0.05);
        o.sounds.clear();
        run(&mut o, &told(Act::Listen, None, 0), 0.8);
        assert!(o.sounds.contains(&Sound::Oh) && o.flight.is_none());
        run(&mut o, &told(Act::Pause, None, 0), 0.4);
        assert_eq!(o.pose, Pose::Start);
        run(&mut o, &told(Act::Pause, None, 0), 1.0);
        assert_eq!(o.pose, Pose::Sleep);
    }

    #[test]
    fn stopped_it_stays_awake_and_sleeps_when_sent_away() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        run(&mut o, &told(Act::Halt, None, 0), 0.4);
        assert!(o.pose == Pose::Start && o.sounds.contains(&Sound::Oh));
        run(&mut o, &told(Act::Halt, None, 0), 0.8);
        assert_eq!(o.pose, Pose::Hail);
        run(&mut o, &told(Act::Halt, None, 0), 2.0);
        assert!(o.pose == Pose::Sit && o.lid.to == 0.0 && o.pos == (800.0, 500.0));
        o.sounds.clear();
        run(&mut o, &told(Act::Listen, None, 0), 0.1);
        assert!(o.pose == Pose::Listen && o.sounds.is_empty(), "it waited for the words: nothing to start at");
        run(&mut o, &told(Act::Halt, None, 0), 1.0);
        run(&mut o, &told(Act::Pause, None, 0), 0.1);
        assert_eq!(o.pose, Pose::Sleep);
    }

    #[test]
    fn asking_about_a_button_it_points_at_it() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        let g = (300.0, 200.0);
        run(&mut o, &told(Act::Wait, Some(g), 0), 1.0);
        assert!(o.miss(g) < 1.0 && !o.covers(g) && o.pos == o.seat(), "{}", o.miss(g));
    }

    #[test]
    fn it_does_not_think_the_same_way_twice_in_a_row() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        let mut seen = Vec::new();
        for n in 0..40 {
            run(&mut o, &told(Act::Think, None, 0), 1.0);
            seen.push(o.thought);
            assert!(o.look().busy.is_some());
            run(&mut o, &told(if n % 2 == 0 { Act::Rest } else { Act::Key }, None, 0), 0.1);
            assert!(o.look().busy.is_none());
        }
        assert!(seen.windows(2).all(|w| w[0] != w[1]));
        assert!(THOUGHTS.iter().all(|t| seen.contains(t)), "{:?}", seen);
    }

    #[test]
    fn a_long_thought_changes_and_leaves_nothing_behind() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        run(&mut o, &told(Act::Think, None, 0), 1.0);
        let first = o.thought;
        run(&mut o, &told(Act::Think, None, 0), LASTS);
        assert!(o.thought != first && o.pos == (800.0, 500.0));
        for thought in THOUGHTS {
            run(&mut o, &told(Act::Think, None, 0), 0.7);
            o.think_of(thought);
            run(&mut o, &told(Act::Think, None, 0), 1.5);
            assert_eq!(o.pose, Pose::Thinks(thought));
            run(&mut o, &told(Act::Rest, None, 0), 0.8);
            assert!(o.pose == Pose::Sit && o.lift.now.abs() < 0.01 && o.mouth.now < 0.01 && o.tilt.iter().all(|t| t.now.abs() < 0.01), "{:?}", thought);
        }
    }

    #[test]
    fn only_with_the_hat_on_it_peels_an_orange() {
        let peels = |hat: bool| {
            let mut o = Octopus::new((800.0, 500.0), 92.0);
            o.hat = hat.then(Hat::new);
            (0..40).any(|_| {
                run(&mut o, &told(Act::Think, None, 0), 1.0);
                run(&mut o, &told(Act::Rest, None, 0), 0.1);
                o.thought == Thought::Peel
            })
        };
        assert!(peels(true) && !peels(false));
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        o.hat = Some(Hat::new());
        run(&mut o, &told(Act::Think, None, 0), 0.7);
        o.think_of(Thought::Peel);
        run(&mut o, &told(Act::Think, None, 0), 8.0);
        assert_eq!(o.thought, Thought::Peel);
        run(&mut o, &told(Act::Think, None, 0), 1.0);
        assert!(o.thought != Thought::Peel);
        run(&mut o, &told(Act::Rest, None, 0), 0.8);
        assert!(o.look().busy.is_none() && o.mouth.now < 0.01);
    }

    #[test]
    fn the_hat_stays_on_the_head() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        o.hat = Some(Hat::new());
        for (n, act) in [Act::Think, Act::Aim, Act::Type, Act::Scroll(true), Act::Key, Act::Drag, Act::Done, Act::Error, Act::Pause, Act::Praise].into_iter().enumerate() {
            let goal = matches!(act, Act::Aim | Act::Type | Act::Drag).then_some((200.0 + n as f64 * 90.0, 300.0));
            for _ in 0..90 {
                o.step(1.0 / 60.0, &told(act, goal, 0));
                let hat = o.hat.unwrap();
                let links = hat.drawn();
                assert!(links.iter().flatten().all(|v| v.is_finite()), "{act:?}");
                assert!(links.windows(2).all(|w| (0..3).map(|k| (w[0][k] - w[1][k]).powi(2)).sum::<f32>().sqrt() < 0.6), "{act:?}: it is torn");
                assert!((0..3).map(|k| (links[0][k] - hat.brim[k]).powi(2)).sum::<f32>().sqrt() < 0.3, "{act:?}: it flew off");
            }
        }
    }

    #[test]
    fn it_snows_on_the_hat_and_a_new_task_ends_it() {
        let snowy = |o: &mut Octopus, act, from: f32, to: f32, calm| {
            for n in (from * 60.0) as usize..(to * 60.0) as usize {
                o.step(1.0 / 60.0, &Input { snow: Some(n as f32 / 60.0), calm, ..told(act, None, 0) });
            }
        };
        let new = |hat: bool| {
            let mut o = Octopus::new((800.0, 500.0), 92.0);
            o.hat = hat.then(Hat::new);
            o
        };
        for (hat, calm) in [(false, false), (true, true)] {
            let mut o = new(hat);
            snowy(&mut o, Act::Done, 0.0, 3.0, calm);
            assert!(o.snow().is_none() && o.white() == 0.0);
        }
        let mut o = new(true);
        snowy(&mut o, Act::Done, 0.0, 3.0, false);
        assert!(o.snow().is_some() && o.white() > 0.5);
        let mut other = new(true);
        snowy(&mut other, Act::Tell, 3.0, 3.1, false);
        assert!((other.white() - o.white()).abs() < 0.05, "the one that tells goes on with it");
        run(&mut o, &told(Act::Aim, Some((870.0, 520.0)), 0), 0.4);
        assert!(o.snow().is_none() && o.white() == 0.0);
        snowy(&mut other, Act::Tell, 3.1, snow::LASTS + 0.1, false);
        run(&mut other, &told(Act::Rest, None, 0), 0.4);
        assert!(other.snow().is_none());
    }

    #[test]
    fn with_less_motion_it_thinks_in_the_plain_way() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        for _ in 0..10 {
            run(&mut o, &Input { calm: true, ..told(Act::Think, None, 0) }, 2.0);
            assert_eq!(o.thought, Thought::Wiggle);
        }
    }

    #[test]
    fn less_motion_means_no_flight() {
        let mut o = Octopus::new((200.0, 500.0), 92.0);
        o.step(1.0 / 60.0, &Input { calm: true, ..told(Act::Aim, Some((1200.0, 300.0)), 0) });
        assert!(o.flight.is_none() && o.pos.0 > 1000.0);
    }

    #[test]
    fn it_stays_in_sight_of_a_place_and_not_on_it() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        let i = Input { near: Some((870.0, 520.0)), ..told(Act::Think, None, 0) };
        run(&mut o, &i, 0.5);
        assert_eq!(o.pos, (800.0, 500.0), "near enough");
        for p in [(200.0, 200.0), o.pos] {
            run(&mut o, &Input { near: Some(p), ..i }, 1.0);
            assert!(!o.covers(p) && o.far(p) < REACH, "{:?} from {:?}", p, o.pos);
        }
    }

    #[test]
    fn everything_it_draws_fits_its_window() {
        let mut o = Octopus::new((800.0, 500.0), 92.0);
        for n in 0..60u32 {
            let g = (f64::from(o.seed % 1440), 25.0 + f64::from(o.seed / 1440 % 875));
            o.rnd();
            let i = told([Act::Aim, Act::Type, Act::Done, Act::Error, Act::Key][n as usize % 5], Some(g), n);
            for _ in 0..30 {
                o.step(1.0 / 60.0, &i);
                for j in o.joints.iter().flatten() {
                    let p = o.on_screen(*j);
                    let (x, y) = ((p.0 - o.pos.0).abs(), (p.1 - o.pos.1).abs());
                    assert!(x < ROOM * o.unit() && y < ROOM * o.unit(), "{} {}", x / o.unit(), y / o.unit());
                }
            }
        }
    }

    /// While text is typed the place creeps to the right.
    #[test]
    fn it_goes_along_with_the_text() {
        let mut o = Octopus::new((300.0, 500.0), 92.0);
        for k in 0..240 {
            let g = (320.0 + k as f64 * 3.0, 400.0);
            o.step(1.0 / 60.0, &told(Act::Type, Some(g), 0));
            assert!(k < 60 || !o.crowds(g), "it sits on the text at {}", k);
            assert!(k < 30 || o.miss(g) < 45.0, "{} at {}", o.miss(g), k);
        }
    }
}
