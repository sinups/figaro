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
            Thought::Conduct => Bearing { lean: [-0.08 + 0.1 * (1.0 - open(age)), 0.0], gaze: (0.0, 3.8), ..Default::default() },
        }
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
    fn a_thought_comes_and_goes_softly() {
        for thought in ALL {
            for age in [0.0, LASTS] {
                assert!(Muse { thought, age, lift: 0.0 }.dots().is_empty(), "{thought:?} at {age}");
            }
            assert!(!Muse { thought, age: 0.6, lift: 0.0 }.dots().is_empty(), "{thought:?} is seen at once");
        }
    }
}
