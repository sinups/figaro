//! A small synthetic desktop for testing the engine without macOS permissions:
//! a menu bar with a ticking clock, a button that opens an animated dialog, a text
//! field with a blinking caret, a status line, and popups the "outside world" can
//! throw in. It provides a frame source, hands, AX and OCR answers.

use super::frames::{FrameSource, Grab};
use super::probes::{Actuator, AxElement, AxHit, AxProbe, AxQuery, AxSnapshot, Found, Listing, OcrProbe};
use super::Rect;
use crate::dsl::{Command, Coord, To};
use crate::exec::{ExecError, PictureMap};
use crate::motion::{self, SpeedPreset};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const W: u32 = 800;
pub const H: u32 = 500;
pub const BUTTON: Rect = Rect { x0: 100.0, y0: 80.0, x1: 220.0, y1: 120.0 };
pub const FIELD: Rect = Rect { x0: 100.0, y0: 160.0, x1: 500.0, y1: 190.0 };
/// A slider Accessibility can set; nothing is drawn for it.
pub const SLIDER: Rect = Rect { x0: 100.0, y0: 500.0, x1: 300.0, y1: 520.0 };
pub const STATUS: Rect = Rect { x0: 100.0, y0: 200.0, x1: 400.0, y1: 222.0 };
pub const DIALOG: Rect = Rect { x0: 300.0, y0: 240.0, x1: 700.0, y1: 440.0 };
pub const DIALOG_LABEL: Rect = Rect { x0: 320.0, y0: 260.0, x1: 440.0, y1: 280.0 };
/// A menu bar item; while its menu is open the front app reads as another one, as on macOS.
pub const MENU: Rect = Rect { x0: 8.0, y0: 2.0, x1: 60.0, y1: 22.0 };
const MENU_LIST: Rect = Rect { x0: 8.0, y0: 24.0, x1: 220.0, y1: 140.0 };
pub const SEND: Rect = Rect { x0: 540.0, y0: 400.0, x1: 680.0, y1: 430.0 };
pub const DIALOG_ANIM_MS: u64 = 250;
pub const STATUS_DELAY_MS: u64 = 150;
pub const CARET_MS: u128 = 530;

pub struct World {
    t0: Instant,
    pub cursor: (f64, f64),
    pub dialog_at: Option<Instant>,
    pub focused: bool,
    pub slider: f64,
    pub text: String,
    pub status_at: Option<Instant>,
    pub popups: Vec<(Rect, String)>,
    pub held: Vec<String>,
    /// The frontmost app as AX reports it: (name, bundle id).
    pub front: (String, String),
    /// The text field is a password field.
    pub secure: bool,
    /// The next field, where a tab leads, is a password field.
    pub tab_to_secure: bool,
    /// ⌘A was pressed: what is typed next takes the place of the text.
    pub all_selected: bool,
    /// The editor draws its text itself: Accessibility sees a tiny field, always empty.
    pub canvas: bool,
    /// What is typed goes nowhere.
    pub deaf: bool,
    /// AXPress calls, and whether «Open» reports itself disabled.
    pub presses: u32,
    pub button_disabled: bool,
    /// The hit test stops at the page around the button.
    pub vague: bool,
    pub menu_open: bool,
    /// A window of another app behind the front one: its area and bundle id.
    pub behind: Option<(Rect, String)>,
    /// How far the page was scrolled, and what comes into view on the way: from this far on.
    pub scrolled: i32,
    pub below: Vec<(i32, String)>,
    /// How long a look at the screen takes on top of the drawing: a slow computer.
    pub look_takes: Duration,
}

/// The page of the made-up screen ends here, and what is further along it is drawn there.
const PAGE_END: i32 = 1200;
const FURTHER: Rect = Rect { x0: 240.0, y0: 200.0, x1: 640.0, y1: 400.0 };

fn test_app() -> (String, String) {
    ("Test Desktop".into(), "test.desktop".into())
}

pub type Shared = Arc<Mutex<World>>;

