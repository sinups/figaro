//! The windows of a drawing on Windows.

use super::ink::{Pane, Picture};
use super::win::Layered;
use crate::engine::prefs::EnginePrefs;
use crate::engine::Rect;
use windows_sys::Win32::Foundation::POINT;

pub struct WinPane {
    window: Layered,
    /// The last picture: Windows takes it anew when only its strength changes.
    last: Option<Picture>,
    alpha: u8,
}

impl Pane for WinPane {
    fn new() -> Option<WinPane> {
        Some(WinPane { window: Layered::new(EnginePrefs::load().recorded).ok()?, last: None, alpha: 0 })
    }

    /// The desktop is in pixels already.
    fn scale(_: &Rect) -> f32 {
        1.0
    }

    fn film(&mut self) {
        self.window.film(EnginePrefs::load().recorded);
    }

    fn put(&mut self, at: (f64, f64), picture: Option<Picture>, _: f32, alpha: f32) {
        let alpha = (alpha * 255.0) as u8;
        let at = POINT { x: at.0.round() as i32, y: at.1.round() as i32 };
        let fresh = picture.is_some();
        if fresh {
            self.last = picture;
        }
        let anew = fresh || alpha != self.alpha;
        self.alpha = alpha;
        self.window.put(at, if anew { self.last.clone() } else { None }, alpha);
        if alpha > 0 {
            self.window.show();
        } else {
            self.window.hide();
        }
    }
}
