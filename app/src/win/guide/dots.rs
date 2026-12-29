//! The first screen of the set-up: Figaro at work, drawn in dots. A face, then a drawing
//! program where a command appears in the line and Figaro's pointer does it, over and over.
//! What is seen at a moment follows from the time alone (`Moment::at`); the picture is
//! drawn small, one pixel for a dot, and the dots hang on springs over it.
use super::super::look::med;
use crate::logo;
use crate::overlay::face;
use crate::tr;
use eframe::egui::{self, pos2, vec2, Color32, ColorImage, Mesh, Pos2, Rect, TextureHandle, TextureOptions, Ui};
use resvg::tiny_skia::{Color, FillRule, LineCap, Mask, Paint, Path, PathBuilder, Pixmap, Rect as Box4, Stroke, Transform};
use std::time::Duration;

type P = (f32, f32);

pub const FIELD: Color32 = Color32::from_rgb(0x15, 0x11, 0x0f);
pub const CREAM: Color32 = Color32::from_rgb(0xff, 0xf7, 0xf0);
pub const ORANGE: Color32 = Color32::from_rgb(0xf0, 0x68, 0x2a);
const DEEP: Color32 = Color32::from_rgb(0x8f, 0x34, 0x10);
const GREY: Color32 = Color32::from_rgb(0x77, 0x71, 0x6c);
const DIM: Color32 = Color32::from_rgb(0x4d, 0x44, 0x3e);
const REST: Color32 = Color32::from_rgb(0x6a, 0x5d, 0x55);
const SKY: Color32 = Color32::from_rgb(0x22, 0x32, 0x4e);
const LIT: Color32 = Color32::from_rgb(0xff, 0xc5, 0x58);
const PANE: Color32 = Color32::from_rgb(0x2b, 0x25, 0x22);

/// The picture's middle is this many dots above the lower edge, and it needs this much room.
const BELOW: f32 = 33.0;
const ROOM: (f32, f32) = (126.0, 66.0);
/// From one frame to the next.
const FRAME: Duration = Duration::from_millis(33);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool {
    Brush,
    Bulb,
    Moon,
}

const TOOLS: [(Tool, P); 3] = [(Tool::Brush, (-41.0, 0.0)), (Tool::Bulb, (-41.0, 11.0)), (Tool::Moon, (-41.0, 22.0))];
const PAINTS: [(P, Color32); 3] = [((41.0, 0.0), CREAM), ((41.0, 11.0), GREY), ((41.0, 22.0), ORANGE)];

/// What a press does to the picture.
#[derive(Clone, Copy)]
enum Does {
    Take(Tool),
    Nothing,
    Roof,
    Night,
    Light,
}

/// Where Figaro presses for each command.
const PRESSES: [&[(P, Does)]; 3] = [
    &[((-39.0, 2.0), Does::Take(Tool::Brush)), ((43.0, 24.0), Does::Nothing), ((6.0, 3.0), Does::Roof)],
    &[((-39.0, 24.0), Does::Night)],
    &[((-39.0, 13.0), Does::Take(Tool::Bulb)), ((8.0, 16.0), Does::Light)],
];

/// The commands and what Figaro says while it does them.
fn commands() -> [(&'static str, &'static str); 3] {
    [
        (tr!("Paint the roof orange"), tr!("Painting the roof")),
        (tr!("Make it night"), tr!("Making it night")),
        (tr!("Turn on the lights"), tr!("Turning on the lights")),
    ]
}

/// What is seen at one moment. The times are when a thing began, on the same clock as `t`.
#[derive(Clone, Debug, Default)]
struct Moment {
    t: f32,
    /// When the drawing program opened; before that it is the face.
    studio: Option<f32>,
    /// The line with the command is there.
    bar: bool,
    text: String,
    /// The command being done.
    doing: Option<usize>,
    pointer: P,
    /// How much of the pointer is seen.
    seen: f32,
    press: Option<f32>,
    tool: Option<Tool>,
    roof: Option<(f32, P)>,
    night: Option<(f32, P)>,
    light: Option<(f32, P)>,
    /// Waves in the dots: from where, and since when.
    waves: Vec<(P, f32)>,
}

