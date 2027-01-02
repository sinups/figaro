//! The overlay window on macOS: borderless, transparent, click-through, above
//! every window and on every Space. A recording of the screen shows it if
//! the person wants that; the engine leaves it out of its own frames (`desktop::picture`). It follows the system pointer; the engine
//! moves the real pointer, so while it works the drop goes where it acts.
//!
//! The drop is drawn by a process of its own (`engine cursor`, `cursor_process`), started by
//! the engine: while a screenshot is taken macOS lets no other thread of that process touch a
//! window, so a drop drawn by the engine stood still for up to half a second and then jumped.
//! The engine's main thread runs the same AppKit loop with nothing drawn, for the icon in the
//! menu bar; the socket listener and the engine work on other threads.

use crate::tr;
use super::draw::{self, Look, Scene};
use super::hand::{self, Wish};
use super::pet::{self, Pet};
use super::{flight, octo, tells};
use super::menubar::{MenuBar, State};
use super::dots::{self, Dots};
use super::{Answer, Visual};
use crate::activity::Activity;
use crate::engine::prefs::{CursorLook, EnginePrefs};
use crate::engine::Rect;
use core_graphics::base::{kCGImageAlphaPremultipliedLast, kCGRenderingIntentDefault, CGFloat};
use core_foundation::base::TCFType;
use core_graphics::color::CGColor;
use core_graphics::context::CGContext;
use core_graphics::geometry::{CGPoint, CGRect, CGSize};
use core_graphics::color_space::CGColorSpace;
use core_graphics::data_provider::CGDataProvider;
use core_graphics::image::CGImage;
use foreign_types::ForeignType;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, sel, AnyThread, Encoding, MainThreadMarker, MainThreadOnly, RefEncode};
use objc2_app_kit::{
    NSMenu, NSMenuItem,
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSApplicationDelegate, NSAutoresizingMaskOptions, NSRunningApplication, NSScreen, NSWorkspace, NSBackingStoreType, NSColor, NSEvent, NSEventMask, NSImage, NSFont, NSFontWeightBold, NSFontWeightHeavy, NSFontWeightMedium,
    NSTextField, NSView, NSWindow, NSWindowCollectionBehavior, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSSize, NSString};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Window size in points: the drop's canvas and room for the label under it.
pub const WIN_W: f64 = 420.0;
pub const WIN_H: f64 = 136.0;
/// The label pill, top left in canvas coordinates.
const PILL_X: f64 = 38.0;
const PILL_Y: f64 = 94.0;
const PILL_H: f64 = 26.0;
const TAIL: f64 = 6.0;
/// An octopus nobody has seen for so long is made anew the next time: that takes 0.03 s.
const REST: Duration = Duration::from_secs(20);
/// Above ordinary, floating and full-screen windows, like a cursor.
pub const LEVEL: isize = 1000;
/// The voice pill's canvas (the dictation indicator), top left in window coordinates:
/// its pill sits where the label pill does.
pub const DOTS_X: f64 = 18.0;
pub const DOTS_Y: f64 = 79.0;

/// A premultiplied RGBA picture: width, height, pixels.
pub type Picture = (usize, usize, Vec<u8>);

/// One frame of an overlay: the drop, seconds since the last click, and the
/// voice pill drawn in place of the label.
pub struct Shown {
    pub visual: Visual,
    pub click_age: Option<f32>,
    pub dots: Option<Picture>,
    /// Where the agent's cursor is, desktop points from the top left; None: at the
    /// system pointer. It flies from one to the other.
    pub at: Option<(f64, f64)>,
    /// The frame around the target and its opacity.
    pub frame: Option<(Rect, f32)>,
    /// What a character plays in place of the drop; None: this is no place for one.
    pub step: Option<octo::Step>,
}

/// The way of the agent's cursor: it starts where it is and eases to the goal,
/// which may itself move (the system pointer).
struct Glide {
    pos: (f64, f64),
    from: (f64, f64),
    goal: Option<(f64, f64)>,
    since: Option<Instant>,
    time: Duration,
}

impl Glide {
    fn at(p: (f64, f64)) -> Glide {
        Glide { pos: p, from: p, goal: None, since: None, time: Duration::ZERO }
    }

    /// The position now, and whether it is away from the system pointer.
    fn step(&mut self, goal: Option<(f64, f64)>, pointer: (f64, f64)) -> ((f64, f64), bool) {
        // a goal that creeps (along the text being typed) is followed, not flown to anew
        let creeps = matches!((goal, self.goal), (Some(a), Some(b)) if (a.0 - b.0).abs() + (a.1 - b.1).abs() < 24.0);
        if creeps {
            self.goal = goal;
        } else if goal != self.goal {
            self.goal = goal;
            self.from = self.pos;
            self.time = flight::time(self.from, goal.unwrap_or(pointer));
            self.since = Some(Instant::now());
        }
        let to = goal.unwrap_or(pointer);
        let t = self.since.filter(|_| !self.time.is_zero()).map(|s| s.elapsed().as_secs_f64() / self.time.as_secs_f64()).unwrap_or(1.0);
        if t >= 1.0 {
            self.since = None;
            self.pos = to;
        } else {
            self.pos = flight::place(self.from, to, t);
        }
        let away = (self.pos.0 - pointer.0).abs() + (self.pos.1 - pointer.1).abs() > 4.0 && (goal.is_some() || self.since.is_some());
        (self.pos, away)
    }
}

/// The frame around the element a step acts on: its own click-through window.
struct Frame {
    window: Retained<NSWindow>,
    shown: bool,
}

impl Frame {
    /// Space between the element and the frame.
    const GAP: f64 = 4.0;

    fn new(mtm: MainThreadMarker, level: isize) -> Frame {
        let window = overlay_window(mtm, NSSize::new(10.0, 10.0), level);
        let root = window.contentView().expect("content view");
        root.setWantsLayer(true);
        let inner = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(1.25, 1.25), NSSize::new(7.5, 7.5)));
        inner.setWantsLayer(true);
        inner.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
        root.addSubview(&inner);
        // light inside dark: it reads on any background
        for (view, color, alpha, width, radius) in [(&*root, 0x1C1C1E, 0.75, 4.0, 9.0), (&*inner, 0xF4F4F6, 1.0, 1.5, 7.75)] {
            unsafe {
                let l = layer_of(view);
                let c = cg_color(color, alpha);
                let _: () = msg_send![l, setBorderColor: c.as_concrete_TypeRef() as *const std::ffi::c_void];
                let _: () = msg_send![l, setBorderWidth: width as CGFloat];
                let _: () = msg_send![l, setCornerRadius: radius as CGFloat];
            }
        }
        Frame { window, shown: false }
    }

    fn show(&mut self, what: Option<(Rect, f32)>, screen_h: f64) {
        // a frame around half the screen says nothing
        let (_, _, sw, sh) = crate::desktop::main_bounds();
        let Some((r, a)) = what.filter(|(r, _)| r.width() * r.height() < 0.5 * sw * sh) else {
            if self.shown {
                self.window.orderOut(None);
                self.shown = false;
            }
            return;
        };
        let r = r.inflate(Self::GAP);
        self.window.setFrame_display(NSRect::new(NSPoint::new(r.x0, screen_h - r.y1), NSSize::new(r.width(), r.height())), true);
        self.window.setAlphaValue(a as CGFloat);
        if !self.shown {
            self.window.orderFrontRegardless();
            self.shown = true;
        }
    }
}

/// What a `CGImageRef` points to, as Objective-C spells it.
#[repr(C)]
struct ImageRef([u8; 0]);

// SAFETY: the encoding of `CGImageRef`.
unsafe impl RefEncode for ImageRef {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}

/// The dots as a menu bar icon, with `words` beside them. A coloured one carries its
/// own white or black for the words, by `dark`; the rest is left to the menu bar.
pub(super) fn dots_picture(look: Dots, f: &dots::Frame, dark: bool, words: Option<&Words>) -> Option<Retained<NSImage>> {
    const PITCH: f64 = 2.2;
    const GAP: f64 = 6.0;
    let columns = dots::columns(look, f);
    let dots_w = columns.len() as f64 * PITCH;
    let size = NSSize::new(dots_w + words.map_or(0.0, |w| GAP + w.size.width), 20.0);
    let image = picture(size, |ctx| {
        put_dots(ctx, f, (-(columns.start as f64) * PITCH, (size.height - dots::ROWS as f64 * PITCH) / 2.0), PITCH, look.color(dark).unwrap_or(0));
        if let Some(w) = words {
            let at = CGPoint::new(dots_w + GAP, ((size.height - w.size.height) / 2.0).round());
            ctx.draw_image(CGRect::new(&at, &CGSize::new(w.size.width, w.size.height)), &w.image);
        }
    })?;
    image.setTemplate(look.color(dark).is_none());
    Some(image)
}

/// Words drawn once, to be put beside the dots many times a second.
pub(super) struct Words {
    image: CGImage,
    size: NSSize,
    pub dark: bool,
}

