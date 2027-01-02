//! The voice in the menu bar: a cursor of dots that shows by colour and movement
//! whether it waits, hears, thinks or acts (`dots`), and a menu with the same in
//! words, the window and an off switch.
//! While the agent is in control it moves beside the words “Esc to stop”, and a click on
//! it stops the agent: nothing lies over the person's windows.
//! An answer or a question to the person drops down from it for as long as it takes
//! to read.
//! It belongs to the ear's process, so it is there exactly while the ear is; with
//! no ear the engine puts up that one itself.

use crate::{tr, trf};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly, Message};
use super::dots::{self, Dots};
use super::octo::Small;
use super::hand;
use super::tells::{self, reading_time, Ear};
use super::keys::Asks;
use super::panel::{self, Content};
use super::{Banner, Note};
use crate::engine::Rect;
use crate::brain::{Brain, ClaudeModel, Thinker};
use objc2_app_kit::{NSAccessibility, NSAppearanceCustomization, NSAutoresizingMaskOptions, NSWindowOrderingMode, NSBezierPath, NSFocusRingType, NSBezelStyle, NSButton, NSColor, NSControlSize, NSEvent, NSEventModifierFlags, NSWindow, NSImage, NSImageView, NSFont, NSMenu, NSMenuItem, NSPopover, NSPopoverBehavior, NSRunningApplication, NSApplication, NSApplicationActivationOptions, NSStatusBar, NSStatusItem, NSScrollView, NSScrollerStyle, NSTextField, NSView, NSViewController, NSWorkspace};
use objc2_foundation::{NSPoint, NSRect, NSRectEdge, NSSize, NSString};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// The choices in the menu, in the order of their items' tags: each Claude, then the rest.
pub const BRAINS: [(Thinker, Option<ClaudeModel>); 5] = [
    (Thinker::Claude, Some(ClaudeModel::Haiku)),
    (Thinker::Claude, Some(ClaudeModel::Sonnet)),
    (Thinker::Claude, Some(ClaudeModel::Opus)),
    (Thinker::Codex, None),
    (Thinker::Ollama, None),
];

fn brain_title((t, m): (Thinker, Option<ClaudeModel>)) -> String {
    match m {
        Some(m) => format!("{} ({})", t.title(), m.title()),
        None => t.title().to_string(),
    }
}

/// A click on the icon, or on something in the panel after which it has to go: told by
/// the delegate, carried out by `tell`.
pub static PANEL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub const TOGGLE: u8 = 1;
pub const CLOSE: u8 = 2;
/// Closes it and gives the keyboard back to the program that had it.
pub const LEAVE: u8 = 3;

/// A brain was chosen in its menu.
pub fn picked(sender: Option<&AnyObject>, change: impl FnOnce(&mut Brain, usize)) {
    let Some(tag) = sender.and_then(|s| s.downcast_ref::<NSMenuItem>()).map(|i| i.tag()) else { return };
    changed(|b| change(b, tag.max(0) as usize));
}

/// Changes the settings, which the next task reads.
pub fn changed(change: impl FnOnce(&mut Brain)) {
    let mut b = Brain::load();
    change(&mut b);
    if let Err(e) = b.save() {
        eprintln!("menu: {}", e);
    }
}

/// The time between two pictures of a moving icon.
pub const STEP: Duration = Duration::from_millis(33);
/// How long the icon says that a task is done.
const DONE: Duration = Duration::from_secs(2);

/// What the menu bar shows: the look of the dots and a line of text.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub look: Dots,
    /// How loud the voice is, 0..1, while listening.
    pub level: f32,
    /// For `Dots::Done`: which task of the pilot it was, so that each is told once.
    pub task: usize,
    pub text: String,
}

pub struct MenuBar {
    item: Retained<NSStatusItem>,
    target: Retained<AnyObject>,
    /// What drops from the icon at a click, while it is there, and what it says.
    panel: Option<(Retained<NSPopover>, Retained<NSView>)>,
    says: Option<Content>,
    /// The line for the answer to a question on the screen.
    reply: Option<Retained<NSTextField>>,
    /// Who had the keyboard before the panel opened.
    from: Option<Retained<NSRunningApplication>>,
    /// The place of the face on the panel, since when the panel is open, when the face was
    /// drawn last and which dots it had.
    face: Option<Retained<NSImageView>>,
    /// Nothing is shown of the agent's work.
    quiet: bool,
    /// The icon is lit: the face at hand is held over it.
    over: bool,
    opened: Instant,
    faced: Option<Instant>,
    /// The octopus on the panel, once it was opened.
    small: Option<Option<Small>>,
    /// The choice of who thinks, opened from the panel.
    menu: Retained<NSMenu>,
    brains: Vec<Retained<NSMenuItem>>,
    /// The plan's limits, and when they were read.
    limits: (Option<Instant>, Vec<crate::usage::Usage>),
    told: Option<Instant>,
    control: Option<Banner>,
    shown: Option<State>,
    /// Since when this look is there, and when it was drawn last.
    since: Instant,
    drawn: Option<Instant>,
    /// The dots on their way from the last picture to the next.
    lit: dots::Frame,
    /// What is on the screen; None: it has to be drawn anew.
    pic: Option<(Dots, bool, dots::Frame)>,
    /// Nothing moves any more: there is nothing to do until something changes.
    rests: bool,
    /// The last task known to be done, and since when the icon says so.
    done: (usize, Option<Instant>),
    /// The loudness on the screen: it follows the voice smoothly.
    level: f32,
    /// “Esc to stop” or “Stopped” beside the dots.
    words: Option<super::mac::Words>,
    note: Option<(Note, Instant)>,
    popover: Option<Retained<NSPopover>>,
    /// The button of the line in the bubble.
    end: Option<panel::End>,
    /// "Go on" in the bubble.
    go: Option<Retained<AnswerButton>>,
    /// The unseen window over the control the popover points at.
    spot: Option<Retained<NSWindow>>,
}