/// Goes through the show up to `t`.
struct Walk {
    t: f32,
    now: f32,
}

impl Walk {
    /// How far into the next `for_` seconds it is; None: they are over.
    fn within(&mut self, for_: f32) -> Option<f32> {
        if self.t < self.now + for_ {
            return Some(self.t - self.now);
        }
        self.now += for_;
        None
    }
}

impl Moment {
    /// The moment `t` seconds into one turn of the show, and how long the turn is if it is over.
    fn walk(t: f32, texts: &[&str; 3]) -> (Moment, Option<f32>) {
        const LETTER: f32 = 0.032;
        let mut m = Moment { t, pointer: (10.0, 24.0), ..Default::default() };
        let mut w = Walk { t, now: 0.0 };
        macro_rules! wait {
            ($s:expr) => {
                if w.within($s).is_some() {
                    return (m, None);
                }
            };
        }
        wait!(2.6);
        m.studio = Some(w.now);
        m.waves.push(((0.0, 0.0), w.now));
        wait!(0.55);
        m.bar = true;
        wait!(0.5);
        for (k, text) in texts.iter().enumerate() {
            m.doing = None;
            if let Some(s) = w.within(text.chars().count() as f32 * LETTER) {
                m.text = text.chars().take((s / LETTER) as usize + 1).collect();
                return (m, None);
            }
            m.text = text.to_string();
            wait!(0.26);
            m.doing = Some(k);
            wait!(0.35);
            for &(to, does) in PRESSES[k] {
                let from = m.pointer;
                let far = (to.0 - from.0).hypot(to.1 - from.1);
                let fly = 0.32 + far * 0.006;
                if let Some(s) = w.within(fly) {
                    let part = s / fly;
                    let e = smooth(part);
                    m.seen = m.seen.max((part * 4.0).min(1.0));
                    // along a light arc
                    m.pointer = (from.0 + (to.0 - from.0) * e, from.1 + (to.1 - from.1) * e - (std::f32::consts::PI * part).sin() * far * 0.1);
                    return (m, None);
                }
                (m.pointer, m.seen) = (to, 1.0);
                wait!(0.09);
                m.press = Some(w.now);
                m.waves.push((to, w.now));
                match does {
                    Does::Take(tool) => m.tool = Some(tool),
                    Does::Nothing => {}
                    Does::Roof => m.roof = Some((w.now, to)),
                    Does::Night => (m.tool, m.night) = (Some(Tool::Moon), Some((w.now, (26.0, 0.0)))),
                    Does::Light => m.light = Some((w.now, to)),
                }
                wait!(0.17);
            }
            wait!(1.5);
        }
        m.doing = None;
        wait!(0.9);
        (m, Some(w.now))
    }

