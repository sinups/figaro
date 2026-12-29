//! How a cursor, the pointer or the agent's own one, gets to a target: it speeds up and slows down evenly, like
//! a hand, along a slight arc, and a longer way takes more time. The times
//! are short, so a click does not wait long.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// Where the cursor is drawn now; None while there is no overlay.
static PLACE: Mutex<Option<(f64, f64)>> = Mutex::new(None);

pub fn set_place(p: Option<(f64, f64)>) {
    *PLACE.lock().unwrap() = p;
}

/// The agent has a cursor of its own on the screen, which goes to the place before the pointer.
pub fn drawn() -> bool {
    PLACE.lock().unwrap().is_some()
}

/// A task goes on: a character that is not out yet is made ready, or the first press would come
/// before it.
static SOON: AtomicBool = AtomicBool::new(false);

pub fn set_soon(yes: bool) {
    SOON.store(yes, Ordering::Relaxed);
}

pub fn soon() -> bool {
    SOON.load(Ordering::Relaxed)
}

/// A character is on the screen: it is quicker than the drop.
static SWIFT: AtomicBool = AtomicBool::new(false);

pub fn set_swift(yes: bool) {
    SWIFT.store(yes, Ordering::Relaxed);
}

/// Is a character drawn, and not the pointer's own drop?
pub fn character() -> bool {
    SWIFT.load(Ordering::Relaxed) && drawn()
}

/// How long the cursor will fly from where it is to `to`; None without an overlay.
pub fn time_to(to: (f64, f64)) -> Option<Duration> {
    let time = if SWIFT.load(Ordering::Relaxed) { swift } else { time };
    PLACE.lock().unwrap().map(|from| time(from, to))
}

/// The time of a character: an arm of it goes ahead, so the eye follows a quicker way too.
pub fn swift(from: (f64, f64), to: (f64, f64)) -> Duration {
    let d = (to.0 - from.0).hypot(to.1 - from.1);
    if d < 2.0 {
        return Duration::ZERO;
    }
    Duration::from_secs_f64((0.09 + d / 9000.0).clamp(0.1, 0.22))
}

pub fn time(from: (f64, f64), to: (f64, f64)) -> Duration {
    let d = (to.0 - from.0).hypot(to.1 - from.1);
    if d < 2.0 {
        return Duration::ZERO;
    }
    Duration::from_secs_f64((0.14 + d / 4500.0).clamp(0.16, 0.36))
}

/// The place at `t` (0…1) of the way: rest, an even rise, the top speed half way, an
/// even fall, rest.
pub fn place(from: (f64, f64), to: (f64, f64), t: f64) -> (f64, f64) {
    let t = t.clamp(0.0, 1.0);
    let k = t * t * t * (10.0 + t * (6.0 * t - 15.0));
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let d = dx.hypot(dy);
    if d < 1e-6 {
        return to;
    }
    // the normal that points up the screen
    let (mut nx, mut ny) = (-dy / d, dx / d);
    if ny > 0.0 || (ny == 0.0 && nx > 0.0) {
        (nx, ny) = (-nx, -ny);
    }
    let lift = (d * 0.1).min(50.0) * 4.0 * k * (1.0 - k);
    (from.0 + dx * k + nx * lift, from.1 + dy * k + ny * lift)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_and_ends_at_rest_and_is_fastest_half_way() {
        let (a, b) = ((100.0, 600.0), (900.0, 200.0));
        assert_eq!(place(a, b, 0.0), a);
        assert_eq!(place(a, b, 1.0), b);
        let step = |t: f64| {
            let (p, q) = (place(a, b, t), place(a, b, t + 0.01));
            (q.0 - p.0).hypot(q.1 - p.1)
        };
        assert!(step(0.0) < step(0.25) && step(0.25) < step(0.495));
        assert!(step(0.99) < step(0.75) && step(0.75) < step(0.495));
        // half of the way in half of the time, above the straight line
        let m = place(a, b, 0.5);
        assert!(m.1 < 400.0 && (m.0 - 500.0).abs() < 60.0, "{:?}", m);
    }

    #[test]
    fn a_longer_way_takes_longer_but_never_long() {
        let t = |d: f64| time((0.0, 0.0), (d, 0.0)).as_millis();
        assert_eq!(t(1.0), 0);
        assert!(t(100.0) < t(400.0) && t(400.0) < t(900.0));
        assert!(t(80.0) >= 150 && t(5000.0) <= 360);
    }
}
