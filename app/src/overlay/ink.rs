//! Drawing on the screen: rings, arrows, lines and handwritten words over what the person is
//! looking at, when they ask to be shown something. The drawing touches nothing: clicks go
//! through it, and the engine's frames never have it.
//!
//! `lay` decides where everything goes: the words where the picture is empty, near what they
//! are about. `Canvas` paints a piece of it stroke by stroke, as a pen would. `Easel` keeps the
//! windows (`Pane`, one for each piece) in step with the sheet that the engine put up
//! (`put_up`, `wipe`); `follow` moves them with the page.

use super::letters::{self, chance, Line, P};
use crate::engine::Rect;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Circle,
    Box,
    Underline,
    Highlight,
    Cross,
    Check,
    Arrow,
    /// One smooth line through points.
    Line,
    Write,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ink {
    #[default]
    Green,
    Red,
    Orange,
    Yellow,
    Blue,
    Purple,
    Black,
    White,
}

impl Ink {
    fn rgb(self) -> [u8; 3] {
        match self {
            Ink::Green => [0x0B, 0x9A, 0x4A],
            Ink::Red => [0xE0, 0x2B, 0x2B],
            Ink::Orange => [0xEE, 0x74, 0x00],
            Ink::Yellow => [0xFF, 0xD0, 0x1F],
            Ink::Blue => [0x1E, 0x66, 0xE8],
            Ink::Purple => [0x8A, 0x3F, 0xE0],
            Ink::Black => [0x1C, 0x1C, 0x1E],
            Ink::White => [0xFF, 0xFF, 0xFF],
        }
    }

    /// The same colour for a dark page.
    fn on_dark(self) -> [u8; 3] {
        match self {
            Ink::Green => [0x3D, 0xDC, 0x84],
            Ink::Red => [0xFF, 0x6B, 0x62],
            Ink::Orange => [0xFF, 0xA0, 0x3C],
            Ink::Blue => [0x6A, 0xA8, 0xFF],
            Ink::Purple => [0xC0, 0x92, 0xFF],
            Ink::Black => [0xF2, 0xF2, 0xF4],
            Ink::Yellow | Ink::White => self.rgb(),
        }
    }
}

/// One thing to draw. `at`: the box of what it is about, `[x0, y0, x1, y1]`; for `Line` the
/// points one after another; for `Write` the upper left corner. The engine takes it in the
/// pixels of a frame and turns it into points of the desktop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub kind: Kind,
    pub at: Vec<f64>,
    /// Where an arrow begins, when that matters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default)]
    pub color: Ink,
}

impl Mark {
    /// What it is about: the box, or the box around its points.
    pub fn area(&self) -> Option<Rect> {
        let pairs: Vec<P2> = self.at.as_chunks::<2>().0.iter().map(|p| (p[0], p[1])).collect();
        let first = *pairs.first()?;
        let mut r = Rect::new(first.0, first.1, first.0, first.1);
        for (x, y) in pairs {
            r = Rect::new(r.x0.min(x), r.y0.min(y), r.x1.max(x), r.y1.max(y));
        }
        Some(r)
    }

    /// The part of it on the display; None: it is not there at all.
    pub fn within(&self, display: &Rect) -> Option<Mark> {
        self.area().filter(|a| a.intersects(display))?;
        let on = |p: P2| [p.0.clamp(display.x0, display.x1), p.1.clamp(display.y0, display.y1)];
        let at = self.at.as_chunks::<2>().0.iter().flat_map(|p| on((p[0], p[1]))).collect();
        Some(Mark { at, from: self.from.map(|p| on((p[0], p[1]))), ..self.clone() })
    }

    /// Has it the numbers it needs?
    pub fn whole(&self) -> bool {
        let numbers = self.at.iter().chain(self.from.iter().flatten()).all(|n| n.is_finite());
        numbers
            && match self.kind {
                Kind::Line => self.at.len() >= 4 && self.at.len() % 2 == 0,
                Kind::Write => self.at.len() == 2 && !self.text.trim().is_empty(),
                _ => self.at.len() == 4,
            }
    }
}

type P2 = (f64, f64);

/// As many as a person can take in at once.
pub const MOST: usize = 12;

// ---------------------------------------------------------------- where it goes

/// Where the picture has something to read, so that the words are not put over it.
pub struct Busy {
    w: usize,
    h: usize,
    /// How many edges there are above and to the left of a pixel.
    sum: Vec<u32>,
    /// The light of the pixels above and to the left.
    light: Vec<u32>,
    /// The frame's display in points.
    display: Rect,
    /// Fields and buttons: an empty field looks like free room, but words in it seem to be its own.
    fields: Vec<Rect>,
}

impl Busy {
    pub fn new(img: &image::RgbImage, display: Rect) -> Busy {
        let (w, h) = (img.width() as usize, img.height() as usize);
        let px = img.as_raw();
        let luma = |x: usize, y: usize| {
            let i = (y * w + x) * 3;
            (px[i] as i32 * 77 + px[i + 1] as i32 * 151 + px[i + 2] as i32 * 28) >> 8
        };
        let mut sum = vec![0u32; (w + 1) * (h + 1)];
        let mut light = sum.clone();
        for y in 0..h {
            let (mut row, mut lights) = (0, 0);
            for x in 0..w {
                let l = luma(x, y);
                let edge = x + 1 < w && (luma(x + 1, y) - l).abs() > 9 || y + 1 < h && (luma(x, y + 1) - l).abs() > 9;
                row += u32::from(edge);
                lights += l as u32;
                sum[(y + 1) * (w + 1) + x + 1] = sum[y * (w + 1) + x + 1] + row;
                light[(y + 1) * (w + 1) + x + 1] = light[y * (w + 1) + x + 1] + lights;
            }
        }
        Busy { w, h, sum, light, display, fields: Vec::new() }
    }

    pub fn with_fields(self, fields: Vec<Rect>) -> Busy {
        Busy { fields, ..self }
    }