    /// The moment to stand still at: the command, the pointer on its button and what came of it.
    fn still(texts: &[&str; 3]) -> Moment {
        let (all, _) = Moment::walk(f32::INFINITY, texts);
        Moment::walk(all.night.map_or(0.0, |n| n.0) + 1.4, texts).0
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The small picture the dots take their colours from.
struct Small {
    map: Pixmap,
    /// The column and the row of the picture's middle.
    middle: P,
}

impl Small {
    fn new(cols: usize, rows: usize) -> Option<Small> {
        Some(Small { map: Pixmap::new(cols as u32, rows as u32)?, middle: (cols as f32 / 2.0, rows as f32 - BELOW) })
    }

    fn place(&self) -> Transform {
        Transform::from_translate(self.middle.0, self.middle.1)
    }

    fn fill(&mut self, path: Option<Path>, ink: Color32, mask: Option<&Mask>) {
        if let Some(path) = path {
            let at = self.place();
            self.map.fill_path(&path, &paint(ink), FillRule::Winding, at, mask);
        }
    }

    fn stroke(&mut self, path: Option<Path>, ink: Color32, width: f32) {
        if let Some(path) = path {
            let at = self.place();
            self.map.stroke_path(&path, &paint(ink), &Stroke { width, line_cap: LineCap::Round, ..Default::default() }, at, None);
        }
    }

    fn disc(&mut self, c: P, r: f32, ink: Color32, mask: Option<&Mask>) {
        self.fill(PathBuilder::from_circle(c.0, c.1, r), ink, mask);
    }

    fn plate(&mut self, x: f32, y: f32, w: f32, h: f32, ink: Color32, mask: Option<&Mask>) {
        self.fill(Box4::from_xywh(x, y, w, h).map(PathBuilder::from_rect), ink, mask);
    }

    /// What a change has reached, going out from where it was made.
    fn reached(&self, t: f32, made: Option<(f32, P)>, far: f32) -> Option<Mask> {
        let (at, c) = made?;
        let mut mask = Mask::new(self.map.width(), self.map.height())?;
        mask.fill_path(&PathBuilder::from_circle(c.0, c.1, smooth((t - at) / 0.7) * far + 0.01)?, FillRule::Winding, true, self.place());
        Some(mask)
    }

    /// Sets the dots where `colour` gives one, for the shapes of the logo.
    fn each(&mut self, from: P, to: P, colour: impl Fn(P) -> Option<Color32>) {
        const FINE: usize = 3;
        let (w, h) = (self.map.width() as usize, self.map.height() as usize);
        let cells = |a: f32, b: f32, most: usize| (a.max(0.0) as usize).min(most)..(b.max(0.0).ceil() as usize).min(most);
        let (cx, cy) = self.middle;
        for y in cells(from.1 + cy, to.1 + cy, h) {
            for x in cells(from.0 + cx, to.0 + cx, w) {
                let (mut sum, mut hits, mut clear) = ([0.0f32; 3], 0.0f32, false);
                for k in 0..FINE * FINE {
                    let at = |v: usize, k: usize| v as f32 + (k as f32 + 0.5) / FINE as f32;
                    if let Some(c) = colour((at(x, k % FINE) - cx, at(y, k / FINE) - cy)) {
                        clear |= c.a() == 0;
                        if c.a() > 0 {
                            hits += 1.0;
                            (0..3).for_each(|i| sum[i] += c[i] as f32 / 255.0);
                        }
                    }
                }
                let px = &mut self.map.pixels_mut()[y * w + x];
                if hits > 0.0 {
                    let part = hits / (FINE * FINE) as f32;
                    if let Some(c) = Color::from_rgba(sum[0] / hits, sum[1] / hits, sum[2] / hits, part) {
                        *px = c.premultiply().to_color_u8();
                    }
                } else if clear {
                    *px = Color::TRANSPARENT.premultiply().to_color_u8();
                }
            }
        }
    }
}

fn paint(c: Color32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r(), c.g(), c.b(), c.a());
    p
}

fn line(points: &[P]) -> Option<Path> {
    let mut b = PathBuilder::new();
    b.move_to(points[0].0, points[0].1);
    points[1..].iter().for_each(|p| b.line_to(p.0, p.1));
    b.finish()
}

/// Figaro's face, half the size of the icon's grid, its middle in the middle of the picture.
fn draw_face(s: &mut Small, pose: &face::Pose) {
    let grid = |p: P| (p.0 * 2.0 + 80.0, p.1 * 2.0 + 84.0);
    s.each((-42.0, -30.0), (42.0, 28.0), |p| {
        let p = grid(p);
        let hair = |p: P| {
            let (sin, cos) = (-pose.hair).sin_cos();
            let (x, y) = (p.0 - 80.0, p.1 - 104.0);
            logo::in_moustache((80.0 + x * cos - y * sin, 104.0 + x * sin + y * cos))
        };
        if hair(p) || hair((logo::SIDE - p.0, p.1)) {
            return Some(ORANGE);
        }
        let eye = logo::EYES.iter().zip(pose.open).any(|(e, open)| {
            let r = 11.0 * pose.big;
            ((p.0 - e.0 - pose.look.0) / r).hypot((p.1 - e.1 - pose.look.1) / (r * open)) <= 1.0
        });
        (eye || logo::in_nose((p.0 - pose.look.0 * 0.35, p.1 - pose.look.1 * 0.35))).then_some(CREAM)
    });
}

/// The drawing program: tools on the left, colours on the right, a house in the middle.
fn draw_studio(s: &mut Small, m: &Moment, mac: bool) {
    let t = m.t;
    if let Some(mask) = s.reached(t, m.night, 95.0) {
        let mask = Some(&mask);
        s.plate(-33.0, -7.0, 66.0, 36.0, SKY, mask);
        for (x, y) in [(-28.0, -3.0), (-20.0, 6.0), (-25.0, 16.0), (-11.0, -4.0), (10.0, -4.0), (29.0, 10.0), (17.0, 1.0)] {
            s.plate(x, y, 1.0, 1.0, CREAM, mask);
        }
        s.disc((26.0, 0.0), 4.6, CREAM, mask);
        s.disc((28.2, -1.4), 4.0, SKY, mask);
    }
    // a tree and a bush, the chimney and the walls
    s.fill(Box4::from_xywh(21.0, 11.0, 10.0, 12.0).and_then(PathBuilder::from_oval), GREY, None);
    s.plate(25.0, 22.0, 2.0, 7.0, GREY, None);
    s.disc((-26.0, 24.0), 4.5, GREY, None);
    s.plate(9.0, -5.0, 4.0, 9.0, GREY, None);
    s.plate(-15.0, 9.0, 30.0, 20.0, CREAM, None);
    let roof = || line(&[(-20.0, 9.0), (0.0, -6.0), (20.0, 9.0)]);
    s.fill(roof(), GREY, None);
    if let Some(mask) = s.reached(t, m.roof, 42.0) {
        s.fill(roof(), ORANGE, Some(&mask));
    }
    let lit = s.reached(t, m.light, 30.0);
    for x in [-11.0, 5.0] {
        s.plate(x, 13.0, 6.0, 6.0, PANE, None);
        if lit.is_some() {
            s.plate(x, 13.0, 6.0, 6.0, LIT, lit.as_ref());
        }
        s.plate(x + 2.5, 13.0, 1.0, 6.0, CREAM, None);
    }
    s.plate(-3.0, 18.0, 6.0, 11.0, DEEP, None);
    s.stroke(line(&[(-33.0, 29.5), (33.0, 29.5)]), GREY, 1.4);
    // the window itself, its foot below the edge
    s.stroke(line(&[(-48.0, 40.0), (-48.0, -11.0), (-47.0, -14.0), (-44.0, -15.0), (44.0, -15.0), (47.0, -14.0), (48.0, -11.0), (48.0, 40.0)]), CREAM, 1.4);
    s.stroke(line(&[(-48.0, -8.0), (48.0, -8.0)]), CREAM, 1.4);
    let left = if mac { -44.0 } else { 35.0 };
    for k in 0..3 {
        s.disc((left + k as f32 * 4.5, -11.6), 1.1, if k == 0 { ORANGE } else { GREY }, None);
    }
    for (tool, (x, y)) in TOOLS {
        let ground = if m.tool == Some(tool) { ORANGE } else { DIM };
        s.plate(x - 4.5, y - 4.5, 9.0, 9.0, ground, None);
        match tool {
            Tool::Brush => {
                s.stroke(line(&[(x + 2.6, y - 2.6), (x - 0.4, y + 0.4)]), CREAM, 1.7);
                s.disc((x - 1.7, y + 1.7), 1.7, CREAM, None);
            }
            Tool::Bulb => {
                s.disc((x, y - 0.9), 2.4, CREAM, None);
                s.plate(x - 1.0, y + 2.0, 2.0, 1.4, CREAM, None);
            }
            Tool::Moon => {
                s.disc((x, y), 3.0, CREAM, None);
                s.disc((x + 1.6, y - 1.0), 2.5, ground, None);
            }
        }
    }
    for (c, ink) in PAINTS {
        s.disc(c, 3.4, ink, None);
        if ink == ORANGE && m.tool == Some(Tool::Brush) {
            s.stroke(PathBuilder::from_circle(c.0, c.1, 5.2), CREAM, 1.2);
        }
    }
    // Figaro's pointer, with a dark edge around it
    if m.seen > 0.5 {
        const SIZE: f32 = 0.28;
        let down = m.press.is_some_and(|p| t - p < 0.17);
        let tip = (m.pointer.0, m.pointer.1 + if down { 1.0 } else { 0.0 });
        let nose = |p: P| logo::in_nose(((p.0 - tip.0) / SIZE + 67.0, (p.1 - tip.1) / SIZE + 37.0));
        s.each((tip.0 - 3.0, tip.1 - 3.0), (tip.0 + 13.0, tip.1 + 18.0), |p| {
            if nose(p) {
                return Some(CREAM);
            }
            let edge = (0..8).any(|k| {
                let (sin, cos) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                nose((p.0 + cos * 1.6, p.1 + sin * 1.6))
            });
            edge.then_some(Color32::TRANSPARENT)
        });
    }
}

/// One dot: where it is, how fast it goes, how large it is and its colour.
#[derive(Clone)]
struct Dot {
    home: Pos2,
    at: Pos2,
    speed: egui::Vec2,
    r: f32,
    ink: [f32; 3],
    late: f32,
    /// Outside the round corner of the card nothing is drawn.
    out: bool,
}

/// The dots of the field, kept from one frame to the next.
pub struct Show {
    /// How long it has been seen: it stands while the window is hidden.
    t: f32,
    /// The turns gone through.
    turns: u32,
    last: Option<f64>,
    size: egui::Vec2,
    cols: usize,
    gap: f32,
    dots: Vec<Dot>,
    look: egui::Vec2,
    disc: Option<TextureHandle>,
    /// One picture and no movement.
    calm: bool,
    /// For a picture: the face, and not the work.
    pub face: bool,
}

impl Show {
    pub fn new(calm: bool) -> Show {
        Show { t: 0.0, turns: 0, last: None, size: egui::Vec2::ZERO, cols: 0, gap: 1.0, dots: Vec::new(), look: egui::Vec2::ZERO, disc: None, calm, face: false }
    }