impl Words {
    pub fn new(mtm: MainThreadMarker, text: &str, dark: bool) -> Option<Words> {
        let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
        let color = if dark { NSColor::whiteColor() } else { NSColor::blackColor() };
        label.setTextColor(Some(&color));
        label.setFont(Some(&NSFont::systemFontOfSize_weight(13.0, unsafe { NSFontWeightMedium })));
        label.sizeToFit();
        let size = NSSize::new(label.frame().size.width.ceil(), label.frame().size.height.ceil());
        // a window gives the view its layer; it never comes to the screen
        let window = overlay_window(mtm, size, LEVEL);
        // a label counts from the top; inside a plain view it comes out the right way up
        let root = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), size));
        root.setWantsLayer(true);
        root.addSubview(&label);
        window.contentView()?.addSubview(&root);
        window.displayIfNeeded();
        let image = bitmap(size, |ctx| unsafe {
            let _: () = msg_send![layer_of(&root), renderInContext: ctx.as_ptr() as *mut std::ffi::c_void];
        })?;
        Some(Words { image, size, dark })
    }
}

/// A premultiplied picture for AppKit, `side` points wide and high.
pub(super) fn square(p: Picture, side: f64) -> Option<Retained<NSImage>> {
    let image = rgba_image(p);
    // SAFETY: as in `picture`.
    unsafe { msg_send![NSImage::alloc(), initWithCGImage: image.as_ptr() as *const ImageRef, size: NSSize::new(side, side)] }
}

/// A picture of `size` points for AppKit.
pub(super) fn picture(size: NSSize, draw: impl FnOnce(&CGContext)) -> Option<Retained<NSImage>> {
    let image = bitmap(size, draw)?;
    // SAFETY: AppKit's own initializer; it keeps the picture it is given.
    unsafe { msg_send![NSImage::alloc(), initWithCGImage: image.as_ptr() as *const ImageRef, size: size] }
}

/// The same as a bitmap, drawn twice as fine.
fn bitmap(size: NSSize, draw: impl FnOnce(&CGContext)) -> Option<CGImage> {
    const SCALE: f64 = 2.0;
    let (pw, ph) = ((size.width * SCALE).ceil() as usize, (size.height * SCALE).ceil() as usize);
    let ctx = CGContext::create_bitmap_context(None, pw, ph, 8, pw * 4, &CGColorSpace::create_device_rgb(), kCGImageAlphaPremultipliedLast);
    ctx.scale(SCALE, SCALE);
    draw(&ctx);
    ctx.create_image()
}

/// The dots with their lower left corner at `at`.
fn put_dots(ctx: &CGContext, f: &dots::Frame, at: (f64, f64), pitch: f64, color: u32) {
    let part = |shift: u32| ((color >> shift) & 0xFF) as f64 / 255.0;
    for (r, row) in f.iter().enumerate() {
        for (c, a) in row.iter().enumerate().filter(|(_, a)| **a > 0.02) {
            ctx.set_rgb_fill_color(part(16), part(8), part(0), *a as f64);
            let (x, y) = (at.0 + c as f64 * pitch, at.1 + (dots::ROWS - 1 - r) as f64 * pitch);
            // a brighter dot is also a bigger one
            let d = pitch * (0.56 + 0.3 * *a as f64);
            let gap = (pitch - d) / 2.0;
            ctx.fill_ellipse_in_rect(CGRect::new(&CGPoint::new(x + gap, y + gap), &CGSize::new(d, d)));
        }
    }
}

/// Whether recordings of the screen show our windows, as the settings say.
static RECORDED: AtomicBool = AtomicBool::new(false);

/// Reads the setting; true if it has changed.
fn recorded_changed(prefs: &EnginePrefs) -> bool {
    let now = prefs.recorded || OCTOPUS.load(Ordering::Relaxed);
    RECORDED.swap(now, Ordering::Relaxed) != now
}

/// Shows `w` to recorders or hides it from them. The engine's own frames do not depend on
/// this (`desktop::picture`).
pub fn share(w: &NSWindow) {
    w.setSharingType(if RECORDED.load(Ordering::Relaxed) { NSWindowSharingType::ReadOnly } else { NSWindowSharingType::None });
}

/// Transparent, click-through, above everything, on every Space.
pub(super) fn overlay_window(mtm: MainThreadMarker, size: NSSize, level: isize) -> Retained<NSWindow> {
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), size),
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window.setHasShadow(false);
    window.setIgnoresMouseEvents(true);
    window.setLevel(level);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    share(&window);
    window
}

struct Overlay {
    window: Retained<NSWindow>,
    level: isize,
    /// The person chose the octopus; and it itself, made when it is first shown.
    octopus: bool,
    /// Where the other process was told that it sits, and when.
    seat: Option<(octo::sim::Point, Instant)>,
    stamp: Option<std::time::SystemTime>,
    figure: Option<octo::mac::Figure>,
    /// How big the person wants it, and whether it says what it does.
    size: f64,
    words: bool,
    /// When it was last hidden: after a while it lets go of the graphics card.
    unseen: Option<Instant>,
    /// Where its words are: beside it on the side that was free, and since when.
    beside: Option<(usize, Instant)>,
    /// The words are in its bubble and not in the dark pill of the drop.
    bubble: bool,
    /// It toots: big letters.
    loud: bool,
    glad: Option<Instant>,
    /// A dot between the bubble and it.
    tail: Retained<NSView>,
    /// It could not be drawn once: it is not tried again.
    broken: bool,
    canvas: Retained<NSView>,
    pill: Retained<NSView>,
    dot: Retained<NSView>,
    dots: Retained<NSView>,
    label: Retained<NSTextField>,
    glide: Glide,
    frame: Frame,
    shown: bool,
    /// Where the drop was put last, and when it last moved.
    moved: ((f64, f64), Option<Instant>),
    /// What was drawn last, to skip identical frames.
    drawn: Option<(Look, u32, u32, u32, bool)>,
    text: Option<String>,
}

fn cg_color(hex: u32, alpha: f64) -> CGColor {
    let c = |s: u32| ((hex >> s) & 255) as CGFloat / 255.0;
    CGColor::rgb(c(16), c(8), c(0), alpha)
}

/// The system pointer, desktop points from the top left of the main screen.
fn pointer() -> (f64, f64) {
    let m = NSEvent::mouseLocation();
    (m.x, crate::desktop::main_bounds().3 - m.y)
}

unsafe fn layer_of(view: &NSView) -> *mut AnyObject {
    unsafe { msg_send![view, layer] }
}