    /// How much of `r` has something in it, from 0 to 1.
    fn share(&self, r: &Rect) -> f64 {
        self.mean(&self.sum, r)
    }

    fn dark(&self, r: &Rect) -> bool {
        self.mean(&self.light, r) < 110.0
    }

    fn mean(&self, sum: &[u32], r: &Rect) -> f64 {
        let (sx, sy) = (self.w as f64 / self.display.width().max(1.0), self.h as f64 / self.display.height().max(1.0));
        let x = |v: f64| ((v - self.display.x0) * sx).round().clamp(0.0, self.w as f64) as usize;
        let y = |v: f64| ((v - self.display.y0) * sy).round().clamp(0.0, self.h as f64) as usize;
        let (x0, x1, y0, y1) = (x(r.x0), x(r.x1), y(r.y0), y(r.y1));
        let at = |x: usize, y: usize| f64::from(sum[y * (self.w + 1) + x]);
        let n = (x1.saturating_sub(x0) * y1.saturating_sub(y0)) as f64;
        if n == 0.0 { 0.0 } else { (at(x1, y1) + at(x0, y0) - at(x0, y1) - at(x1, y0)) / n }
    }
}

/// Over this the words get a sheet of paper under them.
const CROWDED: f64 = 0.012;

fn grown(r: &Rect, by: f64) -> Rect {
    Rect::new(r.x0 - by, r.y0 - by, r.x1 + by, r.y1 + by)
}

fn apart(a: &Rect, b: &Rect) -> f64 {
    let dx = (a.x0 - b.x1).max(b.x0 - a.x1).max(0.0);
    let dy = (a.y0 - b.y1).max(b.y0 - a.y1).max(0.0);
    dx.hypot(dy)
}

/// The best free place for something of `size` near `about`: at least `gap` from it, over
/// nothing to read if there is such a place, and never over what is `taken`.
fn place(size: P2, about: &Rect, gap: f64, screen: &Rect, busy: &Busy, taken: &[Rect]) -> Option<Rect> {
    const REACH: f64 = 460.0;
    const STEP: f64 = 9.0;
    let mut best: Option<(f64, Rect)> = None;
    let mut y = (about.y0 - REACH - size.1).max(screen.y0);
    while y + size.1 <= (about.y1 + REACH + size.1).min(screen.y1) {
        let mut x = (about.x0 - REACH - size.0).max(screen.x0);
        while x + size.0 <= (about.x1 + REACH + size.0).min(screen.x1) {
            let r = Rect::new(x, y, x + size.0, y + size.1);
            let far = apart(&r, about);
            if far >= gap && !taken.iter().any(|t| apart(&r, t) < 6.0) {
                // people look for a note to the right of a thing or under it
                let habit = if r.x0 >= about.x1 { 0.0 } else if r.y0 >= about.y1 { 0.12 } else { 0.25 };
                // and level with it, or in line under it
                let aside = if r.y1 > about.y0 && r.y0 < about.y1 { (r.center().1 - about.center().1).abs() } else { (r.x0 - about.x0).abs().min((r.center().0 - about.center().0).abs()) };
                let inside = if busy.fields.iter().any(|f| f.intersects(&r)) { 4.0 } else { 0.0 };
                let cost = (far - gap) / 190.0 + busy.share(&grown(&r, 4.0)).min(0.2) * 40.0 + inside + habit + aside / 300.0;
                if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                    best = Some((cost, r));
                }
            }
            x += STEP;
        }
        y += STEP;
    }
    best.map(|(_, r)| r)
}

// ---------------------------------------------------------------- the pen

/// One stroke, in points of the desktop, and when it is drawn, in seconds from the start.
#[derive(Clone, Debug)]
pub struct Stroke {
    pub line: Line,
    pub width: f32,
    pub from: f32,
    pub to: f32,
}

/// A piece of the drawing that has a window of its own.
#[derive(Clone, Debug)]
pub struct Piece {
    pub strokes: Vec<Stroke>,
    pub ink: Ink,
    /// A marker: wide, see-through, without an edge.
    pub soft: bool,
    /// On a dark page: light ink with a dark edge.
    pub dark: bool,
    /// White paper under it.
    pub paper: Option<Rect>,
    /// It stays where it is when the page moves.
    pub fixed: bool,
    pub area: Rect,
}

/// The whole drawing.
#[derive(Clone, Debug)]
pub struct Layout {
    pub pieces: Vec<Piece>,
    /// What the marks are about.
    pub about: Vec<Rect>,
    /// There was no room for some of the words.
    pub crowded: bool,
}

const EDGE: f32 = 2.6;

struct Pen<'a> {
    busy: &'a Busy,
    t: f32,
    pieces: Vec<Piece>,
    /// How large everything is: 1 where the desktop is in points.
    k: f64,
}

impl Pen<'_> {
    /// `speed`, in points a second.
    fn draw(&mut self, lines: Vec<Line>, width: f64, speed: f64, ink: Ink, soft: bool, paper: Option<Rect>) {
        let (width, speed) = ((width * self.k) as f32, (speed * self.k) as f32);
        let mut strokes = Vec::new();
        let mut area: Option<Rect> = paper;
        for line in lines.into_iter().filter(|l| l.len() > 1) {
            let long: f32 = line.windows(2).map(|p| (p[0].0 - p[1].0).hypot(p[0].1 - p[1].1)).sum();
            let from = self.t;
            let to = from + (long / speed).max(0.012);
            self.t = to + 0.018;
            for p in &line {
                let r = Rect::new(p.0 as f64, p.1 as f64, p.0 as f64, p.1 as f64);
                area = Some(area.map_or(r, |a| Rect::new(a.x0.min(r.x0), a.y0.min(r.y0), a.x1.max(r.x1), a.y1.max(r.y1))));
            }
            strokes.push(Stroke { line, width, from, to });
        }
        self.t += 0.1;
        let Some(area) = area else { return };
        let area = grown(&area, f64::from(width / 2.0 + EDGE * self.k as f32 + 1.5));
        self.pieces.push(Piece { strokes, ink, soft, dark: paper.is_none() && self.busy.dark(&area), paper, fixed: false, area });
    }
}