    /// Lays the dots out for a field of this size, whose upper corners are round.
    fn lay(&mut self, size: egui::Vec2, round: f32) {
        self.gap = (size.x / ROOM.0).min(size.y / ROOM.1);
        self.cols = (size.x / self.gap).round() as usize;
        let rows = (size.y / self.gap).ceil() as usize;
        self.size = size;
        self.dots = (0..self.cols * rows)
            .map(|k| {
                let home = pos2(((k % self.cols) as f32 + 0.5) * self.gap, ((k / self.cols) as f32 + 0.5) * self.gap);
                // a number of its own for each, the same every time
                let own = ((k as u32).wrapping_mul(2_654_435_761) >> 8) as f32 / (1u32 << 24) as f32;
                let corner = pos2(home.x.clamp(round, size.x - round), home.y.max(round));
                let ink = [REST.r(), REST.g(), REST.b()].map(f32::from);
                Dot { home, at: home, speed: egui::Vec2::ZERO, r: 0.0, ink, late: own * 0.3, out: (home - corner).length() > round - 2.0 }
            })
            .collect();
    }

    /// Draws the field and asks for the next frame. `voice`: commands can be spoken too.
    pub fn show(&mut self, ui: &Ui, area: Rect, round: f32, mac: bool, voice: bool) {
        if (self.size - area.size()).abs().max_elem() > 0.5 {
            self.lay(area.size(), round);
        }
        let now = ui.input(|i| i.time);
        // a pause while the window was hidden is no time of the show
        let dt = (now - self.last.unwrap_or(now)).clamp(0.0, 0.05) as f32;
        self.last = Some(now);
        self.t += dt;
        let all = commands();
        let texts = all.map(|c| c.0);
        let m = if self.face {
            Moment { t: 2.0, ..Default::default() }
        } else if self.calm {
            Moment::still(&texts)
        } else {
            let (mut m, over) = Moment::walk(self.t, &texts);
            if let Some(turn) = over {
                self.t -= turn;
                self.turns += 1;
                m = Moment::walk(self.t, &texts).0;
            }
            m
        };
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p) && !self.calm).map(|p| p - area.min);
        self.step(&m, dt, pointer, mac);
        self.paint(ui, area);
        self.words(ui, area, &m, all.map(|c| c.1), voice);
        if !self.calm {
            ui.ctx().request_repaint_after(FRAME);
        }
    }

    /// Moves every dot to where the picture of this moment wants it.
    fn step(&mut self, m: &Moment, dt: f32, pointer: Option<egui::Vec2>, mac: bool) {
        let rows = self.dots.len() / self.cols.max(1);
        let middle = vec2(self.cols as f32 / 2.0, rows as f32 - BELOW) * self.gap;
        let far = pointer.map_or(egui::Vec2::ZERO, |p| ((p - middle) / (self.size.x / 2.0)).clamp(vec2(-1.0, -1.0), vec2(1.0, 1.0)) * vec2(9.0, 6.5));
        self.look += (far - self.look) * 0.2;

        // the face goes first and again after each turn; a new picture opens from the middle
        let mut pose = if self.calm { face::STILL } else { face::pose(m.t) };
        pose.look = (self.look.x, self.look.y);
        if self.turns > 0 && m.t < 1.4 {
            (pose.open, pose.big) = ([0.42; 2], 1.15);
        }
        let (Some(mut new), Some(mut old)) = (Small::new(self.cols, rows), Small::new(self.cols, rows)) else { return };
        let opened = if self.calm { 1.0 } else { (m.t - m.studio.unwrap_or(0.0)) / 0.8 };
        let before = opened < 1.0 && (m.studio.is_some() || self.turns > 0);
        if m.studio.is_some() {
            draw_studio(&mut new, m, mac);
            if before {
                draw_face(&mut old, &pose);
            }
        } else {
            draw_face(&mut new, &pose);
            if before {
                let (last, _) = Moment::walk(f32::INFINITY, &[""; 3]);
                draw_studio(&mut old, &last, mac);
            }
        }
        let open = if before { smooth(opened) * 94.0 * self.gap } else { f32::INFINITY };

        let calm = self.calm;
        let turns = (dt * 1000.0 / 8.0).round().clamp(1.0, 5.0) as usize;
        let ease = if calm { 1.0 } else { 1.0 - 0.9f32.powi(turns as i32) };
        let born = if self.turns == 0 && !calm { m.t } else { f32::INFINITY };
        let mut waves: Vec<(egui::Vec2, f32)> = m.waves.iter().map(|(p, at)| (middle + vec2(p.0, p.1) * self.gap, m.t - at)).collect();
        if self.turns > 0 {
            waves.push((middle, m.t));
        }
        waves.retain(|w| !calm && w.1 < 1.6);
        let (new, old, gap) = (new.map.pixels(), old.map.pixels(), self.gap);
        for (k, d) in self.dots.iter_mut().enumerate() {
            let home = d.home.to_vec2();
            let off = (home - middle).length();
            let px = if off < open { new[k] } else { old[k] };
            // the further from the middle, the later it comes at the very start
            if d.out || born * 1.5 - off / 900.0 < d.late {
                continue;
            }
            let a = px.alpha() as f32 / 255.0;
            let swell = if calm { 0.0 } else { ((home.x * 0.008 + home.y * 0.011 - m.t * 1.1).sin() + (home.x * 0.013 - home.y * 0.006 - m.t * 0.7).sin() - 0.4).max(0.0) * 0.55 };
            let mut wish = gap * (0.12 * (1.0 + swell)).max(smooth((a - 0.2) / 0.5) * 0.44);
            let mut force = egui::Vec2::ZERO;
            if let Some(p) = pointer {
                let v = d.at.to_vec2() - p;
                let far = v.length() + 0.01;
                let push = (1.0 - far / (gap * 6.5)).max(0.0);
                force += v / far * push * push * 2.2;
            }
            for (c, age) in &waves {
                let v = home - *c;
                let far = v.length() + 0.01;
                let edge = (far - age * 620.0).abs() / 55.0;
                if edge < 1.0 {
                    let f = (1.0 - edge) * (1.0 - age / 1.6);
                    force += v / far * f * 1.1;
                    wish *= 1.0 + f * 0.35;
                }
            }
            for _ in 0..turns {
                d.speed = (d.speed + (d.home - d.at) * 0.012 + force * 0.5) * 0.88;
                d.at += d.speed;
            }
            d.r += (wish - d.r) * ease;
            let c = if px.alpha() > 50 { [px.red(), px.green(), px.blue()].map(|v| v as f32 / a) } else { [REST.r(), REST.g(), REST.b()].map(f32::from) };
            (0..3).for_each(|i| d.ink[i] += (c[i] - d.ink[i]) * ease);
        }
    }

    /// All the dots as one mesh over one small round picture.
    fn paint(&mut self, ui: &Ui, area: Rect) {
        let k = ui.ctx().pixels_per_point();
        let disc = self.disc.get_or_insert_with(|| {
            const SIDE: usize = 24;
            let r = SIDE as f32 / 2.0;
            let px = (0..SIDE * SIDE).map(|i| {
                let far = ((i % SIDE) as f32 + 0.5 - r).hypot((i / SIDE) as f32 + 0.5 - r);
                Color32::from_white_alpha(((r - 1.0 - far + 0.5).clamp(0.0, 1.0) * 255.0) as u8)
            });
            ui.ctx().load_texture("figaro-dot", ColorImage::new([SIDE, SIDE], px.collect()), TextureOptions::LINEAR)
        });
        let mut mesh = Mesh::with_texture(disc.id());
        mesh.reserve_triangles(self.dots.len() * 2);
        mesh.reserve_vertices(self.dots.len() * 4);
        for d in &self.dots {
            // smaller than a pixel it is fainter, not smaller
            let faint = (d.r * k).min(1.0);
            if faint < 0.05 {
                continue;
            }
            let r = d.r.max(1.0 / k) * 24.0 / 22.0;
            let ink = Color32::from_rgb(d.ink[0] as u8, d.ink[1] as u8, d.ink[2] as u8).gamma_multiply(faint);
            mesh.add_rect_with_uv(Rect::from_center_size(area.min + d.at.to_vec2(), vec2(r, r) * 2.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), ink);
        }
        ui.painter().with_clip_rect(area).add(mesh);
    }

    /// The line with the command, and what Figaro says under it.
    fn words(&self, ui: &Ui, area: Rect, m: &Moment, names: [&str; 3], voice: bool) {
        if !m.bar {
            return;
        }
        use super::super::{art, kit};
        let p = ui.painter();
        let busy = m.doing.is_some();
        let bar = Rect::from_min_size(pos2(area.center().x - 160.0, area.top() + 11.0), vec2(320.0, 34.0));
        let ink = Color32::from_rgb(0x1c, 0x16, 0x13);
        p.rect(bar, 17.0, CREAM, egui::Stroke::new(2.0, if busy { ORANGE } else { CREAM }), egui::StrokeKind::Inside);
        kit::line(p, pos2(bar.left() + 16.0, bar.center().y), egui::Align2::LEFT_CENTER, &m.text, med(14.0), ink, 260.0);
        if !busy {
            let x = bar.left() + 17.0 + if m.text.is_empty() { 0.0 } else { kit::width(p, &m.text, med(14.0)) };
            p.vline(x, bar.center().y - 8.0..=bar.center().y + 8.0, egui::Stroke::new(2.0, ORANGE));
        }
        let c = pos2(bar.right() - 17.0, bar.center().y);
        p.circle_filled(c, 13.0, if busy { super::ACCENT } else { Color32::from_rgb(0xe9, 0xdd, 0xd3) });
        if busy {
            p.rect_filled(Rect::from_center_size(c, vec2(9.0, 9.0)), 2.0, Color32::WHITE);
        } else {
            art::icon(p, if voice { art::Icon::Mic } else { art::Icon::Pencil }, c, 16.0, DIM);
        }
        if let Some(k) = m.doing {
            let w = kit::width(p, names[k], med(12.0)) + 24.0;
            let r = Rect::from_center_size(pos2(area.center().x, bar.bottom() + 15.0), vec2(w, 20.0));
            p.rect_filled(r, 10.0, Color32::from_rgb(0x3a, 0x32, 0x2d));
            kit::line(p, r.center(), egui::Align2::CENTER_CENTER, names[k], med(12.0), CREAM, w);
        }
    }
}

