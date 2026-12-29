//! Figaro at hand over every program: a small field with a microphone by the edge of the screen:
//! above, in the middle, unless it is put elsewhere. A click on it,
//! or ⌥⇧Space, opens the line, which has the keyboard and grows with what is typed. While it
//! hears or works, a word or two and a stop button are in the small field. It listens only when
//! it is asked to. It moves to the screen the pointer is on, and can be dragged anywhere; near the corners,
//! the sides and the middle above it sticks to its place.
//! The window never makes our process the active one, so the program in front stays in front.
//! The key and the cursor do without it, so unless the person keeps it on the screen it is a
//! guest there: called to be typed to, it flies out of the icon in the menu bar, or out of the
//! panel under it, and goes back when the command is sent. Dropped on the icon it moves in,
//! pulled out of the panel it stays on the screen.
//! While it lives on the screen all talk goes through it: it listens, thinks and tells the
//! end. While the agent works it says what the task is and has a button to stop it; the agent's
//! own clicks go through it. It is out of sight while the octopus is that cursor, and while a bubble
//! with a question or an answer (`menubar::note_view`) is open.

use super::dots::Dots;
use super::hand::{self, go, plate_at, Area, Call, Far, Form, Home, Rests, Wish, AWAY, BARS, CROSS, DOT, DRAFT, GUEST, HERE, HIGH, KNOB, MARGIN, OPEN, PAD as SIDE, READ_TALL, READ_WIDE, REAR, SHORT, TALL, TOLD, Reading, Turn, VOICE, WIDE, WORDS, Work};
use super::menubar::{AnswerButton, STEP};
use super::tells::{self, Said};
use super::{keys, mac};
use crate::engine::Rect;
use crate::tr;
use core_graphics::geometry::{CGPoint, CGRect, CGSize};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, Sel};
use objc2::{define_class, msg_send, sel, ClassType, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSApplicationActivationOptions, NSAppearance, NSAppearanceCustomization, NSBackingStoreType, NSButton, NSCellImagePosition, NSColor, NSEvent, NSEventModifierFlags, NSFocusRingType, NSFont, NSFontWeightMedium, NSFontWeightSemibold, NSImage,
    NSImageSymbolConfiguration, NSImageView, NSLineBreakMode, NSPanel, NSRunningApplication, NSScreen, NSScrollView, NSTextField, NSTextInputClient, NSTextView, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindowCollectionBehavior, NSWindowStyleMask,
    NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

/// What was pressed, for `tell`.
static PRESSED: AtomicU8 = AtomicU8::new(0);
const SEND: u8 = 1;
const FOLD: u8 = 2;
const TALK: u8 = 3;
const HUSH: u8 = 4;
const STOP: u8 = 5;
/// How wide the bar beside a long text is.
const SLIDE: f64 = 4.0;
/// The mouse went down on the plate.
static GRABBED: AtomicBool = AtomicBool::new(false);

/// What goes on, as the icon in the menu bar knows it.
pub struct Now<'a> {
    pub look: Dots,
    pub level: f32,
    pub text: &'a str,
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

define_class!(
    /// Takes the keyboard only while the line is unfolded.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "FigaroPetPanel"]
    struct PetPanel;

    impl PetPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            OPEN.load(Ordering::Relaxed)
        }
    }
);

define_class!(
    /// The whole of it: everything but the line and the buttons is for clicking and dragging.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "FigaroPetView"]
    struct PetView;

    impl PetView {
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, at: NSPoint) -> Option<Retained<NSView>> {
            // SAFETY: the superclass's own method.
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: at] };
            hit.map(|v| if v.isKindOfClass(NSButton::class()) || v.isKindOfClass(NSTextView::class()) { v } else { self.retained() })
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&AnyObject>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            GRABBED.store(true, Ordering::Relaxed);
        }

        #[unsafe(method(send:))]
        fn send(&self, _sender: Option<&AnyObject>) {
            PRESSED.store(SEND, Ordering::Relaxed);
        }

        #[unsafe(method(fold:))]
        fn fold(&self, _sender: Option<&AnyObject>) {
            PRESSED.store(FOLD, Ordering::Relaxed);
        }

        #[unsafe(method(talk:))]
        fn talk(&self, _sender: Option<&AnyObject>) {
            PRESSED.store(TALK, Ordering::Relaxed);
        }

        #[unsafe(method(halt:))]
        fn halt(&self, _sender: Option<&AnyObject>) {
            PRESSED.store(STOP, Ordering::Relaxed);
        }

        #[unsafe(method(hush:))]
        fn hush(&self, _sender: Option<&AnyObject>) {
            PRESSED.store(HUSH, Ordering::Relaxed);
        }
    }
);

impl PetView {
    fn retained(&self) -> Retained<NSView> {
        use objc2::Message;
        (**self).retain()
    }
}

define_class!(
    /// The line. Return sends, Shift or Option with it begins a new line, Esc folds it up.
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[name = "FigaroPetLine"]
    struct Line;

    impl Line {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&AnyObject>) -> bool {
            true
        }

        #[unsafe(method(doCommandBySelector:))]
        fn command(&self, what: Sel) {
            if what == sel!(insertNewline:) && !NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Shift) {
                PRESSED.store(SEND, Ordering::Relaxed);
            } else if what == sel!(cancelOperation:) {
                PRESSED.store(FOLD, Ordering::Relaxed);
            } else {
                // SAFETY: the superclass's own method.
                unsafe { msg_send![super(self), doCommandBySelector: what] }
            }
        }

        /// The text alone, whatever it looked like where it was copied.
        #[unsafe(method(paste:))]
        fn paste(&self, sender: Option<&AnyObject>) {
            // SAFETY: a standard action of every text view.
            unsafe { msg_send![self, pasteAsPlainText: sender] }
        }
    }
);

fn within(r: NSRect, p: NSPoint) -> bool {
    (r.origin.x..r.origin.x + r.size.width).contains(&p.x) && (r.origin.y..r.origin.y + r.size.height).contains(&p.y)
}

fn parts(c: u32) -> [f64; 3] {
    [16, 8, 0].map(|by| (c >> by & 0xff) as f64 / 255.0)
}

fn color(c: u32, alpha: f64) -> Retained<NSColor> {
    let [r, g, b] = parts(c);
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, alpha)
}