fn f(p: P2) -> P {
    (p.0 as f32, p.1 as f32)
}

/// A curve by hand through a few points.
fn through(points: &[P2], step: f64) -> Line {
    letters::smooth(&points.iter().map(|p| (f(*p), false)).collect::<Vec<_>>(), step as f32)
}

/// Round a box, a little more than once, as a hand does it: the end passes its beginning.
fn ring(r: &Rect, k: f64, seed: u32) -> Line {
    let c = r.center();
    let (a, b) = (r.width() / 2.0, r.height() / 2.0);
    // the longer the box, the flatter the ring runs along it
    let n = 2.0 + (a.max(b) / a.min(b).max(1.0) - 1.0).clamp(0.0, 3.0) * 0.5;
    let u = |i: u32| f64::from(chance(seed.wrapping_mul(13).wrapping_add(i)));
    let (w1, w2) = (u(1) * 6.28, u(2) * 6.28);
    let turns = std::f64::consts::TAU + 0.28;
    let steps = 90;
    (0..=steps)
        .map(|i| {
            let q = i as f64 / steps as f64;
            let t = -2.2 + q * turns;
            let out = k * (-2.0 + 3.5 * q + 1.6 * (t * 2.0 + w1).sin() + 1.1 * (t * 3.0 + w2).sin());
            let pow = |v: f64| v.signum() * v.abs().powf(2.0 / n);
            // less above and below, where the next line is
            f((c.0 + (a + out) * pow(t.cos()), c.1 + (b + out * 0.6) * pow(t.sin())))
        })
        .collect()
}

/// From the edge of `from` to the edge of `to`, with a bend, and its head.
fn arrow(from: P2, to: P2, k: f64, seed: u32) -> Vec<Line> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let long = dx.hypot(dy).max(1.0);
    let side = if dx * dy > 0.0 { 1.0 } else { -1.0 } * (0.13 + 0.06 * f64::from(chance(seed)));
    let bend = |q: f64, s: f64| (from.0 + dx * q - dy * s, from.1 + dy * q + dx * s);
    let line = through(&[from, bend(0.3, side * 0.85), bend(0.65, side * 0.8), to], 2.0 * k);
    // the head goes along the last part of the line
    let near = line[line.len() * 4 / 5];
    let back = (f64::from(near.1) - to.1).atan2(f64::from(near.0) - to.0);
    let size = (long * 0.22).clamp(9.0 * k, 17.0 * k);
    let wing = |a: f64, s: f64| (to.0 + (back + a).cos() * s, to.1 + (back + a).sin() * s);
    let (l, r) = (wing(0.52, size), wing(-0.46, size * 1.06));
    vec![line, letters::smooth(&[(f(l), false), (f(to), true), (f(r), false)], 2.0 * k as f32)]
}

/// The point of the edge of `r` on the way from its middle to `to`.
fn edge(r: &Rect, to: P2) -> P2 {
    let c = r.center();
    let (dx, dy) = (to.0 - c.0, to.1 - c.1);
    let t = (r.width() / 2.0 / dx.abs().max(1e-6)).min(r.height() / 2.0 / dy.abs().max(1e-6)).min(1.0);
    (c.0 + dx * t, c.1 + dy * t)
}

/// The edge of a note where its arrow begins: beside the words, never across them.
fn leaves(note: &Rect, about: &Rect) -> P2 {
    let (c, a) = (note.center(), about.center());
    if about.x0 > note.x1 || about.x1 < note.x0 {
        (if about.x0 > note.x1 { note.x1 } else { note.x0 }, c.1)
    } else {
        (a.0.clamp(note.x0 + note.width() * 0.2, note.x1 - note.width() * 0.2), if a.1 > c.1 { note.y1 } else { note.y0 })
    }
}