impl Overlay {
    fn new(mtm: MainThreadMarker, level: isize) -> Overlay {
        let window = overlay_window(mtm, NSSize::new(WIN_W, WIN_H), level);

        let root = window.contentView().expect("content view");
        root.setWantsLayer(true);
        let canvas = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, WIN_H - draw::H as f64), NSSize::new(draw::W as f64, draw::H as f64)),
        );
        canvas.setWantsLayer(true);
        root.addSubview(&canvas);

        let pill = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(PILL_X, WIN_H - PILL_Y - PILL_H), NSSize::new(100.0, PILL_H)),
        );
        pill.setWantsLayer(true);
        unsafe {
            let l = layer_of(&pill);
            let bg = cg_color(0x1C1C1E, 0.92);
            let border = cg_color(0xFFFFFF, 0.14);
            let _: () = msg_send![l, setBackgroundColor: bg.as_concrete_TypeRef() as *const std::ffi::c_void];
            let _: () = msg_send![l, setBorderColor: border.as_concrete_TypeRef() as *const std::ffi::c_void];
            let _: () = msg_send![l, setBorderWidth: 1.0 as CGFloat];
            let _: () = msg_send![l, setCornerRadius: (PILL_H / 2.0) as CGFloat];
        }
        pill.setHidden(true);
        root.addSubview(&pill);

        let dot = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(11.0, (PILL_H - 7.0) / 2.0), NSSize::new(7.0, 7.0)));
        dot.setWantsLayer(true);
        unsafe {
            let _: () = msg_send![layer_of(&dot), setCornerRadius: 3.5 as CGFloat];
        }
        pill.addSubview(&dot);

        let tail = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(TAIL, TAIL)));
        tail.setWantsLayer(true);
        tail.setHidden(true);
        if let Some(l) = tail.layer() {
            l.setCornerRadius(TAIL / 2.0);
            l.setBackgroundColor(Some(&NSColor::whiteColor().CGColor()));
        }
        root.addSubview(&tail);

        let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        label.setTextColor(Some(&NSColor::whiteColor()));
        label.setFont(Some(&NSFont::systemFontOfSize_weight(12.5, unsafe { NSFontWeightMedium })));
        label.setFrameOrigin(NSPoint::new(24.0, 4.5));
        pill.addSubview(&label);

        let (dw, dh) = dictation::indicator::CANVAS;
        let dots = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(DOTS_X, WIN_H - DOTS_Y - dh as f64), NSSize::new(dw as f64, dh as f64)),
        );
        dots.setWantsLayer(true);
        dots.setHidden(true);
        root.addSubview(&dots);

        let m = pointer();
        flight::set_place(Some(m));
        let glide = Glide::at(m);
        Overlay { window, level, octopus: false, seat: None, stamp: None, figure: None, size: 92.0, words: true, unseen: None, beside: None, bubble: false, loud: false, glad: None, tail, broken: false, canvas, pill, dot, dots, label, glide, frame: Frame::new(mtm, level), shown: false, moved: (m, None), drawn: None, text: None }
    }

    fn hide(&mut self) {
        self.frame.show(None, 0.0);
        // next time it starts from the pointer
        let p = pointer();
        self.glide = Glide::at(p);
        flight::set_place(Some(p));
        self.beside = None;
        if let Some(f) = &mut self.figure {
            f.hide();
            // the graphics card keeps more than a hundred megabytes ready for whoever draws
            if self.unseen.get_or_insert_with(Instant::now).elapsed() > REST && !flight::soon() {
                self.drop_figure();
            }
        } else if self.octopus && flight::soon() {
            self.make_figure(self.window.mtm());
        }
        if self.shown {
            self.window.orderOut(None);
            self.shown = false;
        }
    }

    /// The cursor is on its way, or was a moment ago: frames come at the screen's rate.
    fn scale(&self) -> f32 {
        self.window.backingScaleFactor().max(1.0) as f32
    }

    /// The look the person chose; it changes at once, also in the middle of a task.
    fn choose(&mut self, prefs: &EnginePrefs) {
        CHOSEN.store(prefs.cursor == CursorLook::Octopus || OCTOPUS.load(Ordering::Relaxed), Ordering::Relaxed);
        self.octopus = !self.broken && (prefs.cursor == CursorLook::Octopus || OCTOPUS.load(Ordering::Relaxed));
        (self.size, self.words) = (prefs.cursor_size.points(), prefs.cursor_words);
        flight::set_swift(self.octopus);
        if !self.octopus {
            octo::no_snow();
        }
        if self.figure.as_ref().is_some_and(|f| f.size() != self.size) {
            // the new one sits down where this one was
            self.drop_figure();
        }
        match &mut self.figure {
            Some(f) if self.octopus => f.set(prefs),
            Some(f) => f.hide(),
            None => {}
        }
    }

    fn drop_figure(&mut self) {
        if let Some(mut f) = self.figure.take() {
            f.hide();
            f.window.close();
        }
    }

    /// False: this Mac cannot draw it.
    fn make_figure(&mut self, mtm: MainThreadMarker) -> bool {
        let level = self.level;
        self.figure = octo::mac::Figure::new(mtm, self.size, |size| overlay_window(mtm, size, level));
        let Some(figure) = &mut self.figure else {
            (self.octopus, self.broken) = (false, true);
            flight::set_swift(false);
            return false;
        };
        let prefs = EnginePrefs::load();
        figure.set(&prefs);
        true
    }

    /// The octopus in place of the drop; false: it is not chosen, or cannot be drawn.
    fn figure(&mut self, mtm: MainThreadMarker, step: Option<octo::Step>, v: &Visual) -> bool {
        let (true, Some(step)) = (self.octopus, step) else { return false };
        let mut step = step;
        if step.act == octo::sim::Act::Done && self.stamp.is_some() && octo::mac::seat::stamp() != self.stamp {
            step.called = false;
        }
        if self.figure.as_ref().map_or(!step.called, |f| f.gone(&step)) {
            if step.says && !step.called && v.label.is_some() {
                // the other one is at work: here are only the words the person says to it
                self.only_words(v);
            } else {
                self.hide();
            }
            return true;
        }
        if self.figure.is_none() && !self.make_figure(mtm) {
            return false;
        }
        if !self.canvas.isHidden() {
            self.frame.show(None, 0.0);
            self.dots.setHidden(true);
            self.canvas.setHidden(true);
        }
        self.unseen = None;
        let Some(figure) = &mut self.figure else { return false };
        figure.show(mtm, step, v.opacity, pointer());
        let misses = figure.misses().to_vec();
        if step.called {
            self.tell_seat();
        }
        let Some(figure) = &self.figure else { return false };
        if let Some(p) = figure.place() {
            use octo::sim::Act;
            self.glad = (step.act == Act::Praise).then(|| self.glad.unwrap_or_else(Instant::now));
            let toots = self.glad.is_some_and(|t| t.elapsed().as_secs_f32() < octo::sim::TOOTS);
            let label = octo::words(&step, v, self.words, toots);
            let words = step.called && label.is_some();
            if words {
                self.loud = toots;
                self.say(&Visual { label, ..v.clone() }, true);
                let drags = step.act == Act::Drag;
                if step.says && tells::BUBBLE.load(Ordering::Relaxed) {
                    // its place is taken by what it asks or tells
                    self.beside = None;
                    self.stand_at_pointer();
                } else {
                    self.stand_beside(p, if drags { Some(pointer()) } else { step.at }, matches!(step.act, Act::Think | Act::Work(_)), drags);
                }
            } else {
                self.beside = None;
            }
            if words != self.shown {
                if words { self.window.orderFrontRegardless() } else { self.window.orderOut(None) }
                self.shown = words;
            }
            // the drop goes on from here if the person chooses it again
            self.glide = Glide::at(p);
            flight::set_place(Some(p));
            if let Some(t) = TRACK.lock().unwrap().as_mut() {
                t.push((Instant::now(), p.0, p.1));
                *MISSES.lock().unwrap() = misses;
            }
        }
        true
    }

    /// What the person says while the octopus of the engine is at work elsewhere.
    fn only_words(&mut self, v: &Visual) {
        if let Some(f) = &mut self.figure {
            f.hide();
        }
        self.frame.show(None, 0.0);
        self.dots.setHidden(true);
        self.canvas.setHidden(true);
        self.beside = None;
        self.say(v, true);
        self.stand_at_pointer();
        if !self.shown {
            self.window.orderFrontRegardless();
            self.shown = true;
        }
    }

    fn stand_at_pointer(&self) {
        let (x, y) = pointer();
        self.pill.setAlphaValue(1.0);
        self.tail.setAlphaValue(0.0);
        self.window.setFrameOrigin(NSPoint::new(x - draw::CURSOR.0 as f64, crate::desktop::main_bounds().3 - y - (WIN_H - draw::CURSOR.1 as f64)));
    }

    /// Says where the octopus sits, for the one of the other process.
    fn tell_seat(&mut self) {
        let Some(p) = self.figure.as_ref().and_then(|f| f.seat()) else { return };
        if self.seat.is_none_or(|(at, t)| at != p || t.elapsed() > octo::mac::seat::AGAIN) {
            self.seat = Some((p, Instant::now()));
            octo::mac::seat::write(p);
            self.stamp = octo::mac::seat::stamp();
        }
    }

    /// The bubble goes over the octopus, or where it hides neither `at` nor leaves the screen.
    fn stand_beside(&mut self, p: octo::sim::Point, at: Option<octo::sim::Point>, thinks: bool, drags: bool) {
        let u = self.size / 4.4;
        let NSSize { width: wide, height: tall } = self.pill.frame().size;
        let (_, _, w, h) = crate::desktop::main_bounds();
        // on the main screen it stays whole; the others are not measured here
        let main = (0.0..w).contains(&p.0) && (0.0..h).contains(&p.1);
        let keep = |x: f64| if main { x.min(w - wide - 8.0).max(8.0) } else { x };
        let over = p.1 - (if thinks { 4.35 } else { 3.2 }) * u - tall - 5.0;
        let level = p.1 - 1.3 * u - tall / 2.0;
        let all = [
            (keep(p.0 - wide * 0.62), over),
            (keep(p.0 - wide * 0.5), p.1 + 1.45 * u + 5.0),
            (p.0 - 2.4 * u - wide, level),
            (p.0 + 2.4 * u, level),
        ];
        let free = |(x, y): (f64, f64)| {
            let inside = !main || x >= 4.0 && x + wide <= w - 4.0 && y >= 28.0 && y + tall <= h - 4.0;
            inside && at.is_none_or(|a| a.0 < x - 16.0 || a.0 > x + wide + 16.0 || a.1 < y - 14.0 || a.1 > y + tall + 14.0)
        };
        let (was, since) = self.beside.unwrap_or((0, Instant::now()));
        // it does not jump from side to side while the side is good
        let k = if let Some(a) = at.filter(|_| drags) {
            // on the far side of what it carries: the place it goes to is not covered
            let far = |i: &usize| (all[*i].0 + wide / 2.0 - a.0).hypot(all[*i].1 + tall / 2.0 - a.1) + if *i == was { 40.0 } else { 0.0 };
            (0..all.len()).filter(|i| free(all[*i])).max_by(|i, j| far(i).total_cmp(&far(j))).unwrap_or(0)
        } else if free(all[was]) { was } else { all.iter().position(|q| free(*q)).unwrap_or(0) };
        self.beside = Some((k, since));
        let (x, y) = all[k];
        let born = (since.elapsed().as_secs_f64() / 0.12).min(1.0);
        self.pill.setAlphaValue(born);
        self.tail.setAlphaValue(born);
        let top = self.top();
        let near = (p.0 - x).clamp(14.0, wide - 14.0) - TAIL / 2.0;
        let (tx, ty) = match k {
            0 => (near, top - tall - TAIL - 1.0),
            1 => (near, top + 1.0),
            2 => (wide + 1.0, top - (tall + TAIL) / 2.0),
            _ => (-TAIL - 1.0, top - (tall + TAIL) / 2.0),
        };
        self.tail.setFrameOrigin(NSPoint::new(PILL_X + tx, ty));
        // it comes up a little as it appears
        self.window.setFrameOrigin(NSPoint::new(x - PILL_X, crate::desktop::main_bounds().3 - y - top - 4.0 * (1.0 - born)));
    }

    /// How high in the window the top of the words is, from its bottom.
    fn top(&self) -> f64 {
        WIN_H - PILL_Y + if self.bubble { 20.0 } else { 0.0 }
    }

    /// The octopus speaks in a light bubble, the drop has a dark pill.
    fn dress(&mut self, bubble: bool) {
        if self.bubble == bubble {
            return;
        }
        (self.bubble, self.text) = (bubble, None);
        self.pill.setHidden(true);
        self.dot.setHidden(bubble);
        self.tail.setHidden(!bubble);
        if let Some(l) = self.pill.layer() {
            let back = if bubble { NSColor::whiteColor() } else { NSColor::colorWithSRGBRed_green_blue_alpha(0.11, 0.11, 0.118, 0.92) };
            l.setBackgroundColor(Some(&back.CGColor()));
            l.setBorderColor(Some(&if bubble { NSColor::colorWithWhite_alpha(0.0, 0.1) } else { NSColor::colorWithWhite_alpha(1.0, 0.14) }.CGColor()));
            l.setShadowOpacity(if bubble { 0.2 } else { 0.0 });
            l.setShadowRadius(5.0);
            l.setShadowOffset(NSSize::new(0.0, -2.0));
        }
        let ink = if bubble { NSColor::colorWithWhite_alpha(0.07, 1.0) } else { NSColor::whiteColor() };
        self.label.setTextColor(Some(&ink));
    }

    /// The words in the pill.
    fn say(&mut self, v: &Visual, bubble: bool) {
        self.dress(bubble);
        if self.text != v.label {
            self.text = v.label.clone();
            match &v.label {
                Some(t) => {
                    let loud = bubble && self.loud;
                    let (size, tall, side) = if loud { (21.0, 38.0, 17.0) } else { (12.5, PILL_H, if bubble { 12.0 } else { 24.0 }) };
                    // SAFETY: plain constants of AppKit.
                    let weight = unsafe { if loud { NSFontWeightHeavy } else if bubble { NSFontWeightBold } else { NSFontWeightMedium } };
                    self.label.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
                    self.label.setFrameOrigin(NSPoint::new(side, if loud { 6.0 } else { 4.5 }));
                    self.pill.setFrameOrigin(NSPoint::new(PILL_X, self.top() - tall));
                    if let Some(l) = self.pill.layer() {
                        l.setCornerRadius(tall / 2.0);
                    }
                    self.label.setStringValue(&NSString::from_str(&short(t, 48)));
                    self.label.sizeToFit();
                    let w = self.label.frame().size.width;
                    self.pill.setFrameSize(NSSize::new(w + if bubble { 2.0 * side } else { 36.0 }, tall));
                    unsafe {
                        let c = cg_color(super::dot_color(v.look), 1.0);
                        let _: () = msg_send![layer_of(&self.dot), setBackgroundColor: c.as_concrete_TypeRef() as *const std::ffi::c_void];
                    }
                    self.pill.setHidden(false);
                }
                None => self.pill.setHidden(true),
            }
        }
        self.pill.setAlphaValue(v.opacity as CGFloat);
    }

    /// It is on its way: frames come at the screen's rate.
    fn moving(&self) -> bool {
        let moved = self.shown && self.moved.1.is_some_and(|t| t.elapsed() < Duration::from_millis(400));
        self.glide.since.is_some() || moved || self.octopus && self.figure.as_ref().is_some_and(|f| f.quick())
    }

    fn show(&mut self, mtm: MainThreadMarker, f: Shown) {
        if self.figure(mtm, f.step, &f.visual) {
            return;
        }
        if self.canvas.isHidden() {
            self.canvas.setHidden(false);
        }
        let Shown { visual, click_age, dots, at, frame, .. } = f;
        let v = &visual;
        // AppKit counts from the bottom of the main screen, the engine from its top
        let screen_h = crate::desktop::main_bounds().3;
        self.frame.show(frame, screen_h);
        // the hotspot at the canvas's `CURSOR` point
        let ((x, y), arrow) = self.glide.step(at, pointer());
        let origin = NSPoint::new(x - draw::CURSOR.0 as f64, screen_h - y - (WIN_H - draw::CURSOR.1 as f64));
        if self.moved.0 != (x, y) || !self.shown {
            self.moved = ((x, y), Some(Instant::now()));
            self.window.setFrameOrigin(origin);
        }
        flight::set_place(Some((x, y)));
        if let Some(t) = TRACK.lock().unwrap().as_mut() {
            t.push((Instant::now(), x, y));
        }
        let scale = self.window.backingScaleFactor().max(1.0) as f32;
        let click_age = click_age.filter(|a| *a < draw::CLICK_RING_S);
        // the frame only changes when the look, its animation or the fade does
        let anim = v.look.animated(v.phase_t, click_age);
        let key = (
            v.look,
            if anim { (v.phase_t * 60.0) as u32 ^ (click_age.map(|a| (a * 60.0) as u32 + 1).unwrap_or(0) << 16) } else { 0 },
            (v.opacity * 100.0) as u32,
            scale.to_bits(),
            arrow,
        );
        if self.drawn != Some(key) {
            self.drawn = Some(key);
            let scene = Scene { look: v.look, phase_t: v.phase_t, click_age, opacity: v.opacity, arrow };
            self.set_picture(scene, scale);
        }
        self.say(v, false);
        // the voice pill stands in for the label while there is no text
        match dots.filter(|_| v.label.is_none()) {
            Some(p) => {
                set_image(&self.dots, p, scale);
                self.dots.setHidden(false);
            }
            None => self.dots.setHidden(true),
        }
        if !self.shown {
            self.window.orderFrontRegardless();
            self.shown = true;
        }
    }

    fn set_picture(&self, scene: Scene, scale: f32) {
        set_image(&self.canvas, draw::render(scene, scale), scale);
    }
}

