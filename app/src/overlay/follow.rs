//! Keeps a drawing on what it is about: when the page scrolls or its window is moved, the
//! drawing goes along; when the page is gone or something covers it, the drawing hides and
//! comes back with it. It compares the engine's own frames, which do not have the drawing.

use super::ink;
use crate::engine::frames::{Frame, FrameHub};
use crate::engine::Rect;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Columns a row of the picture is told by.
const BANDS: usize = 32;
/// The picture is compared in cells of so many rows and columns: a browser's bar, a menu that
/// stays while the page goes under it, or a word just typed spoil their own cells only.
const CELL: usize = 12;
const SPAN: usize = 8;
/// A cell is the same when it is so alike, 1 being the same to a pixel; one scrolled by half a
/// pixel still is.
const ALIKE: f32 = 0.8;
/// So much of it has to be the same where it was last, and elsewhere, where another list of
/// the same height of line may look much the same.
const STILL: f32 = 0.4;
const MOVED: f32 = 0.55;

/// A drawing whose page does not come back for so long is not waited for.
const FORGET: Duration = Duration::from_secs(600);

type Row = [f32; BANDS];

/// The rows of a part of a picture, columns `x0..x1`.
fn rows(img: &image::RgbImage, x0: usize, x1: usize) -> Vec<Row> {
    let (w, px) = (img.width() as usize, img.as_raw());
    let (x0, x1) = (x0.min(w.saturating_sub(1)), x1.min(w));
    let wide = x1.saturating_sub(x0).max(1);
    px.chunks_exact(w * 3)
        .map(|line| {
            let mut r = [0.0; BANDS];
            for (b, v) in r.iter_mut().enumerate() {
                let (a, z) = (x0 + wide * b / BANDS, (x0 + wide * (b + 1) / BANDS).max(x0 + wide * b / BANDS + 1).min(w));
                let sum: u32 = line[a * 3..z * 3].iter().map(|c| u32::from(*c)).sum();
                *v = sum as f32 / ((z - a) * 3) as f32;
            }
            r
        })
        .collect()
}

/// What the drawing was made on: rows `top..` of the picture.
struct Print {
    rows: Vec<Row>,
    top: i64,
    /// The cells with something in them: row, column, how much they count.
    cells: Vec<(usize, usize, f32)>,
}

/// The correlation of a cell with another; None for one colour, which says nothing.
fn alike(a: &[Row], b: &[Row], from: usize) -> Option<f32> {
    let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0f32, 0f32, 0f32, 0f32, 0f32);
    for (a, b) in a.iter().zip(b) {
        for (x, y) in a[from..from + SPAN].iter().zip(&b[from..from + SPAN]) {
            (sa, sb) = (sa + x, sb + y);
            (saa, sbb, sab) = (saa + x * x, sbb + y * y, sab + x * y);
        }
    }
    let n = (CELL * SPAN) as f32;
    let (va, vb) = (saa - sa * sa / n, sbb - sb * sb / n);
    let told = |v: f32| v / n > 4.0;
    // the same shade too: the same frame on a dark page is another page
    let shade = (sa - sb).abs() / n < 24.0;
    told(va).then(|| if told(vb) && shade { (sab - sa * sb / n) / (va * vb).sqrt() } else { 0.0 })
}

impl Print {
    /// `marks`: the rows and columns of the picture the marks are about; they count for more.
    fn new(img: &image::RgbImage, x: (usize, usize), y: (usize, usize), marks: &[[f64; 4]]) -> Print {
        let all = rows(img, x.0, x.1);
        let part = all[y.0.min(all.len())..y.1.min(all.len())].to_vec();
        let band = (x.1.saturating_sub(x.0)) as f64 / BANDS as f64;
        let mut cells = Vec::new();
        for r in (0..(part.len() + 1).saturating_sub(CELL)).step_by(CELL) {
            for c in (0..BANDS).step_by(SPAN) {
                if alike(&part[r..r + CELL], &part[r..r + CELL], c).is_some() {
                    let (cx, cy) = (x.0 as f64 + c as f64 * band, (y.0 + r) as f64);
                    let on = |m: &[f64; 4]| m[0] < cx + SPAN as f64 * band && cx < m[2] && m[1] < cy + CELL as f64 && cy < m[3];
                    cells.push((r, c, if marks.iter().any(on) { 3.0 } else { 1.0 }));
                }
            }
        }
        Print { rows: part, top: y.0 as i64, cells }
    }