/// Everything in its place. `screen`: the display, `busy`: what is on it, `k`: how large a
/// point of the drawing is in units of the desktop.
pub fn lay(marks: &[Mark], screen: Rect, busy: &Busy, k: f64, hint: &str) -> Layout {
    const X: f64 = 9.6;
    let mut pen = Pen { busy, t: 0.0, pieces: Vec::new(), k };
    let room = grown(&screen, -10.0 * k);
    let about: Vec<Rect> = marks.iter().filter_map(Mark::area).collect();
    // no words over anything a mark is about, also one that comes later
    let mut taken: Vec<Rect> = marks.iter().filter(|m| m.kind != Kind::Write).filter_map(Mark::area).map(|r| grown(&r, 9.0 * k)).collect();
    // the words alone, for one that finds no place beside what it is about
    let (mut written, mut crowded) = (Vec::new(), false);
    let put = |lines: Vec<Line>, r: &Rect| -> Vec<Line> { lines.into_iter().map(|l| l.into_iter().map(|p| (p.0 + r.x0 as f32, p.1 + r.y0 as f32)).collect()).collect() };
    // the way out is told at the lower edge
    let way_out = (!hint.is_empty()).then(|| {
        let w = letters::write(hint, (6.4 * k) as f32, 1e6);
        let (ww, wh) = (f64::from(w.size.0), f64::from(w.size.1));
        let (cx, y1) = (screen.center().0, screen.y1 - 96.0 * k);
        let r = Rect::new(cx - ww / 2.0, y1 - wh, cx + ww / 2.0, y1);
        taken.push(grown(&r, 14.0 * k));
        (put(w.strokes, &r), Rect::new(r.x0 - 14.0 * k, r.y0 - 6.0 * k, r.x1 + 14.0 * k, r.y1 + 6.0 * k))
    });
    for (i, m) in marks.iter().take(MOST).enumerate() {
        let Some(r) = m.area() else { continue };
        let seed = i as u32 * 31 + (r.x0 + r.y1) as u32;
        let u = |n: u32| f64::from(chance(seed.wrapping_add(n))) - 0.5;
        let (w, h) = (r.width(), r.height());
        let mut target = grown(&r, 5.0 * k);
        match m.kind {
            Kind::Circle => {
                target = Rect::new(r.x0 - (7.0 * k + h * 0.12), r.y0 - 5.0 * k, r.x1 + (7.0 * k + h * 0.12), r.y1 + 5.0 * k);
                pen.draw(vec![ring(&target, k, seed)], 3.4, 1500.0, m.color, false, None);
                target = grown(&target, 6.0 * k);
            }
            Kind::Box => {
                target = grown(&r, 6.0 * k);
                let t = &target;
                let j = |n: u32| u(n) * 5.0 * k;
                let corners = [(t.x0 + j(1), t.y0 - 2.0 * k), (t.x0 + j(2) * 0.4, t.y1 + j(3) * 0.4), (t.x1 + j(4) * 0.4, t.y1 + j(5) * 0.4), (t.x1 + j(6) * 0.4, t.y0 + j(7) * 0.4), (t.x0 - 7.0 * k, t.y0 + 1.5 * k)];
                // the sides are not quite straight
                let mut points = vec![(f(corners[0]), false)];
                for (n, p) in corners.windows(2).enumerate() {
                    let mid = ((p[0].0 + p[1].0) / 2.0 + j(20 + n as u32) * 0.5, (p[0].1 + p[1].1) / 2.0 + j(30 + n as u32) * 0.5);
                    points.extend([(f(mid), false), (f(p[1]), true)]);
                }
                pen.draw(vec![letters::smooth(&points, 3.0 * k as f32)], 3.2, 1700.0, m.color, false, None);
                target = grown(&target, 4.0 * k);
            }
            Kind::Underline => {
                let y = r.y1 + 3.0 * k;
                let wave = (w * 0.012).clamp(1.0 * k, 3.5 * k);
                let line = through(&[(r.x0 - 3.0 * k, y + u(1) * 2.0 * k), (r.x0 + w * 0.3, y - wave * 0.6), (r.x0 + w * 0.68, y + wave * 0.5), (r.x1 + 5.0 * k, y - wave)], 3.0 * k);
                pen.draw(vec![line], 3.4, 1300.0, m.color, false, None);
                target = Rect::new(target.x0, target.y0, target.x1, target.y1 + 4.0 * k);
            }
            Kind::Highlight => {
                // one pass of the marker for each line of the text
                let rows = (h / (30.0 * k)).round().max(1.0);
                let high = h / rows;
                let lines = (0..rows as usize).map(|n| {
                    let y = r.y0 + high * (n as f64 + 0.5);
                    through(&[(r.x0 + 1.0 * k, y + u(n as u32) * 2.0 * k), (r.x0 + w / 2.0, y - 0.6 * k), (r.x1 - 1.0 * k, y + u(n as u32 + 9) * 2.0 * k)], 3.0 * k)
                });
                let ink = if m.color == Ink::Green { Ink::Yellow } else { m.color };
                pen.draw(lines.collect(), (high * 0.96 / k).clamp(8.0, 34.0), 1300.0, ink, true, None);
            }
            Kind::Cross => {
                let (x0, y0, x1, y1) = (r.x0 - 2.0 * k, r.y0 - 2.0 * k, r.x1 + 2.0 * k, r.y1 + 2.0 * k);
                let bow = 3.0 * k;
                let a = through(&[(x0, y0), ((x0 + x1) / 2.0 + bow, (y0 + y1) / 2.0 - bow), (x1, y1)], 3.0 * k);
                let b = through(&[(x1, y0 + u(3) * bow), ((x0 + x1) / 2.0 + bow, (y0 + y1) / 2.0 + bow), (x0, y1)], 3.0 * k);
                let ink = if m.color == Ink::Green { Ink::Red } else { m.color };
                pen.draw(vec![a, b], 3.8, 1500.0, ink, false, None);
            }
            Kind::Check => {
                // before the thing, at its height
                let s = h.clamp(16.0 * k, 34.0 * k);
                let (x, y) = (r.x0 - s * 0.5 - 6.0 * k, r.center().1);
                let line = letters::smooth(&[(f((x - s * 0.5, y + s * 0.02)), false), (f((x - s * 0.18, y + s * 0.42)), true), (f((x + s * 0.12, y - s * 0.2)), false), (f((x + s * 0.55, y - s * 0.62)), false)], 2.0 * k as f32);
                pen.draw(vec![line], 3.8, 900.0, m.color, false, None);
                target = Rect::new(x - s * 0.6, target.y0, target.x1, target.y1);
            }
            Kind::Line => {
                let points: Vec<P2> = m.at.as_chunks::<2>().0.iter().map(|p| (p[0], p[1])).collect();
                pen.draw(vec![through(&points, 2.0 * k)], 3.2, 1300.0, m.color, false, None);
            }
            Kind::Arrow | Kind::Write => {}
        }
        // --- its words, and the arrow from them
        let words = letters::write(&m.text, (X * k) as f32, 250.0 * k as f32);
        let size = (f64::from(words.size.0), f64::from(words.size.1));
        let has_words = !words.strokes.is_empty();
        let points = m.kind == Kind::Arrow;
        if m.kind == Kind::Write {
            let words = letters::write(&m.text, (X * k) as f32, (room.x1 - r.x0).clamp(120.0 * k, 420.0 * k) as f32);
            let size = (f64::from(words.size.0), f64::from(words.size.1));
            let (x, y) = (r.x0.min(room.x1 - size.0).max(room.x0), r.y0.min(room.y1 - size.1).max(room.y0));
            let at = Rect::new(x, y, x + size.0, y + size.1);
            taken.push(at.clone());
            written.push(grown(&at, 6.0 * k));
            let paper = (busy.share(&at) > CROWDED).then(|| grown(&at, 7.0 * k));
            pen.draw(put(words.strokes, &at), 2.5, 520.0, m.color, false, paper);
            continue;
        }
        let start = m.from.map(|p| (p[0], p[1]));
        if !has_words {
            if points {
                let from = start.or_else(|| place((26.0 * k, 26.0 * k), &target, 62.0 * k, &room, busy, &taken).map(|r| r.center()));
                if let Some(from) = from {
                    pen.draw(arrow(from, edge(&target, from), k, seed), 3.4, 900.0, m.color, false, None);
                }
            }
            continue;
        }
        // an arrow needs room to be seen; a ring with its words close by needs no arrow
        let gap = if points { 46.0 * k } else { 9.0 * k };
        let near = start.map(|p| Rect::new(p.0, p.1, p.0, p.1));
        let found = match &near {
            Some(p) => place(size, p, 2.0 * k, &room, busy, &taken),
            None => place(size, &target, gap, &room, busy, &taken).map(|r| {
                // neither beside it nor far from it: it goes on until an arrow fits between
                let far = apart(&r, &target);
                if points || far < 26.0 * k || far >= 46.0 * k { r } else { place(size, &target, 46.0 * k, &room, busy, &taken).unwrap_or(r) }
            }),
        };
        // what it is about fills the screen: the words go over the middle of it
        let Some(at) = found.or_else(|| {
            let c = target.center();
            place(size, &Rect::new(c.0, c.1, c.0, c.1), 0.0, &room, busy, &written)
        }) else {
            crowded = true;
            continue;
        };
        written.push(grown(&at, 6.0 * k));
        taken.push(at.clone());
        let ink = if m.kind == Kind::Cross && m.color == Ink::Green { Ink::Red } else { m.color };
        let paper = (busy.share(&at) > CROWDED).then(|| grown(&at, 7.0 * k));
        pen.draw(put(words.strokes, &at), 2.5, 520.0, ink, false, paper);
        if points || apart(&at, &target) >= 26.0 * k {
            let from = start.unwrap_or_else(|| leaves(&grown(&at, 6.0 * k), &target));
            pen.draw(arrow(from, edge(&target, from), k, seed), 3.2, 900.0, ink, false, None);
        }
    }
    // a long drawing is drawn faster: nobody waits for a pen
    const LONGEST: f32 = 3.6;
    let quick = (LONGEST / pen.t).min(1.0);
    for s in pen.pieces.iter_mut().flat_map(|p| &mut p.strokes) {
        (s.from, s.to) = (s.from * quick, s.to * quick);
    }
    pen.t *= quick;
    if let Some((lines, paper)) = way_out.filter(|_| !pen.pieces.is_empty()) {
        pen.draw(lines, 1.6, 3000.0, Ink::Black, false, Some(paper));
        if let Some(p) = pen.pieces.last_mut() {
            p.fixed = true;
        }
    }
    Layout { pieces: pen.pieces, about, crowded }
}

