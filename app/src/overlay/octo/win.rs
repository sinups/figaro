//! The octopus on the screen of Windows: a window with soft edges that takes one picture after
//! another. Points of the desktop are pixels here, so it is as many times bigger as the
//! person has set the size of everything.

use super::{paint::View, Now, Octopus, Painter, Play, Step};
use crate::engine::Rect;
use crate::overlay::win::Layered;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};

pub struct Figure {
    window: Layered,
    painter: Painter,
    play: Play,
    calm: bool,
}

/// The display this place is on.
fn screen((x, y): super::Point) -> Rect {
    // SAFETY: `info` is on the stack and says its own size
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromPoint(POINT { x: x as i32, y: y as i32 }, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
            let (x, y, w, h) = crate::desktop::main_bounds();
            return Rect::new(x, y, x + w, y + h);
        }
        let r = info.rcMonitor;
        Rect::new(r.left as f64, r.top as f64, r.right as f64, r.bottom as f64)
    }
}

/// The person turned the animations of Windows off.
fn calm() -> bool {
    let mut on: i32 = 1;
    // SAFETY: the call writes one BOOL
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut on as *mut i32).cast(), 0) != 0 && on == 0 }
}

impl Figure {
    /// None: this computer cannot draw it, and the usual cursor stays.
    /// `size`: how wide it sits, in pixels.
    pub fn new(filmed: bool, size: f64) -> Option<Figure> {
        let painter = Painter::new().map_err(|e| eprintln!("The octopus cannot be drawn: {}", e)).ok()?;
        let window = Layered::new(filmed).map_err(|e| eprintln!("The octopus has no window: {}", e)).ok()?;
        let mut figure = Figure { window, painter, play: Play::new(size), calm: false };
        // the first picture takes much longer than the others: it is made before anyone waits for it
        let (side, body) = (figure.play.side(), Octopus::new((0.0, 0.0), size));
        figure.painter.picture(&body, &figure.play.paint, View { left: 0.0, top: 0.0, scale: 1.0 }, side, side)?;
        Some(figure)
    }

    /// What the person chose.
    pub fn set(&mut self, prefs: &crate::engine::prefs::EnginePrefs) {
        self.play.set(prefs);
    }

    /// Shows it to recorders or hides it from them.
    pub fn film(&mut self, on: bool) {
        self.window.film(on);
    }

    pub fn size(&self) -> f64 {
        self.play.size
    }

    /// Nobody calls for it, and it has faded away.
    pub fn gone(&self, step: &Step) -> bool {
        self.play.gone(step)
    }

    /// Does it move now, so that every frame counts?
    pub fn quick(&self) -> bool {
        self.play.quick()
    }

    pub fn misses(&self) -> &[f64] {
        &self.play.misses
    }

    pub fn hide(&mut self) {
        if self.play.body.take().is_some() {
            self.window.hide();
        }
    }

    /// Where it is now. None: the graphics card is gone, and with it the octopus.
    pub fn show(&mut self, step: Step, opacity: f32, pointer: super::Point) -> Option<super::Point> {
        if self.play.body.is_none() {
            self.calm = calm();
        }
        let (side, paint) = (self.play.side(), self.play.paint);
        let now = Now { step, from: None, pointer, screen: screen(step.at.unwrap_or(pointer)), calm: self.calm };
        let (body, (left, top)) = self.play.next(now);
        let at = body.pos;
        let painter = &mut self.painter;
        let picture = crate::overlay::win::aside(|| painter.picture(body, &paint, View { left, top, scale: 1.0 }, side, side))??;
        let alpha = (opacity * self.play.fade * 255.0) as u8;
        self.window.put(POINT { x: left as i32, y: top as i32 }, Some(picture), alpha);
        self.window.show();
        Some(at)
    }
}