impl World {
    pub fn new() -> Shared {
        Arc::new(Mutex::new(World {
            t0: Instant::now(),
            cursor: (400.0, 300.0),
            dialog_at: None,
            focused: false,
            slider: 0.0,
            text: String::new(),
            status_at: None,
            popups: Vec::new(),
            held: Vec::new(),
            front: test_app(),
            secure: false,
            tab_to_secure: false,
            all_selected: false,
            canvas: false,
            deaf: false,
            presses: 0,
            button_disabled: false,
            vague: false,
            menu_open: false,
            behind: None,
            scrolled: 0,
            below: Vec::new(),
            look_takes: Duration::ZERO,
        }))
    }

    pub fn reset(&mut self) {
        self.look_takes = Duration::ZERO;
        self.dialog_at = None;
        self.focused = false;
        self.slider = 0.0;
        self.text.clear();
        self.status_at = None;
        self.popups.clear();
        self.held.clear();
        self.front = test_app();
        self.secure = false;
        self.tab_to_secure = false;
        self.all_selected = false;
        self.canvas = false;
        self.deaf = false;
        self.presses = 0;
        self.button_disabled = false;
        self.vague = false;
        self.menu_open = false;
        self.behind = None;
        self.scrolled = 0;
        self.below.clear();
    }

    fn dialog_progress(&self) -> f64 {
        self.dialog_at.map(|t| (t.elapsed().as_millis() as f64 / DIALOG_ANIM_MS as f64).min(1.0)).unwrap_or(0.0)
    }

    fn dialog_open(&self) -> bool {
        self.dialog_progress() >= 1.0
    }

    fn status_visible(&self) -> bool {
        self.status_at.map(|t| Instant::now() >= t).unwrap_or(false)
    }

    /// The one further along the page that is in view now.
    fn passed(&self) -> impl Iterator<Item = &String> {
        self.below.iter().filter(|(from, _)| (*from..*from + 360).contains(&self.scrolled)).map(|(_, t)| t)
    }
    fn labels(&self) -> Vec<(Rect, String)> {
        let mut v = vec![(BUTTON, "Open".to_string())];
        if !self.text.is_empty() {
            v.push((FIELD, self.text.clone()));
        }
        if self.status_visible() {
            v.push((STATUS, "Sent".into()));
        }
        if self.dialog_open() {
            v.push((DIALOG_LABEL, "Done".into()));
            v.push((SEND, "Send".into()));
        }
        for (r, t) in &self.popups {
            v.push((*r, t.clone()));
        }
        v.extend(self.passed().map(|t| (FURTHER, t.clone())));
        v
    }