// ---------------------------------------------------------------- paint

/// A piece painted so far. The strokes only ever add to it.
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    scale: f32,
    /// How far each stroke is drawn: points of its line passed.
    done: Vec<usize>,
    ink: Vec<u8>,
    edge: Vec<u8>,
}

/// A premultiplied RGBA picture: width, height, bytes.
pub type Picture = (usize, usize, Vec<u8>);

impl Canvas {
    /// `scale`: pixels in a unit of the desktop.
    pub fn new(p: &Piece, scale: f32) -> Canvas {
        let (w, h) = ((p.area.width() as f32 * scale).ceil().max(1.0) as usize, (p.area.height() as f32 * scale).ceil().max(1.0) as usize);
        Canvas { w, h, scale, done: vec![0; p.strokes.len()], ink: vec![0; w * h], edge: if p.soft { Vec::new() } else { vec![0; w * h] } }
    }

    /// Draws on until `t`; false when nothing was added.
    pub fn draw(&mut self, p: &Piece, t: f32) -> bool {
        let mut added = false;
        for (i, s) in p.strokes.iter().enumerate() {
            let n = s.line.len() - 1;
            let until = if t >= s.to { n } else if t <= s.from { 0 } else { ((t - s.from) / (s.to - s.from) * n as f32) as usize };
            for j in self.done[i]..until {
                self.piece_of_line(p, s, j, n);
                added = true;
            }
            self.done[i] = self.done[i].max(until);
        }
        added
    }

