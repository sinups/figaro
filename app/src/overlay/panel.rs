//! What drops from the menu bar icon at a click: a plate with the octopus and what goes
//! on now, tiles with icons, as in Control Centre,
//! and a bar with the plan's limit and this program's own part of it. `menubar` decides
//! when it is there and what it says.

use super::octo::Small;
use super::menubar::AnswerButton;
use crate::{tr, trf};
use crate::usage::Usage;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAccessibility, NSBox, NSBoxType, NSColor, NSEvent, NSEventMask, NSEventType, NSFont, NSFontWeightRegular, NSFontWeightSemibold, NSFocusRingType, NSImage, NSImageSymbolConfiguration, NSImageView, NSLineBreakMode, NSMenu, NSTextField, NSTitlePosition, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

#[derive(Clone, Debug, PartialEq)]
pub struct Content {
    /// What goes on now, in a line; under it, what a click there does.
    pub status: String,
    pub hint: Option<&'static str>,
    pub speak: bool,
    /// "Claude Code" and "Sonnet".
    pub brain: (String, String),
    /// The limits to show; empty until the first task.
    pub limits: Vec<Usage>,
    /// The limits belong to this account.
    pub account: Option<String>,
    /// A newer version that only waits for the click.
    pub update: Option<String>,
}

const WIDTH: f64 = 320.0;
const PAD: f64 = 14.0;
const GAP: f64 = 10.0;
const INNER: f64 = WIDTH - 2.0 * PAD;
const TILE: f64 = 56.0;
const CARD: f64 = 80.0;
/// How round the tiles are.
pub(super) const ROUND: f64 = 16.0;
const HERO: f64 = 92.0;
/// How much of the first tile is left to the words.
const WORDS: f64 = 164.0;
const FOOT: f64 = 62.0;
const UPDATE: f64 = 48.0;
const REPORT: f64 = 48.0;
/// The line to type in.
pub(super) const ENTRY: f64 = 40.0;

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

/// A rounded patch; its colour follows the light or dark look by itself.
fn patch(mtm: MainThreadMarker, r: NSRect, radius: f64, color: &NSColor) -> Retained<NSBox> {
    let b = NSBox::initWithFrame(NSBox::alloc(mtm), r);
    b.setBoxType(NSBoxType::Custom);
    b.setTitlePosition(NSTitlePosition::NoTitle);
    b.setBorderWidth(0.0);
    b.setCornerRadius(radius);
    b.setFillColor(color);
    b
}

/// The grey of a tile, and the stronger one of what lies on it. A named colour: one made
/// from another keeps the look, light or dark, that it was made in; the system fill colours need macOS 14.
fn tile_grey() -> Retained<NSColor> {
    NSColor::quaternaryLabelColor()
}

fn mark_grey() -> Retained<NSColor> {
    NSColor::tertiaryLabelColor()
}

define_class!(
    /// The plate with the face. A click brings the face out to type to, and it can be pulled out.
    #[unsafe(super(AnswerButton))]
    #[thread_kind = MainThreadOnly]
    #[name = "FigaroPlate"]
    struct Plate;

    impl Plate {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, down: &NSEvent) {
            let Some(w) = self.window() else { return };
            let from = down.locationInWindow();
            let what = NSEventMask::LeftMouseUp | NSEventMask::LeftMouseDragged;
            while let Some(e) = w.nextEventMatchingMask(what) {
                let p = e.locationInWindow();
                if e.r#type() == NSEventType::LeftMouseUp {
                    // SAFETY: the target and the action were set by `press`.
                    unsafe { self.performClick(None) };
                    return;
                }
                if (p.x - from.x).hypot(p.y - from.y) > 4.0 {
                    super::hand::call(super::hand::Call::Held);
                    return;
                }
            }
        }
    }
);

/// Draws the panel from the top down into `root`.
struct Painter<'a> {
    mtm: MainThreadMarker,
    root: &'a NSView,
    target: &'a AnyObject,
}