/// How loud it is, in four bars at the moment `t`; None: the words are being recognized.
fn bars(level: Option<f64>, t: f64, ink: u32) -> Option<Retained<NSImage>> {
    mac::picture(NSSize::new(BARS.0, BARS.1), |ctx| {
        let [r, g, b] = parts(ink);
        ctx.set_rgb_fill_color(r, g, b, 1.0);
        for k in 0..4 {
            let (w, h) = (2.6, level.map_or_else(|| hand::wave(k, t), |l| hand::bar(k, l, t)));
            let at = CGRect::new(&CGPoint::new(k as f64 * 4.7, (BARS.1 - h) / 2.0), &CGSize::new(w, h));
            // two circles and what is between them
            let dot = |y: f64| CGRect::new(&CGPoint::new(at.origin.x, y), &CGSize::new(w, w));
            ctx.fill_ellipse_in_rect(dot(at.origin.y));
            ctx.fill_ellipse_in_rect(dot(at.origin.y + h - w));
            ctx.fill_rect(CGRect::new(&CGPoint::new(at.origin.x, at.origin.y + w / 2.0), &CGSize::new(w, h - w)));
        }
    })
}

/// A round button with a symbol.
fn knob(mtm: MainThreadMarker, root: &PetView, (symbol, size): (&str, f64), side: f64, says: &str, action: Sel) -> Retained<AnswerButton> {
    // SAFETY: plain `init` of a view, and the selectors are the view's own methods.
    let b: Retained<AnswerButton> = unsafe { msg_send![AnswerButton::alloc(mtm), init] };
    b.setBordered(false);
    b.setFocusRingType(NSFocusRingType::None);
    b.setImagePosition(NSCellImagePosition::ImageOnly);
    let how = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, unsafe { NSFontWeightSemibold });
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(symbol), None);
    b.setImage(image.and_then(|i| i.imageWithSymbolConfiguration(&how)).as_deref());
    b.setWantsLayer(true);
    resize(&b, side);
    b.setAccessibilityLabel(Some(&NSString::from_str(says)));
    b.setToolTip(Some(&NSString::from_str(says)));
    unsafe {
        b.setTarget(Some(root));
        b.setAction(Some(action));
    }
    root.addSubview(&b);
    b
}

fn resize(b: &AnswerButton, side: f64) {
    b.setFrameSize(NSSize::new(side, side));
    if let Some(l) = b.layer() {
        l.setCornerRadius(side / 2.0);
    }
}

/// The system is dark now.
fn dark(mtm: MainThreadMarker) -> bool {
    NSApplication::sharedApplication(mtm).effectiveAppearance().name().to_string().contains("Dark")
}

/// How far the shadow of the plate goes.
const SOFT: usize = 11;

pub struct Pet {
    window: Retained<PetPanel>,
    root: Retained<PetView>,
    /// Round the line that has the keyboard.
    ring: Retained<NSView>,
    /// The shadow of the plate, ring after ring. The system's own would keep the outline of the
    /// octopus as it was when the window last changed.
    soft: Vec<Retained<NSView>>,
    glass: Retained<NSVisualEffectView>,
    shade: Retained<NSView>,
    scroll: Retained<NSScrollView>,
    line: Retained<Line>,
    hint: Retained<NSTextField>,
    words: Retained<NSTextField>,
    /// The words of the running phrase, as they are recognized, and the frame they do not leave.
    live: Retained<NSTextField>,
    clip: Retained<NSView>,
    /// Never seen: how wide the text is on one row.
    ruler: Retained<NSTextField>,
    bars: Retained<NSImageView>,
    /// Beside a text longer than its place.
    slide: Retained<NSView>,
    mic: Retained<AnswerButton>,
    send: Retained<AnswerButton>,
    stop: Retained<AnswerButton>,
    /// Stops the agent.
    halt: Retained<AnswerButton>,
    cross: Retained<AnswerButton>,
    dark: bool,
    /// The text of the line: how wide on one row, and whether it takes many.
    row: (f64, bool),
    /// It lives on the screen, by the settings, and when they were read.
    stays: bool,
    read: Option<Instant>,
    /// It is on the screen now, or on its way there or back.
    on: bool,
    home: Home,
    /// It was called and is not folded up yet.
    guest: bool,
    /// A bubble with words is open.
    covered: bool,
    /// Who had the keyboard before our panel took it.
    from: Option<Retained<NSRunningApplication>>,
    /// How far it is on its way into the icon or the panel, 0..1, and the door there.
    tucked: f64,
    door: (f64, f64),
    /// The part of the screen it may be on, and since when the pointer is on another one.
    area: Area,
    looked: Option<Instant>,
    other: Option<Instant>,
    /// The middle of its nearer end: where it is, and its place at home.
    at: (f64, f64),
    base: (f64, f64),
    /// How far out of sight it is, 0..1.
    gone: f64,
    /// The pointer is on it, 0..1.
    warm: f64,
    /// Which edges are near: the plate unfolds away from them.
    side: Far,
    /// Held by the mouse: from its middle to the pointer, where the pointer was, and whether it
    /// has moved.
    held: Option<((f64, f64), NSPoint, bool)>,
    /// How fast the hand moves it, points a second.
    speed: (f64, f64),
    /// Since when the pointer is on it.
    touched: Option<Instant>,
    rests: Rests,
    /// Nothing goes on: the small field says what it is for.
    idle: bool,
    /// It is on the screen by the settings and was not closed.
    lives: bool,
    /// A command has just been sent: the plate waits for the work to begin.
    sent: Option<Instant>,
    form: Form,
    /// How the last look and the last words began.
    look: (Dots, Instant),
    text: (String, Instant),
    /// What the ear has to say, and whether that is trouble.
    reading: Reading,
    turn: Turn,
    level: f64,
    born: Instant,
    ticked: Instant,
    faced: Option<Instant>,
    /// The agent's cursor is shown.
    cursor: bool,
    /// It is an octopus.
    twin: bool,
    /// Since when that octopus is no longer at work; the plate is out of sight until it has left.
    aside: Option<Instant>,
    /// The line has the keyboard, 0..1.
    focus: f64,
    /// Where the pointer was seen last, and when it moved.
    pointer: (NSPoint, Instant),
    opened: Instant,
}