/// By its layer the engine knows what is ours and leaves it out of its frames
/// (`desktop::over_the_screen`): the agent must not take its own question for a part of
/// the screen.
fn over_windows(view: &NSView) {
    if let Some(w) = view.window() {
        super::mac::share(&w);
        if w.level() == 0 {
            w.setLevel(super::mac::LEVEL);
        }
    }
}

/// A popover lets through what is behind it, and over a white page its white words are lost: this
/// lies under them, the arrow included.
fn backed(mtm: MainThreadMarker, view: &NSView) {
    // SAFETY: a plain getter, on the main thread.
    let Some(frame) = (unsafe { view.superview() }) else { return };
    let back = NSView::initWithFrame(NSView::alloc(mtm), frame.bounds());
    back.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    back.setWantsLayer(true);
    let dark = frame.effectiveAppearance().name().to_string().contains("Dark");
    if let Some(l) = back.layer() {
        l.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(if dark { 0.16 } else { 1.0 }, 0.82).CGColor()));
    }
    frame.addSubview_positioned_relativeTo(&back, NSWindowOrderingMode::Below, Some(view));
}

define_class!(
    /// The panel itself. Esc closes it, and what is typed goes to the face, which comes out.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "FigaroPanelView"]
    struct PanelView;

    impl PanelView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, e: &NSEvent) {
            let typed = e.characters().map(|c| c.to_string()).unwrap_or_default();
            let keys = NSEventModifierFlags::Command | NSEventModifierFlags::Control;
            // arrows and their kin come as characters of a private range
            if e.modifierFlags().intersects(keys) || typed.trim().is_empty() || typed.chars().any(|c| c.is_control() || ('\u{f700}'..='\u{f8ff}').contains(&c)) {
                // SAFETY: the superclass's own method.
                return unsafe { msg_send![super(self), keyDown: e] };
            }
            hand::call(hand::Call::Line(typed));
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel(&self, _sender: Option<&AnyObject>) {
            PANEL.store(LEAVE, std::sync::atomic::Ordering::Relaxed);
        }
    }
);

define_class!(
    /// A button that takes the first click although our process is never the active app:
    /// otherwise that click would only wake the window.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[name = "FigaroAnswerButton"]
    pub(super) struct AnswerButton;

    impl AnswerButton {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&AnyObject>) -> bool {
            true
        }

        /// The ring of the keyboard's focus around a tile of the panel: as round as the tile.
        #[unsafe(method(drawFocusRingMask))]
        fn draw_focus_ring_mask(&self) {
            if !self.isTransparent() {
                // SAFETY: the superclass draws its own.
                return unsafe { msg_send![super(self), drawFocusRingMask] };
            }
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(self.bounds(), panel::ROUND, panel::ROUND).fill();
        }
    }
);

/// The views of a note that are changed while it is open.
pub struct NoteView {
    pub view: Retained<NSView>,
    end: panel::End,
    /// "Go on", as long as Return presses it too.
    go: Option<Retained<AnswerButton>>,
}

/// What the line under a note is for.
fn line_hint(n: &Note) -> &'static str {
    match (n.confirm, n.question) {
        (true, _) => tr!("Or write what to change"),
        (_, true) => tr!("Write or say the answer"),
        _ => tr!("Talk or type"),
    }
}