/// For the pictures: what is at the pointer with `words` beside it.
pub fn pointer_sample(mtm: MainThreadMarker, look: Look, words: Option<String>, octopus: bool) -> Retained<NSView> {
    let mut ov = Overlay::new(mtm, 0);
    let root = ov.window.contentView().expect("content view");
    let v = Visual { look, phase_t: 0.5, label: words, doing: false, opacity: 1.0 };
    ov.say(&v, octopus);
    ov.tail.setHidden(true);
    let (side, at, picture) = if octopus {
        let dots = match look { Look::Listening => Dots::Listening, Look::Thinking => Dots::Thinking, Look::Error => Dots::Problem, _ => Dots::Ready };
        (octo::Small::SIDE, 0.0, octo::Small::still(dots, 2.0))
    } else {
        (draw::W as f64, WIN_H - draw::H as f64, Some(draw::render(Scene { look, phase_t: 0.5, click_age: None, opacity: 1.0, arrow: false }, 2.0)))
    };
    if let Some(image) = picture.and_then(|p| square(p, side)) {
        let place = objc2_app_kit::NSImageView::imageViewWithImage(&image, mtm);
        place.setFrame(NSRect::new(NSPoint::new(0.0, if octopus { WIN_H - side } else { at }), NSSize::new(side, side)));
        root.addSubview(&place);
    }
    ov.window.setContentView(None);
    root
}

pub(super) fn rgba_image((w, h, px): Picture) -> CGImage {
    let provider = CGDataProvider::from_buffer(Arc::new(px));
    CGImage::new(w, h, 8, 32, w * 4, &CGColorSpace::create_device_rgb(), kCGImageAlphaPremultipliedLast, &provider, false, kCGRenderingIntentDefault)
}

/// Puts a premultiplied RGBA picture into a layer-backed view.
fn set_image(view: &NSView, p: Picture, scale: f32) {
    let image = rgba_image(p);
    unsafe {
        let l = layer_of(view);
        let _: () = msg_send![l, setContentsScale: scale as CGFloat];
        let _: () = msg_send![l, setContents: image.as_ptr() as *mut AnyObject];
    }
}

/// Every place the cursor was drawn at, while `demo` runs.
static TRACK: Mutex<Option<Vec<(Instant, f64, f64)>>> = Mutex::new(None);
/// How far an arm of the octopus was from the place at each press of the demo.
static MISSES: Mutex<Vec<f64>> = Mutex::new(Vec::new());
/// `--cursor-demo octopus` runs: it is shown whatever the settings say, to recorders too.
static OCTOPUS: AtomicBool = AtomicBool::new(false);
/// The person chose the octopus, whether or not this Mac can draw it: the engine's process shows
/// it (or the drop in its place), and the process of the drop shows nothing.
static CHOSEN: AtomicBool = AtomicBool::new(false);

/// `--cursor-demo`: the agent's cursor flies over the screen by itself, with no engine
/// and no clicks, and the way it went is measured: how even the frames are and how the
/// speed changes. The system pointer is not touched.
///
/// `octopus`: the octopus, with targets to reach; between them it types, scrolls and presses keys.
/// Esc ends it.
pub fn demo(octopus: bool) -> ! {
    if octopus {
        octopus_demo();
    }
    const STAY: Duration = Duration::from_millis(1000);
    let (_, _, w, h) = crate::desktop::main_bounds();
    let spots: Vec<(f64, f64)> = [(0.2, 0.3), (0.7, 0.7), (0.25, 0.65), (0.29, 0.62), (0.8, 0.25), (0.5, 0.5)].iter().map(|(x, y)| (w * x, h * y)).collect();
    *TRACK.lock().unwrap() = Some(Vec::new());
    let t0 = Instant::now();
    let mut act = Activity::default();
    act.connected(true);
    let mut sent = 0;
    let nothing = Control { what: Box::new(|| None), stop: Box::new(|| {}), note: Box::new(|| None), answer: Box::new(|_| {}), say: Box::new(|_| {}), mic: None, forget: Box::new(|| {}) };
    run_all(LEVEL, None, nothing, move |_| {
        let n = (t0.elapsed().as_millis() / STAY.as_millis()) as usize;
        if n >= spots.len() {
            report(&TRACK.lock().unwrap().take().unwrap_or_default());
            std::process::exit(0);
        }
        if sent <= n {
            sent = n + 1;
            act.apply(&serde_json::json!({"type": "task", "on": true}));
            act.apply(&serde_json::json!({"type": "request", "cmd": "run", "token": n}));
            act.apply(&serde_json::json!({"type": "show", "step": 1, "act": "aim", "at": spots[n]}));
        }
        super::visual(&act).map(|visual| Shown { visual, click_age: None, dots: None, at: super::away(&act), frame: None, step: None })
    })
}