    /// How much of it is there when it has gone `by` rows down, from 0 to 1. None when too
    /// little of it is in the picture to tell.
    fn alike(&self, now: &[Row], by: i64) -> Option<f32> {
        let (mut same, mut seen, mut whole) = (0f32, 0f32, 0f32);
        for (r, c, counts) in &self.cells {
            whole += counts;
            let y = self.top + *r as i64 + by;
            let Some(there) = usize::try_from(y).ok().and_then(|y| now.get(y..y + CELL)) else { continue };
            seen += counts;
            let how = alike(&self.rows[*r..*r + CELL], there, *c).unwrap_or(0.0);
            // the nearer to the same the better, so that of two rows beside each other the right one wins
            same += counts * if how >= ALIKE { how } else { 0.0 };
        }
        (seen > 0.0 && seen * 3.0 >= whole).then(|| same / seen)
    }

    fn best(&self, now: &[Row], at: std::ops::RangeInclusive<i64>, last: i64) -> Option<(i64, f32)> {
        at.filter_map(|by| Some((by, self.alike(now, by)?))).max_by(|a, b| a.1.total_cmp(&b.1).then((b.0 - last).abs().cmp(&(a.0 - last).abs())))
    }

    /// How far it has gone, looked for first where it was last; None: it is not there.
    fn find(&self, now: &[Row], last: i64) -> Option<i64> {
        if self.cells.is_empty() {
            // an empty page tells nothing of a scroll: its window is followed while it stays empty
            return self.as_empty(now, last).then_some(last);
        }
        let near = self.best(now, last - 3..=last + 3, last).filter(|(by, s)| *s >= MOVED && (by - last).abs() < 3);
        let most = now.len() as i64;
        near.or_else(|| self.best(now, -most..=most, last)).filter(|(by, s)| *s >= if (by - last).abs() <= 3 { STILL } else { MOVED }).map(|(by, _)| by)
    }

    /// Is it one colour there still, and the same?
    fn as_empty(&self, now: &[Row], by: i64) -> bool {
        let from = (self.top + by).max(0) as usize;
        let part = &now[from.min(now.len())..(from + self.rows.len()).min(now.len())];
        let flat = |r: &[Row]| {
            let all = || r.iter().flatten();
            let mean = all().sum::<f32>() / (r.len() * BANDS).max(1) as f32;
            (mean, all().filter(|v| (**v - mean).abs() > 12.0).count() * 20 <= r.len() * BANDS)
        };
        let ((a, _), (b, even)) = (flat(&self.rows), flat(part));
        even && (a - b).abs() < 12.0
    }

}

/// The windows as they lie now: which one is seen at a point of the desktop, by its number.
#[cfg(target_os = "macos")]
fn windows_now() -> impl Fn((f64, f64)) -> Option<u64> {
    let all = crate::desktop::windows();
    move |(x, y)| all.iter().find(|w| w.shown && w.frame.contains(x, y)).map(|w| u64::from(w.id))
}

/// Where the window is; None once it is closed.
#[cfg(target_os = "macos")]
fn frame_of(id: u64) -> Option<Rect> {
    crate::desktop::window(id as u32).map(|w| w.frame)
}

#[cfg(target_os = "windows")]
fn windows_now() -> impl Fn((f64, f64)) -> Option<u64> {
    window_at
}

#[cfg(target_os = "windows")]
fn window_at((x, y): (f64, f64)) -> Option<u64> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, WindowFromPoint, GA_ROOT};
    // our own windows let clicks through and are passed over here too
    // SAFETY: plain values; no window there gives null.
    let h = unsafe { GetAncestor(WindowFromPoint(POINT { x: x.round() as i32, y: y.round() as i32 }), GA_ROOT) };
    (!h.is_null()).then_some(h as usize as u64)
}

