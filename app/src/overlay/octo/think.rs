use std::f32::consts::{PI, TAU};

pub const LASTS: f32 = 5.4;
const FADE: f32 = 0.22;
const PUZZLE: f32 = LASTS / 2.0;
const ROUND: f32 = 2.7;
const BREATH: f32 = 1.8;
const MARK: [(f32, f32); 6] = [(-0.3, 0.32), (0.0, 0.56), (0.3, 0.32), (0.2, 0.02), (0.0, -0.2), (0.0, -0.58)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thought {
    Wiggle,
    Scratch,
    Meditate,
    Conduct,
    Peel,
}

pub const THOUGHTS: [Thought; 3] = [Thought::Scratch, Thought::Meditate, Thought::Conduct];

#[derive(Clone, Copy, Debug)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub alpha: f32,
    pub rimmed: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Muse {
    pub thought: Thought,
    pub age: f32,
    pub lift: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Bearing {
    pub lean: [f32; 2],
    pub yaw: f32,
    pub lift: f32,
    pub lid: f32,
    pub gaze: (f32, f32),
    pub mouth: f32,
}

pub const RIND: usize = 17;
const BANDS: f32 = 3.0;
const PEELS: (f32, f32) = (0.45, 3.35);
const PICKS: [f32; 3] = [3.8, 5.15, 6.5];
const HALF: f32 = 0.4;

#[derive(Clone, Copy, Debug)]
pub struct Orange {
    pub at: [f32; 3],
    pub size: f32,
    pub bare: f32,
    pub spin: f32,
    pub rind: [[f32; 4]; RIND],
    pub left: f32,
    pub slice: [f32; 4],
    pub tilt: f32,
}

impl Thought {
    pub fn lasts(self) -> f32 {
        if self == Thought::Peel { 8.6 } else { LASTS }
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let x = ((x - a) / (b - a)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn pop(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.7 * x.powi(3) + 1.7 * x.powi(2)
}

fn open(age: f32) -> f32 {
    let x = age % BREATH / BREATH;
    if x < 0.45 { 1.0 - smooth(0.0, 0.45, x) } else { pop((x - 0.45) / 0.3) }
}

fn curve(a: (f32, f32), b: (f32, f32), c: (f32, f32), s: f32) -> (f32, f32) {
    let q = 1.0 - s;
    let at = |a: f32, b: f32, c: f32| q * q * a + 2.0 * q * s * b + s * s * c;
    (at(a.0, b.0, c.0), at(a.1, b.1, c.1))
}

impl Muse {
    pub fn dots(&self) -> Vec<Dot> {
        let age = self.age;
        let shown = smooth(0.0, FADE, age) * smooth(LASTS, LASTS - FADE, age);
        let plain = |x: f32, y: f32, size: f32, alpha: f32| Dot { x, y, size, alpha, rimmed: false };
        let mut all: Vec<Dot> = match self.thought {
            Thought::Peel => Vec::new(),
            Thought::Wiggle => (0..6)
                .map(|k| {
                    let a = (k as f32 / 6.0 - age * 1.3).rem_euclid(1.0) * TAU;
                    plain(a.sin() * 0.36, 3.35 - a.cos() * 0.36, 0.12, 1.0 - k as f32 * 0.14)
                })
                .collect(),
            Thought::Scratch => {
                let now = age % PUZZLE;
                let (sn, c) = (0.2 * (age * 4.2).sin()).sin_cos();
                MARK.into_iter()
                    .enumerate()
                    .filter_map(|(k, (x, y))| {
                        let t = now - 0.15 - k as f32 * 0.1;
                        let gone = smooth(PUZZLE - 0.25, PUZZLE, now);
                        let wide = 1.0 + gone * 0.9;
                        (t > 0.0).then(|| plain((x * c - y * sn) * wide, 3.5 + (x * sn + y * c) * wide, 0.15 * pop(t / 0.28), 1.0 - gone))
                    })
                    .collect()
            }
            Thought::Meditate => (0..6)
                .map(|k| {
                    let side: f32 = if k < 3 { 1.0 } else { -1.0 };
                    let a = age * TAU / ROUND - (k % 3) as f32 * 0.42 + if k < 3 { 0.0 } else { PI };
                    let (u, near) = (a.sin() * 1.85, a.cos());
                    let (sn, c) = (0.5 * side).sin_cos();
                    let v = -near * 0.4;
                    let (x, y) = (u * c - v * sn, u * sn + v * c);
                    let seen = if near < 0.0 { smooth(0.85, 1.1, (x / 1.02).hypot(y / 0.95)) } else { 1.0 };
                    Dot { x, y: 2.1 + self.lift * 0.887 + y, size: 0.24 * (0.85 + 0.2 * near) * (1.0 - (k % 3) as f32 * 0.2), alpha: seen, rimmed: true }
                })
                .collect(),
            Thought::Conduct => {
                let wide = open(age);
                (0..8)
                    .map(|k| {
                        let a = k as f32 * TAU / 8.0 + age * 1.1 + (1.0 - wide) * 2.4;
                        plain(a.sin() * (0.07 + 0.55 * wide), 3.42 + a.cos() * (0.07 + 0.55 * wide), 0.18 - 0.05 * wide, 1.0)
                    })
                    .collect()
            }
        };
        for d in &mut all {
            d.size *= mix(0.4, 1.0, shown);
            d.alpha *= shown;
        }
        all.retain(|d| d.alpha > 0.01 && d.size > 0.01);
        all
    }

    pub fn bearing(&self) -> Bearing {
        let age = self.age;
        match self.thought {
            Thought::Wiggle => Bearing { gaze: ((age * 0.7).sin() * 0.8, -0.6), ..Default::default() },
            Thought::Scratch => {
                let side = if age < PUZZLE { 1.0 } else { -1.0 };
                Bearing { lean: [0.0, 0.2 * side], yaw: -0.14 * side, gaze: (-1.2 * side, 3.8), ..Default::default() }
            }
            Thought::Meditate => Bearing { lift: 0.62 + 0.14 * (age * 2.0).sin(), lid: 1.0, ..Default::default() },
            Thought::Peel => {
                let open = self.opens();
                let (_, t) = self.meal().unwrap_or((0, 0.0));
                let last = age >= PICKS[2] + 0.95;
                let chews = if last { smooth(8.1, 7.9, age) } else { smooth(1.32, 1.2, t) } * smooth(0.95, 1.0, t);
                let glad = smooth(0.9, 1.0, t) * if last { smooth(8.5, 8.3, age) } else { smooth(1.34, 1.22, t) };
                let up = smooth(0.15, 0.5, t);
                let sway = 0.07 * chews * (age * 11.0).sin();
                Bearing { lean: [0.1 - 0.1 * up, sway], gaze: (0.4 * smooth(0.0, 0.2, t) * (1.0 - up), mix(-2.6, -0.9, up)), mouth: (1.15 * open).max(0.3 * chews * (age * 15.0).sin().max(0.0)), lid: 0.92 * glad, ..Default::default() }
            }
            Thought::Conduct => Bearing { lean: [-0.08 + 0.1 * (1.0 - open(age)), 0.0], gaze: (0.0, 3.8), ..Default::default() },
        }
    }

    fn meal(&self) -> Option<(usize, f32)> {
        PICKS.iter().rposition(|p| self.age >= *p).map(|n| (n, self.age - PICKS[n]))
    }

    fn opens(&self) -> f32 {
        self.meal().map_or(0.0, |(_, t)| smooth(0.42, 0.56, t) * smooth(0.7, 0.62, t) + smooth(0.72, 0.8, t) * smooth(0.96, 0.86, t))
    }

    pub fn orange(&self) -> Option<Orange> {
        if self.thought != Thought::Peel {
            return None;
        }
        let age = self.age;
        let bare = ((age - PEELS.0) / (PEELS.1 - PEELS.0)).clamp(0.0, 1.0);
        let at = [0.0, -0.62, 1.95];
        let (mut left, mut slice, mut tilt) = (1.0, [0.0; 4], 0.0);
        if let Some((n, t)) = self.meal() {
            left = 1.0 - (n as f32 + smooth(0.0, 0.16, t)) / 3.0;
            let way = smooth(0.1, 0.52, t);
            let (x, y) = curve((0.34, -0.55), (1.15, -0.5), (0.05, 0.02), way);
            let bitten = 1.0 - 0.36 * smooth(0.62, 0.68, t) - 0.64 * smooth(0.86, 0.95, t);
            slice = [x, y + 0.1 * (1.0 - bitten), mix(2.15, 1.62, way), HALF * smooth(0.0, 0.16, t) * bitten];
            tilt = mix(-0.9, 0.12, way);
        }
        let size = 0.54 * pop(age / 0.35) * if left < 0.02 { 0.0 } else { 1.0 };
        let whole = bare * (BANDS + 1.0);
        let spin = 0.9 - whole * TAU;
        let peel = self.peel_at(at, 0.5);
        let drop = (age - PEELS.1 - 0.1).max(0.0);
        let shown = smooth(0.42, 0.2, drop) * smooth(0.0, 0.08, bare);
        let long = 0.066 * (bare * 1.25).min(1.0);
        let rind = std::array::from_fn(|k| {
            let n = k as f32;
            let a = n * 0.52 + (age * 2.6).sin() * 0.06 * n / 3.0;
            let wide = 0.2 * (n / 5.0).min(1.0);
            [peel[0] + 0.012 * n * bare + a.sin() * wide, peel[1] - n * long - 3.2 * drop * drop, peel[2] + (a.cos() - 0.4) * wide, 0.1 * shown]
        });
        Some(Orange { at, size, bare, spin, rind, left, slice, tilt })
    }

    fn peel_at(&self, at: [f32; 3], size: f32) -> [f32; 3] {
        let bare = ((self.age - PEELS.0) / (PEELS.1 - PEELS.0)).clamp(0.0, 1.0);
        let y = (1.0 - 2.0 * bare).clamp(-0.92, 0.92);
        let round = (1.0 - y * y).sqrt() * size;
        [at[0] + round * 0.78, at[1] + y * size * 0.95, at[2] + round * 0.62]
    }

    pub fn raised(&self, arm: usize, s: f32) -> f32 {
        if self.thought == Thought::Meditate { (0.14 * (self.age * 2.6 - s * 2.2 + arm as f32 * 0.8).sin() - 0.42) * s } else { 0.0 }
    }

    pub fn led(&self, arm: usize, s: f32) -> Option<[f32; 3]> {
        let side = match arm {
            2 => 1.0,
            5 => -1.0,
            _ => return None,
        };
        let ((x, y), depth) = match self.thought {
            Thought::Peel => {
                let orange = self.orange()?;
                let hold = [side * 0.46, orange.at[1] - 0.12, orange.at[2] - 0.05];
                let mut tip = if side > 0.0 && self.age < PEELS.1 + 0.15 { self.peel_at(orange.at, 0.5) } else { hold };
                let mut gone = smooth(PICKS[2], PICKS[2] + 0.3, self.age);
                if let Some((n, t)) = self.meal().filter(|_| side > 0.0) {
                    let slice = orange.slice;
                    let back = smooth(0.92, 1.2, t);
                    let from = smooth(0.0, 0.12, t);
                    tip = [0, 1, 2].map(|k| mix(mix(hold[k], slice[k] + [0.55 * slice[3], -0.04, 0.0][k], from), hold[k], back));
                    gone = if n == 2 { back } else { 0.0 };
                }
                let tip = [mix(tip[0], side * 1.7, gone), mix(tip[1], -0.45, gone), mix(tip[2], 0.9, gone)];
                (curve((side * 0.5, 0.3), (side * 2.25, -0.55), (tip[0] + side * 0.06, tip[1]), s), mix(0.0, tip[2] + 0.1, smooth(0.0, 0.85, s)))
            }
            Thought::Scratch if (side > 0.0) == (self.age < PUZZLE) => {
                let to = 0.13 * (self.age * 15.0).sin();
                (curve((side * 0.55, 0.5), (side * 3.0, 1.3), (side * 0.42 + to, 2.42), s), mix(-0.2, 0.45, s))
            }
            Thought::Meditate => (curve((side * 0.5, 0.35), (side * 2.5, -0.3), (side * 1.62, 1.0), s), 0.3),
            Thought::Conduct => {
                let tip = (side * (0.72 + 0.8 * open(self.age)), 3.3 + 0.1 * (self.age * 3.0).sin());
                (curve((side * 0.5, 0.5), (side * 2.3, 0.9), tip, s), mix(-0.1, 0.1, s))
            }
            _ => return None,
        };
        Some([x, y, depth])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Thought; 4] = [Thought::Wiggle, Thought::Scratch, Thought::Meditate, Thought::Conduct];

    #[test]
    fn each_thought_stays_in_its_place() {
        for thought in ALL {
            for n in 0..=(LASTS * 60.0) as usize {
                let muse = Muse { thought, age: n as f32 / 60.0, lift: 0.76 };
                for d in muse.dots() {
                    assert!([d.x, d.y, d.size, d.alpha].iter().all(|v| v.is_finite()), "{thought:?} at {}", muse.age);
                    assert!(d.x.abs() + d.size < 3.0 && d.y + d.size < 4.8 && d.alpha <= 1.0, "{thought:?} at {}: {d:?}", muse.age);
                }
            }
        }
    }

    #[test]
    fn the_orange_is_peeled_and_eaten_whole() {
        let at = |age| Muse { thought: Thought::Peel, age, lift: 0.0 };
        assert!(ALL.iter().all(|t| Muse { thought: *t, age: 1.0, lift: 0.0 }.orange().is_none()));
        let mut before = (0.0, 1.0);
        for n in 0..=(Thought::Peel.lasts() * 60.0) as usize {
            let muse = at(n as f32 / 60.0);
            let o = muse.orange().unwrap();
            let strip = o.rind.iter().filter(|p| p[3] > 0.005);
            let all = [[o.at[0], o.at[1], o.at[2], o.size], o.slice];
            for p in all.iter().filter(|p| p[3] > 0.01).chain(strip) {
                assert!(p.iter().all(|v| v.is_finite()) && p[0].abs() < 2.0 && (-3.0..1.0).contains(&p[1]), "{p:?} at {}", muse.age);
            }
            assert!(o.bare >= before.0 && o.left <= before.1 + 1e-5, "it does not grow back at {}", muse.age);
            before = (o.bare, o.left);
            for arm in [2, 5] {
                assert!((0..=8).all(|k| muse.led(arm, k as f32 / 8.0).unwrap().iter().all(|v| v.abs() < 3.0)), "arm {arm} at {}", muse.age);
            }
        }
        assert!(before.0 == 1.0 && before.1 < 0.01);
        let end = at(Thought::Peel.lasts()).orange().unwrap();
        assert!(end.size == 0.0 && end.slice[3] < 0.01 && end.rind.iter().all(|p| p[3] < 0.005));
    }

    #[test]
    fn a_thought_comes_and_goes_softly() {
        for thought in ALL {
            for age in [0.0, LASTS] {
                assert!(Muse { thought, age, lift: 0.0 }.dots().is_empty(), "{thought:?} at {age}");
            }
            assert!(!Muse { thought, age: 0.6, lift: 0.0 }.dots().is_empty(), "{thought:?} is seen at once");
        }
    }
}