    fn piece_of_line(&mut self, p: &Piece, s: &Stroke, j: usize, n: usize) {
        let k = self.scale;
        let at = |q: P| ((q.0 - p.area.x0 as f32) * k, (q.1 - p.area.y0 as f32) * k);
        let (a, b) = (at(s.line[j]), at(s.line[j + 1]));
        // a pen: thinner where it lands and leaves, never quite even
        let q = (j as f32 + 0.5) / n as f32;
        let press = if p.soft { 1.0 } else { (0.62 + q * 3.2).min(1.0) * (0.55 + (1.0 - q) * 3.6).min(1.0) * (0.95 + 0.09 * (q * 9.0 + s.from * 7.0).sin()) };
        let r = s.width / 2.0 * k * press;
        let halo = if p.soft { 0.0 } else { EDGE * k };
        let far = r + halo + 1.0;
        let (x0, x1) = ((a.0.min(b.0) - far).floor().max(0.0) as usize, ((a.0.max(b.0) + far).ceil() as usize).min(self.w));
        let (y0, y1) = ((a.1.min(b.1) - far).floor().max(0.0) as usize, ((a.1.max(b.1) + far).ceil() as usize).min(self.h));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let long = (dx * dx + dy * dy).max(1e-6);
        for y in y0..y1 {
            for x in x0..x1 {
                let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
                let on = ((px * dx + py * dy) / long).clamp(0.0, 1.0);
                let d = (px - dx * on).hypot(py - dy * on);
                if d >= far {
                    continue;
                }
                let i = y * self.w + x;
                let c = ((r - d + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                self.ink[i] = self.ink[i].max(c);
                if halo > 0.0 {
                    // full beside the ink, soft outside
                    let e = (((r + halo - d) / (halo * 0.7)).clamp(0.0, 1.0) * 235.0) as u8;
                    self.edge[i] = self.edge[i].max(e);
                }
            }
        }
    }

    pub fn picture(&self, p: &Piece) -> Picture {
        let rgb = if p.dark { p.ink.on_dark() } else { p.ink.rgb() };
        // white ink is read by a dark edge
        let light = if p.dark || p.ink == Ink::White { [22u32; 3] } else { [255u32; 3] };
        let mut out = vec![0u8; self.w * self.h * 4];
        let paper = p.paper.as_ref().map(|r| {
            let k = self.scale;
            let m = ((r.x0 - p.area.x0) as f32 * k, (r.y0 - p.area.y0) as f32 * k, (r.x1 - p.area.x0) as f32 * k, (r.y1 - p.area.y0) as f32 * k);
            (m, (9.0 * k).min((m.3 - m.1) / 2.0))
        });
        for (i, o) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let ink = u32::from(self.ink[i]);
            let mut edge = if p.soft { 0 } else { u32::from(self.edge[i]) };
            if let Some(((x0, y0, x1, y1), r)) = paper {
                let (x, y) = ((i % self.w) as f32 + 0.5, (i / self.w) as f32 + 0.5);
                let (dx, dy) = ((x0 + r - x).max(x - x1 + r).max(0.0), (y0 + r - y).max(y - y1 + r).max(0.0));
                edge = edge.max(((r - dx.hypot(dy) + 0.5).clamp(0.0, 1.0) * 242.0) as u32);
            }
            if ink == 0 && edge == 0 {
                continue;
            }
            let ink = if p.soft { ink * 105 / 255 } else { ink };
            let under = edge * (255 - ink) / 255;
            for c in 0..3 {
                o[c] = ((u32::from(rgb[c]) * ink + light[c] * under) / 255) as u8;
            }
            o[3] = (ink + under) as u8;
        }
        (self.w, self.h, out)
    }
}

// ---------------------------------------------------------------- the sheet now on the screen

#[derive(Default)]
pub struct Sheet {
    pub layout: Option<Arc<Layout>>,
    /// Tells it from an earlier one.
    pub n: u64,
    /// How far the page has gone since it was drawn, points.
    pub shift: P2,
    /// What it was drawn on is there to be seen.
    pub seen: bool,
}

impl Sheet {
    /// The person sees a drawing now.
    pub fn shown(&self) -> bool {
        self.seen && self.layout.is_some()
    }
}

#[cfg(not(test))]
static SHEET: Mutex<Sheet> = Mutex::new(Sheet { layout: None, n: 0, shift: (0.0, 0.0), seen: false });

pub fn sheet() -> std::sync::MutexGuard<'static, Sheet> {
    // tests run side by side, and an engine of one would wipe the drawing of another
    #[cfg(test)]
    return tests::OWN.with(|s| s.lock().unwrap_or_else(|e| e.into_inner()));
    #[cfg(not(test))]
    SHEET.lock().unwrap_or_else(|e| e.into_inner())
}

/// Puts a drawing up in place of the one before; its number.
pub fn put_up(l: Layout) -> u64 {
    let mut s = sheet();
    *s = Sheet { layout: Some(Arc::new(l)), n: s.n + 1, shift: (0.0, 0.0), seen: true };
    s.n
}

/// False: there was nothing to wipe.
pub fn wipe() -> bool {
    sheet().layout.take().is_some()
}

/// The person's Esc: it wipes what they see. One hidden with its page is left alone, that Esc
/// was for something else.
pub fn wipe_seen() -> bool {
    let mut s = sheet();
    s.seen && s.layout.take().is_some()
}

/// How large a point of the drawing is in units of the desktop, which on Windows are pixels.
pub fn unit() -> f64 {
    #[cfg(target_os = "windows")]
    // SAFETY: no arguments and no pointers.
    return (f64::from(unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() }) / 96.0).max(1.0);
    #[cfg(not(target_os = "windows"))]
    1.0
}

/// A window for one piece: over everything, see-through, and clicks go through it.
pub trait Pane: Sized {
    fn new() -> Option<Self>;
    /// Pixels in a unit of the desktop at this place.
    fn scale(at: &Rect) -> f32;
    /// Its upper left corner, and a new picture when there is one.
    fn put(&mut self, at: P2, picture: Option<Picture>, scale: f32, alpha: f32);
    /// Recorders of the screen have it or not, as the settings say now.
    fn film(&mut self);
}

struct Held<W> {
    /// Which of the layout's pieces it is.
    piece: usize,
    pane: W,
    canvas: Canvas,
    scale: f32,
    placed: Option<(P2, f32)>,
}

/// Keeps the windows in step with the sheet: called for every frame of the overlay.
pub struct Easel<W: Pane> {
    n: u64,
    layout: Option<Arc<Layout>>,
    held: Vec<Held<W>>,
    began: Instant,
    last: Instant,
    /// When the panes were last told about recorders.
    filmed: Instant,
    shift: P2,
    alpha: f32,
}

impl<W: Pane> Default for Easel<W> {
    fn default() -> Self {
        let now = Instant::now();
        Easel { n: 0, layout: None, held: Vec::new(), began: now, last: now, filmed: now, shift: (0.0, 0.0), alpha: 0.0 }
    }
}