/// Whether the person asked the system for less motion.
pub fn calm() -> bool {
    #[cfg(target_os = "macos")]
    return objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
        let mut on: i32 = 1;
        let read = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut on as *mut i32).cast(), 0) };
        read != 0 && on == 0
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXTS: [&str; 3] = ["Paint", "Night", "Lights"];

    #[test]
    fn each_command_is_done_and_the_show_ends() {
        let (end, long) = Moment::walk(f32::INFINITY, &TEXTS);
        assert!(end.roof.is_some() && end.night.is_some() && end.light.is_some());
        assert!((10.0..30.0).contains(&long.unwrap()));
        let first = Moment::walk(1.0, &TEXTS).0;
        assert!(first.studio.is_none() && !first.bar);
        // nothing changes before it is asked for
        for k in 0..2000 {
            let m = Moment::walk(k as f32 * 0.01, &TEXTS).0;
            assert!(m.roof.is_none() || !m.text.is_empty());
            assert!(m.night.is_none() || m.roof.is_some());
        }
    }

    #[test]
    fn without_motion_one_finished_picture_stands() {
        let m = Moment::still(&TEXTS);
        assert_eq!((m.text.as_str(), m.doing, m.tool), ("Night", Some(1), Some(Tool::Moon)));
        assert!(m.night.is_some_and(|n| m.t - n.0 > 0.7) && m.light.is_none());
    }

    #[test]
    fn the_picture_has_the_house_and_the_face() {
        let count = |s: &Small, c: Color32| s.map.pixels().iter().filter(|p| p.alpha() == 255 && (p.red(), p.green(), p.blue()) == (c.r(), c.g(), c.b())).count();
        let mut s = Small::new(126, 66).unwrap();
        draw_face(&mut s, &face::STILL);
        assert!(count(&s, ORANGE) > 300 && count(&s, CREAM) > 200);
        let mut s = Small::new(126, 66).unwrap();
        draw_studio(&mut s, &Moment::still(&TEXTS), true);
        assert!(count(&s, SKY) > 500 && count(&s, ORANGE) > 150 && count(&s, LIT) == 0);
    }

    /// What a second of the show takes of one processor core, without the graphics card:
    /// `cargo test --release show_takes -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn what_the_show_takes() {
        for (name, moves) in [("the show", true), ("the still picture", false)] {
            let ctx = egui::Context::default();
            super::super::super::art::fonts(&ctx);
            let mut show = Show::new(!moves);
            let size = vec2(720.0, 392.0);
            let (mut begun, frames) = (std::time::Instant::now(), 900);
            for k in 0..frames + 30 {
                if k == 30 {
                    begun = std::time::Instant::now();
                }
                let mut input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), time: Some(k as f64 * 0.0333), ..Default::default() };
                input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(2.0);
                let out = ctx.run_ui(input, |ui| show.show(ui, Rect::from_min_size(Pos2::ZERO, size), 22.0, true, true));
                std::hint::black_box(ctx.tessellate(out.shapes, 2.0));
            }
            let ms = begun.elapsed().as_secs_f64() * 1000.0 / frames as f64;
            println!("{name}: {} dots, {ms:.2} ms a frame, {:.1} % of a core at 30 frames a second", show.dots.len(), ms * 3.0);
        }
    }
}
