//! What is given to the shader: the same numbers on both systems. `metal` draws them on a Mac
//! (`octo.metal`), `dx` on Windows (`octo.wgsl`). The two shaders show the same: change both.

use super::hat::{self, DRAWN};
use super::snow;
use super::sim::{Octopus, Sign, ARMS, JOINTS};
use super::think::{Thought, RIND};

/// Signs in one frame, at most.
pub const MARKS: usize = 80;
const FLAKE: f32 = 8.0;

/// Its three colours, all from the one the person chooses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    base: [f32; 3],
    pale: [f32; 3],
    dark: [f32; 3],
}

impl Paint {
    pub fn of(rgb: u32) -> Paint {
        let [_, r, g, b] = rgb.to_be_bytes();
        let base = [r, g, b].map(|v| f32::from(v) / 255.0);
        let grey = base[0] * 0.3 + base[1] * 0.59 + base[2] * 0.11;
        Paint {
            base,
            pale: base.map(|v| v + (1.0 - v) * 0.76),
            // a little more colour than the light of it, or it looks like dirt
            dark: base.map(|v| ((v + (v - grey) * 0.35) * 0.6).clamp(0.02, 1.0)),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Body {
    pub at: [f32; 4],
    state: [f32; 4],
    more: [f32; 4],
    look: [f32; 4],
    turn: [[f32; 4]; 3],
    colors: [[f32; 4]; 3],
    arms: [[f32; 4]; ARMS],
    joints: [[f32; 4]; ARMS * JOINTS],
    brim: [f32; 4],
    crown: [f32; 4],
    aside: [f32; 4],
    felt: [f32; 4],
    links: [[f32; 4]; DRAWN],
    fruit: [f32; 4],
    skin: [f32; 4],
    rind: [[f32; 4]; RIND],
    slice: [f32; 4],
    wedge: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Mark {
    at: [f32; 4],
    color: [f32; 4],
    more: [f32; 4],
}

/// The part of the desktop that is drawn: its left top corner in points, pixels in a point.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub left: f64,
    pub top: f64,
    pub scale: f64,
}

fn four(v: [f32; 3]) -> [f32; 4] {
    [v[0], v[1], v[2], 0.0]
}

fn with(c: [f32; 3], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

/// Everything in a picture `w` × `h` pixels: the octopus and the signs over it.
pub fn scene(o: &Octopus, paint: &Paint, view: View, w: f32, h: f32) -> (Body, Vec<Mark>) {
    let look = o.look();
    let px = |p: (f64, f64)| [((p.0 - view.left) * view.scale) as f32, ((p.1 - view.top) * view.scale) as f32];
    let unit = (o.unit() * view.scale) as f32;
    let at = px(o.pos);
    let mut b = Body {
        at: [w, h, at[0], at[1]],
        state: [unit, look.lift, look.squash, look.lid],
        more: [look.mouth, look.ball, 0.3, 0.0],
        look: [look.eyes.0, look.eyes.1, 0.0, 0.0],
        turn: look.turn.map(four),
        colors: [paint.base, paint.pale, paint.dark].map(four),
        arms: o.thick,
        joints: [[0.0; 4]; ARMS * JOINTS],
        brim: [0.0; 4],
        crown: [0.0; 4],
        aside: [0.0; 4],
        felt: [0.0; 4],
        links: [[0.0; 4]; DRAWN],
        fruit: [0.0; 4],
        skin: [0.0; 4],
        rind: [[0.0; 4]; RIND],
        slice: [0.0; 4],
        wedge: [0.0; 4],
    };
    if let Some(f) = look.busy.and_then(|m| m.orange()) {
        let space = |p: [f32; 3], r: f32| with(super::sim::plane(p[0], p[1], p[2]), r);
        b.fruit = space(f.at, f.size);
        b.skin = [f.bare, f.spin, 1.0, 0.0];
        b.slice = space([f.slice[0], f.slice[1], f.slice[2]], f.slice[3]);
        b.wedge = [f.left, f.tilt, 0.0, 0.0];
        b.rind = f.rind.map(|p| space([p[0], p[1], p[2]], p[3]));
    }
    if let Some(hat) = &o.hat {
        b.brim = with(hat.brim, hat.wide);
        b.crown = with(hat.up, hat::FUR);
        b.aside = with(hat.right, hat::BALL);
        b.felt = with(hat::RED, 1.0);
        b.look[2] = o.white();
        b.links = hat.drawn();
    }
    let over = look.busy.is_some_and(|m| m.thought != Thought::Meditate);
    let rise = if o.hat.is_some() && over { hat::RISE } else { 0.0 };
    for (to, j) in b.joints.iter_mut().zip(o.joints.iter().flatten()) {
        *to = four(*j);
    }
    let mut marks: Vec<Mark> = Vec::new();
    for d in look.busy.map_or(Vec::new(), |m| m.dots()) {
        let p = px((o.pos.0 + f64::from(d.x) * o.unit(), o.pos.1 - f64::from(d.y + rise) * o.unit()));
        let mut mark = |size: f32, color| marks.push(Mark { at: [p[0], p[1], size * unit, 0.0], color: with(color, d.alpha), more: [5.0, 0.0, 0.0, 0.0] });
        if d.rimmed {
            mark(d.size + 0.045, paint.dark);
        }
        mark(d.size, if d.rimmed { paint.pale } else { paint.base });
    }
    let above = if o.hat.is_some() { hat::RISE * 0.9 } else { 0.0 };
    if let Some(t) = look.sheets {
        for k in 0..3 {
            let a = (t + k as f32 / 3.0).fract();
            // over in a high bow, back in a low one
            let (x, high) = if a < 0.6 { (a / 0.6, 1.3) } else { ((1.0 - a) / 0.4, 0.35) };
            let p = px((o.pos.0 + (f64::from(x) * 2.0 - 1.0) * 1.5 * o.unit(), o.pos.1 - (2.3 + f64::from(above) + high * 4.0 * f64::from(x * (1.0 - x))) * o.unit()));
            let turn = (x - 0.5) * 1.1;
            let mut mark = |dx: f32, dy: f32, size: f32, color, kind| {
                let (s, c) = turn.sin_cos();
                marks.push(Mark { at: [p[0] + dx * c + dy * s, p[1] - dx * s + dy * c, size, turn], color, more: [kind, 0.0, 0.0, 0.0] });
            };
            mark(0.0, 0.0, unit * 0.5, with(paint.dark, 1.0), 6.0);
            mark(0.0, 0.0, unit * 0.43, [1.0, 1.0, 1.0, 1.0], 6.0);
            for line in [-0.14, 0.02, 0.18] {
                mark(0.0, line * unit, unit * 0.2, with(paint.base, 1.0), 3.0);
            }
        }
    }
    for s in &o.sparks {
        let (p, age) = (px(s.at), s.age(o.t));
        let fade = (1.0 - age).min(1.0) * 1.6;
        let (kind, color, turn) = match s.sign {
            Sign::Heart => (0.0, [1.0, 0.36, 0.45], (age * 9.0).sin() * 0.2),
            Sign::Star => (1.0, [1.0, 0.79, 0.24], age * 2.0),
            Sign::Sleep => (2.0, paint.dark, 0.15),
            // seen on a dark page and on a light one
            Sign::Dash(a) => (3.0, paint.base, -a),
            Sign::Ring => (4.0, paint.dark, 0.0),
        };
        let size = s.size * view.scale as f32 * if matches!(s.sign, Sign::Heart | Sign::Star) { (age * 8.0).min(1.0) } else { 1.0 } / if s.sign == Sign::Ring { 1.0 } else { 1.6 };
        if s.sign == Sign::Ring {
            // a light edge, or it is lost on a dark page
            marks.push(Mark { at: [p[0], p[1], size, turn], color: with(paint.pale, fade.min(1.0)), more: [kind, age, unit * 0.24, 0.0] });
        }
        marks.push(Mark { at: [p[0], p[1], size, turn], color: with(color, fade.min(1.0)), more: [kind, age, unit * 0.12, 0.0] });
    }
    if let Some((snow, at)) = o.snow() {
        let (behind, before): (Vec<_>, Vec<_>) = snow.flakes().filter(|f| f.alpha > 0.01).partition(|f| f.behind);
        let flake = |f: snow::Flake| {
            let p = px((at.0 + f64::from(f.x) * o.unit(), at.1 - f64::from(f.y) * o.unit()));
            Mark { at: [p[0], p[1], (f.size * unit).max(1.2), f.turn], color: [1.0, 1.0, 1.0, f.alpha], more: [FLAKE, 0.0, f.blur, f32::from(u8::from(f.behind))] }
        };
        marks.splice(0..0, behind.into_iter().map(flake));
        marks.extend(before.into_iter().map(flake));
    }
    marks.truncate(MARKS);
    (b, marks)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn behind(marks: &[Mark]) -> usize {
    marks.iter().take_while(|m| m.more[3] > 0.5).count()
}

/// A square of the picture this many pixels wide has a list of its own.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const TILE: usize = 16;

/// What can be seen in one square of the picture, a bit for each part.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    /// Pieces of the arms, eight to an arm; and those whose shadow is there.
    arms: [u32; 2],
    shade: [u32; 2],
    signs: [u32; 3],
    /// 1 the head, 2 the shadow of it, 4 the hat, 8 the orange.
    body: u32,
    /// Between what depths the arms and the head are.
    near: f32,
    far: f32,
}

/// The squares of the picture, row by row. The shader looks only at what is named here.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn tiles(b: &Body, marks: &[Mark]) -> Vec<Tile> {
    use super::sim::CAM;
    // an arm and the head melt into each other this near, and a dark corner is felt as far
    const ROUND: f32 = 0.34;
    const HEAD: f32 = 2.0;
    let [w, h, cx, cy] = b.at;
    let (unit, lift) = (b.state[0], b.state[1]);
    let (cols, rows) = ((w as usize).div_ceil(TILE), (h as usize).div_ceil(TILE));
    let mut all = vec![Tile { arms: [0; 2], shade: [0; 2], signs: [0; 3], body: 0, near: f32::MAX, far: f32::MIN }; cols * rows];
    // the squares that come as near as `r` to the line from `p` to `q`, all in pixels
    let mut put = |p: [f32; 2], q: [f32; 2], r: f32, mark: &mut dyn FnMut(&mut Tile)| {
        let span = |a: f32, b: f32, n: usize| {
            let (a, b) = ((a.min(b) - r) / TILE as f32, (a.max(b) + r) / TILE as f32);
            (a.floor().clamp(0.0, n as f32) as usize, (b.ceil().clamp(0.0, n as f32)) as usize)
        };
        let ((x0, x1), (y0, y1)) = (span(p[0], q[0], cols), span(p[1], q[1], rows));
        let d = [q[0] - p[0], q[1] - p[1]];
        let long = (d[0] * d[0] + d[1] * d[1]).max(1e-5);
        let far = r + TILE as f32 * 0.7072;
        for y in y0..y1 {
            for x in x0..x1 {
                let c = [(x as f32 + 0.5) * TILE as f32 - p[0], (y as f32 + 0.5) * TILE as f32 - p[1]];
                let k = ((c[0] * d[0] + c[1] * d[1]) / long).clamp(0.0, 1.0);
                if (c[0] - d[0] * k).hypot(c[1] - d[1] * k) <= far {
                    mark(&mut all[y * cols + x]);
                }
            }
        }
    };
    let flat = |j: &[f32; 4]| [j[0], j[1] * CAM.0 - j[2] * CAM.1];
    let deep = |j: &[f32; 4]| -j[1] * CAM.1 - j[2] * CAM.0;
    let px = |p: [f32; 2], x: f32, y: f32| [cx + (p[0] + x) * unit, cy - (p[1] + y) * unit];
    let (sx, sy, soft) = (0.42 + lift * 0.35, -0.3 - lift * 0.75, 0.38 + lift * 0.35);
    for arm in 0..ARMS {
        let thick = b.arms[arm][0].max(b.arms[arm][1]);
        for k in 0..JOINTS - 1 {
            let (p, q) = (&b.joints[arm * JOINTS + k], &b.joints[arm * JOINTS + k + 1]);
            let (n, one) = (arm / 4, 1 << (arm % 4 * 8 + k));
            let (near, far) = (deep(p).min(deep(q)) - thick - 0.05, deep(p).max(deep(q)) + thick + 0.05);
            put(px(flat(p), 0.0, 0.0), px(flat(q), 0.0, 0.0), (thick + ROUND) * unit, &mut |t| {
                t.arms[n] |= one;
                (t.near, t.far) = (t.near.min(near), t.far.max(far));
            });
            put(px(flat(p), sx, sy), px(flat(q), sx, sy), (thick + soft) * unit, &mut |t| t.shade[n] |= one);
        }
    }
    let mid = [0, 1, 2].map(|k| b.turn[k][1] * 0.65 + if k == 1 { 0.55 + lift } else { 0.0 });
    let mid = [mid[0], mid[1], mid[2], 0.0];
    let c = px(flat(&mid), 0.0, 0.0);
    put(c, c, (HEAD + 0.1) * unit, &mut |t| {
        t.body |= 1;
        (t.near, t.far) = (t.near.min(deep(&mid) - HEAD - 0.2), t.far.max(deep(&mid) + HEAD + 0.2));
    });
    for (parts, bit) in [(worn(b), 4), (held(b), 8)] {
        for p in &parts {
            let r = p[3] + 0.2;
            let c = px(flat(p), 0.0, 0.0);
            put(c, c, r * unit, &mut |t| {
                t.body |= bit;
                (t.near, t.far) = (t.near.min(deep(p) - r - 0.05), t.far.max(deep(p) + r + 0.05));
            });
        }
    }
    let c = px([0.0, 0.12], sx, sy);
    put(c, c, 1.25 * (1.0 + (0.5 + lift * 0.35) / 0.8) * unit, &mut |t| t.body |= 2);
    for (k, m) in marks.iter().enumerate() {
        let c = [m.at[0], m.at[1]];
        put(c, c, m.at[2] * 1.415, &mut |t| t.signs[k / 32] |= 1 << (k % 32));
    }
    all
}

fn worn(b: &Body) -> Vec<[f32; 4]> {
    if b.felt[3] == 0.0 {
        return Vec::new();
    }
    let last = b.links[DRAWN - 1];
    let brim = [b.brim[0], b.brim[1], b.brim[2], b.brim[3] + b.crown[3]];
    let ball = [last[0], last[1], last[2], b.aside[3]];
    b.links.into_iter().chain([brim, ball]).collect()
}

fn held(b: &Body) -> Vec<[f32; 4]> {
    let strip = b.rind.into_iter().filter(|p| p[3] > 0.005);
    strip.chain([b.fruit, b.slice].into_iter().filter(|p| p[3] > 0.01)).collect()
}

/// The part of the picture the body, the arms and their shadow can be in: left, top, width,
/// height in pixels. Nothing else has to be looked at, which matters where there is no graphics card.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn bounds(b: &Body) -> [u32; 4] {
    use super::sim::CAM;
    let (unit, lift) = (b.state[0], b.state[1]);
    let flat = |j: &[f32; 4]| (j[0], j[1] * CAM.0 - j[2] * CAM.1);
    let mut all = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let mut take = |x: f32, y: f32, rx: f32, ry: f32| {
        all = [all[0].min(x - rx), all[1].min(y - ry), all[2].max(x + rx), all[3].max(y + ry)];
    };
    let (sx, sy, soft) = (0.42 + lift * 0.35, -0.3 - lift * 0.75, 0.95 + lift * 0.35);
    for (x, y) in b.joints.iter().map(flat) {
        take(x, y, 0.6, 0.6);
        take(x + sx, y + sy, soft, soft);
    }
    for p in worn(b).iter().chain(&held(b)) {
        let (x, y) = flat(p);
        take(x, y, p[3] + 0.15, p[3] + 0.15);
    }
    let mid = [0, 1, 2].map(|k| b.turn[k][1] * 0.65 + if k == 1 { 0.55 + lift } else { 0.0 });
    let (x, y) = flat(&[mid[0], mid[1], mid[2], 0.0]);
    take(x, y, 2.1, 2.1);
    let wide = 1.0 + (0.5 + lift * 0.35) / 0.8;
    take(sx, sy + 0.12, 1.25 * wide, 0.72 * wide);
    let [w, h, cx, cy] = b.at;
    let (l, r) = ((cx + all[0] * unit).floor().clamp(0.0, w), (cx + all[2] * unit).ceil().clamp(0.0, w));
    let (t, d) = ((cy - all[3] * unit).floor().clamp(0.0, h), (cy - all[1] * unit).ceil().clamp(0.0, h));
    [l as u32, t as u32, (r - l) as u32, (d - t) as u32]
}
