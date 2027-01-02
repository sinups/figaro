use super::think::{Thought, LASTS};

type V3 = [f32; 3];

pub const LINKS: usize = 5;
pub const DRAWN: usize = 13;
const LAG: f32 = 0.06;
const SWAY: f32 = 0.1;

const WIDE: f32 = 0.93;
const SIZES: [f32; LINKS] = [0.86, 0.72, 0.5, 0.31, 0.15];
const STEPS: [f32; LINKS] = [0.12, 0.42, 0.66, 0.78, 0.82];
const BENDS: [f32; LINKS] = [0.0, 0.2, 1.2, 2.1, 2.95];
const SEAT: [f32; 2] = [-0.08, 0.03];
pub const FUR: f32 = 0.18;
pub const BALL: f32 = 0.28;
pub const RISE: f32 = 0.9;
pub const RED: [f32; 3] = [0.87, 0.14, 0.18];

#[derive(Clone, Copy, Debug)]
pub struct Head {
    pub up: V3,
    pub right: V3,
    pub front: V3,
    pub middle: V3,
    pub wide: f32,
    pub gone: V3,
}

#[derive(Clone, Copy, Debug)]
pub struct Hat {
    pub brim: V3,
    pub up: V3,
    pub right: V3,
    pub wide: f32,
    pub links: [V3; LINKS],
    rests: Option<[V3; LINKS]>,
    lags: [V3; LINKS],
    off: V3,
    tip: f32,
}

fn add(a: V3, b: V3, k: f32) -> V3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

fn long(a: V3) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn unit(a: V3) -> V3 {
    let l = long(a).max(1e-5);
    a.map(|v| v / l)
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

impl Hat {
    pub fn new() -> Hat {
        let place = [0.0, 2.0, 0.0];
        Hat { brim: place, up: [0.0, 1.0, 0.0], right: [1.0, 0.0, 0.0], wide: 0.9, links: [place; LINKS], rests: None, lags: [[0.0; 3]; LINKS], off: [0.0; 3], tip: 0.0 }
    }

    pub fn step(&mut self, dt: f32, thought: Option<(Thought, f32)>, head: &Head) {
        let ease = 1.0 - (-dt * 7.0).exp();
        let (off, tip) = match thought {
            Some((Thought::Scratch, t)) => {
                let side = if t < LASTS / 2.0 { 1.0 } else { -1.0 };
                ([-0.1 * side, 0.12, 0.0], -0.2 * side)
            }
            _ => ([0.0; 3], 0.0),
        };
        self.off = add(self.off, add(off, self.off, -1.0), ease);
        self.tip += (tip - self.tip) * ease;

        let axis = |tz: f32| unit(add(add(head.up, head.right, tz.tan()), head.front, SEAT[0].tan()));
        let high = (1.0 - WIDE * WIDE).sqrt() + 0.04;
        let brim = add(head.middle, axis(SEAT[1]), high);
        self.brim = add(add(add(brim, head.right, self.off[0]), head.up, self.off[1]), head.front, self.off[2]);
        self.up = axis(SEAT[1] + self.tip);
        self.right = unit(cross(self.up, unit(cross(head.right, self.up))));
        self.wide = WIDE * head.wide;

        let ahead = unit(cross(self.right, self.up));
        let droop = unit(add(self.right, ahead, 0.25));
        let mut rests = [add(self.brim, self.up, STEPS[0]); LINKS];
        for k in 1..LINKS {
            let (s, c) = BENDS[k].sin_cos();
            let mut p = add(rests[k - 1], add(self.up.map(|v| v * c), droop, s), STEPS[k]);
            if k > 1 {
                let out = add(p, head.middle, -1.0);
                let room = 0.98 * head.wide + if k == LINKS - 1 { BALL } else { SIZES[k] * 0.8 };
                if long(out) < room {
                    p = add(head.middle, unit(out), room);
                }
            }
            rests[k] = p;
        }
        let was = self.rests.unwrap_or(rests);
        for k in 0..LINKS {
            let far = (k as f32 / (LINKS - 1) as f32).powi(2);
            let left = add(add(was[k], rests[k], -1.0), head.gone, -1.0);
            let lag = add(self.lags[k], left, far).map(|v| v * (-dt / LAG).exp());
            let most = SWAY * far;
            self.lags[k] = if long(lag) > most { unit(lag).map(|v| v * most) } else { lag };
            self.links[k] = add(rests[k], self.lags[k], 1.0);
        }
        self.rests = Some(rests);
    }

    pub fn drawn(&self) -> [[f32; 4]; DRAWN] {
        let at = |k: isize| {
            let k = k.clamp(0, LINKS as isize - 1) as usize;
            let p = self.links[k];
            [p[0], p[1], p[2], SIZES[k]]
        };
        std::array::from_fn(|n| {
            let x = n as f32 * (LINKS - 1) as f32 / (DRAWN - 1) as f32;
            let k = (x as isize).min(LINKS as isize - 2);
            let t = x - k as f32;
            let (a, b, c, d) = (at(k - 1), at(k), at(k + 1), at(k + 2));
            [0, 1, 2, 3].map(|i| 0.5 * (2.0 * b[i] + (c[i] - a[i]) * t + (2.0 * a[i] - 5.0 * b[i] + 4.0 * c[i] - d[i]) * t * t + (3.0 * b[i] - a[i] - 3.0 * c[i] + d[i]) * t * t * t))
        })
    }
}
