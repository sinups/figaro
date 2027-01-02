pub const FLAKES: usize = 64;
pub const LASTS: f32 = 5.9;
pub const SHAKES: f32 = 4.2;
const SHOOK: f32 = 0.75;
const BITS: usize = 26;
const TOP: f32 = 5.0;
const DEEP: f32 = 6.9;
const SIDE: f32 = 3.7;

#[derive(Clone, Copy, Debug)]
pub struct Snow {
    pub age: f32,
    pub shown: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Flake {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub alpha: f32,
    pub blur: f32,
    pub turn: f32,
    pub behind: bool,
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let x = ((x - a) / (b - a)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn chance(n: usize, salt: u32) -> f32 {
    let mut h = (n as u32).wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

impl Snow {
    pub fn flakes(&self) -> impl Iterator<Item = Flake> + '_ {
        let t = self.age;
        let calm = smooth(SHAKES + 0.1, SHAKES - 1.0, t);
        let falls = (0..FLAKES).map(move |n| {
            let near = (n as f32 + 0.5) / FLAKES as f32;
            let r = |salt| chance(n, salt);
            let close = near > 0.93;
            let size = if close { 0.24 + 0.12 * r(1) } else { 0.065 + 0.11 * near * near + 0.03 * r(1) };
            let speed = 0.75 + 0.75 * near + 0.25 * r(2);
            let gone = r(3) * DEEP + t * speed;
            let round = (gone / DEEP).floor();
            let y = gone - round * DEEP;
            let sway = (t * (0.7 + 0.6 * r(4)) + r(5) * 6.3).sin() * (0.14 + 0.2 * r(6)) + (t * 2.1 + r(7) * 6.3).sin() * 0.05;
            let wind = 0.3 * (t * 0.55).sin() * (0.5 + near);
            let x = (chance(n, 11 + round as u32) * 2.0 - 1.0) * SIDE + sway + wind;
            let edge = smooth(0.0, 1.1, y) * smooth(DEEP, DEEP - 1.5, y) * smooth(SIDE + 0.3, SIDE - 0.9, x.abs());
            let late = smooth(r(8) * 0.9, r(8) * 0.9 + 0.7, t);
            Flake { x, y: TOP - y, size, alpha: edge * late * calm * self.shown * if close { 0.42 } else { 0.75 + 0.25 * near }, blur: if close { 1.0 } else { 0.55 - 0.35 * near }, turn: r(9) * 6.3 + t * (r(10) - 0.5), behind: near < 0.45 }
        });
        let bits = (0..BITS).filter_map(move |n| {
            let r = |salt: u32| chance(n, 40 + salt);
            let since = t - SHAKES - 0.06 - 0.42 * r(1);
            (since > 0.0).then(|| {
                let side = if n % 2 == 0 { 1.0 } else { -1.0 };
                let slow = 1.0 - (-since * 2.6).exp();
                let x = side * (0.35 + 0.6 * r(2)) + side * (0.7 + 1.7 * r(3)) * slow;
                let y = 2.45 + 0.35 * r(4) + (0.5 + 1.2 * r(5)) * slow - 3.4 * since * since;
                Flake { x, y, size: 0.06 + 0.1 * r(6), alpha: self.shown * smooth(1.15, 0.7, since), blur: 0.3 + 0.4 * r(7), turn: r(8) * 6.3, behind: false }
            })
        });
        bits.chain(falls)
    }
}

pub fn shake(age: f32) -> f32 {
    smooth(SHAKES, SHAKES + 0.12, age) * smooth(SHAKES + SHOOK, SHAKES + SHOOK * 0.45, age)
}

pub fn white(age: f32) -> f32 {
    (0.3 * age.min(SHAKES) - 2.6 * (age - SHAKES).max(0.0)).clamp(0.0, 1.0)
}

pub fn fades(age: f32) -> f32 {
    smooth(LASTS, LASTS - 0.2, age)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snow_begins_and_ends_with_nothing_on_the_screen() {
        let seen = |age: f32| Snow { age, shown: fades(age) }.flakes().filter(|f| f.alpha > 0.01).count();
        assert_eq!((seen(0.0), seen(LASTS)), (0, 0));
        assert!(seen(2.5) > 30 && white(0.0) == 0.0 && white(SHAKES) == 1.0 && white(LASTS) == 0.0);
        for n in 0..(LASTS * 60.0) as usize {
            let age = n as f32 / 60.0;
            for f in (Snow { age, shown: fades(age) }).flakes().filter(|f| f.alpha > 0.01) {
                assert!(f.x.abs() + f.size < 5.0 && (-6.0..6.0).contains(&f.y) && f.alpha <= 1.0 && f.size > 0.0, "{f:?} at {age}");
            }
        }
    }

    #[test]
    fn it_shakes_only_when_the_snow_is_over() {
        assert!(shake(SHAKES - 0.01) == 0.0 && shake(SHAKES + 0.15) > 0.9 && shake(SHAKES + SHOOK) == 0.0);
    }
}