impl<W: Pane> Easel<W> {
    pub fn frame(&mut self) {
        let (layout, n, to, seen) = {
            let s = sheet();
            (s.layout.clone(), s.n, s.shift, s.seen)
        };
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.1);
        self.last = now;
        if let Some(l) = layout.as_ref().filter(|_| n != self.n || self.layout.is_none()) {
            (self.n, self.began, self.shift, self.alpha) = (n, now, to, 1.0);
            self.layout = Some(l.clone());
            self.held = l.pieces.iter().enumerate().filter_map(|(piece, p)| {
                let scale = W::scale(&p.area);
                Some(Held { piece, pane: W::new()?, canvas: Canvas::new(p, scale), scale, placed: None })
            }).collect();
        }
        let Some(l) = self.layout.clone() else { return };
        let on = layout.is_some() && seen;
        self.alpha = (self.alpha + if on { dt / 0.12 } else { -dt / 0.16 }).clamp(0.0, 1.0);
        if layout.is_none() && self.alpha == 0.0 {
            self.layout = None;
            self.held.clear();
            return;
        }
        // the page is seen some fifteen times a second; between that the drawing glides
        let glide = f64::from(1.0 - (-dt / 0.035).exp());
        let next = |a: f64, b: f64| if (b - a).abs() < 0.4 || (b - a).abs() > 400.0 { b } else { a + (b - a) * glide };
        self.shift = (next(self.shift.0, to.0), next(self.shift.1, to.1));
        let t = (now - self.began).as_secs_f32();
        let film = now.duration_since(self.filmed).as_secs() >= 1;
        if film {
            self.filmed = now;
        }
        for h in &mut self.held {
            let p = &l.pieces[h.piece];
            if film {
                h.pane.film();
            }
            let fresh = h.canvas.draw(p, t) || h.placed.is_none();
            let shift = if p.fixed { (0.0, 0.0) } else { self.shift };
            let at = (p.area.x0 + shift.0, p.area.y0 + shift.1);
            // paper with nothing on it yet is not shown
            let begun = p.strokes.first().is_none_or(|s| t >= s.from);
            let alpha = if begun { self.alpha } else { 0.0 };
            if fresh || h.placed != Some((at, alpha)) {
                h.placed = Some((at, alpha));
                h.pane.put(at, fresh.then(|| h.canvas.picture(p)), h.scale, alpha);
            }
        }
    }
}

// ---------------------------------------------------------------- a picture of it