impl Painter<'_> {
    fn text(&self, s: &str, r: NSRect, size: f64, strong: bool, color: &NSColor) -> Retained<NSTextField> {
        let l = NSTextField::labelWithString(&NSString::from_str(s), self.mtm);
        // SAFETY: AppKit's own constants.
        let weight = unsafe { if strong { NSFontWeightSemibold } else { NSFontWeightRegular } };
        l.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
        l.setTextColor(Some(color));
        l.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        l.setFrame(r);
        self.root.addSubview(&l);
        l
    }

    fn icon(&self, symbol: &str, r: NSRect, size: f64, color: &NSColor) -> Retained<NSImageView> {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(symbol), None).unwrap_or_default();
        // SAFETY: AppKit's own constant.
        let how = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, unsafe { NSFontWeightSemibold });
        let image = image.imageWithSymbolConfiguration(&how).unwrap_or(image);
        let v = NSImageView::imageViewWithImage(&image, self.mtm);
        v.setContentTintColor(Some(color));
        v.setFrame(r);
        self.root.addSubview(&v);
        v
    }

    /// The whole of `r` can be clicked; `says` is for VoiceOver.
    fn press(&self, r: NSRect, says: &str, action: Sel) -> Retained<AnswerButton> {
        // SAFETY: plain `init` of a view, and the selectors are the delegate's own methods.
        self.place(unsafe { msg_send![AnswerButton::alloc(self.mtm), init] }, r, says, action)
    }

    fn place(&self, b: Retained<AnswerButton>, r: NSRect, says: &str, action: Sel) -> Retained<AnswerButton> {
        b.setTransparent(true);
        b.setFrame(r);
        b.setAccessibilityLabel(Some(&NSString::from_str(says)));
        unsafe {
            b.setTarget(Some(self.target));
            b.setAction(Some(action));
        }
        self.root.addSubview(&b);
        b
    }

    /// An icon in a circle, coloured while it is on, with a name and a value beside it.
    fn tile(&self, r: NSRect, symbol: &str, on: bool, name: &str, value: &str, action: Sel) -> Retained<AnswerButton> {
        const MARK: f64 = 34.0;
        let (behind, front) = if on { (NSColor::controlAccentColor(), NSColor::whiteColor()) } else { (mark_grey(), NSColor::labelColor()) };
        let (x, y) = (r.origin.x, r.origin.y);
        self.root.addSubview(&patch(self.mtm, r, ROUND, &tile_grey()));
        let circle = rect(x + 10.0, y + (r.size.height - MARK) / 2.0, MARK, MARK);
        self.root.addSubview(&patch(self.mtm, circle, MARK / 2.0, &behind));
        self.icon(symbol, circle, 14.0, &front);
        let (left, w) = (x + MARK + 18.0, r.size.width - MARK - 24.0);
        self.text(name, rect(left, y + 28.0, w, 17.0), 12.5, true, &NSColor::labelColor());
        self.text(value, rect(left, y + 11.0, w, 16.0), 11.5, false, &NSColor::secondaryLabelColor());
        self.press(r, &format!("{name}: {value}"), action)
    }

    /// An icon with its name under it.
    fn shortcut(&self, r: NSRect, symbol: &str, name: &str, about: &str, action: Sel) {
        let (x, y, w) = (r.origin.x, r.origin.y, r.size.width);
        self.root.addSubview(&patch(self.mtm, r, ROUND, &tile_grey()));
        self.icon(symbol, rect(x, y + 27.0, w, 26.0), 16.0, &NSColor::labelColor());
        let l = self.text(name, rect(x + 4.0, y + 9.0, w - 8.0, 15.0), 11.5, false, &NSColor::labelColor());
        l.setAlignment(objc2_app_kit::NSTextAlignment::Center);
        self.press(r, name, action).setToolTip(Some(&NSString::from_str(about)));
    }

    /// What goes on now, beside the octopus; the returned view is for the octopus itself.
    fn hero(&self, r: NSRect, says: &str, hint: Option<&str>) -> Retained<NSImageView> {
        self.root.addSubview(&patch(self.mtm, r, ROUND, &tile_grey()));
        // the octopus sits on the right, a little into the tile's edges: its picture has room for its arms
        let place = rect(r.origin.x + WORDS + 14.0 + (r.size.width - WORDS - 14.0 - Small::SIDE) / 2.0, r.origin.y + 6.0, Small::SIDE, Small::SIDE);
        let face = NSImageView::initWithFrame(NSImageView::alloc(self.mtm), place);
        face.setAccessibilityElement(false);
        self.root.addSubview(&face);
        // the key to hold is read at a glance; the outcome of a task is longer
        let size = if says.chars().count() <= 40 { 16.0 } else { 12.5 };
        let l = NSTextField::wrappingLabelWithString(&NSString::from_str(says), self.mtm);
        l.setSelectable(false);
        l.setFont(Some(&NSFont::systemFontOfSize_weight(size, unsafe { NSFontWeightSemibold })));
        l.setTextColor(Some(&NSColor::labelColor()));
        l.setMaximumNumberOfLines(4);
        if let Some(c) = l.cell() {
            c.setTruncatesLastVisibleLine(true);
        }
        l.setToolTip(Some(&NSString::from_str(says)));
        let w = WORDS;
        let h = l.sizeThatFits(NSSize::new(w, 400.0)).height.min(r.size.height - 12.0);
        let under = hint.map_or(0.0, |_| 20.0);
        let low = r.origin.y + ((r.size.height - h - under) / 2.0).round();
        l.setFrame(rect(r.origin.x + 16.0, low + under, w, h));
        self.root.addSubview(&l);
        if let Some(hint) = hint {
            self.text(hint, rect(r.origin.x + 14.0, low, w + 4.0, 15.0), 11.5, false, &NSColor::secondaryLabelColor());
        }
        // SAFETY: plain `init` of a view.
        let plate: Retained<Plate> = unsafe { msg_send![Plate::alloc(self.mtm), init] };
        self.place(plate.into_super(), r, tr!("Type to Figaro"), sel!(writeToIt:)).setToolTip(Some(&NSString::from_str(tr!("Click to type. Pull the octopus out to keep the line on the screen"))));
        face
    }

    /// A newer version, in the accent colour: the only thing here that asks for a click.
    fn update(&self, r: NSRect, version: &str) {
        let (x, y, w) = (r.origin.x, r.origin.y, r.size.width);
        self.root.addSubview(&patch(self.mtm, r, ROUND, &NSColor::controlAccentColor()));
        self.icon("arrow.down.circle.fill", rect(x + 12.0, y + 11.0, 26.0, 26.0), 18.0, &NSColor::whiteColor());
        let name = trf!("Update to {}", version);
        self.text(&name, rect(x + 48.0, y + 24.0, w - 60.0, 17.0), 12.5, true, &NSColor::whiteColor());
        self.text(tr!("Figaro will restart"), rect(x + 48.0, y + 8.0, w - 60.0, 15.0), 11.0, false, &NSColor::whiteColor());
        self.press(r, &name, sel!(installUpdate:));
    }

    /// A bug in the logo's orange, and a plea: diagnostics are how we learn what went wrong.
    fn report(&self, r: NSRect) {
        let (x, y, w) = (r.origin.x, r.origin.y, r.size.width);
        let [cr, cg, cb] = crate::logo::ORANGE.map(|v| v as f64 / 255.0);
        let orange = NSColor::colorWithSRGBRed_green_blue_alpha(cr, cg, cb, 1.0);
        self.root.addSubview(&patch(self.mtm, r, ROUND, &tile_grey()));
        self.icon("ladybug.fill", rect(x + 12.0, y + 11.0, 26.0, 26.0), 17.0, &orange);
        let name = tr!("Send a report");
        self.text(name, rect(x + 48.0, y + 24.0, w - 76.0, 17.0), 12.5, true, &NSColor::labelColor());
        self.text(tr!("It helps us a lot"), rect(x + 48.0, y + 8.0, w - 76.0, 15.0), 11.0, false, &NSColor::secondaryLabelColor());
        self.icon("chevron.right", rect(x + w - 26.0, y + 16.0, 14.0, 16.0), 11.0, &NSColor::tertiaryLabelColor());
        self.press(r, name, sel!(sendReport:)).setToolTip(Some(&NSString::from_str(tr!("Diagnostics go to the makers of Figaro. Keys, mail and names are taken out"))));
    }

    /// How full a limit is: this program's part first, then everything else.
    fn limit(&self, r: NSRect, u: &Usage, account: Option<&str>) {
        const BAR: f64 = 8.0;
        let (x, y, w) = (r.origin.x + 14.0, r.origin.y, r.size.width - 28.0);
        let (orange, blue) = (NSColor::systemOrangeColor(), NSColor::systemBlueColor());
        let card = patch(self.mtm, r, ROUND, &tile_grey());
        // the fine print is for who looks for it
        let more = [Some(u.limit.words()), Some(u.counted()), account.map(str::to_string)].into_iter().flatten().collect::<Vec<_>>().join("\n");
        card.setToolTip(Some(&NSString::from_str(&more)));
        self.root.addSubview(&card);
        let right = |s: &str, y: f64| {
            let l = self.text(s, rect(x + w - 80.0, y, 80.0, 17.0), 12.5, true, &NSColor::labelColor());
            l.setAlignment(objc2_app_kit::NSTextAlignment::Right);
        };
        self.text(u.title(), rect(x, y + 51.0, w - 84.0, 17.0), 12.5, true, &NSColor::labelColor());
        right(&trf!("{:.0}%", u.limit.used * 100.0), y + 51.0);

        let at = y + 36.0;
        self.root.addSubview(&patch(self.mtm, rect(x, at, w, BAR), BAR / 2.0, &mark_grey()));
        let (used, ours) = widths(u, w);
        // the part of the others lies under ours, so that both ends are round
        if used > ours {
            self.root.addSubview(&patch(self.mtm, rect(x, at, used, BAR), BAR / 2.0, &blue));
        }
        if ours > 0.0 {
            self.root.addSubview(&patch(self.mtm, rect(x, at, ours, BAR), BAR / 2.0, &orange));
        }
        // what each colour is, with its number
        let mut left = x;
        for (color, said) in [(&orange, format!("Figaro {}", u.ours_words())), (&blue, format!("{} {}", tr!("Other sessions"), u.others_words()))] {
            self.root.addSubview(&patch(self.mtm, rect(left, y + 15.0, 7.0, 7.0), 3.5, color));
            let l = self.text(&said, rect(left + 11.0, y + 11.0, w / 2.0, 15.0), 11.5, false, &NSColor::labelColor());
            l.sizeToFit();
            left += 11.0 + l.frame().size.width + 14.0;
        }
    }
}