/// The words, under them the buttons: two for a confirmation, one to go on; and the line to type
/// in, `reply`. The same card is on Windows (`pet_view`). The octopus is not in it: it would only
/// take room from the words.
pub fn note_view(mtm: MainThreadMarker, n: &Note, reply: &NSTextField, target: &AnyObject) -> NoteView {
    const PAD: f64 = 14.0;
    /// From the edge to the line.
    const EDGE: f64 = 8.0;
    /// Words taller than this are scrolled. Half a row more: it is seen that they go on.
    const TALL_WORDS: f64 = 10.5 * 16.0;
    // where the words begin
    let left = PAD + 2.0;
    let width = hand::CARD - left - PAD;
    const GAP: f64 = 8.0;
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(&n.text), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    let size = label.sizeThatFits(NSSize::new(width, 2000.0));
    let button = |title: &str, action| {
        // SAFETY: plain `init` of a view, and the selectors are the delegate's own methods.
        let b: Retained<AnswerButton> = unsafe { msg_send![AnswerButton::alloc(mtm), init] };
        b.setTitle(&NSString::from_str(title));
        b.setBezelStyle(NSBezelStyle::Push);
        b.setControlSize(NSControlSize::Large);
        unsafe {
            b.setTarget(Some(target));
            b.setAction(Some(action));
        }
        b.sizeToFit();
        b
    };
    let buttons = if n.confirm {
        Some((Some(button(tr!("No"), sel!(confirmNo:))), button(tr!("Yes  ↩"), sel!(confirmYes:))))
    } else {
        n.go_on.then(|| (None, button(tr!("Go on  ↩"), sel!(goOn:)))).or_else(|| n.put_back.then(|| (None, button(tr!("Put back as it was"), sel!(putBack:)))))
    };
    let line = EDGE + panel::ENTRY + 12.0;
    let mut foot = line;
    if let Some((no, yes)) = &buttons {
        // the same as on the line at hand: "yes" first, both round; a layer's colour does not
        // follow the look, so the grey is one that is seen on light and on dark
        const TALL: f64 = 28.0;
        for (b, behind, front) in [(Some(yes), panel::orange(), NSColor::whiteColor()), (no.as_ref(), NSColor::colorWithSRGBRed_green_blue_alpha(0.5, 0.5, 0.5, 0.25), NSColor::labelColor())] {
            let Some(b) = b else { continue };
            // a bezel turns grey in a window that is not active, and ours never is
            b.setBordered(false);
            b.setWantsLayer(true);
            b.setContentTintColor(Some(&front));
            b.setFrameSize(NSSize::new(b.frame().size.width + 16.0, TALL));
            if let Some(l) = b.layer() {
                l.setBackgroundColor(Some(&behind.CGColor()));
                l.setCornerRadius(TALL / 2.0);
            }
        }
        let (a, b) = (yes.frame().size.width, no.as_ref().map_or(-GAP, |no| no.frame().size.width));
        debug_assert!(a + GAP + b <= width);
        foot += TALL + 10.0;
        yes.setFrameOrigin(NSPoint::new(left, line));
        if let Some(no) = no {
            no.setFrameOrigin(NSPoint::new(left + a + GAP, line));
        }
    }
    let seen = size.height.min(TALL_WORDS);
    let place = NSRect::new(NSPoint::new(left, foot), NSSize::new(if seen < size.height { width } else { size.width }, seen));
    let full = NSSize::new(left + width + PAD, seen + foot + PAD);
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), full));
    if seen < size.height {
        label.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), size));
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), place);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        // the thin one whatever the system's setting: it lies over the words
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setDocumentView(Some(&label));
        view.addSubview(&scroll);
        label.scrollPoint(NSPoint::new(0.0, if label.isFlipped() { 0.0 } else { size.height }));
        scroll.flashScrollers();
    } else {
        label.setFrame(place);
        view.addSubview(&label);
    }
    let end = panel::entry(mtm, &view, NSRect::new(NSPoint::new(EDGE, EDGE), NSSize::new(full.width - 2.0 * EDGE, panel::ENTRY)), reply, target);
    if let Some((no, yes)) = &buttons {
        if let Some(no) = no {
            view.addSubview(no);
        }
        view.addSubview(yes);
    }
    NoteView { view, end, go: buttons.filter(|_| n.go_on && !n.confirm).map(|(_, yes)| yes) }
}

/// What the panel shows of the plan: the week, and a shorter limit if that runs out first.
fn worth_showing(all: Vec<crate::usage::Usage>) -> Vec<crate::usage::Usage> {
    let first = crate::usage::fullest(&all);
    all.into_iter().filter(|u| u.is_week() || first.as_ref() == Some(u)).collect()
}

/// What a click on the panel's plate does.
fn plate_hint() -> &'static str {
    if crate::ear::voice_on() { tr!("or click to type") } else { tr!("Click to type") }
}

/// Who thinks, for a click on the brain's tile.
fn brain_menu(mtm: MainThreadMarker, target: &AnyObject) -> (Retained<NSMenu>, Vec<Retained<NSMenuItem>>) {
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    let items = BRAINS.iter().enumerate().map(|(n, b)| {
        // SAFETY: the selector is the delegate's own method.
        let i = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(&brain_title(*b)), Some(sel!(pickBrain:)), &NSString::from_str(""))
        };
        unsafe { i.setTarget(Some(target)) };
        i.setTag(n as isize);
        menu.addItem(&i);
        i
    });
    let items = items.collect();
    (menu, items)
}