/// `--overlay-snapshot OUT.png ink SCREEN.png MARKS.json`: the marks over a picture of a screen,
/// 1 point to a pixel of it; twice as fine if the picture is wider than any screen in points.
pub fn snapshot(out: &str, args: &[String]) -> Result<(), String> {
    let [screen, marks, ..] = args else { return Err("usage: --overlay-snapshot OUT.png ink SCREEN.png MARKS.json [SECONDS]".into()) };
    let mut img = image::open(screen).map_err(|e| e.to_string())?.to_rgb8();
    let marks: Vec<Mark> = serde_json::from_str(&std::fs::read_to_string(marks).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let scale = if img.width() > 2200 { 2.0 } else { 1.0 };
    let display = Rect::new(0.0, 0.0, f64::from(img.width()) / scale, f64::from(img.height()) / scale);
    let small = image::imageops::thumbnail(&img, 1024, (1024.0 * display.height() / display.width()) as u32);
    let l = lay(&marks, display.clone(), &Busy::new(&small, display), 1.0, crate::tr!("Esc: wipe it off"));
    let t = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(1e6);
    for p in l.pieces.iter().filter(|p| p.strokes.first().is_none_or(|s| t >= s.from)) {
        let mut c = Canvas::new(p, scale as f32);
        c.draw(p, t);
        let (w, h, px) = c.picture(p);
        let (x0, y0) = ((p.area.x0 * scale).round() as i64, (p.area.y0 * scale).round() as i64);
        for (i, s) in px.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (x0 + (i % w) as i64, y0 + (i / w) as i64);
            if s[3] == 0 || i / w >= h || x < 0 || y < 0 || x >= i64::from(img.width()) || y >= i64::from(img.height()) {
                continue;
            }
            let d = img.get_pixel_mut(x as u32, y as u32);
            for c in 0..3 {
                d[c] = (u32::from(s[c]) + u32::from(d[c]) * (255 - u32::from(s[3])) / 255).min(255) as u8;
            }
        }
    }
    img.save(out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        pub static OWN: &'static Mutex<Sheet> = Box::leak(Box::default());
    }

    fn page() -> (Rect, Busy) {
        let display = Rect::new(0.0, 0.0, 1000.0, 700.0);
        // text on the left half, nothing on the right one
        let img = image::RgbImage::from_fn(1000, 700, |x, y| image::Rgb(if x < 500 && y % 20 < 9 && x % 7 < 3 { [20; 3] } else { [250; 3] }));
        (display, Busy::new(&img, display))
    }

    fn at(kind: Kind, at: &[f64], text: &str) -> Mark {
        Mark { kind, at: at.to_vec(), from: None, text: text.into(), color: Ink::Green }
    }

    #[test]
    fn words_go_where_it_is_empty() {
        let (display, busy) = page();
        let marks = [at(Kind::Circle, &[380.0, 300.0, 480.0, 330.0], "Press here"), at(Kind::Arrow, &[380.0, 400.0, 480.0, 430.0], "Then this")];
        let l = lay(&marks, display, &busy, 1.0, "Esc");
        let words: Vec<&Piece> = l.pieces.iter().filter(|p| !p.fixed && p.strokes.len() > 4).collect();
        assert_eq!(words.len(), 2);
        for w in &words {
            assert!(w.paper.is_none() && w.area.x0 > 480.0, "{:?}", w.area);
            assert!(!l.about.iter().any(|a| a.intersects(&w.area)), "never over what it is about");
        }
        assert!(!words[0].area.intersects(&words[1].area));
        assert!(l.pieces.iter().all(|p| p.area.x0 >= -10.0 && p.area.x1 <= 1010.0 && p.area.y1 <= 710.0));
        assert!(l.pieces.iter().filter(|p| !p.fixed).flat_map(|p| &p.strokes).all(|s| s.to <= 3.61));
    }

    #[test]
    fn words_are_not_written_into_another_field() {
        let display = Rect::new(0.0, 0.0, 1000.0, 700.0);
        let img = image::RgbImage::from_pixel(1000, 700, image::Rgb([250; 3]));
        let fields: Vec<Rect> = (0..5).map(|n| Rect::new(100.0, 100.0 + 88.0 * f64::from(n), 720.0, 144.0 + 88.0 * f64::from(n))).collect();
        for m in [at(Kind::Circle, &[100.0, 188.0, 720.0, 232.0], "The number goes here"), at(Kind::Arrow, &[100.0, 188.0, 720.0, 232.0], "Here")] {
            let of = |busy: Busy| lay(std::slice::from_ref(&m), display, &busy, 1.0, "").pieces.into_iter().find(|p| p.strokes.len() > 4).unwrap().area;
            let words = of(Busy::new(&img, display).with_fields(fields.clone()));
            assert!(!fields.iter().any(|f| f.intersects(&words)), "{:?} {:?}", m.kind, words);
        }
        // nowhere else to go: better in a field than not at all
        let all = Busy::new(&img, display).with_fields(vec![display]);
        assert!(!lay(&[at(Kind::Circle, &[100.0, 188.0, 720.0, 232.0], "Here")], display, &all, 1.0, "").crowded);
    }

    #[test]
    fn every_kind_is_drawn_also_at_the_edge() {
        let (display, busy) = page();
        for kind in [Kind::Circle, Kind::Box, Kind::Underline, Kind::Highlight, Kind::Cross, Kind::Check, Kind::Arrow, Kind::Line] {
            for place in [[0.0, 0.0, 30.0, 12.0], [960.0, 680.0, 1000.0, 700.0], [0.0, 0.0, 1000.0, 700.0], [500.0, 300.0, 500.0, 300.0]] {
                let l = lay(&[at(kind, &place, "")], display, &busy, 1.0, "");
                // on a whole screen there is no place an arrow could come from
                if kind == Kind::Arrow && place[2] - place[0] > 900.0 {
                    continue;
                }
                let p = l.pieces.first().unwrap_or_else(|| panic!("{:?} {:?}", kind, place));
                let mut c = Canvas::new(p, 1.0);
                assert!(c.draw(p, 1e6), "{:?}", kind);
                assert!(c.picture(p).2.iter().any(|b| *b > 0), "{:?} {:?}", kind, place);
            }
        }
    }

    #[test]
    fn a_mark_stays_on_the_display() {
        let (display, busy) = page();
        let huge = at(Kind::Circle, &[-1e300, -5.0, 1e300, 1e9], "").within(&display).unwrap();
        assert_eq!(huge.at, vec![0.0, 0.0, 1000.0, 700.0]);
        assert_eq!(at(Kind::Box, &[2000.0, 10.0, 2100.0, 40.0], "").within(&display), None);
        // the words and the arrow of a mark as large as the screen are drawn too
        for kind in [Kind::Box, Kind::Arrow] {
            let l = lay(&[at(kind, &huge.at, "All of this")], display, &busy, 1.0, "");
            assert!(!l.crowded && !l.pieces.is_empty(), "{:?}", kind);
        }
        assert!(lay(&[at(Kind::Box, &huge.at, &"word ".repeat(400))], display, &busy, 1.0, "").crowded);
    }

    #[test]
    fn a_mark_needs_its_numbers() {
        assert!(at(Kind::Box, &[1.0, 2.0, 3.0, 4.0], "").whole());
        assert!(!at(Kind::Box, &[1.0, 2.0], "").whole());
        assert!(!at(Kind::Box, &[1.0, 2.0, f64::NAN, 4.0], "").whole());
        assert!(!at(Kind::Write, &[1.0, 2.0], " ").whole());
        assert!(!at(Kind::Line, &[1.0, 2.0, 3.0], "").whole());
    }

    /// A window that only remembers what it was told.
    struct Told((f64, f64), f32);
    static LAST: Mutex<Vec<((f64, f64), f32)>> = Mutex::new(Vec::new());
    impl Pane for Told {
        fn film(&mut self) {}
        fn new() -> Option<Told> {
            Some(Told((0.0, 0.0), 0.0))
        }
        fn scale(_: &Rect) -> f32 {
            1.0
        }
        fn put(&mut self, at: P2, _: Option<Picture>, _: f32, alpha: f32) {
            (self.0, self.1) = (at, alpha);
            LAST.lock().unwrap().push((at, alpha));
        }
    }

    #[test]
    fn it_moves_hides_and_is_wiped() {
        let (display, busy) = page();
        let mut e = Easel::<Told>::default();
        let mut run = |ms: u64| {
            let until = Instant::now() + std::time::Duration::from_millis(ms);
            while Instant::now() < until {
                e.frame();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            LAST.lock().unwrap().last().copied()
        };
        put_up(lay(&[at(Kind::Circle, &[600.0, 300.0, 700.0, 330.0], "")], display, &busy, 1.0, ""));
        let (from, seen) = run(80).unwrap();
        assert_eq!(seen, 1.0);
        sheet().shift = (0.0, -50.0);
        let (to, _) = run(400).unwrap();
        assert!((to.1 - from.1 + 50.0).abs() < 0.5, "{:?} {:?}", from, to);
        sheet().seen = false;
        assert_eq!(run(300).unwrap().1, 0.0, "the page is gone");
        sheet().seen = true;
        assert_eq!(run(300).unwrap().1, 1.0, "and is back");
        sheet().seen = false;
        wipe_seen();
        assert!(sheet().layout.is_some() && !sheet().shown(), "Esc is not for what is not seen");
        sheet().seen = true;
        wipe_seen();
        assert!(!wipe(), "Esc has wiped it");
        run(300);
        assert!(e.held.is_empty() && e.layout.is_none(), "and its windows are closed");
    }
}
