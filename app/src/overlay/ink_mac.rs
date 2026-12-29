//! The windows of a drawing on macOS.

use super::ink::{Pane, Picture};
use super::mac::{overlay_window, rgba_image, share, LEVEL};
use crate::engine::Rect;
use foreign_types::ForeignType;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{msg_send, MainThreadMarker};
use objc2_app_kit::{NSScreen, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};

pub struct MacPane {
    window: Retained<NSWindow>,
    size: (f64, f64),
}

impl Pane for MacPane {
    fn new() -> Option<MacPane> {
        let window = overlay_window(MainThreadMarker::new()?, NSSize::new(1.0, 1.0), LEVEL - 1);
        window.contentView()?.setWantsLayer(true);
        Some(MacPane { window, size: (1.0, 1.0) })
    }

    fn scale(at: &Rect) -> f32 {
        let Some(mtm) = MainThreadMarker::new() else { return 2.0 };
        let (cx, cy) = at.center();
        let top = crate::desktop::main_bounds().3;
        let on = NSScreen::screens(mtm).iter().find(|s| {
            let f = s.frame();
            let y = top - cy;
            cx >= f.origin.x && cx < f.origin.x + f.size.width && y >= f.origin.y && y < f.origin.y + f.size.height
        });
        on.map_or(2.0, |s| s.backingScaleFactor() as f32)
    }

    fn film(&mut self) {
        share(&self.window);
    }

    fn put(&mut self, at: (f64, f64), picture: Option<Picture>, scale: f32, alpha: f32) {
        if let Some(p) = picture {
            self.size = (p.0 as f64 / f64::from(scale), p.1 as f64 / f64::from(scale));
            let image = rgba_image(p);
            if let Some(v) = self.window.contentView() {
                // SAFETY: the view is layer-backed; the layer keeps the image it is given.
                unsafe {
                    let l: *mut AnyObject = msg_send![&v, layer];
                    let _: () = msg_send![l, setContentsScale: f64::from(scale)];
                    let _: () = msg_send![l, setContents: image.as_ptr() as *mut AnyObject];
                }
            }
        }
        let y = crate::desktop::main_bounds().3 - at.1 - self.size.1;
        self.window.setFrame_display(NSRect::new(NSPoint::new(at.0, y), NSSize::new(self.size.0, self.size.1)), false);
        self.window.setAlphaValue(f64::from(alpha));
        if alpha > 0.0 {
            if !self.window.isVisible() {
                self.window.orderFrontRegardless();
            }
        } else {
            self.window.orderOut(None);
        }
    }
}

impl Drop for MacPane {
    fn drop(&mut self) {
        self.window.orderOut(None);
        self.window.close();
    }
}