impl Pet {
    pub fn new(mtm: MainThreadMarker) -> Pet {
        let size = NSSize::new(HIGH + 2.0 * MARGIN, HIGH + 2.0 * MARGIN);
        // SAFETY: plain creation of a window that Rust owns (not released when closed).
        let window: Retained<PetPanel> = unsafe {
            let w: Retained<PetPanel> = msg_send![PetPanel::alloc(mtm), initWithContentRect: NSRect::new(NSPoint::new(0.0, 0.0), size), styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel, backing: NSBackingStoreType::Buffered, defer: false];
            w.setReleasedWhenClosed(false);
            w
        };
        window.setHidesOnDeactivate(false);
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setLevel(mac::LEVEL);
        window.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::Stationary | NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::IgnoresCycle);
        mac::share(&window);

        // SAFETY: plain `init` of a view.
        let root: Retained<PetView> = unsafe { msg_send![PetView::alloc(mtm), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), size)] };
        root.setWantsLayer(true);
        window.setContentView(Some(&root));

        let nothing = rect(0.0, 0.0, HIGH, HIGH);
        let glass = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), nothing);
        glass.setMaterial(NSVisualEffectMaterial::HUDWindow);
        glass.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        glass.setState(NSVisualEffectState::Active);
        glass.setWantsLayer(true);
        let shade = NSView::initWithFrame(NSView::alloc(mtm), nothing);
        shade.setWantsLayer(true);
        if let Some(l) = shade.layer() {
            l.setMasksToBounds(true);
        }
        let soft = (0..SOFT).map(|k| {
            let v = NSView::initWithFrame(NSView::alloc(mtm), nothing);
            v.setWantsLayer(true);
            if let Some(l) = v.layer() {
                l.setBorderWidth(1.0);
                let far = 1.0 - k as f64 / SOFT as f64;
                l.setBorderColor(Some(&color(0, 0.16 * far * far).CGColor()));
            }
            root.addSubview(&v);
            v
        }).collect();
        let ring = NSView::initWithFrame(NSView::alloc(mtm), nothing);
        ring.setWantsLayer(true);
        for v in [&*ring, &**glass, &shade] {
            if let Some(l) = v.layer() {
                l.setMasksToBounds(true);
            }
            root.addSubview(v);
        }

        let font = NSFont::systemFontOfSize(14.0);
        let label = |says: &str| {
            let l = NSTextField::labelWithString(&NSString::from_str(says), mtm);
            l.setFont(Some(&font));
            l.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            root.addSubview(&l);
            l
        };
        let hint = label(tr!("Talk or type"));
        let words = label("");
        let ruler = label("");
        let live = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        live.setSelectable(false);
        live.setFont(Some(&font));
        let clip = NSView::initWithFrame(NSView::alloc(mtm), nothing);
        clip.setWantsLayer(true);
        if let Some(l) = clip.layer() {
            l.setMasksToBounds(true);
        }
        clip.addSubview(&live);
        clip.setHidden(true);
        root.addSubview(&clip);
        ruler.setHidden(true);
        words.setFont(Some(&NSFont::systemFontOfSize_weight(14.0, unsafe { NSFontWeightMedium })));
        if let Some(c) = words.cell() {
            c.setTruncatesLastVisibleLine(true);
        }

        // SAFETY: plain `init` of a view.
        let line: Retained<Line> = unsafe { msg_send![Line::alloc(mtm), initWithFrame: rect(0.0, 0.0, WIDE, 20.0)] };
        line.setRichText(false);
        line.setDrawsBackground(false);
        line.setFont(Some(&font));
        line.setAllowsUndo(true);
        line.setTextContainerInset(NSSize::new(0.0, 0.0));
        line.setVerticallyResizable(true);
        line.setHorizontallyResizable(false);
        line.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
        line.setAutomaticQuoteSubstitutionEnabled(false);
        line.setAutomaticDashSubstitutionEnabled(false);
        line.setAccessibilityLabel(Some(&NSString::from_str(tr!("What to do"))));
        // SAFETY: the container is the view's own.
        if let Some(c) = unsafe { line.textContainer() } {
            c.setWidthTracksTextView(true);
            c.setLineFragmentPadding(0.0);
        }
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), nothing);
        scroll.setDrawsBackground(false);
        // the system's bar is as wide as a finger with a mouse at hand: ours is `slide`
        scroll.setHasVerticalScroller(false);
        scroll.setDocumentView(Some(&line));
        root.addSubview(&scroll);

        let bars = NSImageView::initWithFrame(NSImageView::alloc(mtm), rect(0.0, 0.0, BARS.0, BARS.1));
        bars.setAccessibilityElement(false);
        root.addSubview(&bars);
        let slide = NSView::initWithFrame(NSView::alloc(mtm), nothing);
        slide.setWantsLayer(true);
        if let Some(l) = slide.layer() {
            l.setCornerRadius(SLIDE / 2.0);
        }
        slide.setHidden(true);
        root.addSubview(&slide);

        let mic = knob(mtm, &root, ("mic", 13.0), KNOB, tr!("Speak"), sel!(talk:));
        let send = knob(mtm, &root, ("arrow.up", 12.0), KNOB, tr!("Send  ↩"), sel!(send:));
        let stop = knob(mtm, &root, ("stop.fill", 9.0), KNOB, tr!("That is all, carry it out"), sel!(hush:));
        let halt = knob(mtm, &root, ("stop.fill", 9.0), KNOB, tr!("Stop (Esc)"), sel!(halt:));
        let cross = knob(mtm, &root, ("xmark", 9.0), CROSS, tr!("Close"), sel!(fold:));

        let now = Instant::now();
        let area = screen_of(mtm, NSEvent::mouseLocation()).unwrap_or(Area { x: 0.0, y: 0.0, w: 1440.0, h: 900.0 });
        let home = Home::load();
        let mut pet = Pet {
            window, root, ring, soft, glass, shade, scroll, line, hint, words, live, clip, ruler, bars, slide, mic, send, stop, halt, cross,
            dark: dark(mtm),
            row: (0.0, false),
            stays: false,
            read: None,
            on: false,
            home,
            guest: false,
            covered: false,
            from: None,
            tucked: 1.0,
            door: home.middle(area),
            area,
            looked: None,
            other: None,
            at: home.middle(area),
            base: home.middle(area),
            gone: 0.0,
            warm: 0.0,
            side: hand::sides(home.middle(area), area),
            held: None,
            speed: (0.0, 0.0),
            touched: None,
            rests: Rests::default(),
            idle: false,
            lives: false,
            sent: None,
            form: Form::rest(0.0),
            look: (Dots::Ready, now),
            text: (String::new(), now),
            reading: Reading::default(),
            turn: Turn::default(),
            level: 0.0,
            born: now,
            ticked: now,
            faced: None,
            cursor: false,
            twin: false,
            aside: None,
            focus: 0.0,
            pointer: (NSEvent::mouseLocation(), now),
            opened: now,
        };
        pet.paint();
        pet.lay_out();
        pet
    }

    /// Gives everything its colours, as the system has them now.
    fn paint(&self) {
        let t = hand::tint(self.dark);
        let name = if self.dark { "NSAppearanceNameDarkAqua" } else { "NSAppearanceNameAqua" };
        self.window.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(name)).as_deref());
        if let Some(l) = self.shade.layer() {
            l.setBackgroundColor(Some(&color(t.paper, t.glass).CGColor()));
        }
        let ink = color(t.ink, 1.0);
        let faint = color(t.ink, 0.6);
        self.hint.setTextColor(Some(&faint));
        self.words.setTextColor(Some(if self.idle { &faint } else { &ink }));
        self.live.setTextColor(Some(&ink));
        self.line.setTextColor(Some(&ink));
        self.line.setInsertionPointColor(Some(&super::panel::orange()));
        if let Some(l) = self.slide.layer() {
            l.setBackgroundColor(Some(&color(t.ink, 0.35).CGColor()));
        }
        let (none, white, paper) = (color(t.paper, 0.0), color(0xffffff, 1.0), color(t.paper, 1.0));
        for (b, behind, front) in [(&self.mic, &none, &ink), (&self.send, &super::panel::orange(), &white), (&self.stop, &ink, &paper), (&self.halt, &ink, &paper), (&self.cross, &color(t.quiet, 1.0), &ink)] {
            b.setContentTintColor(Some(front));
            if let Some(l) = b.layer() {
                l.setBackgroundColor(Some(&behind.CGColor()));
            }
        }
    }

    fn text(&self) -> String {
        self.line.string().to_string()
    }

    /// How tall the line's text is.
    fn tall(&self) -> f64 {
        // SAFETY: the view's own parts, on the main thread.
        let used = unsafe {
            match (self.line.layoutManager(), self.line.textContainer()) {
                (Some(m), Some(c)) => {
                    m.ensureLayoutForTextContainer(&c);
                    m.usedRectForTextContainer(&c).size.height
                }
                _ => 0.0,
            }
        };
        used.clamp(18.0, TALL).ceil()
    }

    /// The setting about recordings has changed.
    pub fn share(&self) {
        mac::share(&self.window);
    }

    fn unfold(&mut self) {
        if !OPEN.swap(true, Ordering::Relaxed) {
            self.opened = Instant::now();
        }
        self.window.makeKeyAndOrderFront(None);
        self.window.makeFirstResponder(Some(&self.line));
    }

    /// The keyboard goes back to the program in front: it was never made inactive.
    fn fold(&mut self) {
        if OPEN.swap(false, Ordering::Relaxed) {
            self.window.orderOut(None);
            self.window.orderFrontRegardless();
            self.give_back();
        }
    }

    /// The panel made our process the active one: this is the one it came from.
    pub fn came_from(&mut self, app: Option<Retained<NSRunningApplication>>) {
        self.from = app;
    }

    fn give_back(&mut self) {
        let active = NSApplication::sharedApplication(self.window.mtm()).isActive();
        if let Some(a) = self.from.take().filter(|_| active) {
            a.activateWithOptions(NSApplicationActivationOptions::empty());
        }
    }

    /// A bubble with words is open: they are told there, and not here as well.
    pub fn covered(&mut self, covered: bool) {
        self.covered = covered;
    }

    /// Where the words to the person come out: at the plate, if it is on the screen, else where
    /// the agent's cursor or the pointer is. Desktop points from the top left.
    pub fn place(&self, mtm: MainThreadMarker) -> Rect {
        let top = NSScreen::screens(mtm).iter().next().map_or(0.0, |s| s.frame().size.height);
        if self.stays {
            let (w, h) = Form::pill(SHORT, true).size();
            let (x, y) = plate_at(self.base, (w, h), self.side, self.area);
            return Rect::new(x, top - y - h, x + w, top - y);
        }
        let (x, y) = hand::work().at.unwrap_or_else(|| {
            let p = NSEvent::mouseLocation();
            (p.x, top - p.y)
        });
        Rect::new(x - 8.0, y - 8.0, x + 8.0, y + 8.0)
    }

    /// Reads the settings now and then.
    fn look_up(&mut self) {
        if self.read.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        if self.read.replace(Instant::now()).is_none() {
            keys::summon_by_keys(true);
        }
        let dark = dark(self.window.mtm());
        if self.dark != dark {
            self.dark = dark;
            self.paint();
        }
        let prefs = crate::engine::prefs::EnginePrefs::load();
        self.stays = prefs.face_stays();
        self.cursor = prefs.overlay;
        self.twin = prefs.overlay && prefs.cursor == crate::engine::prefs::CursorLook::Octopus && super::octo::drawable();
        if self.held.is_none() {
            // it may have been sent elsewhere from the settings
            self.home = Home::load();
        }
    }

    /// Whether it lives on the screen from now on.
    fn stay(&mut self, stays: bool) {
        if self.stays != stays {
            self.stays = stays;
            let mut prefs = crate::engine::prefs::EnginePrefs::load();
            prefs.face = Some(stays);
            if let Err(e) = prefs.save() {
                eprintln!("pet: {}", e);
            }
        }
    }

    /// Where it is between its place and its den, and how solid it is.
    fn way(&self) -> ((f64, f64), f64) {
        let (p, s) = hand::on_the_way(self.base, self.door, self.tucked);
        (p, s * (1.0 - self.gone))
    }

    /// The part of the screen it may be on: on its way into the menu bar that too.
    fn room(&self) -> Area {
        Area { h: self.area.h + 60.0 * self.tucked, ..self.area }
    }

    /// One turn of the main loop.
    pub fn tell(&mut self, mtm: MainThreadMarker, now: Now) -> Option<Wish> {
        self.look_up();
        let call = hand::called();
        let keyed = keys::summoned();
        if call.is_some() || keyed {
            self.guest = true;
        }
        let covered = self.covered && !OPEN.load(Ordering::Relaxed);
        GUEST.store(self.guest, Ordering::Relaxed);
        self.lives = hand::lives(self.stays);
        HERE.store((self.lives || self.guest) && !covered, Ordering::Relaxed);
        let on = self.lives || self.guest || self.tucked < 1.0;
        if on != self.on {
            self.on = on;
            self.ticked = Instant::now();
            if on {
                self.window.setAlphaValue(0.0);
                self.window.orderFrontRegardless();
            } else {
                self.window.orderOut(None);
            }
        }
        if !on {
            self.gone = 0.0;
            return None;
        }
        let dt = self.ticked.elapsed().as_secs_f64().min(0.1);
        self.ticked = Instant::now();
        let work = hand::work();
        let voice = VOICE.load(Ordering::Relaxed) || now.look == Dots::Listening;
        // a question is for the person to answer, here as well: the agent touches nothing then
        let works = work.busy && !work.asks;
        let look = hand::look(now.look, voice, matches!(tells::now(&work, ""), Some(Said::Missed(_))), &work);
        if self.look.0 != look {
            self.look = (look, Instant::now());
        }
        if self.text.0 != now.text {
            self.text = (now.text.to_string(), Instant::now());
        }
        let by_button = self.turn.by_button(voice);
        let hears = now.look == Dots::Listening;
        let wanted = hears || voice || work.asks || self.held.is_some() || OPEN.load(Ordering::Relaxed);
        let away = hand::away_at_work(self.twin, &work);
        let out = hand::steps_aside(&mut self.aside, away, wanted) || covered;
        let before = self.text();
        if let Some(said) = hand::said(&before) {
            let end = NSRange::new(before.encode_utf16().count(), 0);
            // SAFETY: the range is the end of the text.
            unsafe { self.line.insertText_replacementRange(&NSString::from_str(&said), end) };
        }

        let mut wish = None;
        match call {
            Some(Call::Line(typed)) if !works => {
                // under the icon, where the panel was
                let d = hand::den().icon;
                let p = NSPoint::new(d.0 + d.2 / 2.0, d.1);
                self.area = screen_of(mtm, p).unwrap_or(self.area);
                self.unfold();
                if !typed.is_empty() {
                    let end = NSRange::new(self.text().encode_utf16().count(), 0);
                    // SAFETY: the range is the end of the text.
                    unsafe { self.line.insertText_replacementRange(&NSString::from_str(&typed), end) };
                }
            }
            Some(Call::Held) => {
                let p = NSEvent::mouseLocation();
                self.area = screen_of(mtm, p).unwrap_or(self.area);
                (self.tucked, self.base) = (0.0, (p.x, p.y));
                self.held = Some(((0.0, 0.0), p, true));
            }
            _ => {}
        }
        if keyed && !works {
            if OPEN.load(Ordering::Relaxed) {
                self.fold();
            } else {
                let p = NSEvent::mouseLocation();
                self.area = screen_of(mtm, p).unwrap_or(self.area);
                self.unfold();
                // ⌥ alone began to record before the rest of the keys came. A phrase already
                // being recognized is the person's, and it goes on
                if hand::RECORDING.load(Ordering::Relaxed) {
                    wish = Some(Wish::Forget);
                }
            }
        }
        match PRESSED.swap(0, Ordering::Relaxed) {
            // the command is still being said: Return ends that, and the next one sends it whole
            SEND if hears => wish = Some(Wish::Mic(false)),
            SEND if tells::ear().recognizes => {}
            SEND => {
                let text = self.text().trim().to_string();
                if !text.is_empty() {
                    self.line.setString(&NSString::from_str(""));
                    self.fold();
                    self.sent = Some(Instant::now());
                    wish = Some(Wish::Say(text));
                }
            }
            FOLD => {
                let open = OPEN.load(Ordering::Relaxed);
                self.fold();
                if hears {
                    // closed in the middle of a phrase: it is not to be carried out
                    wish = Some(Wish::Forget);
                } else if !open {
                    hand::SHUT.store(true, Ordering::Relaxed);
                    self.guest = false;
                }
            }
            TALK => {
                // with nothing typed it is a command of its own: the pill is enough
                if self.text().trim().is_empty() {
                    self.fold();
                }
                self.turn.press();
                wish = Some(Wish::Mic(true));
            }
            HUSH => wish = Some(Wish::Mic(false)),
            STOP => wish = Some(Wish::Stop),
            _ => {}
        }
        // the agent may type and click now: none of that is for the line
        if works {
            self.fold();
        }
        // the waves and the shadow are not it: clicks there are for the program behind
        let p = NSEvent::mouseLocation();
        let over = self.over(p);
        self.touched = if over { self.touched.or(Some(Instant::now())) } else { None };
        // while the agent works a press may be its own: the person's hand rests on it first
        let top = NSScreen::screens(mtm).iter().next().map_or(0.0, |s| s.frame().size.height);
        let rests = self.rests.now((p.x, p.y), over, work.at.map(|(x, y)| (x, top - y)));
        let through = self.gone > 0.0 || self.tucked > 0.5 || !(self.held.is_some() || (over && (!works || rests)));
        if self.window.ignoresMouseEvents() != through {
            self.window.setIgnoresMouseEvents(through);
        }
        self.warm = go(self.warm, if through { 0.0 } else { 1.0 }, 1.0 - (-dt * 14.0).exp(), 0.02);
        let was = self.at;
        self.drag(through, works, dt);
        let empty = self.text().trim().is_empty();
        let open = OPEN.load(Ordering::Relaxed);
        DRAFT.store(!empty, Ordering::Relaxed);
        // a click elsewhere: what is typed stays in sight, an empty line has no use
        if open && empty && !self.window.isKeyWindow() && self.opened.elapsed() > Duration::from_millis(300) {
            self.fold();
        }
        // up quickly but not at a bound, down slowly
        let loud = now.level as f64;
        self.level = if loud > self.level { self.level + (loud - self.level) * (1.0 - (-dt * 30.0).exp()) } else { loud.max(self.level * 0.9) };
        // what it was called for is over, the work too
        let goes = !hand::told_by_cursor(self.stays, self.cursor, &work) && (work.busy || work.end.is_some() || self.sent.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) || (self.sent.is_some() && matches!(now.look, Dots::Thinking | Dots::Working | Dots::Question)));
        if !goes {
            self.sent = None;
        }
        if self.guest && !goes && !OPEN.load(Ordering::Relaxed) && !voice && !by_button && wish.is_none() && self.held.is_none() && !self.turn.pending() && !self.reading.holds() {
            self.guest = false;
        }
        self.settle(mtm, &work, (open, hears), out, dt, was);
        self.enliven(hears);
        wish
    }

    /// Whether `p` is on the plate, or on the cross at the plate's corner.
    fn over(&self, p: NSPoint) -> bool {
        let (x, y) = plate_at(self.at, self.form.size(), self.side, self.room());
        let out = if OPEN.load(Ordering::Relaxed) { 5.0 } else { 0.0 };
        within(rect(x - out, y, self.form.w + out, self.form.h + out), p)
    }

    /// Follows the mouse that holds it; a click without a move unfolds the line.
    fn drag(&mut self, through: bool, works: bool, dt: f64) {
        let p = NSEvent::mouseLocation();
        if GRABBED.swap(false, Ordering::Relaxed) && !through {
            self.held = Some(((self.at.0 - p.x, self.at.1 - p.y), p, false));
            self.speed = (0.0, 0.0);
        }
        let Some((from, start, moved)) = self.held else { return };
        let moved = moved || (p.x - start.x).hypot(p.y - start.y) > 4.0;
        let hand_at = (p.x + from.0, p.y + from.1);
        let over = moved && hand::den().takes((p.x, p.y));
        hand::set_den(|d| d.over = over);
        if NSEvent::pressedMouseButtons() & 1 != 0 {
            self.held = Some((from, start, moved));
            if moved {
                // near a place it already sticks to it, so letting go changes nothing
                let to = if over { self.door } else { hand::near(hand_at, self.area).middle(self.area) };
                let before = self.base;
                // a little behind the hand, so that it glides into a place instead of jumping
                let k = 1.0 - (-dt * 34.0).exp();
                self.base = (go(before.0, to.0, k, 0.1), go(before.1, to.1, k, 0.1));
                if dt > 0.0 {
                    let now = ((self.base.0 - before.0) / dt, (self.base.1 - before.1) / dt);
                    self.speed = (self.speed.0 * 0.6 + now.0 * 0.4, self.speed.1 * 0.6 + now.1 * 0.4);
                }
            }
            return;
        }
        self.held = None;
        hand::set_den(|d| d.over = false);
        if !moved {
            if !OPEN.load(Ordering::Relaxed) && self.reading.click() {
                return;
            }
            if !works {
                self.unfold();
            }
            return;
        }
        if over {
            self.fold();
            self.give_back();
            return self.stay(false);
        }
        // it stays where it was put, also on the other screens
        self.home = hand::near(hand::thrown(hand_at, self.speed), self.area);
        if let Err(e) = self.home.keep() {
            eprintln!("pet: {}", e);
        }
        self.stay(true);
        if !OPEN.load(Ordering::Relaxed) {
            self.give_back();
        }
    }

    /// Moves and grows a step towards what it has to be now.
    fn settle(&mut self, mtm: MainThreadMarker, work: &Work, (open, hears): (bool, bool), out: bool, dt: f64, was: (f64, f64)) {
        let p = NSEvent::mouseLocation();
        if p != self.pointer.0 {
            self.pointer = (p, Instant::now());
        }
        let dragged = self.held.is_some_and(|(_, _, moved)| moved);
        if self.looked.is_none_or(|t| t.elapsed() > Duration::from_millis(200)) {
            self.looked = Some(Instant::now());
            if let Some(a) = screen_of(mtm, p) {
                // passing through another screen is not yet working there
                if a == self.area || dragged {
                    (self.area, self.other) = (a, None);
                } else if !open && self.other.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(400) {
                    (self.area, self.other) = (a, None);
                }
            }
        }
        let news = matches!(self.look.0, Dots::Thinking | Dots::Problem) && !work.busy && (self.sent.is_some() || self.text.1.elapsed() < TOLD);
        let works = work.busy && !work.asks;
        let said = tells::now(work, &if open { self.text() } else { String::new() });
        // the words being said, and for a moment what they became; in the line they have joined the text
        let live = match &said {
            Some(Said::Phrase(t)) if !open || hand::heard("").is_some() => Some(t.clone()),
            _ => None,
        };
        let says = match said {
            Some(Said::Listens | Said::Phrase(_)) => Some(tr!("Listening").to_string()),
            Some(Said::Recognizes) => Some(tr!("Recognizing…").to_string()),
            Some(Said::Asks) => Some(tr!("Waiting for your answer").to_string()),
            Some(Said::Works(t) | Said::Missed(t) | Said::Ended(_, t)) => Some(t),
            None => news.then(|| self.text.0.clone()),
        };
        let says = says.map(|s| s.replace(['\r', '\n'], " "));
        let elsewhere = open || hears || out || work.busy || dragged;
        let over = self.touched.is_some();
        let words = &self.words;
        let says = self.reading.says(says.as_deref(), |s| wide(words, s) > WORDS, over, elsewhere);
        let hint = wide(&self.hint, tr!("Talk or type")) + 6.0;
        let to = match &says {
            _ if live.is_some() => {
                let text = live.as_deref().unwrap_or_default();
                let long = wide(&self.ruler, text);
                self.row = (long, hand::many(long, text));
                let said = NSString::from_str(text);
                if !self.live.stringValue().isEqualToString(&said) {
                    self.live.setStringValue(&said);
                }
                Form::open(long, self.live_tall().min(TALL), self.row.1, hears)
            }
            _ if open => {
                let text = self.text();
                let long = wide(&self.ruler, &text);
                self.row = (long, hand::many(long, &text));
                Form::open(if text.is_empty() { hint } else { long }, self.tall(), self.row.1, hears)
            }
            Some(says) => {
                let own = wide(&self.words, says);
                if self.reading.whole() {
                    self.words.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
                    let w = own.min(READ_WIDE);
                    let tall = self.words.cell().map_or(18.0, |c| c.cellSizeForBounds(rect(0.0, 0.0, w, 10_000.0)).height);
                    Form::whole(w, tall.ceil().min(READ_TALL))
                } else {
                    self.words.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                    Form::pill(own, hears || works)
                }
            }
            None => {
                self.words.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                Form::rest(wide(&self.words, hand::at_rest()))
            }
        };
        let idle = !open && live.is_none() && says.is_none();
        if self.idle != idle {
            self.idle = idle;
            self.paint();
        }
        let live = live.is_some();
        hide(&self.clip, !live);
        let calm = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        let step = |rate: f64| if calm { 1.0 } else { 1.0 - (-dt * rate).exp() };
        let before = (self.form, was, self.side, self.gone, self.tucked);
        let den = hand::den();
        if let Some(d) = den.door() {
            self.door = d;
        }
        // with the panel open it looks out of there
        let inside = !dragged && !open && !(out && self.gone > 0.0) && (den.panel.is_some() || !(self.lives || self.guest));
        self.tucked = hand::fly(self.tucked, inside, dt, calm);
        if self.gone == 1.0 && out && !self.lives && !self.guest {
            // it is the cursor now, and the engine shows that
            self.tucked = 1.0;
        }
        hand::set_den(|d| d.inside = self.tucked);
        self.form = self.form.toward(to, step(24.0));
        let focus = self.focus;
        self.focus = go(focus, if open { 1.0 } else { 0.0 }, step(11.0), 0.01);
        self.gone = hand::fly(self.gone, out, dt, calm);
        if !dragged {
            let home = self.home.middle(self.area);
            // out of sight it has no way to go
            let k = if self.tucked == 1.0 { 1.0 } else { step(13.0) };
            self.base = (go(self.base.0, home.0, k, 0.5), go(self.base.1, home.1, k, 0.5));
            let (left, up) = hand::sides(home, self.area);
            self.side = (go(self.side.0, left, k, 0.01), if open { self.side.1 } else { up });
        }
        // out of sight there is nothing to move
        if self.gone < 1.0 {
            self.at = self.way().0;
        }
        let quiet = !open && says.is_none() && self.look.0 == Dots::Ready && self.held.is_none();
        let idle = quiet && self.pointer.1.elapsed() > AWAY;
        let alpha = self.window.alphaValue();
        let want = if idle { 0.0 } else { self.way().1 };
        if alpha != want {
            let next = alpha + (want - alpha) * step(if idle { 4.0 } else { 18.0 });
            self.window.setAlphaValue(if (want - next).abs() < 0.02 { want } else { next });
        }
        if before != (self.form, self.at, self.side, self.gone, self.tucked) || focus != self.focus || open || hears || live {
            self.lay_out();
        }
        let folded = self.form.line < 0.02 || !open;
        hide(&self.stop, !hears);
        let recognizes = matches!(self.look.0, Dots::Thinking) && tells::ear().recognizes;
        hide(&self.bars, !((hears || recognizes) && (open || live)));
        hide(&self.halt, hears || !works);
        // one button in one place: what it does is what there is to do now
        let typed = open && !self.text().trim().is_empty();
        hide(&self.mic, hears || works || typed || live || !(open || self.idle));
        hide(&self.send, folded || hears || works || live || !typed);
    }

    /// Puts everything in its place for the present form.
    fn lay_out(&mut self) {
        let Form { w, h, line, pill, .. } = self.form;
        let all = self.form.size();
        let (x, y) = plate_at(self.at, all, self.side, self.room());
        let frame = rect((x - MARGIN).round(), (y - MARGIN).round(), (all.0 + 2.0 * MARGIN).round(), (all.1 + 2.0 * MARGIN).round());
        if self.window.frame() != frame {
            self.window.setFrame_display(frame, false);
        }
        self.root.setFrameSize(frame.size);
        let inside = self.form.inside();
        for (k, v) in self.soft.iter().enumerate() {
            let out = k as f64 + 1.0;
            v.setFrame(rect(MARGIN - out, MARGIN - out, w + 2.0 * out, h + 2.0 * out));
            v.setAlphaValue(self.form.plate());
            if let Some(l) = v.layer() {
                l.setCornerRadius(self.form.round() + out);
            }
        }
        let open = OPEN.load(Ordering::Relaxed);
        for v in [&**self.glass, &*self.shade] {
            v.setFrame(rect(MARGIN, MARGIN, w, h));
            v.setAlphaValue(self.form.plate());
            if let Some(l) = v.layer() {
                l.setCornerRadius(self.form.round());
            }
        }
        if let Some(l) = self.shade.layer() {
            let t = hand::tint(self.dark);
            l.setBorderWidth(1.0);
            l.setBorderColor(Some(&color(t.ink, t.edge * (1.0 - self.focus)).CGColor()));
        }
        // the line has the keyboard: it shows that
        let (out, seen) = hand::ring(self.focus);
        self.ring.setFrame(rect(MARGIN - out, MARGIN - out, w + 2.0 * out, h + 2.0 * out));
        self.ring.setAlphaValue(seen * line);
        if let Some(l) = self.ring.layer() {
            l.setBorderWidth(out + 0.5);
            l.setBorderColor(Some(&super::panel::orange().CGColor()));
            l.setCornerRadius(self.form.round() + out);
        }
        // the button is larger in the line than on the pill
        let side = DOT + (KNOB - DOT) * line;
        let gap = 4.0 + (REAR - 4.0) * line;
        let button = NSPoint::new(MARGIN + w - gap - side, MARGIN + gap);
        for b in [&self.stop, &self.halt, &self.mic] {
            resize(b, side);
            b.setFrameOrigin(button);
            b.setAlphaValue(inside.max(pill));
        }
        let button = NSPoint::new(MARGIN + w - REAR - KNOB, MARGIN + REAR);
        self.send.setFrameOrigin(button);
        self.send.setAlphaValue(inside);
        // with no button there the loudness is in its place
        let bars = if self.stop.isHidden() { button.x + KNOB - BARS.0 - 6.0 } else { button.x - 8.0 - BARS.0 };
        self.bars.setFrameOrigin(NSPoint::new(bars, button.y + (KNOB - BARS.1) / 2.0));
        self.bars.setAlphaValue(inside);

        // the button of a tall line is under its text, which has all of the width
        let (left, pad, many) = (MARGIN + SIDE, (HIGH - 18.0) / 2.0, (open || !self.clip.isHidden()) && self.row.1);
        let end = if !self.bars.isHidden() { bars } else { button.x } - 10.0;
        let room = if many { WIDE - 2.0 * SIDE } else { (end - left).max(1.0) };
        let under = if many { KNOB } else { 0.0 };
        self.scroll.setFrame(rect(left, MARGIN + pad + under, room, (h - 2.0 * pad - under).max(1.0)));
        self.scroll.setAlphaValue(inside);
        self.scroll.setHidden(line < 0.02 || !open || !self.clip.isHidden());
        let place = self.scroll.frame();
        let slide = (!self.scroll.isHidden() && line > 0.98).then(|| hand::slider(self.scroll.documentVisibleRect().origin.y, place.size.height, self.line.frame().size.height)).flatten();
        if let Some((from, long)) = slide {
            let tall = place.size.height;
            self.slide.setFrame(rect(MARGIN + w - SLIDE - 5.0, place.origin.y + tall * (1.0 - from - long), SLIDE, tall * long));
        }
        hide(&self.slide, slide.is_none());
        // the last words stay in sight when there are more than fit
        if !self.clip.isHidden() {
            let frame = rect(left - 2.0, MARGIN + pad + under - 0.5, room + 4.0, (h - 2.0 * pad - under + 1.0).max(1.0));
            self.clip.setFrame(frame);
            let tall = self.live_tall();
            let low = if tall > frame.size.height { 0.0 } else { frame.size.height - tall };
            self.live.setFrame(rect(0.0, low, if self.row.1 { room + 4.0 } else { self.row.0 + 8.0 }, tall));
            self.clip.setAlphaValue(inside);
        }
        self.hint.setFrame(rect(left - 2.0, MARGIN + pad - 0.5, (end - left).max(1.0), 18.0));
        self.hint.setAlphaValue(inside);
        self.hint.setHidden(line < 0.02 || !self.clip.isHidden() || (open && !self.text().is_empty()));
        let tail = if self.halt.isHidden() && self.stop.isHidden() && self.mic.isHidden() { 14.0 } else { 9.0 + DOT + 4.0 };
        self.words.setFrame(rect(MARGIN + 12.0, MARGIN + 5.0, (w - 14.0 - tail + 4.0).max(1.0), (h - 10.0).max(1.0)));
        self.words.setAlphaValue(pill);
        self.words.setHidden(pill < 0.02 || line > 0.5);
        let (aside, above) = hand::CORNER;
        self.cross.setFrameOrigin(NSPoint::new(MARGIN + aside, MARGIN + all.1 - CROSS + above));
        // only under the pointer: Esc and a click elsewhere fold it up too
        let near = if self.halt.isHidden() { inside.max(pill) * self.warm } else { 0.0 };
        self.cross.setAlphaValue(near);
        self.cross.setHidden(near < 0.02);
    }

    /// The next picture of the loudness.
    fn enliven(&mut self, hears: bool) {
        // at rest it only breathes: half as many pictures are enough
        let step = if self.idle && self.look.0 == Dots::Ready && self.held.is_none() { STEP * 2 } else { STEP };
        if self.faced.is_some_and(|t| t.elapsed() < step) || self.window.alphaValue() == 0.0 {
            return;
        }
        self.faced = Some(Instant::now());
        let t = self.born.elapsed().as_secs_f32();
        if !self.bars.isHidden() {
            self.bars.setImage(bars(hears.then_some(self.level), t as f64, hand::tint(self.dark).ink).as_deref());
        }
    }

    /// How tall the words of the running phrase are, on as many rows as they take.
    fn live_tall(&self) -> f64 {
        let w = if self.row.1 { WIDE - 2.0 * SIDE + 4.0 } else { 100_000.0 };
        self.live.cell().map_or(18.0, |c| c.cellSizeForBounds(rect(0.0, 0.0, w, 100_000.0)).height.ceil().max(18.0))
    }

    /// For the pictures: how it looks with `text` in the open line, or folded up.
    pub fn sample(mtm: MainThreadMarker, look: Dots, says: &str, text: Option<&str>, (near, whole, dark): (bool, bool, bool), work: &Work) -> Retained<NSView> {
        let mut pet = Pet::new(mtm);
        pet.dark = dark;
        pet.paint();
        OPEN.store(text.is_some(), Ordering::Relaxed);
        pet.look = (look, Instant::now());
        pet.text = (says.to_string(), Instant::now());
        pet.level = 0.8;
        (pet.stays, pet.lives, pet.tucked) = (true, true, 0.0);
        pet.area = Area { x: 0.0, y: 0.0, w: 1440.0, h: 900.0 };
        pet.lay_out();
        pet.line.setString(&NSString::from_str(text.unwrap_or_default()));
        // the pointer is on a line with a text: the cross is there
        pet.warm = if near || text.is_some_and(|t| !t.is_empty()) { 1.0 } else { 0.0 };
        // as long as any way to a new form takes
        for k in 0..120 {
            if whole && k == 60 {
                pet.reading.click();
            }
            pet.settle(mtm, work, (text.is_some(), look == Dots::Listening), false, 0.1, pet.at);
        }
        pet.bars.setImage(bars((look == Dots::Listening).then_some(0.8), 0.4, hand::tint(dark).ink).as_deref());
        OPEN.store(false, Ordering::Relaxed);
        pet.window.setContentView(None);
        pet.root.clone().into_super()
    }
}

/// Told again what it knows, AppKit would still draw the window anew.
fn wide(words: &NSTextField, says: &str) -> f64 {
    let says = NSString::from_str(says);
    if !words.stringValue().isEqualToString(&says) {
        words.setStringValue(&says);
    }
    words.cell().map_or(0.0, |c| c.cellSizeForBounds(rect(0.0, 0.0, 100_000.0, 100.0)).width.ceil())
}

fn hide(v: &NSView, hidden: bool) {
    if v.isHidden() != hidden {
        v.setHidden(hidden);
    }
}

/// What of the screen with `p` on it windows may use.
fn screen_of(mtm: MainThreadMarker, p: NSPoint) -> Option<Area> {
    let r = NSScreen::screens(mtm).iter().find(|s| within(s.frame(), p))?.visibleFrame();
    Some(Area { x: r.origin.x, y: r.origin.y, w: r.size.width, h: r.size.height })
}