fn octopus_demo() -> ! {
    OCTOPUS.store(true, Ordering::Relaxed);
    *TRACK.lock().unwrap() = Some(Vec::new());
    let mut demo = octo::Demo::new(crate::desktop::main_bounds());
    let nothing = Control { what: Box::new(|| None), stop: Box::new(|| {}), note: Box::new(|| None), answer: Box::new(|_| {}), say: Box::new(|_| {}), mic: None, forget: Box::new(|| {}) };
    let mut targets: Option<Vec<Retained<NSWindow>>> = None;
    run_all(LEVEL, None, nothing, move |_| {
        // the app has to be there first: a window without it has no screen
        if targets.is_none() {
            targets = Some(demo.spots.iter().filter_map(|p| target(*p)).collect());
            demo.start();
        }
        let now = demo.now().map(|a| (octo::Step::of(a), super::visual(a))).filter(|_| !crate::desktop::key_down_now(crate::keys::ESCAPE));
        let Some((step, visual)) = now else {
            report(&TRACK.lock().unwrap().take().unwrap_or_default());
            octo::Demo::report(&MISSES.lock().unwrap());
            std::process::exit(0);
        };
        let visual = visual.unwrap_or(Visual { look: Look::Working, phase_t: 0.0, label: None, doing: false, opacity: 1.0 });
        Some(Shown { visual, click_age: None, dots: None, at: step.at, frame: None, step: Some(step) })
    })
}

fn target((x, y): (f64, f64)) -> Option<Retained<NSWindow>> {
    const SIDE: f64 = 28.0;
    let mtm = MainThreadMarker::new()?;
    let window = overlay_window(mtm, NSSize::new(SIDE, SIDE), LEVEL - 1);
    let view = window.contentView()?;
    view.setWantsLayer(true);
    set_image(&view, octo::Demo::target(SIDE as usize * 2), 2.0);
    window.setFrameOrigin(NSPoint::new(x - SIDE / 2.0, crate::desktop::main_bounds().3 - y - SIDE / 2.0));
    window.orderFrontRegardless();
    Some(window)
}

fn report(track: &[(Instant, f64, f64)]) {
    let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1000.0;
    let mut gaps: Vec<f64> = track.windows(2).map(|w| ms(w[0].0, w[1].0)).collect();
    gaps.sort_by(f64::total_cmp);
    let at = |q: f64| gaps.get(((gaps.len().max(1) - 1) as f64 * q) as usize).copied().unwrap_or(0.0);
    println!("frames {}: median {:.1} ms, 95% {:.1} ms, longest {:.1} ms", track.len(), at(0.5), at(0.95), at(1.0));
    let step = |w: &[(Instant, f64, f64)]| (w[1].1 - w[0].1).hypot(w[1].2 - w[0].2);
    for leg in track.windows(2).collect::<Vec<_>>().split(|w| step(w) < 0.02).filter(|l| l.len() > 3) {
        let (a, b) = (leg[0][0], leg[leg.len() - 1][1]);
        let far = (b.1 - a.1).hypot(b.2 - a.2);
        let whole = ms(a.0, b.0);
        let fastest = leg.iter().max_by(|x, y| (step(x) / ms(x[0].0, x[1].0)).total_cmp(&(step(y) / ms(y[0].0, y[1].0)))).unwrap();
        let half = leg.iter().find(|w| (w[1].1 - a.1).hypot(w[1].2 - a.2) >= far / 2.0).unwrap();
        println!(
            "flight {:>5.0} pt in {:>4.0} ms: {:>3} frames, fastest at {:>2.0}% of the time, half way at {:>2.0}%, longest jump {:>3.0} pt",
            far,
            whole,
            leg.len(),
            ms(a.0, fastest[0].0) / whole * 100.0,
            ms(a.0, half[1].0) / whole * 100.0,
            leg.iter().map(|w| step(w)).fold(0.0, f64::max)
        );
    }
}

/// “Esc to stop” in the menu bar was clicked; the loop below acts on it.
static STOP_PRESSED: AtomicBool = AtomicBool::new(false);

/// A button under a question was clicked; the loop below passes it on.
static ANSWERED: AtomicU8 = AtomicU8::new(0);
/// Return in the line to type in, or its button; the loop below takes the words.
static SEND_TYPED: AtomicBool = AtomicBool::new(false);
/// The microphone of a question was pressed: the recording begins, or ends.
static TALK_ANSWER: AtomicBool = AtomicBool::new(false);
/// Return and Esc answer the question now (`--confirm-demo` tells it).
static KEYS_TAKEN: AtomicBool = AtomicBool::new(false);
const YES: u8 = 1;
const NO: u8 = 2;
const GO_ON: u8 = 3;
const PUT_BACK: u8 = 4;

define_class!(
    /// The engine and the ear run from the app's bundle, so macOS takes them for
    /// the running app: opening it from Finder, the Dock or `open` reaches them
    /// and starts nothing. They answer by bringing up the real window.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "FigaroBackgroundDelegate"]
    struct Background;

    unsafe impl NSObjectProtocol for Background {}

    unsafe impl NSApplicationDelegate for Background {
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _app: &NSApplication, _visible: bool) -> bool {
            leave_dock();
            show_app_window();
            false
        }
    }

    impl Background {
        #[unsafe(method(openWindow:))]
        fn open_window(&self, _sender: Option<&AnyObject>) {
            super::menubar::PANEL.store(super::menubar::CLOSE, Ordering::Relaxed);
            show_app_window();
        }

        #[unsafe(method(togglePanel:))]
        fn toggle_panel(&self, _sender: Option<&AnyObject>) {
            super::menubar::PANEL.store(super::menubar::TOGGLE, Ordering::Relaxed);
        }

        /// Opens the menu a tile carries, right under it.
        #[unsafe(method(showChoices:))]
        fn show_choices(&self, sender: Option<&AnyObject>) {
            let Some(b) = sender.and_then(|s| s.downcast_ref::<objc2_app_kit::NSButton>()) else { return };
            let at = NSPoint::new(0.0, if b.isFlipped() { b.bounds().size.height + 4.0 } else { -4.0 });
            if let Some(m) = b.menu() {
                m.popUpMenuPositioningItem_atLocation_inView(None, at, Some(b));
            }
        }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            super::menubar::PANEL.store(super::menubar::CLOSE, Ordering::Relaxed);
            crate::setup::ask_settings();
            show_app_window();
        }

        #[unsafe(method(sendReport:))]
        fn send_report(&self, _sender: Option<&AnyObject>) {
            super::menubar::PANEL.store(super::menubar::CLOSE, Ordering::Relaxed);
            crate::setup::ask_report();
            show_app_window();
        }

        #[unsafe(method(voiceOff:))]
        fn voice_off(&self, _sender: Option<&AnyObject>) {
            // asks this very process to end over its socket: not from its main thread
            std::thread::spawn(crate::home::turn_off);
        }

        /// In the panel there is no task under way: it closes when one begins.
        #[unsafe(method(installUpdate:))]
        fn install_update(&self, _sender: Option<&AnyObject>) {
            super::menubar::PANEL.store(super::menubar::CLOSE, Ordering::Relaxed);
            std::thread::spawn(crate::update::install);
        }

        /// The plate of the panel was clicked.
        #[unsafe(method(writeToIt:))]
        fn write_to_it(&self, _sender: Option<&AnyObject>) {
            hand::call(hand::Call::Line(String::new()));
        }

        #[unsafe(method(sendTyped:))]
        fn send_typed(&self, _sender: Option<&AnyObject>) {
            SEND_TYPED.store(true, Ordering::Relaxed);
        }

        #[unsafe(method(talkAnswer:))]
        fn talk_answer(&self, _sender: Option<&AnyObject>) {
            TALK_ANSWER.store(true, Ordering::Relaxed);
        }

        /// Esc at a question is the pilot's to see.
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _field: &AnyObject, _editor: &AnyObject, what: Sel) -> bool {
            what == sel!(cancelOperation:)
        }

        #[unsafe(method(confirmYes:))]
        fn confirm_yes(&self, _sender: Option<&AnyObject>) {
            if by_hand() {
                ANSWERED.store(YES, Ordering::Relaxed);
            }
        }

        #[unsafe(method(confirmNo:))]
        fn confirm_no(&self, _sender: Option<&AnyObject>) {
            ANSWERED.store(NO, Ordering::Relaxed);
        }

        #[unsafe(method(goOn:))]
        fn go_on(&self, _sender: Option<&AnyObject>) {
            if by_hand() {
                ANSWERED.store(GO_ON, Ordering::Relaxed);
            }
        }

        #[unsafe(method(putBack:))]
        fn put_back(&self, _sender: Option<&AnyObject>) {
            if by_hand() {
                ANSWERED.store(PUT_BACK, Ordering::Relaxed);
            }
        }

        #[unsafe(method(pickBrain:))]
        fn pick_brain(&self, sender: Option<&AnyObject>) {
            super::menubar::picked(sender, |b, n| {
                if let Some((t, m)) = super::menubar::BRAINS.get(n) {
                    b.planner = *t;
                    if let Some(m) = m {
                        b.claude_model = *m;
                    }
                }
            });
        }

        #[unsafe(method(toggleSpeak:))]
        fn toggle_speak(&self, _sender: Option<&AnyObject>) {
            super::menubar::changed(|b| b.speak = !b.speak);
        }

        #[unsafe(method(stopAgent:))]
        fn stop_agent(&self, _sender: Option<&AnyObject>) {
            STOP_PRESSED.store(true, Ordering::Relaxed);
        }
    }
);