/// A line to type an answer in.
pub fn field(mtm: MainThreadMarker, hint: &str, target: &AnyObject) -> Retained<NSTextField> {
    let f = NSTextField::textFieldWithString(&NSString::from_str(""), mtm);
    f.setPlaceholderString(Some(&NSString::from_str(hint)));
    f.setAccessibilityLabel(Some(&NSString::from_str(hint)));
    f.setBezeled(false);
    f.setBordered(false);
    f.setDrawsBackground(false);
    f.setFocusRingType(NSFocusRingType::None);
    f.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    if let Some(c) = f.cell() {
        c.setUsesSingleLineMode(true);
        c.setScrollable(true);
    }
    // SAFETY: the delegate's own methods, and it lives forever. Return sends the action.
    unsafe {
        f.setTarget(Some(target));
        f.setAction(Some(sel!(sendTyped:)));
        let _: () = msg_send![&f, setDelegate: target];
    }
    f
}

/// The button at the end of the line: it speaks while nothing is typed, sends what is typed, and
/// ends the recording.
pub struct End {
    behind: Retained<NSBox>,
    icons: [Retained<NSImageView>; 3],
    button: Retained<AnswerButton>,
    now: std::cell::Cell<usize>,
}

impl End {
    /// `typed`: there is something to send; `hears`: the voice is being recorded.
    pub fn show(&self, typed: bool, hears: bool) {
        let k = if hears { 2 } else if typed { 1 } else { 0 };
        if self.now.replace(k) == k {
            return;
        }
        self.behind.setHidden(k == 0);
        self.behind.setFillColor(&*if k == 1 { orange() } else { NSColor::labelColor() });
        for (n, i) in self.icons.iter().enumerate() {
            i.setHidden(n != k);
        }
        let (says, action) = [(tr!("Speak"), sel!(talkAnswer:)), (tr!("Send  ↩"), sel!(sendTyped:)), (tr!("That is all, carry it out"), sel!(talkAnswer:))][k];
        self.button.setAccessibilityLabel(Some(&NSString::from_str(says)));
        self.button.setToolTip(Some(&NSString::from_str(says)));
        // SAFETY: the delegate's own methods.
        unsafe { self.button.setAction(Some(action)) };
    }
}