#[cfg(target_os = "windows")]
fn frame_of(id: u64) -> Option<Rect> {
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindow};
    let h = id as usize as HWND;
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: `r` is on the stack; a stale handle only makes the calls fail.
    let got = unsafe { IsWindow(h) != 0 && GetWindowRect(h, &mut r) != 0 };
    got.then(|| Rect::new(r.left.into(), r.top.into(), r.right.into(), r.bottom.into()))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn windows_now() -> impl Fn((f64, f64)) -> Option<u64> {
    |_| None
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn frame_of(_: u64) -> Option<Rect> {
    None
}

/// Is every place `spots` tells of, moved by `by`, still in the window it was in: not covered
/// by another one, not on another desktop, not put away in the Dock?
fn uncovered(spots: &[((f64, f64), Option<u64>)], by: (f64, f64), at: impl Fn((f64, f64)) -> Option<u64>) -> bool {
    spots.iter().all(|((x, y), id)| id.is_none() || at((x + by.0, y + by.1)) == *id)
}

/// Follows drawing `n`, made on `was`, until it is wiped.
pub fn begin(n: u64, was: Frame, hub: Arc<FrameHub>) {
    let Some(l) = ink::sheet().layout.clone() else { return };
    let Some(about) = l.about.iter().copied().reduce(|a, b| a.union(&b)) else { return };
    // each mark in its window; the drawing moves with that of the first
    let at_first = windows_now();
    let spots: Vec<_> = l.about.iter().map(|r| (r.center(), at_first(r.center()))).collect();
    let on = spots.first().and_then(|s| s.1).and_then(|id| Some((id, frame_of(id)?)));
    std::thread::spawn(move || {
        let img = &was.rgb;
        let (w, h) = (f64::from(img.width()), f64::from(img.height()));
        // the marks with some of the page around them, inside the window
        let mut part = about.inflate(130.0);
        if let Some((_, o)) = on.filter(|(_, o)| o.intersects(&about)) {
            part = Rect::new(part.x0.max(o.x0), part.y0.max(o.y0), part.x1.min(o.x1), part.y1.min(o.y1));
        }
        let px = was.meta.points_to_px(&part);
        let to = |v: f64, most: f64| v.clamp(0.0, most) as usize;
        let (x, y) = ((to(px[0], w), to(px[2], w)), (to(px[1], h), to(px[3], h)));
        let marks: Vec<[f64; 4]> = l.about.iter().map(|r| was.meta.points_to_px(&r.inflate(12.0))).collect();
        let print = Print::new(img, x, y, &marks);
        let one = was.meta.display_rect().height() / h;
        let (mut last, mut seen_id, mut lost) = (0i64, was.meta.id, None::<Instant>);
        let (mut window_went, mut window_was) = (0i64, (0.0, 0.0));
        // what the last frame of this display told, and when the window was last looked at
        let (mut page_there, mut asked) = (true, Instant::now());
        loop {
            std::thread::sleep(Duration::from_millis(30));
            {
                let s = ink::sheet();
                if s.n != n || s.layout.is_none() {
                    return;
                }
            }
            // how far the window itself has gone; None: closed, or put away
            let window_moved = || match &on {
                None => Some((0.0, 0.0)),
                Some((id, o)) => frame_of(*id).map(|w| (w.x0 - o.x0, w.y0 - o.y0)),
            };
            let Some(f) = hub.latest().filter(|f| f.meta.id != seen_id && f.meta.same_display(&was.meta)) else {
                // no picture of this display: the person works on the other one, or nothing is
                // grabbed. The page cannot be looked at, but its window can.
                if asked.elapsed() < Duration::from_millis(150) {
                    continue;
                }
                asked = Instant::now();
                let shift = ink::sheet().shift;
                let stays = window_moved() == Some(window_was) && uncovered(&spots, shift, windows_now());
                let mut s = ink::sheet();
                if s.n != n {
                    return;
                }
                s.seen = page_there && stays;
                if s.seen {
                    lost = None;
                } else if lost.get_or_insert_with(Instant::now).elapsed() > FORGET {
                    s.layout = None;
                    return;
                }
                continue;
            };
            (seen_id, asked) = (f.meta.id, Instant::now());
            // the window itself, first: the page is looked for where it has gone
            let moved = window_moved();
            // closed, or put away: the system does not tell which, and it may come back
            let there = moved.is_some();
            let moved = moved.unwrap_or(window_was);
            window_was = moved;
            let side = (moved.0 / one).round() as i64;
            let at = |x: usize| (x as i64 + side).max(0) as usize;
            // where the window went is looked at first: a page mostly goes with it, unscrolled
            let now = rows(&f.rgb, at(x.0), at(x.1));
            let went = (moved.1 / one).round() as i64;
            let guess = last + went - std::mem::replace(&mut window_went, went);
            let found = print.find(&now, guess).filter(|by| there && uncovered(&spots, (moved.0, *by as f64 * one), windows_now()));
            let mut s = ink::sheet();
            if s.n != n {
                return;
            }
            match found {
                Some(by) => {
                    (last, lost) = (by, None);
                    s.shift = (moved.0, by as f64 * one);
                    // what it points at may be out of the window
                    let c = about.center();
                    s.seen = on.as_ref().is_none_or(|(_, o)| {
                        let v = Rect::new(o.x0 + moved.0, o.y0 + moved.1, o.x1 + moved.0, o.y1 + moved.1);
                        v.contains(c.0 + s.shift.0, c.1 + s.shift.1)
                    });
                    page_there = s.seen;
                }
                None => {
                    // one odd frame in the middle of a scroll is not a page gone
                    let since = lost.get_or_insert_with(Instant::now).elapsed();
                    if since > Duration::from_millis(60) {
                        s.seen = false;
                        page_there = false;
                    }
                    if since > FORGET {
                        s.layout = None;
                        return;
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page of uneven lines of text, scrolled by `by`, with a bar that stays on top.
    fn page(by: i64, typed: bool) -> image::RgbImage {
        image::RgbImage::from_fn(400, 300, |x, y| {
            let row = i64::from(y) + by;
            let line = row.div_euclid(20);
            // words of their own in every line
            let word = |at: i64| ((line * 73_856_093) ^ (at * 19_349_663)).wrapping_mul(2_654_435_761).rem_euclid(1009);
            let long = 60 + word(-1) % 300;
            let ink = row.rem_euclid(20) < 9 && i64::from(x) < long && word(i64::from(x) / 9) % 3 != 0 || typed && row.rem_euclid(300) > 130 && row.rem_euclid(300) < 139 && x > 330;
            image::Rgb(if y < 24 { [90; 3] } else if ink { [30; 3] } else { [245; 3] })
        })
    }

    #[test]
    fn a_drawing_goes_with_the_page() {
        let p = Print::new(&page(0, false), (20, 380), (90, 220), &[[60.0, 130.0, 160.0, 160.0]]);
        let at = |by: i64, last: i64| p.find(&rows(&page(by, false), 20, 380), last);
        assert_eq!(at(0, 0), Some(0));
        assert_eq!(at(37, 0), Some(-37), "scrolled on, it went up");
        assert_eq!(at(37, -37), Some(-37));
        assert_eq!(at(-25, 0), Some(25));
        // the screen moves by its own pixels, finer than the frame's
        let (one, next) = (page(37, false), page(38, false));
        let half = image::RgbImage::from_fn(400, 300, |x, y| image::Rgb([((u16::from(one.get_pixel(x, y).0[0]) + u16::from(next.get_pixel(x, y).0[0])) / 2) as u8; 3]));
        assert!(matches!(p.find(&rows(&half, 20, 380), 0), Some(-37 | -38)));
        // half of it has gone under the bar on top
        assert_eq!(at(120, -100), Some(-120));
        assert_eq!(p.find(&rows(&page(0, true), 20, 380), 0), Some(0), "a word typed there is the same page");
        for by in [400, 900, 4000, 7777] {
            assert_eq!(at(by, 0), None, "another part of it: {:?}", p.best(&rows(&page(by, false), 20, 380), -300..=300, 0));
        }
        assert_eq!(p.find(&rows(&image::RgbImage::from_pixel(400, 300, image::Rgb([245; 3])), 20, 380), 0), None, "gone");
    }

    #[test]
    fn an_empty_page_is_left_to_its_window() {
        let blank = image::RgbImage::from_pixel(400, 300, image::Rgb([245; 3]));
        let p = Print::new(&blank, (0, 400), (50, 200), &[]);
        assert_eq!(p.find(&rows(&blank, 0, 400), 0), Some(0));
        assert_eq!(p.find(&rows(&blank, 0, 400), 12), Some(12), "with its window");
        assert_eq!(p.find(&rows(&page(0, false), 0, 400), 0), None, "something is there now");
        assert_eq!(p.find(&rows(&image::RgbImage::from_pixel(400, 300, image::Rgb([40; 3])), 0, 400), 0), None, "another page");
    }

    #[test]
    fn a_covered_place_is_not_pointed_at() {
        let spots = [((50.0, 50.0), Some(7)), ((150.0, 50.0), Some(7))];
        assert!(uncovered(&spots, (0.0, 0.0), |_| Some(7)));
        assert!(!uncovered(&spots, (0.0, 0.0), |(x, _)| Some(if x > 100.0 { 9 } else { 7 })), "one of them is covered");
        assert!(uncovered(&spots, (-60.0, 0.0), |(x, _)| Some(if x > 100.0 { 9 } else { 7 })), "moved out from under it");
        assert!(!uncovered(&spots, (0.0, 0.0), |_| None), "put away");
    }
}