#[repr(C)]
struct ProcessSerialNumber {
    high: u32,
    low: u32,
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn TransformProcessType(psn: *const ProcessSerialNumber, kind: u32) -> i32;
    fn CGEventGetIntegerValueField(event: *mut std::ffi::c_void, field: u32) -> i64;
    fn CGEventPostToPid(pid: i32, event: *mut std::ffi::c_void);
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
}

/// The click being handled came from the mouse, not from a program: an event a program posts
/// carries its process id, one from the mouse none. A press through Accessibility comes with no
/// mouse event at all, only whatever event the app was handling. A "yes" to a risky step must be the person's.
fn by_hand() -> bool {
    const SOURCE_PID: u32 = 41; // kCGEventSourceUnixProcessID
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let Some(event) = NSApplication::sharedApplication(mtm).currentEvent() else { return false };
    // SAFETY: `event` lives through the call; CGEvent is a plain getter, null when it has none.
    let cg: *mut std::ffi::c_void = unsafe { msg_send![&*event, CGEvent] };
    // SAFETY: a live CGEvent owned by `event`.
    let pid = if cg.is_null() { -1 } else { unsafe { CGEventGetIntegerValueField(cg, SOURCE_PID) } };
    let mouse = matches!(event.r#type(), objc2_app_kit::NSEventType::LeftMouseDown | objc2_app_kit::NSEventType::LeftMouseUp);
    // a click posted straight to this process carries no pid either, but the hardware never saw it
    // SAFETY: a plain query; 1: the hardware, 2: left mouse up.
    let hardware = unsafe { CGEventSourceSecondsSinceLastEventType(1, 2) };
    mouse && !cg.is_null() && pid == 0 && hardware < 0.5
}

/// "Confirm" in this process's windows.
fn confirm_button(mtm: MainThreadMarker) -> Option<Retained<objc2_app_kit::NSButton>> {
    fn find(v: &NSView) -> Option<Retained<objc2_app_kit::NSButton>> {
        if let Some(b) = v.downcast_ref::<objc2_app_kit::NSButton>().filter(|b| b.action() == Some(sel!(confirmYes:))) {
            return Some(objc2::Message::retain(b));
        }
        v.subviews().iter().find_map(|s| find(&s))
    }
    NSApplication::sharedApplication(mtm).windows().iter().find_map(|w| w.contentView().and_then(|v| find(&v)))
}

/// `--confirm-demo --by-program`: "Confirm" pressed the way Accessibility presses it, then
/// clicked with mouse events a program posts, to this process only. Neither may answer.
fn press_as_a_program(mtm: MainThreadMarker, how: u8) {
    use core_graphics::event::{CGEvent, CGEventType, CGMouseButton};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    let Some(b) = confirm_button(mtm) else { return };
    if how == 0 {
        println!("{{\"pressed\": \"accessibility\"}}");
        // SAFETY: on the main thread, with no sender.
        unsafe { b.performClick(None) };
        return;
    }
    let Some(w) = b.window() else { return };
    let r = w.convertRectToScreen(b.convertRect_toView(b.bounds(), None));
    let top = NSScreen::screens(mtm).iter().next().map(|s| s.frame().size.height).unwrap_or(0.0);
    let at = CGPoint::new(r.origin.x + r.size.width / 2.0, top - r.origin.y - r.size.height / 2.0);
    let Ok(source) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else { return };
    let global = how == 2;
    println!("{{\"pressed\": \"{}\"}}", if global { "posted mouse, system-wide" } else { "posted mouse, to this process" });
    for kind in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
        if let Ok(e) = CGEvent::new_mouse_event(source.clone(), kind, at, CGMouseButton::Left) {
            if global {
                // onto this very button: the question is in front of everything
                e.post(core_graphics::event::CGEventTapLocation::HID);
            } else {
                // SAFETY: a live event, posted to this very process.
                unsafe { CGEventPostToPid(std::process::id() as i32, e.as_ptr() as *mut std::ffi::c_void) };
            }
        }
    }
}

/// `--confirm-demo`: the question with its buttons over a made-up control, for 10 s or
/// until a button is clicked. Clicks nothing itself; unlike the real one it can be captured.
/// With `by_program` it presses "Confirm" itself, as a program would: that must not count.
/// With `stopped` it is the offer to go on, as the octopus makes it.
pub fn confirm_demo(by_program: bool, stopped: bool) -> ! {
    OCTOPUS.store(stopped, Ordering::Relaxed);
    let mut pressed = 0u8;
    let t0 = Instant::now();
    let mut told = false;
    let about = Rect::new(600.0, 300.0, 720.0, 332.0);
    let note = super::Note { n: 1, text: tr!("Confirm: press “Send”?\nYou can also answer by voice: hold the key and say “yes” or “no”. Esc stops everything.").into(), question: true, confirm: true, go_on: false, put_back: false, trouble: false, about: Some(about) };
    let note = match stopped {
        true => super::Note { text: tr!("Stopped: you clicked or pressed a key.\nTo go on from here, click below or say “go on”.").into(), question: false, confirm: false, go_on: true, about: None, ..note },
        false => note,
    };
    let control = Control {
        what: Box::new(|| None),
        stop: Box::new(|| {}),
        note: Box::new(move || Some(note.clone())),
        say: Box::new(|_| {}),
        mic: None, forget: Box::new(|| {}),
        answer: Box::new(|a| {
            println!("{{\"answer\": {}}}", matches!(a, Answer::Yes | Answer::GoOn));
            std::process::exit(0)
        }),
    };
    let bar = Box::new(|| State { look: Dots::Question, level: 0.0, task: 0, text: tr!("Button check").into() });
    run_with(LEVEL, bar, control, move |_| {
        if KEYS_TAKEN.swap(false, Ordering::Relaxed) && !std::mem::replace(&mut told, true) {
            println!("{{\"keys\": true}}");
        }
        if by_program && pressed < 3 && t0.elapsed() > Duration::from_secs(2 + 2 * pressed as u64) {
            if let Some(mtm) = MainThreadMarker::new() {
                press_as_a_program(mtm, pressed);
            }
            pressed += 1;
        }
        let esc = crate::desktop::key_down_now(crate::keys::ESCAPE);
        if esc || t0.elapsed() > Duration::from_secs(10) {
            println!("{{\"answer\": {}}}", if esc { "false" } else { "null" });
            std::process::exit(0);
        }
        if stopped {
            return None;
        }
        let visual = Visual { look: super::draw::Look::Thinking, phase_t: t0.elapsed().as_secs_f32(), label: None, doing: false, opacity: 1.0 };
        Some(Shown { visual, click_age: None, dots: None, at: Some(about.center()), frame: Some((about, 1.0)), step: None })
    })
}

fn short(t: &str, most: usize) -> String {
    if t.chars().count() > most { t.chars().take(most - 1).chain(['…']).collect() } else { t.into() }
}

/// `r`, desktop points from the top left, in AppKit's, which run up from the main screen's lower edge.
pub fn on_screen(mtm: MainThreadMarker, r: Rect) -> Option<NSRect> {
    let top = NSScreen::screens(mtm).iter().next()?.frame().size.height;
    let (w, h) = (r.width().max(4.0), r.height().max(4.0));
    Some(NSRect::new(NSPoint::new(r.x0, top - r.y0 - h), NSSize::new(w, h)))
}

/// An unseen window over `r` (desktop points from the top left), for a popover to point
/// at. Clicks go through it. None when `r` is on no screen.
pub fn spot(mtm: MainThreadMarker, r: Rect) -> Option<Retained<NSWindow>> {
    let at = on_screen(mtm, r)?;
    let (w, h) = (at.size.width, at.size.height);
    let (cx, cy) = (at.origin.x + w / 2.0, at.origin.y + h / 2.0);
    let seen = NSScreen::screens(mtm).iter().any(|s| {
        let f = s.frame();
        cx >= f.origin.x && cx <= f.origin.x + f.size.width && cy >= f.origin.y && cy <= f.origin.y + f.size.height
    });
    if !seen {
        return None;
    }
    // SAFETY: plain creation of a window that Rust owns (not released when closed).
    let win = unsafe {
        let win = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), at, NSWindowStyleMask::Borderless, NSBackingStoreType::Buffered, false);
        win.setReleasedWhenClosed(false);
        win
    };
    win.setOpaque(false);
    win.setBackgroundColor(Some(&NSColor::clearColor()));
    win.setIgnoresMouseEvents(true);
    win.setLevel(LEVEL);
    win.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary);
    win.orderFrontRegardless();
    Some(win)
}