/// The colour of what is pressed: the same as on the line at hand.
pub(super) fn orange() -> Retained<NSColor> {
    let [r, g, b] = crate::logo::ORANGE.map(|v| v as f64 / 255.0);
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

/// Puts the line to type in at `r`, with its button.
pub(super) fn entry(mtm: MainThreadMarker, root: &NSView, r: NSRect, field: &NSTextField, target: &AnyObject) -> End {
    const SEND: f64 = 26.0;
    let (x, y, w) = (r.origin.x, r.origin.y, r.size.width);
    field.setFrame(rect(x + 12.0, y + (ENTRY - 18.0) / 2.0, w - SEND - 28.0, 18.0));
    root.addSubview(&patch(mtm, r, ENTRY / 2.0, &tile_grey()));
    root.addSubview(field);
    let p = Painter { mtm, root, target };
    let at = rect(x + w - SEND - 7.0, y + (ENTRY - SEND) / 2.0, SEND, SEND);
    let behind = patch(mtm, at, SEND / 2.0, &orange());
    root.addSubview(&behind);
    let icons = [
        p.icon("mic", at, 13.0, &NSColor::labelColor()),
        p.icon("arrow.up", at, 12.0, &NSColor::whiteColor()),
        p.icon("stop.fill", at, 9.0, &NSColor::textBackgroundColor()),
    ];
    let end = End { behind, icons, button: p.press(at, "", sel!(sendTyped:)), now: std::cell::Cell::new(9) };
    end.show(false, false);
    end
}

/// The widths of all that is used and of our own part, on a bar `w` wide. Ours is never
/// too small to see, nor wider than all.
fn widths(u: &Usage, w: f64) -> (f64, f64) {
    let used = (u.limit.used.clamp(0.0, 1.0) * w).max(8.0);
    (used, if u.ours > 0.0 { (u.ours * w).clamp(8.0, used) } else { 0.0 })
}

/// Puts `c` into `root` in place of what was there; returns its size and the view for the face. `brains` opens from the brain's tile.
pub fn fill(mtm: MainThreadMarker, root: &NSView, c: &Content, brains: &NSMenu, target: &AnyObject) -> (NSSize, Retained<NSImageView>) {
    for v in root.subviews() {
        v.removeFromSuperview();
    }
    let cards = c.limits.len().max(1) as f64;
    let empty = c.limits.is_empty();
    let middle = if empty { 40.0 } else { cards * CARD + (cards - 1.0) * GAP };
    let size = NSSize::new(WIDTH, PAD + HERO + GAP + TILE + GAP + middle + GAP + FOOT + GAP + REPORT + PAD + c.update.as_ref().map_or(0.0, |_| UPDATE + GAP));
    root.setFrameSize(size);
    let p = Painter { mtm, root, target };
    let mut y = size.height - PAD - HERO;
    let face = p.hero(rect(PAD, y, INNER, HERO), &c.status, c.hint);

    if let Some(v) = &c.update {
        y -= GAP + UPDATE;
        p.update(rect(PAD, y, INNER, UPDATE), v);
    }

    y -= GAP + TILE;
    let half = (INNER - GAP) / 2.0;
    let (symbol, value) = if c.speak { ("speaker.wave.2.fill", tr!("Aloud")) } else { ("speaker.slash.fill", tr!("In text")) };
    p.tile(rect(PAD, y, half, TILE), symbol, c.speak, tr!("Replies"), value, sel!(toggleSpeak:)).setToolTip(Some(&NSString::from_str(tr!("Figaro says its answers and questions aloud. Click to turn it on or off."))));
    let brain = p.tile(rect(PAD + half + GAP, y, half, TILE), "brain", false, &c.brain.0, &c.brain.1, sel!(showChoices:));
    // SAFETY: a menu made by `menubar`, on the main thread.
    unsafe { brain.setMenu(Some(brains)) };

    for u in &c.limits {
        y -= GAP + CARD;
        p.limit(rect(PAD, y, INNER, CARD), u, c.account.as_deref());
    }
    if empty {
        y -= GAP + middle;
        p.root.addSubview(&patch(mtm, rect(PAD, y, INNER, middle), ROUND, &tile_grey()));
        p.text(tr!("Claude limit: known after a task"), rect(PAD + 14.0, y + 12.0, INNER - 28.0, 16.0), 11.5, false, &NSColor::secondaryLabelColor());
    }

    y -= GAP + REPORT;
    p.report(rect(PAD, y, INNER, REPORT));

    y -= GAP + FOOT;
    let third = (INNER - 2.0 * GAP) / 3.0;
    let all = [("macwindow", tr!("Open"), tr!("Open Figaro"), sel!(openWindow:)), ("gearshape.fill", tr!("Settings"), tr!("Open the settings"), sel!(openSettings:)), ("power", tr!("Turn off"), tr!("Turn off voice commands"), sel!(voiceOff:))];
    for (n, (symbol, name, about, action)) in all.into_iter().enumerate() {
        p.shortcut(rect(PAD + n as f64 * (third + GAP), y, third, FOOT), symbol, name, about, action);
    }
    (size, face)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_part_is_seen_and_never_longer_than_all() {
        let u = |used, ours| Usage { limit: crate::usage::Limit { kind: "seven_day".into(), used, resets_at: 0 }, per_weight: None, ours, at_most: false, from: None };
        assert_eq!(widths(&u(0.5, 0.1), 200.0), (100.0, 20.0));
        assert_eq!(widths(&u(0.77, 0.001), 200.0), (154.0, 8.0));
        assert_eq!(widths(&u(0.0, 0.01), 200.0), (8.0, 8.0));
        assert_eq!(widths(&u(0.5, 0.0), 200.0).1, 0.0);
    }
}