impl MenuBar {
    /// `target` answers `togglePanel:`, `openWindow:`, `openSettings:`, `voiceOff:`,
    /// `stopAgent:`, `showChoices:`, `pickBrain:`, `toggleSpeak:`, `installUpdate:`,
    /// `writeToIt:` and `sendTyped:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> MenuBar {
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(-1.0); // as wide as its image
        if let Some(button) = item.button(mtm) {
            // SAFETY: the selector is the delegate's own method, and it lives forever.
            unsafe {
                button.setTarget(Some(target));
                button.setAction(Some(sel!(togglePanel:)));
            }
        }
        let (menu, brains) = brain_menu(mtm, target);
        MenuBar { item, target: target.retain(), panel: None, says: None, reply: None, go: None, from: None, face: None, quiet: false, over: false, opened: Instant::now(), faced: None, small: None, menu, brains, limits: (None, Vec::new()), told: None, control: None, shown: None, since: Instant::now(), drawn: None, lit: dots::still(Dots::Ready), pic: None, rests: false, done: (0, None), level: 0.0, words: None, note: None, popover: None, end: None, spot: None }
    }

    pub fn remove(self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }

    /// Opens and closes the panel and keeps what it says up to date.
    pub fn tell(&mut self, mtm: MainThreadMarker) {
        use std::sync::atomic::Ordering;
        match PANEL.swap(0, Ordering::Relaxed) {
            CLOSE => self.close_panel(mtm, false),
            LEAVE => self.close_panel(mtm, true),
            TOGGLE if self.panel.is_some() => self.close_panel(mtm, true),
            // a question must be answered first: it drops from the same place
            TOGGLE if self.asks() != Asks::Confirm => {
                self.close_note();
                self.open_panel(mtm);
            }
            _ => {}
        }
        if self.panel.is_some() && hand::calling() {
            // the face comes out: it takes the keyboard, and gives it back in the end
            self.close_panel(mtm, false);
        }
        self.home(mtm);
        if self.end.is_some() && self.faced.is_none_or(|t| t.elapsed() >= STEP) {
            self.enliven_note();
        }
        if self.panel.is_none() {
            return;
        }
        if self.clicked_elsewhere(mtm) {
            // the click itself says who is next
            return self.close_panel(mtm, false);
        }
        if self.told.is_none_or(|t| t.elapsed() > Duration::from_millis(100)) {
            self.refresh(mtm);
        }
        if self.faced.is_none_or(|t| t.elapsed() >= STEP) {
            self.enliven();
        }
    }

    /// Tells the face where its den is, and lights the icon up when it is held over it.
    fn home(&mut self, mtm: MainThreadMarker) {
        let Some(button) = self.item.button(mtm) else { return };
        let r = button.window().map(|w| w.frame()).unwrap_or_default();
        let panel = self.face.as_ref().and_then(|v| {
            let middle = NSPoint::new(Small::SIDE / 2.0, Small::SIDE / 2.0);
            Some(v.window()?.convertPointToScreen(v.convertPoint_toView(middle, None)))
        });
        let mut over = false;
        hand::set_den(|d| {
            (d.icon, d.panel) = ((r.origin.x, r.origin.y, r.size.width, r.size.height), panel.map(|p| (p.x, p.y)));
            over = d.over;
        });
        if over != self.over {
            self.over = over;
            button.highlight(over || self.panel.is_some());
        }
        if let Some(v) = &self.face {
            // it is drawn here once it has come in
            v.setAlphaValue(((hand::den().inside - 0.7) / 0.3).clamp(0.0, 1.0));
        }
    }

    /// Who had the keyboard before the panel opened.
    pub fn take_from(&mut self) -> Option<Retained<NSRunningApplication>> {
        self.from.take()
    }

    /// The next picture of the octopus on the panel.
    fn enliven(&mut self) {
        self.faced = Some(Instant::now());
        let Some(v) = &self.face else { return };
        let calm = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        let mood = self.shown.as_ref().map_or(Dots::Ready, |s| s.look);
        let small = self.small.get_or_insert_with(|| {
            let prefs = crate::engine::prefs::EnginePrefs::load();
            Small::new(prefs.color(), prefs.winter())
        });
        if let Some(s) = small {
            let scale = v.window().map_or(2.0, |w| w.backingScaleFactor().max(1.0));
            v.setImage(s.next(mood, self.level, calm, scale).and_then(|p| super::mac::square(p, Small::SIDE)).as_deref());
        }
    }

    /// The line under the words: what is heard is written there.
    fn enliven_note(&mut self) {
        self.faced = Some(Instant::now());
        let hears = self.hears();
        if let (Some(end), Some(f)) = (&self.end, &self.reply) {
            end.show(!f.stringValue().to_string().trim().is_empty(), hears);
            // what is being said is seen where the answer is written
            let said = hand::heard("").filter(|_| hears);
            let own = self.note.as_ref().map_or("", |(n, _)| line_hint(n));
            let hint = NSString::from_str(said.as_deref().unwrap_or(if hears { tr!("Listening") } else { own }));
            if !f.placeholderString().is_some_and(|p| p.isEqualToString(&hint)) {
                f.setPlaceholderString(Some(&hint));
            }
        }
    }

    fn open_panel(&mut self, mtm: MainThreadMarker) {
        let Some(button) = self.item.button(mtm) else { return };
        // SAFETY: plain `init` of a view.
        let view: Retained<PanelView> = unsafe { msg_send![PanelView::alloc(mtm), init] };
        view.setFocusRingType(NSFocusRingType::None);
        let view = view.into_super();
        let holder = NSViewController::new(mtm);
        holder.setView(&view);
        let p = NSPopover::new(mtm);
        // our process is never the active app, so AppKit would not close it by itself
        p.setBehavior(NSPopoverBehavior::ApplicationDefined);
        p.setContentViewController(Some(&holder));
        self.panel = Some((p.clone(), view.clone()));
        (self.says, self.limits.0) = (None, None);
        self.opened = Instant::now();
        self.refresh(mtm);
        p.showRelativeToRect_ofView_preferredEdge(button.bounds(), &button, NSRectEdge::MinY);
        button.highlight(true);
        // what is typed goes to the face at once
        let me = std::process::id() as i32;
        self.from = NSWorkspace::sharedWorkspace().frontmostApplication().filter(|a| a.processIdentifier() != me);
        #[allow(deprecated)] // `activate` alone needs macOS 14
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        if let Some(w) = view.window() {
            w.setInitialFirstResponder(Some(&view));
            w.makeKeyWindow();
            w.makeFirstResponder(Some(&view));
        }
        over_windows(&view);
    }

    /// `back`: the program the person came from takes the keyboard again.
    fn close_panel(&mut self, mtm: MainThreadMarker, back: bool) {
        self.face = None;
        let Some((p, _)) = self.panel.take() else { return };
        p.close();
        if back {
            if let Some(a) = self.from.take().filter(|_| NSApplication::sharedApplication(mtm).isActive()) {
                a.activateWithOptions(NSApplicationActivationOptions::empty());
            }
        }
        if let Some(b) = self.item.button(mtm) {
            b.highlight(false);
        }
    }

    /// Takes the answer typed to a question, and the question out of the way of the next
    /// screenshot.
    pub fn typed(&mut self) -> Option<String> {
        let text = self.reply.as_ref()?.stringValue().to_string().trim().to_string();
        if text.is_empty() {
            return None;
        }
        self.close_note();
        Some(text)
    }

    /// A mouse button is down, and not on the panel or its icon.
    fn clicked_elsewhere(&self, mtm: MainThreadMarker) -> bool {
        if NSEvent::pressedMouseButtons() == 0 {
            return false;
        }
        let at = NSEvent::mouseLocation();
        let within = |w: Option<Retained<NSWindow>>| {
            w.is_some_and(|w| {
                let f = w.frame();
                (f.origin.x..=f.origin.x + f.size.width).contains(&at.x) && (f.origin.y..=f.origin.y + f.size.height).contains(&at.y)
            })
        };
        !within(self.panel.as_ref().and_then(|(_, v)| v.window())) && !within(self.item.button(mtm).and_then(|b| b.window()))
    }

    fn refresh(&mut self, mtm: MainThreadMarker) {
        self.told = Some(Instant::now());
        if self.limits.0.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.limits = (Some(Instant::now()), worth_showing(crate::usage::current()));
        }
        let b = Brain::load();
        for (i, c) in self.brains.iter().zip(BRAINS) {
            i.setState(isize::from(c.0 == b.planner && c.1.is_none_or(|m| m == b.claude_model)));
        }
        let (status, hint) = match &self.shown {
            // how the last task ended was told when it did
            Some(s) if s.look != Dots::Ready => (s.text.clone(), None),
            _ => (crate::ear::ready_words(), Some(plate_hint())),
        };
        let says = Content {
            status,
            hint,
            speak: b.speak,
            brain: (b.planner.title().into(), if b.planner == Thinker::Claude { b.claude_model.title() } else { tr!("Thinks") }.into()),
            limits: self.limits.1.clone(),
            account: crate::usage::account(),
            update: crate::update::ready(),
        };
        if self.says.as_ref() == Some(&says) {
            return;
        }
        if let Some((p, view)) = &self.panel {
            let (size, face) = panel::fill(mtm, view, &says, &self.menu, &self.target);
            p.setContentSize(size);
            // the tile that had the keyboard is gone
            if let Some(w) = view.window() {
                w.makeFirstResponder(Some(view));
            }
            self.face = Some(face);
            self.enliven();
        }
        self.says = Some(says);
    }

    /// The agent took control, was stopped, or is done. `quiet`: its cursor says how to stop it,
    /// so here nothing moves and nothing is written.
    pub fn control(&mut self, mtm: MainThreadMarker, b: Option<Banner>, quiet: impl FnOnce() -> bool) {
        if self.control == b {
            return;
        }
        self.quiet = b.is_some() && quiet();
        self.control = b;
        self.shown = None;
        (self.pic, self.rests) = (None, false);
        let Some(button) = self.item.button(mtm) else { return };
        let active = b == Some(Banner::Active);
        // SAFETY: the selectors are the delegate's own methods.
        unsafe { button.setAction(Some(if active { sel!(stopAgent:) } else { sel!(togglePanel:) })) };
        if active {
            self.close_panel(mtm, true);
        }
        self.words = None;
        if let Some(b) = b {
            let hint = NSString::from_str(b.hint());
            self.since = Instant::now();
            button.setAccessibilityLabel(Some(&hint));
            button.setToolTip(Some(&hint));
        }
    }

    /// A note is open.
    pub fn speaks(&self) -> bool {
        self.popover.as_ref().is_some_and(|p| p.isShown())
    }

    /// Shows `n`, once; a new one, or none, takes its place. It points at what it is about, or
    /// comes out at `at`; with neither it hangs from the icon. With `by` the octopus there says it,
    /// and the bubble goes up (true) or down from it.
    pub fn note(&mut self, mtm: MainThreadMarker, n: Option<Note>, at: Option<Rect>, by: Option<(Rect, bool)>) {
        let same = self.note.as_ref().map(|(x, _)| x) == n.as_ref();
        if same {
            // it does not go while the person reads it or answers
            if self.held() {
                if let Some((_, at)) = &mut self.note {
                    *at = Instant::now();
                }
            }
            if self.note.as_ref().is_some_and(|(x, at)| !x.question && at.elapsed() > reading_time(x)) {
                self.close_note();
            }
            return;
        }
        self.close_note();
        if n.is_some() {
            self.close_panel(mtm, true);
        }
        self.note = n.map(|n| (n, Instant::now()));
        let (Some((n, _)), Some(button)) = (&self.note, self.item.button(mtm)) else { return };
        let reply = panel::field(mtm, line_hint(n), &self.target);
        let NoteView { view, end, go } = note_view(mtm, n, &reply, &self.target);
        self.reply = Some(reply);
        let full = view.frame().size;
        let holder = NSViewController::new(mtm);
        holder.setView(&view);
        let p = NSPopover::new(mtm);
        // a question stays until it is answered; an answer goes at a click elsewhere
        p.setBehavior(if n.question { NSPopoverBehavior::ApplicationDefined } else { NSPopoverBehavior::Transient });
        p.setAnimates(!n.confirm && !n.go_on && !n.put_back);
        p.setContentViewController(Some(&holder));
        p.setContentSize(full);
        let edge = if by.is_some_and(|(_, up)| up) { NSRectEdge::MaxY } else { NSRectEdge::MinY };
        let spot = by.map(|(r, _)| r).or(n.about).or(at).and_then(|r| super::mac::spot(mtm, r));
        match spot.as_ref().and_then(|w| w.contentView()) {
            Some(v) => p.showRelativeToRect_ofView_preferredEdge(v.bounds(), &v, edge),
            None => p.showRelativeToRect_ofView_preferredEdge(button.bounds(), &button, NSRectEdge::MinY),
        }
        over_windows(&view);
        backed(mtm, &view);
        self.spot = spot;
        self.popover = Some(p);
        self.end = Some(end);
        self.go = go;
    }

    /// The setting about recordings has changed: for what is open now.
    pub fn share(&self) {
        let note = self.popover.as_ref().and_then(|p| p.contentViewController()).map(|c| c.view());
        for v in self.panel.iter().map(|(_, v)| v).chain(&note) {
            over_windows(v);
        }
    }

    /// What is open waits for an answer.
    pub fn questions(&self) -> bool {
        self.popover.is_some() && self.note.as_ref().is_some_and(|(n, _)| n.question)
    }

    /// Something is written in the line of the note.
    fn writes(&self) -> bool {
        self.reply.as_ref().is_some_and(|f| !f.stringValue().to_string().trim().is_empty())
    }

    /// The person is on the note: the pointer is there, or an answer is said or written.
    fn held(&self) -> bool {
        let at = NSEvent::mouseLocation();
        let on = self.popover.as_ref().and_then(|p| p.contentViewController()).and_then(|c| c.view().window()).is_some_and(|w| {
            let f = w.frame();
            (f.origin.x..f.origin.x + f.size.width).contains(&at.x) && (f.origin.y..f.origin.y + f.size.height).contains(&at.y)
        });
        self.speaks() && (on || self.writes() || self.hears())
    }

    /// The keys that answer what is on the screen: Return for "Confirm" and for "Go on", Esc
    /// against both. With an answer in the line, or the other line open to type in, Return is for
    /// that, and is no "yes".
    pub fn asks(&self) -> Asks {
        match self.told().filter(|_| !self.writes() && !hand::OPEN.load(Ordering::Relaxed)) {
            Some(n) if n.confirm => Asks::Confirm,
            Some(n) if n.go_on => Asks::GoOn,
            _ => Asks::Nothing,
        }
    }

    /// The person has gone on with something else: Return is theirs, and the button says so.
    pub fn keys_given_up(&mut self) {
        if let Some(b) = self.go.take() {
            b.setTitle(&NSString::from_str(tr!("Go on")));
        }
    }

    /// The note that is open now.
    pub fn told(&self) -> Option<&Note> {
        self.note.as_ref().map(|(n, _)| n).filter(|_| self.speaks())
    }

    /// This very note was already shown.
    pub fn knows(&self, n: &Note) -> bool {
        self.note.as_ref().is_some_and(|(x, _)| x == n)
    }

    /// A note with its line and buttons is on the screen: a click on it must not take the focus
    /// from the program in front.
    pub fn has_buttons(&self) -> bool {
        self.popover.is_some()
    }

    pub fn close_note(&mut self) {
        (self.reply, self.end, self.go) = (None, None, None);
        if let Some(p) = self.popover.take() {
            p.close();
        }
        if let Some(w) = self.spot.take() {
            w.orderOut(None);
        }
    }

    pub fn show(&mut self, mtm: MainThreadMarker, mut s: State) {
        if s.look == Dots::Done {
            // what was done before this icon was there is no news
            if s.task != self.done.0 && self.drawn.is_some() {
                self.done.1 = Some(Instant::now());
            }
            self.done.0 = s.task;
            if self.done.1.is_none_or(|t| t.elapsed() > DONE) {
                s.look = Dots::Ready;
            }
        }
        let before = self.shown.replace(s.clone());
        if before.as_ref().is_none_or(|b| b.look != s.look) {
            self.since = Instant::now();
            self.rests = false;
        }
        if before.as_ref().is_none_or(|b| b.text != s.text) {
            if let Some(b) = self.item.button(mtm) {
                let text = NSString::from_str(&s.text);
                b.setToolTip(Some(&text));
                b.setAccessibilityLabel(Some(&text));
            }
        }
    }

    /// What goes on now; None: nothing is known yet.
    pub fn state(&self) -> Option<&State> {
        self.shown.as_ref()
    }

    /// It follows the voice now. During a task the icon itself is told nothing about the voice.
    pub fn hears(&self) -> bool {
        hand::RECORDING.load(Ordering::Relaxed) || self.shown.as_ref().is_some_and(|s| s.look == Dots::Listening)
    }

    /// Draws the next picture when it is time and the dots have changed.
    pub fn animate(&mut self, mtm: MainThreadMarker) {
        if self.rests || self.drawn.is_some_and(|t| t.elapsed() < STEP) {
            return;
        }
        let (look, level) = match (self.control, &self.shown) {
            (Some(_), _) if self.quiet => (Dots::Ready, 0.0),
            (Some(Banner::Active), _) => (Dots::Working, 0.0),
            (Some(Banner::Stopped), _) => (Dots::Ready, 0.0),
            (None, Some(s)) => (s.look, s.level),
            (None, None) => return,
        };
        let dt = self.drawn.replace(Instant::now()).map_or(1.0, |t| t.elapsed().as_secs_f32());
        // up at once, down slowly
        self.level = level.max(self.level * 0.9);
        let calm = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        let to = if calm { dots::still(look) } else { dots::frame(look, self.since.elapsed().as_secs_f32(), self.level) };
        if calm {
            self.lit = to;
        } else {
            dots::toward(&mut self.lit, &to, look, dt);
        }
        self.rests = (calm || !look.moves()) && self.lit == to;
        let Some(button) = self.item.button(mtm) else { return };
        // the wallpaper decides whether the menu bar is dark
        let dark = button.effectiveAppearance().name().to_string().contains("Dark");
        let pic = Some((look, dark, self.lit));
        if self.pic == pic {
            return;
        }
        self.pic = pic;
        if let Some(b) = self.control.filter(|_| !self.quiet && self.words.as_ref().is_none_or(|w| w.dark != dark)) {
            self.words = super::mac::Words::new(mtm, b.text(), dark);
        }
        button.setImage(super::mac::dots_picture(look, &self.lit, dark, self.words.as_ref()).as_deref());
    }
}