/// Back to a process without a Dock icon: opening the bundle makes macOS turn
/// the background process into a regular app, and AppKit does not notice, so
/// `setActivationPolicy` would do nothing.
fn leave_dock() {
    const CURRENT_PROCESS: ProcessSerialNumber = ProcessSerialNumber { high: 0, low: 2 };
    const TO_UI_ELEMENT: u32 = 4;
    // SAFETY: a plain call with a pointer to a constant that outlives it.
    unsafe { TransformProcessType(&CURRENT_PROCESS, TO_UI_ELEMENT) };
}

/// The window's process is an ordinary app with a Dock icon. The bundle itself
/// says it has none (`LSUIElement`), so the engine and the ear never flash one.
pub fn enter_dock() {
    const CURRENT_PROCESS: ProcessSerialNumber = ProcessSerialNumber { high: 0, low: 2 };
    const TO_FOREGROUND: u32 = 1;
    // SAFETY: as above.
    unsafe { TransformProcessType(&CURRENT_PROCESS, TO_FOREGROUND) };
}

/// Activates the app's window process, or starts it when there is none.
fn show_app_window() {
    let Some(bundle) = crate::identity::app_bundle() else { return };
    let me = std::process::id() as i32;
    if let Some(id) = NSRunningApplication::currentApplication().bundleIdentifier() {
        for a in NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).iter() {
            // the engine and the ear are accessories; only the window is a regular app
            if a.processIdentifier() != me && a.activationPolicy() == NSApplicationActivationPolicy::Regular {
                a.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
                return;
            }
        }
    }
    // -n: without it `open` would find this very process again
    match std::process::Command::new("/usr/bin/open").arg("-n").arg(&bundle).spawn() {
        Ok(mut c) => {
            std::thread::spawn(move || c.wait());
        }
        Err(e) => eprintln!("Cannot open the window: {}", e),
    }
}

/// Runs the engine's overlay on the main thread, forever. `act` is kept current
/// by the engine's events from another thread. How to stop the agent is said by the
/// ear's icon; only when there is no ear does the engine put up one of its own.
///
/// `cursor`: the agent's cursor is shown at all; `apart`: another process draws the drop, and
/// only the octopus is left to this one, which knows where it is and how long it will fly.
pub fn run(act: Arc<Mutex<Activity>>, cursor: bool, apart: bool, stop: impl Fn() + 'static) -> ! {
    let state = act.clone();
    let mut ear: Option<bool> = None;
    let what = move || {
        let b = super::banner(&state.lock().unwrap());
        if b.is_none() {
            ear = None;
            return None;
        }
        // asked once per stretch of work
        b.filter(|_| crate::engine::daemon::window().is_some() || !*ear.get_or_insert_with(crate::ear::is_running))
    };
    let mut drop = drop_of(act, move || cursor && (!apart || CHOSEN.load(Ordering::Relaxed)));
    let mut easel = super::ink::Easel::<super::ink_mac::MacPane>::default();
    let next = move |s| {
        easel.frame();
        drop(s)
    };
    run_all(LEVEL, None, Control { what: Box::new(what), stop: Box::new(stop), note: Box::new(|| None), answer: Box::new(|_| {}), say: Box::new(|_| {}), mic: None, forget: Box::new(|| {}) }, next)
}

/// What the drop shows now, by the engine's events.
fn drop_of(act: Arc<Mutex<Activity>>, mine: impl Fn() -> bool) -> impl FnMut(f32) -> Option<Shown> {
    let mut yields = super::Yields::default();
    move |_| {
        if !mine() {
            return None;
        }
        let mut a = act.lock().unwrap();
        a.tick();
        flight::set_soon(a.in_control());
        let click_age = a.last_click.map(|t| t.elapsed().as_secs_f32());
        // the way out is said where the person looks
        let esc = a.in_control() && !a.waits && a.leaves.is_none();
        let visual = super::visual(&a).filter(|_| !yields.now(&a));
        let visual = visual.map(|v| super::Visual { label: v.label.map(|l| if esc { format!("{} · {}", short(&l, 30), super::Banner::Active.text()) } else { l }), ..v });
        visual.map(|visual| Shown { visual, click_age, dots: None, at: super::away(&a), frame: super::frame(&a), step: Some(octo::Step::of(&a)) })
    }
}

/// Starts the process that draws the drop; false when it could not be started. It ends with
/// this one: its input closes.
pub fn start_cursor() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    match std::process::Command::new(exe).args(["engine", "cursor"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn() {
        Ok(mut c) => {
            std::thread::spawn(move || {
                // held open for as long as the engine lives
                let _input = c.stdin.take();
                let ended = c.wait();
                eprintln!("The cursor's process ended: {:?}", ended);
            });
            true
        }
        Err(e) => {
            eprintln!("The cursor's process did not start: {}", e);
            false
        }
    }
}

/// `engine cursor`: draws the drop after the engine's events until the engine ends.
pub fn cursor_process() -> ! {
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        std::process::exit(0);
    });
    let act = Arc::new(Mutex::new(Activity::default()));
    crate::engine::daemon::follow(act.clone());
    let nothing = Control { what: Box::new(|| None), stop: Box::new(|| {}), note: Box::new(|| None), answer: Box::new(|_| {}), say: Box::new(|_| {}), mic: None, forget: Box::new(|| {}) };
    run_all(LEVEL, None, nothing, drop_of(act, || !CHOSEN.load(Ordering::Relaxed)))
}

/// Runs the ear's overlay window at `level` on the main thread, forever; `next` says
/// what to show, given the screen's pixels per point, about 60 times a second.
/// `bar` is the icon in the menu bar, asked for a few times a second.
pub fn run_with(level: isize, bar: Box<dyn FnMut() -> State>, control: Control, next: impl FnMut(f32) -> Option<Shown>) -> ! {
    run_all(level, Some(bar), control, next)
}

/// Whether the agent is in control now, and what a click on “Esc to stop” does.
pub struct Control {
    pub what: Box<dyn FnMut() -> Option<super::Banner>>,
    pub stop: Box<dyn Fn()>,
    /// What the person should read now.
    pub note: Box<dyn FnMut() -> Option<super::Note>>,
    /// "Confirm" (true) or "Decline" was clicked.
    pub answer: Box<dyn Fn(Answer)>,
    /// A command, or an answer in words, was typed.
    pub say: Box<dyn Fn(String)>,
    /// Starts (true) or ends a recording. With it comes the face at hand (`pet`).
    pub mic: Option<Box<dyn Fn(bool)>>,
    /// Throws away what is being recorded.
    pub forget: Box<dyn Fn()>,
}

/// ⌘V and its kin reach a field through the app's Edit menu; ours is never seen.
fn edit_keys(mtm: MainThreadMarker, app: &NSApplication) {
    let (bar, edit) = (NSMenu::new(mtm), NSMenu::new(mtm));
    for (action, key) in [(sel!(undo:), "z"), (sel!(redo:), "Z"), (sel!(cut:), "x"), (sel!(copy:), "c"), (sel!(paste:), "v"), (sel!(selectAll:), "a")] {
        // SAFETY: the standard editing actions, answered by whoever has the keyboard.
        let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(key), Some(action), &NSString::from_str(key)) };
        edit.addItem(&item);
    }
    let holder = NSMenuItem::new(mtm);
    holder.setSubmenu(Some(&edit));
    bar.addItem(&holder);
    app.setMainMenu(Some(&bar));
}