    pub fn render(&self) -> image::RgbImage {
        let mut img = image::RgbImage::from_pixel(W, H, image::Rgb([248, 248, 246]));
        let fill = |img: &mut image::RgbImage, r: Rect, c: [u8; 3]| {
            let (x0, y0) = (r.x0.max(0.0) as u32, r.y0.max(0.0) as u32);
            let (x1, y1) = ((r.x1 as u32).min(W), (r.y1 as u32).min(H));
            for y in y0..y1 {
                for x in x0..x1 {
                    img.put_pixel(x, y, image::Rgb(c));
                }
            }
        };
        let text = |img: &mut image::RgbImage, x: f64, y: f64, s: &str, c: [u8; 3]| {
            // Each character is a 7×12 block with a pattern from its code.
            for (k, ch) in s.chars().enumerate() {
                let code = ch as u32;
                for row in 0..12u32 {
                    for col in 0..7u32 {
                        if (code.wrapping_mul(2654435761).rotate_left(row * 3 + col)) & 3 != 0 {
                            let px = x as u32 + k as u32 * 9 + col;
                            let py = y as u32 + row;
                            if px < W && py < H {
                                img.put_pixel(px, py, image::Rgb(c));
                            }
                        }
                    }
                }
            }
        };
        // menu bar with a clock that changes every second
        fill(&mut img, Rect::new(0.0, 0.0, W as f64, 24.0), [228, 228, 230]);
        let secs = self.t0.elapsed().as_secs();
        text(&mut img, 730.0, 6.0, &format!("{:02}", secs % 60), [40, 40, 40]);
        // button and field
        fill(&mut img, BUTTON, [40, 110, 220]);
        text(&mut img, BUTTON.x0 + 12.0, BUTTON.y0 + 14.0, "Open", [255, 255, 255]);
        let border = if self.focused { [60, 130, 240] } else { [170, 170, 170] };
        fill(&mut img, FIELD, border);
        fill(&mut img, FIELD.inflate(-2.0), [255, 255, 255]);
        text(&mut img, FIELD.x0 + 6.0, FIELD.y0 + 9.0, &self.text, [20, 20, 20]);
        if self.focused && (self.t0.elapsed().as_millis() / CARET_MS).is_multiple_of(2) {
            let x = FIELD.x0 + 6.0 + self.text.chars().count() as f64 * 9.0;
            fill(&mut img, Rect::new(x, FIELD.y0 + 6.0, x + 2.0, FIELD.y1 - 6.0), [20, 20, 20]);
        }
        if self.status_visible() {
            text(&mut img, STATUS.x0, STATUS.y0 + 5.0, "Sent", [20, 120, 40]);
        }
        // dialog grows from its centre
        let p = self.dialog_progress();
        if p > 0.0 {
            let (cx, cy) = DIALOG.center();
            let r = Rect::new(
                cx - DIALOG.width() / 2.0 * p,
                cy - DIALOG.height() / 2.0 * p,
                cx + DIALOG.width() / 2.0 * p,
                cy + DIALOG.height() / 2.0 * p,
            );
            fill(&mut img, r, [90, 90, 96]);
            fill(&mut img, r.inflate(-3.0), [236, 236, 240]);
            if p >= 1.0 {
                text(&mut img, DIALOG_LABEL.x0, DIALOG_LABEL.y0 + 4.0, "Done", [20, 20, 20]);
                fill(&mut img, SEND, [40, 160, 90]);
                text(&mut img, SEND.x0 + 14.0, SEND.y0 + 9.0, "Send", [255, 255, 255]);
            }
        }
        if self.menu_open {
            fill(&mut img, MENU_LIST, [120, 120, 126]);
            fill(&mut img, MENU_LIST.inflate(-2.0), [244, 244, 246]);
            text(&mut img, MENU_LIST.x0 + 10.0, MENU_LIST.y0 + 10.0, "About This Mac", [20, 20, 20]);
        }
        for (r, t) in &self.popups {
            fill(&mut img, *r, [250, 200, 60]);
            text(&mut img, r.x0 + 6.0, r.y0 + 6.0, t, [60, 40, 0]);
        }
        for t in self.passed() {
            // each part of the page looks different from the one before it
            let shade = 230 - (self.scrolled / 360 % 4) as u8 * 40;
            fill(&mut img, FURTHER, [shade, shade, 200]);
            text(&mut img, FURTHER.x0 + 6.0, FURTHER.y0 + 6.0, t, [20, 20, 20]);
        }
        img
    }

    fn submit(&mut self) {
        if self.focused && !self.text.is_empty() {
            self.status_at = Some(Instant::now() + Duration::from_millis(STATUS_DELAY_MS));
        }
    }

    fn click_at(&mut self, p: (f64, f64)) {
        if self.behind.as_ref().is_some_and(|(r, _)| r.contains(p.0, p.1)) {
            // another app's panel: it takes the click, the keys stay where they were
            return;
        }
        if MENU.contains(p.0, p.1) {
            self.menu_open = !self.menu_open;
            return;
        }
        if self.menu_open && MENU_LIST.contains(p.0, p.1) {
            // an item that was not chosen: the menu just goes away
            self.menu_open = false;
            return;
        }
        if self.dialog_open() && SEND.contains(p.0, p.1) {
            self.status_at = Some(Instant::now() + Duration::from_millis(STATUS_DELAY_MS));
        } else if BUTTON.contains(p.0, p.1) && !self.button_disabled {
            if self.dialog_at.is_none() {
                self.dialog_at = Some(Instant::now());
            }
        } else if FIELD.contains(p.0, p.1) {
            self.focused = true;
        } else if !(self.dialog_open() && DIALOG.contains(p.0, p.1)) {
            self.focused = false;
        }
    }
}

