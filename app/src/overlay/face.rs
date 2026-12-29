//! How the logo's face looks at each moment of the first set-up: it blinks, sometimes winks, and
//! its moustache twitches. Only the pose; `win/guide/dots.rs` draws it.

type P = (f32, f32);

/// How the face looks at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// How far the eyes have turned, in the icon's units.
    pub look: P,
    /// How open each eye is, and how big both are.
    pub open: [f32; 2],
    pub big: f32,
    /// How far each half of the moustache has turned, in radians.
    pub hair: f32,
}

pub const STILL: Pose = Pose { look: (0.0, 0.0), open: [1.0, 1.0], big: 1.0, hair: 0.0 };

/// The face `t` seconds after it appeared.
pub fn pose(t: f32) -> Pose {
    const TURN: f32 = 4.2;
    const FIRST: f32 = 1.2;
    let mut p = STILL;
    let beat = (t - FIRST).rem_euclid(TURN);
    if t > FIRST && beat < 0.24 {
        let shut = 1.0 - 0.92 * (std::f32::consts::PI * beat / 0.24).sin();
        // every third time with one eye only
        let wink = ((t - FIRST) / TURN) as u32 % 3 == 2;
        p.open = [if wink { 1.0 } else { shut }, shut];
    }
    if t > FIRST && (0.2..1.1).contains(&beat) {
        p.hair = ((beat - 0.2) / 0.9 * std::f32::consts::PI * 4.0).sin() * (1.1 - beat) * 0.22;
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_blinks_winks_and_twitches() {
        let (mut shut, mut winks, mut twitch) = (0, 0, 0.0f32);
        for k in 0..1400 {
            let p = pose(k as f32 * 0.01);
            shut += (p.open[0] < 0.2 && p.open[1] < 0.2) as u32;
            winks += (p.open[0] == 1.0 && p.open[1] < 0.2) as u32;
            twitch = twitch.max(p.hair.abs());
        }
        assert!(shut > 0 && winks > 0 && twitch > 0.1);
    }
}
