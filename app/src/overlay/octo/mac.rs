//! The octopus on the screen of a Mac: its window, drawn at the screen's rate.

use super::{paint::View, Now, Octopus, Painter, Play, Step};
use crate::engine::Rect;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSView, NSWindow, NSWorkspace};
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSPoint, NSSize};
use objc2_metal::{MTLCommandBuffer, MTLDrawable, MTLPixelFormat};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer, CATransaction};

/// The engine draws the octopus at work and the ear the one that hears and tells, and to the
/// person it is one. So whoever has it says where it sits, and the other goes on from there.
pub mod seat {
    use super::super::Point;
    use std::time::Duration;

    /// Written at least this often while it is there.
    pub const AGAIN: Duration = Duration::from_secs(1);
    /// An older place is of an earlier time.
    const FRESH: Duration = Duration::from_secs(4);

    fn file() -> std::path::PathBuf {
        crate::engine::daemon::support_dir().join("octopus-seat")
    }

    pub fn write(p: Point) {
        // a place that is lost costs a jump, no more
        let _ = std::fs::write(file(), format!("{} {}\n", p.0, p.1));
    }

    pub fn stamp() -> Option<std::time::SystemTime> {
        std::fs::metadata(file()).ok()?.modified().ok()
    }

    pub fn read() -> Option<Point> {
        let age = std::fs::metadata(file()).ok()?.modified().ok()?.elapsed().ok()?;
        (age < FRESH).then(|| std::fs::read_to_string(file()).ok()).flatten().and_then(|s| parse(&s))
    }

    /// The end of the line says that it is whole.
    pub fn parse(s: &str) -> Option<Point> {
        let (x, y) = s.strip_suffix('\n')?.split_once(' ')?;
        let (x, y) = (x.parse::<f64>().ok()?, y.parse::<f64>().ok()?);
        (x.is_finite() && y.is_finite()).then_some((x, y))
    }

    #[test]
    fn half_a_place_is_none() {
        assert_eq!(parse("900.5 -20\n"), Some((900.5, -20.0)));
        assert!(["", "900.5 -2", "900.5\n", "a b\n", "NaN 1\n"].iter().all(|s| parse(s).is_none()));
    }
}

pub struct Figure {
    pub window: Retained<NSWindow>,
    layer: Retained<CAMetalLayer>,
    painter: Painter,
    play: Play,
    calm: bool,
}

impl Figure {
    /// None: this Mac cannot draw it, and the usual cursor stays.
    pub fn new(mtm: MainThreadMarker, size: f64, window: impl FnOnce(NSSize) -> Retained<NSWindow>) -> Option<Figure> {
        let painter = Painter::new().map_err(|e| eprintln!("The octopus cannot be drawn: {}", e)).ok()?;
        let play = Play::new(size);
        let window = window(NSSize::new(play.side(), play.side()));
        let layer = CAMetalLayer::new();
        layer.setDevice(Some(&painter.device));
        layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        layer.setOpaque(false);
        // the drawing is written by a program, not made of triangles
        layer.setFramebufferOnly(false);
        // the picture and the window's place change together
        layer.setPresentsWithTransaction(true);
        let view = NSView::new(mtm);
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        window.setContentView(Some(&view));
        Some(Figure { window, layer, painter, play, calm: false })
    }

    /// What the person chose.
    pub fn set(&mut self, prefs: &crate::engine::prefs::EnginePrefs) {
        self.play.set(prefs);
    }

    pub fn size(&self) -> f64 {
        self.play.size
    }

    /// Nobody calls for it, and it has faded away.
    pub fn gone(&self, step: &Step) -> bool {
        self.play.gone(step)
    }

    /// Does it move now, so that frames should come at the screen's rate?
    pub fn quick(&self) -> bool {
        self.play.quick()
    }

    pub fn misses(&self) -> &[f64] {
        &self.play.misses
    }

    /// Where it is now.
    pub fn place(&self) -> Option<super::Point> {
        self.play.body.as_ref().map(|b: &Octopus| b.pos)
    }

    /// Where it sits or is about to land; None: it is not there.
    pub fn seat(&self) -> Option<super::Point> {
        self.play.body.as_ref().map(Octopus::seat)
    }

    /// It is whole on the screen and stays where it is: a bubble may point at it.
    pub fn settled(&self) -> Option<Rect> {
        let u = self.play.size / 4.4;
        self.play.body.as_ref().filter(|b| !b.flies() && self.play.fade >= 1.0).map(|b| Rect::new(b.pos.0 - 1.6 * u, b.pos.1 - 2.6 * u, b.pos.0 + 1.6 * u, b.pos.1 + 1.0 * u))
    }

    pub fn hide(&mut self) {
        if self.play.body.take().is_some() {
            self.window.orderOut(None);
        }
    }

    pub fn show(&mut self, mtm: MainThreadMarker, step: Step, opacity: f32, pointer: super::Point) {
        let new = self.play.body.is_none();
        let from = new.then(seat::read).flatten();
        if new {
            self.calm = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        }
        // AppKit counts from the bottom of the main screen, the engine from its top
        let tall = crate::desktop::main_bounds().3;
        let at = step.at.unwrap_or(pointer);
        let screens = NSScreen::screens(mtm).iter().map(|s| s.frame()).map(|f| Rect::new(f.origin.x, tall - f.origin.y - f.size.height, f.origin.x + f.size.width, tall - f.origin.y)).collect::<Vec<_>>();
        let inside = |s: &&Rect| at.0 >= s.x0 && at.0 < s.x1 && at.1 >= s.y0 && at.1 < s.y1;
        let screen = screens.iter().find(inside).or(screens.first()).copied().unwrap_or(Rect::new(0.0, 0.0, 1440.0, 900.0));
        let side = self.play.side();
        let paint = self.play.paint;
        let (body, (left, top)) = self.play.next(Now { step, from, pointer, screen, calm: self.calm });
        let scale = self.window.backingScaleFactor().max(1.0);
        let px = CGSize { width: side * scale, height: side * scale };
        if self.layer.drawableSize() != px {
            self.layer.setContentsScale(scale);
            self.layer.setDrawableSize(px);
        }
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.window.setFrameOrigin(NSPoint::new(left, tall - top - side));
        if let Some(d) = self.layer.nextDrawable() {
            if let Some(buf) = self.painter.draw(body, &paint, View { left, top, scale }, &d.texture()) {
                buf.commit();
                buf.waitUntilScheduled();
                let d: &ProtocolObject<dyn CAMetalDrawable> = &d;
                MTLDrawable::present(d);
            }
        }
        self.window.setAlphaValue(f64::from(opacity * self.play.fade));
        CATransaction::commit();
        if new {
            self.window.orderFrontRegardless();
        }
    }
}