pub fn map() -> PictureMap {
    PictureMap { pic_w: W as f64, pic_h: H as f64, origin: (0.0, 0.0), size_pts: (W as f64, H as f64) }
}

pub struct WorldSource(pub Shared);
impl FrameSource for WorldSource {
    fn grab(&mut self) -> Result<Grab, String> {
        let slow = self.0.lock().unwrap().look_takes;
        std::thread::sleep(slow);
        let w = self.0.lock().unwrap();
        Ok(Grab { rgb: w.render(), map: map(), cursor_pt: w.cursor })
    }
    fn part(&mut self, a: &Rect) -> Result<image::RgbImage, String> {
        let (rgb, m) = (self.0.lock().unwrap().render(), map());
        let (p, q) = (m.to_picture(a.x0, a.y0), m.to_picture(a.x1, a.y1));
        Ok(image::imageops::crop_imm(&rgb, p.0 as u32, p.1 as u32, (q.0 - p.0) as u32, (q.1 - p.1) as u32).to_image())
    }
}

/// Hands for the synthetic desktop; moves take the time the real curve takes.
pub struct WorldHands(pub Shared);
impl Actuator for WorldHands {
    fn run(&mut self, cmd: &Command, map: &PictureMap) -> Result<(), ExecError> {
        match cmd {
            Command::Move { x, y, speed } => {
                let from = self.0.lock().unwrap().cursor;
                let (cx, cy) = map.to_picture(from.0, from.1);
                let px = match x {
                    Coord::Abs(v) => *v,
                    Coord::Rel(d) => cx + d,
                };
                let py = match y {
                    Coord::Abs(v) => *v,
                    Coord::Rel(d) => cy + d,
                };
                if px < 0.0 || py < 0.0 || px > map.pic_w || py > map.pic_h {
                    return Err(ExecError::Failed("Absolute mouse coordinates must be within the picture.".into()));
                }
                let to = map.to_points(px, py);
                let dist = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
                let secs = motion::move_duration(dist, SpeedPreset::Balanced, *speed);
                std::thread::sleep(Duration::from_secs_f64(secs));
                self.0.lock().unwrap().cursor = to;
            }
            Command::Click { count, at, .. } => {
                let mut w = self.0.lock().unwrap();
                if let Some((x, y)) = at {
                    w.cursor = map.to_points(*x, *y);
                }
                let p = w.cursor;
                for _ in 0..*count {
                    w.click_at(p);
                }
            }
            Command::Down(_) | Command::Up { .. } => {}
            Command::Text(t) => {
                for ch in t.chars() {
                    std::thread::sleep(Duration::from_millis(2));
                    let mut w = self.0.lock().unwrap();
                    if ch == '\n' {
                        w.submit();
                    } else if w.focused && !w.deaf {
                        if std::mem::take(&mut w.all_selected) {
                            w.text.clear();
                        }
                        w.text.push(ch);
                    }
                }
            }
            Command::Key(names) => {
                let mut w = self.0.lock().unwrap();
                let lower: Vec<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
                if lower.iter().any(|n| n == "escape" || n == "esc") {
                    w.menu_open = false;
                }
                if lower == ["cmd", "a"] {
                    w.all_selected = w.focused;
                }
                if lower.iter().any(|n| n == "return" || n == "enter") {
                    w.submit();
                } else if lower.iter().any(|n| n == "backspace" || n == "delete") {
                    w.text.pop();
                } else if lower.iter().any(|n| n == "tab") {
                    w.secure |= w.tab_to_secure;
                    w.text.push('|');
                }
            }
            Command::Hold(names) => {
                let mut w = self.0.lock().unwrap();
                for n in names {
                    if !w.held.contains(n) {
                        w.held.push(n.clone());
                    }
                }
            }
            Command::Release => self.0.lock().unwrap().held.clear(),
            Command::Scroll { dy, .. } => {
                let mut w = self.0.lock().unwrap();
                w.scrolled = (w.scrolled + dy).clamp(0, PAGE_END);
            }
            Command::Sleep(ms) => std::thread::sleep(Duration::from_millis(*ms)),
            _ => return Err(ExecError::Failed("Not supported by the test desktop.".into())),
        }
        Ok(())
    }
    fn release_all(&mut self) -> Result<(), ExecError> {
        self.0.lock().unwrap().held.clear();
        Ok(())
    }
    fn held(&self) -> Vec<String> {
        self.0.lock().unwrap().held.clone()
    }
    fn cursor_pt(&self) -> (f64, f64) {
        self.0.lock().unwrap().cursor
    }
    fn press(&mut self, pt: (f64, f64), _role: &str) -> Result<(), ExecError> {
        let mut w = self.0.lock().unwrap();
        w.presses += 1;
        w.click_at(pt);
        Ok(())
    }
    fn set(&mut self, pt: (f64, f64), to: To) -> Result<Option<String>, ExecError> {
        let mut w = self.0.lock().unwrap();
        match to {
            To::Value(v) if SLIDER.contains(pt.0, pt.1) => {
                w.slider = v;
                Ok(Some(format!("it is {}", v)))
            }
            // the field of this desktop is a page's: only a click and typing fill it
            To::Text(_) if FIELD.contains(pt.0, pt.1) => Ok(None),
            _ => Err(ExecError::Failed("Nothing here can be set so.".into())),
        }
    }
}