/// Every picture the menu bar may show, and a question and an answer as they drop from it,
/// drawn into PNG files without showing anything: `--menubar-snapshot FOLDER [dark]`.
pub fn snapshot(args: &[String]) -> i32 {
    /// How many pictures of a look, a tenth of a second apart, from the waiting cursor on.
    const SHOTS: usize = 18;
    /// And of the face on the panel, fifteen a second.
    use objc2::AnyThread;
    use objc2_app_kit::{NSAppearance, NSApplication, NSBackingStoreType, NSBitmapImageFileType, NSWindowStyleMask};
    use objc2_foundation::{NSDictionary, NSObject};
    let Some(dir) = args.first().map(std::path::PathBuf::from) else {
        eprintln!("--menubar-snapshot FOLDER [dark]");
        return 2;
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("{}: {}", dir.display(), e);
        return 1;
    }
    let mtm = MainThreadMarker::new().expect("the main thread");
    let _app = NSApplication::sharedApplication(mtm);
    let dark = args.iter().any(|a| a == "dark");
    let look = NSAppearance::appearanceNamed(&NSString::from_str(if dark { "NSAppearanceNameDarkAqua" } else { "NSAppearanceNameAqua" }));
    let picture = |name: &str, view: &NSView| -> Result<(), String> {
        // a window gives the view its layers and its scale; it never comes to the screen
        // SAFETY: plain creation of a window that Rust owns (not released when closed).
        let win = unsafe {
            let w = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), view.frame(), NSWindowStyleMask::Borderless, NSBackingStoreType::Buffered, false);
            w.setReleasedWhenClosed(false);
            w
        };
        win.setAppearance(look.as_deref());
        win.setOpaque(false);
        win.setBackgroundColor(Some(&NSColor::clearColor()));
        win.setContentView(Some(view));
        win.displayIfNeeded();
        let rep = view.bitmapImageRepForCachingDisplayInRect(view.bounds()).ok_or("no bitmap")?;
        view.cacheDisplayInRect_toBitmapImageRep(view.bounds(), &rep);
        let none = NSDictionary::<NSString, AnyObject>::new();
        // SAFETY: no properties are given.
        let png = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &none) }.ok_or("no PNG")?;
        let path = dir.join(format!("{}.png", name));
        std::fs::write(&path, png.to_vec()).map_err(|e| format!("{}: {}", path.display(), e))
    };
    let icon = |image: Option<Retained<NSImage>>| -> Option<Retained<NSView>> {
        let image = image?;
        let size = image.size();
        let v = NSImageView::imageViewWithImage(&image, mtm);
        v.setContentTintColor(Some(&NSColor::labelColor()));
        v.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(size.width.ceil() + 4.0, size.height.ceil() + 4.0)));
        Some(v.into_super().into_super())
    };
    let mut views: Vec<(String, Option<Retained<NSView>>)> = Vec::new();
    for (look, name) in Dots::ALL {
        let mut lit = dots::still(Dots::Ready);
        for k in 0..SHOTS {
            let words = (look == Dots::Working).then(|| super::mac::Words::new(mtm, Banner::Active.text(), dark)).flatten();
            dots::toward(&mut lit, &dots::frame(look, k as f32 * 0.1, [0.3, 1.0, 0.6, 0.1][k % 4]), look, if k == 0 { 0.033 } else { 0.1 });
            views.push((format!("{name}-{k:02}"), icon(super::mac::dots_picture(look, &lit, dark, words.as_ref()))));
        }
    }
    // nobody clicks a picture: anything may be the target
    let target: Retained<NSObject> = unsafe { msg_send![NSObject::alloc(), init] };
    let plain = Note { n: 1, text: String::new(), question: false, confirm: false, go_on: false, put_back: false, trouble: false, about: None };
    let (asks, confirm) = (Note { question: true, ..plain.clone() }, Note { question: true, confirm: true, ..plain.clone() });
    let (halt, back) = (Note { go_on: true, ..plain.clone() }, Note { put_back: true, ..plain.clone() });
    let stopped = tr!("Stopped: you clicked or pressed a key.\nTo go on from here, click below or say “go on”.");
    let done = tr!("Presentation made: 6 slides with pictures and a common style. The file is in Documents.");
    for (name, n, text) in [
        ("question", &confirm, tr!("Confirm: press “Send”?\nYou can also answer by voice: hold the key and say “yes” or “no”. Esc stops everything.").to_string()),
        ("answer", &plain, tr!("Done: Calculator shows 1000.").to_string()),
        ("answer-long", &plain, [done; 6].join("\n")),
        ("stopped", &halt, stopped.to_string()),
        ("files", &confirm, tr!("Confirm: change files, 18 in all?\n• 2 to the Trash from “Downloads”: “Player.dmg”, “Fonts.dmg”\n• 12 from “Downloads” to “Downloads › Documents” (new): “Bill 3.pdf”, “Offer.docx”, “Plan.pdf”, “Act.pdf” and 8 more\n• 4 from “Downloads” to “Downloads › Pictures” (new): “IMG_1.jpg”, “IMG_2.jpg”, “IMG_3.jpg”, “IMG_4.jpg”\nYou can also answer by voice: hold the key and say “yes” or “no”. Esc stops everything.").to_string()),
        ("put-back", &back, tr!("Downloads are sorted: documents and pictures are in their folders.\nTo undo it, click below or say “put the files back”.").to_string()),
        ("ask", &asks, tr!("What should the letter to Anna be about?\nType the answer, or hold the key and say it. Esc cancels.").to_string()),
    ] {
        let n = Note { text, ..n.clone() };
        views.push((name.into(), Some(note_view(mtm, &n, &panel::field(mtm, line_hint(&n), &target), &target).view)));
    }
    // made-up numbers: a picture must not tell whose plan it is
    let used = |used, ours, at_most| crate::usage::Usage { limit: crate::usage::Limit { kind: "seven_day".into(), used, resets_at: crate::usage::in_days(1.2) }, per_weight: None, ours, at_most, from: Some(crate::usage::in_days(if at_most { -0.5 } else { -5.8 })) };
    let (choices, _) = brain_menu(mtm, &target);
    for (name, speak, limits, update) in [("panel", true, vec![used(0.77, 0.021, false)], None), ("panel-early", false, vec![used(0.12, 0.01, true)], None), ("panel-new", true, vec![], None), ("panel-update", true, vec![used(0.77, 0.021, false)], Some("0.4.0"))] {
        let c = Content { status: if name == "panel-early" { tr!("Presentation made: 6 slides with pictures and a common style. The file is in Documents.").into() } else { trf!("Hold {} and speak", tr!("left\u{a0}⌥")) }, hint: (name != "panel-early").then(|| tr!("or click to type")), speak, brain: ("Claude Code".into(), "Sonnet".into()), limits, account: None, update: update.map(str::to_string) };
        let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0)));
        let (_, place) = panel::fill(mtm, &view, &c, &choices, &target);
        place.setImage(Small::still(Dots::Ready, 2.0).and_then(|p| super::mac::square(p, Small::SIDE)).as_deref());
        views.push((name.into(), Some(view)));
    }
    // the face at hand over every program
    let long = tr!("Open the presentation in Downloads, add a slide with the three questions we were asked most often this month, and tell me when it is ready");
    let tall = [long; 5].join(" ");
    for (name, look, says, text, near) in [
        ("pet", Dots::Ready, "", None, false),
        ("pet-key", Dots::Listening, "", None, false),
        ("pet-near", Dots::Ready, "", None, true),
        ("pet-listens", Dots::Listening, "", None, true),
        ("pet-problem", Dots::Problem, long, None, false),
        ("pet-problem-whole", Dots::Problem, long, None, false),
        ("pet-line", Dots::Ready, "", Some(""), false),
        ("pet-typed", Dots::Ready, "", Some(tr!("Open Notes")), false),
        ("pet-long", Dots::Ready, "", Some(long), false),
        ("pet-tall", Dots::Ready, "", Some(tall.as_str()), false),
        ("pet-speaks", Dots::Listening, "", Some(long), true),
    ] {
        tells::set_ear(Ear { listens: look == Dots::Listening, ..Ear::default() });
        views.push((name.into(), Some(super::pet::Pet::sample(mtm, look, says, text, (near, name == "pet-problem-whole", dark), &hand::Work::default()))));
    }
    // every moment of a command twice: on the line on the screen, and at the pointer
    let task = tr!("Open Notes");
    hand::set_going(Some(crate::pilot::Going { task: task.into(), asks: None }));
    let (free, now) = (hand::Work::default(), Instant::now());
    let (listens, recognizes) = (Ear { listens: true, ..Ear::default() }, Ear { recognizes: true, ..Ear::default() });
    let told = |bad, t: &str| Ear { told: Some((bad, t.into(), now)), ..Ear::default() };
    let ends = |bad, done, t: &str| hand::Work { end: Some((bad, t.into())), since: Some(now), done, ..Default::default() };
    let thinks = hand::Work { busy: true, ..Default::default() };
    let works = hand::Work { out: true, ..thinks.clone() };
    for (name, look, ear, so_far, work) in [
        ("listens", Dots::Listening, listens.clone(), "", &free),
        ("says", Dots::Listening, listens.clone(), task, &free),
        ("dictates", Dots::Listening, listens.clone(), long, &free),
        ("recognizes", Dots::Thinking, recognizes.clone(), "", &free),
        ("recognizes-says", Dots::Thinking, recognizes, task, &free),
        ("heard", Dots::Thinking, told(false, task), "", &free),
        ("missed", Dots::Problem, told(true, tr!("Did not catch that")), "", &free),
        ("thinks", Dots::Thinking, told(false, task), "", &thinks),
        ("works", Dots::Thinking, Ear::default(), "", &works),
        ("works-hears", Dots::Listening, listens, task, &works),
        ("stopped", Dots::Ready, Ear::default(), "", &ends(false, false, tr!("Stopped"))),
        ("failed", Dots::Problem, Ear::default(), "", &ends(true, false, tr!("Nothing changed on the screen"))),
        ("done", Dots::Done, Ear::default(), "", &ends(false, true, tr!("Done"))),
    ] {
        tells::set_ear(ear.clone());
        hand::hearing(so_far);
        views.push((format!("line-{name}"), Some(super::pet::Pet::sample(mtm, look, "", None, (false, false, dark), work))));
        // the agent's own cursor tells the deed and the end
        let own = match name {
            "works" => Some((super::draw::Look::Working, Some(tr!("Opening Calculator").to_string()))),
            "done" => Some((super::draw::Look::Done, Some(tr!("Done").to_string()))),
            _ => None,
        };
        let said = own.or(tells::at_pointer(tells::now(work, "").as_ref(), &ear, work, false));
        for octopus in [false, true] {
            views.push((format!("{}-{name}", if octopus { "octopus" } else { "pointer" }), said.clone().map(|(look, words)| super::mac::pointer_sample(mtm, look, words, octopus))));
        }
    }
    // nothing there is an answer too: the agent's own cursor speaks then
    views.retain(|(name, v)| v.is_some() || !(name.starts_with("pointer-") || name.starts_with("octopus-")));
    tells::set_ear(Ear::default());
    hand::hearing("");
    for (name, view) in views {
        let done = view.ok_or("no such picture".to_string()).and_then(|v| picture(&name, &v));
        if let Err(e) = done {
            eprintln!("{}: {}", name, e);
            return 1;
        }
    }
    println!("{}", dir.display());
    0
}