fn run_all(level: isize, mut bar: Option<Box<dyn FnMut() -> State>>, mut control: Control, mut next: impl FnMut(f32) -> Option<Shown>) -> ! {
    let mtm = MainThreadMarker::new().expect("the overlay runs on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    // no Dock icon and no menu bar: a background process
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let delegate: Retained<Background> = unsafe { msg_send![Background::alloc(mtm), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate))); // kept alive: this never returns
    app.finishLaunching();
    edit_keys(mtm, &app);
    recorded_changed(&EnginePrefs::load());
    let mut recorded_at = Instant::now();
    let mut icon = bar.is_some().then(|| MenuBar::new(mtm, &delegate));
    let mut pet = control.mic.is_some().then(|| Pet::new(mtm));
    let mut bar_at: Option<Instant> = None;
    let mut heard: Option<super::menubar::State> = None;
    let mut note_at: Option<Instant> = None;
    // the program the person works in: the click on our button must not take the focus from it
    let mut keys = super::keys::Keys::default();
    let mut front: Option<Retained<NSRunningApplication>> = None;
    // the octopus, once chosen, also tells and asks: what it is about to say and since when,
    // and whether what is open waits for an answer and has got one
    let mut teller = octo::Teller::default();
    let mut to_tell: Option<(super::Note, Instant)> = None;
    let (mut told, mut taken) = (None, false);
    let mut last: Option<octo::Step> = None;
    let mut speaker = EnginePrefs::load();
    let mut aloud = crate::brain::Brain::load().speak;
    let mut ov = Overlay::new(mtm, level);
    ov.choose(&EnginePrefs::load());
    let frame = Duration::from_millis(16);
    // what the display can show while the cursor moves (120 on a ProMotion one)
    let fast = Duration::from_secs_f64(1.0 / NSScreen::mainScreen(mtm).map(|s| s.maximumFramesPerSecond()).unwrap_or(60).clamp(60, 120) as f64);
    let mut due = Instant::now();
    loop {
        objc2::rc::autoreleasepool(|_| {
            // by the clock, not «a pause after each frame»: drawing time must not slow it down
            let now = Instant::now();
            due = (due + if ov.moving() { fast } else { frame }).max(now);
            // let AppKit handle what it needs (screen changes, window server)
            let event = |wait: Option<Duration>| {
                let until = wait.map(|w| NSDate::dateWithTimeIntervalSinceNow(w.as_secs_f64()));
                unsafe { app.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, until.as_deref(), NSDefaultRunLoopMode, true) }
            };
            let mut ev = event(Some(due - now));
            let _drawn = crate::desktop::drawing();
            while let Some(e) = ev {
                app.sendEvent(&e);
                ev = event(None); // after the wait, only what is already queued
            }
            if STOP_PRESSED.swap(false, Ordering::Relaxed) {
                (control.stop)();
            }
            if let (true, Some(mic)) = (TALK_ANSWER.swap(false, Ordering::Relaxed), &control.mic) {
                mic(!icon.as_ref().is_some_and(|i| i.hears()));
            }
            if SEND_TYPED.swap(false, Ordering::Relaxed) {
                if let Some(text) = icon.as_mut().and_then(|i| i.typed()) {
                    if let Some(a) = front.take().filter(|_| app.isActive()) {
                        a.activateWithOptions(NSApplicationActivationOptions::empty());
                    }
                    taken = true;
                    (control.say)(text);
                }
            }
            if recorded_at.elapsed() > Duration::from_secs(1) {
                recorded_at = Instant::now();
                let prefs = EnginePrefs::load();
                ov.choose(&prefs);
                speaker = prefs.clone();
                aloud = crate::brain::Brain::load().speak;
                if recorded_changed(&prefs) {
                    share(&ov.window);
                    share(&ov.frame.window);
                    if let Some(f) = &ov.figure {
                        share(&f.window);
                    }
                    if let Some(i) = &icon {
                        i.share();
                    }
                    if let Some(p) = &pet {
                        p.share();
                    }
                }
            }
            let mut answered = ANSWERED.swap(0, Ordering::Relaxed);
            let asks = icon.as_ref().map(|i| i.asks()).unwrap_or_default();
            let key = keys.poll(asks);
            if let Some(i) = icon.as_mut().filter(|_| keys.given_up()) {
                i.keys_given_up();
            }
            match key {
                Some(super::keys::RETURN) if answered == 0 => answered = if asks == super::keys::Asks::GoOn { GO_ON } else { YES },
                // the pilot sees this press itself, with or without us
                Some(super::keys::ESC) => {
                    if let Some(i) = &mut icon {
                        i.close_note();
                    }
                }
                _ => {}
            }
            KEYS_TAKEN.store(keys.taken(), Ordering::Relaxed);
            if answered != 0 {
                taken = true;
                // first out of the way of the next screenshot
                if let Some(i) = &mut icon {
                    i.close_note();
                }
                if let Some(a) = front.take().filter(|_| app.isActive()) {
                    a.activateWithOptions(NSApplicationActivationOptions::empty());
                }
                (control.answer)(match answered {
                    YES => Answer::Yes,
                    GO_ON => Answer::GoOn,
                    PUT_BACK => Answer::PutBack,
                    _ => Answer::No,
                });
            }
            let now = (control.what)();
            if bar.is_none() {
                // the engine's own icon: there only while there is something to stop
                if now.is_some() && icon.is_none() {
                    icon = Some(MenuBar::new(mtm, &delegate));
                } else if let Some(i) = icon.take_if(|_| now.is_none()) {
                    i.remove();
                }
            }
            if let Some(i) = &mut icon {
                i.control(mtm, now, || {
                        // the octopus has no words, so the icon says how to stop
                        let p = EnginePrefs::load();
                        bar.is_some() && p.overlay && p.cursor == CursorLook::Usual
                    });
                if note_at.is_none_or(|t| t.elapsed() > Duration::from_millis(300)) {
                    note_at = Some(Instant::now());
                    let n = (control.note)();
                    // the plate, where it lives on the screen, has its own face
                    let octopus = bar.is_some() && ov.octopus && speaker.overlay && !speaker.face_stays();
                    match n {
                        Some(n) if octopus && !i.knows(&n) => {
                            if to_tell.as_ref().is_none_or(|(x, _)| *x != n) {
                                to_tell = Some((n, Instant::now()));
                            }
                        }
                        n => {
                            to_tell = None;
                            taken |= n.as_ref().is_none_or(|n| !i.knows(n));
                            i.note(mtm, n, pet.as_ref().map(|p| p.place(mtm)), None);
                        }
                    }
                }
                // first it is there, then it speaks; if it does not come, the face does
                let seat = ov.figure.as_ref().and_then(|f| f.settled());
                if let Some((n, _)) = to_tell.take_if(|(n, t)| seat.is_some() && (n.about.is_none() || t.elapsed() > Duration::from_millis(100)) || t.elapsed() > Duration::from_millis(1200)) {
                    let by = seat.map(|r| (r, n.about.is_some_and(|a| r.center().1 < a.center().1)));
                    i.note(mtm, Some(n), pet.as_ref().map(|p| p.place(mtm)), by);
                    taken = false;
                }
                let open = i.told().map(|n| (n.go_on, n.question));
                if let (Some((go_on, question)), None) = (told, open) {
                    if (go_on || question) && (taken || go_on) {
                        teller.closed(taken);
                    }
                }
                if open.is_some() || told.is_some() {
                    taken = false;
                }
                told = open;
                if let Some(p) = &mut pet {
                    // an answer is read: the person begins the next command
                    if hand::OPEN.load(Ordering::Relaxed) && i.speaks() && !i.questions() {
                        i.close_note();
                    }
                    p.covered(i.speaks());
                    tells::BUBBLE.store(i.speaks(), Ordering::Relaxed);
                }
                {
                    if i.has_buttons() {
                        let me = std::process::id() as i32;
                        let before = front.take();
                        front = NSWorkspace::sharedWorkspace().frontmostApplication().filter(|a| a.processIdentifier() != me).or(before);
                    }
                }
            }
            if let (Some(i), Some(b)) = (&mut icon, &mut bar) {
                // the voice moves the dots, so it is asked about more often
                let hears = i.hears() || hand::VOICE.load(Ordering::Relaxed);
                if bar_at.is_none_or(|t| t.elapsed() > if hears { super::menubar::STEP } else { Duration::from_millis(300) }) {
                    bar_at = Some(Instant::now());
                    let s = b();
                    // during the work the icon says how to stop it, and the face still hears
                    if now.is_none() {
                        i.show(mtm, s);
                    } else {
                        heard = Some(s);
                    }
                }
                i.tell(mtm);
            }
            if let (Some(p), Some(i), true) = (&mut pet, &mut icon, hand::calling()) {
                p.came_from(i.take_from());
            }
            if let (Some(p), Some(s)) = (&mut pet, if now.is_none() { icon.as_ref().and_then(|i| i.state()) } else { heard.as_ref() }) {
                let now = pet::Now { look: s.look, level: s.level, text: &s.text };
                match p.tell(mtm, now) {
                    Some(Wish::Say(text)) => (control.say)(text),
                    Some(Wish::Mic(on)) => {
                        if let Some(mic) = &control.mic {
                            mic(on);
                        }
                    }
                    Some(Wish::Forget) => (control.forget)(),
                    Some(Wish::Stop) => (control.stop)(),
                    None => {}
                }
            }
            if let Some(i) = &mut icon {
                i.animate(mtm);
            }
            let mut shown = next(ov.scale());
            // the voice is shown in one place: in the face if it is there, else here
            if ov.octopus && bar.is_some() {
                let open = to_tell.as_ref().map(|(n, _)| n).or(icon.as_ref().and_then(|i| i.told()));
                let work = hand::work();
                let free = speaker.overlay && !speaker.face_stays() && !hand::HERE.load(Ordering::Relaxed);
                let talks = teller.talks(open, open.is_some() && aloud);
                let step = teller.step(open, talks, &work).filter(|_| free);
                let still = |step| Shown { visual: Visual { look: Look::Idle, phase_t: 0.0, label: None, doing: false, opacity: 1.0 }, click_age: None, dots: None, at: None, frame: None, step: Some(step) };
                shown = match (shown, step) {
                    // the same one hears, and says what it hears
                    (Some(f), Some(s)) => f.step.map(|h| Shown { visual: f.visual, ..still(octo::Teller::hears(s, h)) }),
                    (None, Some(s)) => Some(still(s)),
                    // it fades, unless the one at work has taken its place
                    (None, None) if !work.busy && ov.figure.as_ref().is_some_and(|f| f.seat().is_some()) => last.map(|s| still(octo::Step { called: false, ..s })),
                    (f, _) => f,
                };
                last = shown.as_ref().and_then(|f| f.step).or(last);
            }
            match shown {
                Some(f) => ov.show(mtm, f),
                None => ov.hide(),
            }
            // now, not in the wait for the next frame: the picture is whole before the windows
            // may be asked for. AppKit draws its own when the loop is about to rest
            objc2_quartz_core::CATransaction::flush();
            if let Some(e) = event(Some(Duration::from_micros(500))) {
                app.sendEvent(&e);
            }
        });
    }
}