pub struct WorldAx(pub Shared);
impl WorldAx {
    fn search(&mut self, q: &AxQuery, enabled: Option<bool>) -> Result<Found, String> {
        let w = self.0.lock().unwrap();
        let mut els = vec![
            ("AXButton", "Open".to_string(), "open-main", "Main", !w.button_disabled),
            ("AXTextField", w.text.clone(), "search", "Main", true),
        ];
        if w.dialog_open() {
            els.push(("AXStaticText", "Done".into(), "", "Dialog", true));
            els.push(("AXButton", "Send".into(), "send", "Dialog", true));
        }
        if w.status_visible() {
            els.push(("AXStaticText", "Sent".into(), "", "Main", true));
        }
        let found = els.iter().any(|(role, title, id, inside, available)| {
            q.role.as_ref().is_none_or(|r| r.eq_ignore_ascii_case(role)) && q.name_fits(title)
                && q.id_fits(id) && q.inside_fits(inside) && enabled.is_none_or(|want| want == *available)
        });
        Ok(Found::new(found, true))
    }
}

impl AxProbe for WorldAx {
    fn snapshot(&mut self) -> Result<AxSnapshot, String> {
        let w = self.0.lock().unwrap();
        Ok(AxSnapshot {
            app: if w.menu_open { "UserNotificationCenter".into() } else { w.front.0.clone() },
            bundle: w.front.1.clone(),
            window_title: if w.dialog_open() { "Dialog".into() } else { "Main".into() },
            focused_role: if w.focused { "AXTextField".into() } else { "AXWindow".into() },
            focused_title: if w.focused && !w.canvas { w.text.clone() } else { String::new() },
            focused_frame: if w.focused && w.canvas { Some(Rect::new(0.0, 0.0, 1.0, 1.0)) } else if w.focused { Some(FIELD) } else { None },
            window_kind: if w.dialog_open() { "dialog".into() } else { "AXStandardWindow".into() },
            secure_field: w.focused && w.secure,
            focused_value: if w.focused && w.canvas { Some(String::new()) } else if w.focused && !w.secure { Some(w.text.clone()) } else { None },
            ..Default::default()
        })
    }
    fn elements(&mut self, limit: usize) -> Result<Listing, String> {
        let w = self.0.lock().unwrap();
        let mut v = vec![
            AxElement { role: "AXButton".into(), title: "Open".into(), state: String::new(), frame: BUTTON, inside: "Main".into(), id: "open-main".into() },
            AxElement { role: "AXTextField".into(), title: "Search".into(), state: String::new(), frame: FIELD, inside: "Main".into(), id: "search".into() },
        ];
        if w.dialog_open() {
            v.push(AxElement { role: "AXButton".into(), title: "Send".into(), state: String::new(), frame: SEND, inside: "Dialog".into(), id: "send".into() });
        }
        let more = v.len() > limit;
        v.truncate(limit);
        Ok(Listing { items: v, more, ..Default::default() })
    }
    fn element_at(&mut self, pt: (f64, f64)) -> Result<Option<AxHit>, String> {
        let w = self.0.lock().unwrap();
        let button = |title: &str, frame: Rect| AxHit { role: "AXButton".into(), title: title.into(), frame: Some(frame), enabled: true, pressable: true, in_web: false, bundle: w.front.1.clone(), inside: if title == "Send" { "Dialog" } else { "Main" }.into(), around: vec![("AXGroup".into(), if title == "Send" { "Dialog" } else { "Main" }.into(), String::new())], id: match title { "Open" => "open-main", "Send" => "send", _ => "" }.into() };
        Ok(if let Some((r, bundle)) = w.behind.as_ref().filter(|(r, _)| r.contains(pt.0, pt.1)) {
            Some(AxHit { role: "AXWindow".into(), title: String::new(), frame: Some(*r), enabled: true, pressable: false, in_web: false, bundle: bundle.clone(), inside: String::new(), around: vec![], id: String::new() })
        } else if MENU.contains(pt.0, pt.1) {
            Some(AxHit { role: "AXMenuBarItem".into(), ..button("Apple", MENU) })
        } else if w.dialog_open() && SEND.contains(pt.0, pt.1) {
            Some(button("Send", SEND))
        } else if w.vague && BUTTON.contains(pt.0, pt.1) {
            Some(AxHit { role: "AXWebArea".into(), pressable: false, ..button("Page", BUTTON) })
        } else if BUTTON.contains(pt.0, pt.1) {
            Some(AxHit { enabled: !w.button_disabled, ..button("Open", BUTTON) })
        } else if FIELD.contains(pt.0, pt.1) {
            Some(AxHit { role: "AXTextField".into(), title: w.text.clone(), frame: Some(FIELD), enabled: true, pressable: false, in_web: false, bundle: w.front.1.clone(), inside: "Main".into(), around: vec![], id: "search".into() })
        } else {
            None
        })
    }
    fn is_under(&mut self, q: &AxQuery, pt: (f64, f64)) -> bool {
        self.0.lock().unwrap().vague && BUTTON.contains(pt.0, pt.1) && q.fits(&AxHit { role: "AXButton".into(), title: "Open".into(), id: "open-main".into(), inside: "Main".into(), around: vec![("AXGroup".into(), "Main".into(), String::new())], ..Default::default() })
    }
    fn has_element(&mut self, q: &AxQuery) -> Result<Found, String> {
        self.search(q, None)
    }
    fn has_enabled(&mut self, q: &AxQuery, enabled: bool) -> Result<Found, String> {
        self.search(q, Some(enabled))
    }

}

pub struct WorldOcr(pub Shared);
impl OcrProbe for WorldOcr {
    fn read(&mut self, region: Rect) -> Result<Vec<String>, String> {
        let w = self.0.lock().unwrap();
        Ok(w.labels().into_iter().filter(|(r, _)| r.intersects(&region)).map(|(_, t)| t).collect())
    }
    fn places(&mut self, _: image::RgbImage) -> Result<Vec<super::print::Line>, String> {
        // the picture of this screen is as large as the screen
        Ok(self.0.lock().unwrap().labels().into_iter().map(|(r, t)| (t, [r.x0, r.y0, r.x1, r.y1])).collect())
    }
}
