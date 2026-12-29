//! What the reflexes can ask the system: an Accessibility snapshot and element
//! search, OCR of a region, and the hands (an actuator for DSL commands).

use super::Rect;
use crate::dsl::{Command, To};
use crate::exec::{ExecError, Executor, PictureMap};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct AxSnapshot {
    pub app: String,
    pub bundle: String,
    pub window_title: String,
    pub focused_role: String,
    /// The focused field is a page's and takes several lines (Windows tells).
    pub several_lines: bool,
    pub focused_title: String,
    pub focused_frame: Option<Rect>,
    /// `sheet`, `dialog` (AXDialog, AXSystemDialog) or the focused window's subrole.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub window_kind: String,
    /// The focused element is a password field (AXSecureTextField).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub secure_field: bool,
    /// The focused text element's value, for checking typed text. Never written to
    /// the journal or sent out; empty for secure fields and non-text elements.
    #[serde(skip)]
    pub focused_value: Option<String>,
    /// There is text in it already: said without telling the text.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub focused_filled: bool,
    /// What Return presses in the focused window or its sheet: the default button's
    /// title. Empty when the window has none or the system does not tell.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub default_button: String,
    /// The file or folder the focused window shows, when the app tells (a document,
    /// a Finder window).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub document: String,
}

impl AxSnapshot {
    pub fn modal(&self) -> bool {
        matches!(self.window_kind.as_str(), "sheet" | "dialog")
    }
    pub fn text_role(&self) -> bool {
        TEXT_FIELDS.contains(&self.focused_role.as_str())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AxQuery {
    #[serde(default)]
    pub role: Option<String>,
    /// Matched (case-insensitive, substring) against title, description and value.
    #[serde(default)]
    pub title: Option<String>,
    /// Exact, case-sensitive application identifier; never a persistent native handle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Exact (case-insensitive) name of a containing group, toolbar or pane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inside: Option<String>,
    /// Match the whole title, case-insensitively; old queries retain substring matching.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exact: bool,
}

/// A control of the focused window the planner can aim at by name.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AxElement {
    pub role: String,
    /// Title, description, placeholder or short value: what a person would call it.
    pub title: String,
    /// «on», «off», «mixed», «selected», «disabled»; empty when there is nothing to say.
    pub state: String,
    /// Desktop points.
    pub frame: Rect,
    /// The nearest named group, toolbar or pane it is in: what tells two «Home» apart.
    pub inside: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
}

#[derive(Debug, Default)]
pub struct Listing {
    pub items: Vec<AxElement>,
    /// A limit stopped the walk: the window has, or may have, more.
    pub more: bool,
    /// Names of the controls further along the page, which `reveal` can bring into view.
    pub beyond: Vec<String>,
}

/// How many of those are told, at most.
#[cfg(target_os = "windows")]
pub const BEYOND_MOST: usize = 40;

/// A name short enough for the list; a cut one ends with «…», so it is not taken for the whole.
pub fn short_title(t: &str) -> String {
    const MAX: usize = 60;
    let t = t.trim();
    if t.chars().count() <= MAX {
        return t.to_string();
    }
    t.chars().take(MAX - 1).collect::<String>().trim_end().to_string() + "…"
}

/// What a control's state is called for the planner.
pub fn state_words(enabled: Option<bool>, toggled: Option<i64>, selected: Option<bool>) -> String {
    let toggled = toggled.map(|t| match t {
        0 => "off",
        1 => "on",
        _ => "mixed",
    });
    let selected = (selected == Some(true) && toggled.is_none()).then_some("selected");
    let disabled = (enabled == Some(false)).then_some("disabled");
    [toggled, selected, disabled].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// A slider's value among what it can be: «40 of 0–100».
pub fn range_words(v: f64, min: f64, max: f64) -> String {
    let n = |v: f64| (v * 1000.0).round() / 1000.0;
    if min < max { format!("{} of {}–{}", n(v), n(min), n(max)) } else { n(v).to_string() }
}

/// How a control brought to `want` answers: done, done as near as its steps allow, or not at all.
pub fn set_value_words(before: f64, now: f64, want: f64, min: f64, max: f64) -> Result<String, String> {
    let near = ((max - min).abs() * 0.001).max(1e-6);
    let words = range_words(now, min, max);
    if (now - want).abs() <= near {
        Ok(format!("it is {}", words))
    } else if (now - want).abs() < (before - want).abs() - 1e-9 {
        Ok(format!("it is {}, the nearest it takes to {}", words, want))
    } else {
        Err(format!("It stayed at {}; move it with the pointer or the arrow keys.", words))
    }
}

/// Fields text goes into.
pub const TEXT_FIELDS: &[&str] = &["AXTextField", "AXTextArea", "AXSearchField", "AXComboBox"];

/// May the field's text be replaced with `new`? A long text is never lost to one step,
/// and a line break in a one-line field would be Return.
pub fn may_fill(role: &str, old: &str, new: &str) -> Result<(), String> {
    let area = role == "AXTextArea";
    if new.contains('\n') && !area {
        return Err("The field takes one line: no \\n in it.".into());
    }
    if (area || old.contains('\n')) && !old.trim().is_empty() && !same_text(old, new) {
        return Err("There is text in it already, and it is not a one-line field: set would lose it. Click where the new text goes and type, or select what must go first.".into());
    }
    Ok(())
}

/// Is what was clicked a program of its own beside the one in front? Not a part of it (a
/// helper, a site installed as a program), and not of macOS: the Dock, the menu bar and the
/// panels for files are drawn by its own processes and take no keys from a program.
pub fn other_program(clicked: &str, front: &str) -> bool {
    let part = |a: &str, b: &str| a == b || a.strip_prefix(b).is_some_and(|rest| rest.starts_with('.'));
    !clicked.is_empty() && !front.is_empty() && !clicked.starts_with("com.apple.") && !part(clicked, front) && !part(front, clicked)
}

/// The same but for spaces: a field may trim or turn them.
pub fn same_text(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

/// Is `now` what was typed with letters of it lost, and nothing put in by the field itself?
pub fn lost_letters(now: &str, typed: &str) -> bool {
    let mut left = typed.chars();
    let part = now.chars().all(|c| left.any(|t| t == c));
    // a number put in shape («75.0» as «75») is the field's own doing
    part && !now.is_empty() && now.chars().count() < typed.chars().count() && !same_text(now, typed) && typed.chars().any(char::is_alphabetic)
}

/// The item called `want` among `names`: exactly, else whatever its case.
pub fn item_called(names: &[String], want: &str) -> Result<usize, String> {
    let find = |same: &dyn Fn(&str) -> bool| names.iter().enumerate().filter(|(_, n)| same(n.trim())).map(|(i, _)| i).collect::<Vec<_>>();
    let mut hits = find(&|n| n == want.trim());
    if hits.is_empty() {
        hits = find(&|n| n.to_lowercase() == want.trim().to_lowercase());
    }
    match hits.as_slice() {
        [i] => Ok(*i),
        [] => {
            let all: Vec<String> = names.iter().filter(|n| !n.trim().is_empty()).take(40).map(|n| format!("«{}»", n.trim())).collect();
            Err(format!("There is no «{}» in the list. It has: {}.", want, all.join(", ")))
        }
        _ => Err(format!("{} items are called «{}»; click the list and choose by sight.", hits.len(), want)),
    }
}

/// A name of a menu as it is compared: case, the «…» of a dialog and spaces left out.
pub fn menu_name(s: &str) -> String {
    s.trim().trim_end_matches('…').trim_end_matches("...").trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Which of the menu items, each given by its names from the menu bar down, `want`
/// A keyboard shortcut as a menu shows it: the key and the modifiers, ⌘ among them.
/// `None` for keys no menu item has (Return, Delete, a bare letter).
#[derive(Debug, PartialEq)]
pub struct Shortcut {
    pub key: String,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn shortcut(combo: &str) -> Option<Shortcut> {
    let (mut cmd, mut s) = (false, Shortcut { key: String::new(), shift: false, alt: false, ctrl: false });
    for k in combo.split('+').map(|k| k.trim().to_lowercase()) {
        match k.as_str() {
            "cmd" | "command" | "⌘" | "meta" => cmd = true,
            "shift" | "⇧" => s.shift = true,
            "alt" | "option" | "opt" | "⌥" => s.alt = true,
            "ctrl" | "control" | "⌃" => s.ctrl = true,
            _ if s.key.is_empty() && k.chars().count() == 1 => s.key = k,
            _ => return None,
        }
    }
    (cmd && !s.key.is_empty()).then_some(s)
}

/// Does a menu item's shortcut (`AXMenuItemCmdChar`, `AXMenuItemCmdModifiers`: 1 ⇧, 2 ⌥,
/// 4 ⌃, 8 no ⌘) say `s`?
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn shortcut_is(s: &Shortcut, key: &str, mods: i64) -> bool {
    mods & 8 == 0 && key.to_lowercase() == s.key && (mods & 1 != 0) == s.shift && (mods & 2 != 0) == s.alt && (mods & 4 != 0) == s.ctrl
}

/// names. A whole path is matched from the top, a shorter one by its end: `New Slide`
/// finds `Insert > New Slide`. Several fit: the one the path names whole, or an error.
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn menu_item(items: &[Vec<String>], want: &[String]) -> Result<usize, String> {
    let want: Vec<String> = want.iter().map(|w| menu_name(w)).collect();
    let names = |i: usize| -> Vec<String> { items[i].iter().map(|n| menu_name(n)).collect() };
    let whole: Vec<usize> = (0..items.len()).filter(|&i| names(i) == want).collect();
    let ends: Vec<usize> = (0..items.len()).filter(|&i| names(i).ends_with(&want)).collect();
    let shown = |i: &usize| format!("«{}»", items[*i].join(" > "));
    match (whole.as_slice(), ends.as_slice()) {
        ([i], _) | ([], [i]) => Ok(*i),
        ([], []) => {
            // what there is: the menus of the bar, or the items of the one named first
            let top = items.iter().filter(|p| p.len() == 2 && menu_name(&p[0]) == want[0]).map(|p| format!("«{}»", p[1])).collect::<Vec<_>>();
            let bar = items.iter().filter_map(|p| p.first()).fold(Vec::<String>::new(), |mut v, n| {
                if !v.contains(n) {
                    v.push(n.clone());
                }
                v
            });
            if want.len() > 1 && !top.is_empty() {
                Err(format!("The menu «{}» has no «{}». It has: {}.", items.iter().find(|p| menu_name(&p[0]) == want[0]).map(|p| p[0].as_str()).unwrap_or_default(), want[1..].join(" > "), top.into_iter().take(40).collect::<Vec<_>>().join(", ")))
            } else {
                Err(format!("No menu item «{}». The menu bar has: {}.", want.join(" > "), bar.iter().map(|n| format!("«{}»", n)).collect::<Vec<_>>().join(", ")))
            }
        }
        (_, many) => Err(format!("Several menu items fit: {}; name the whole path.", many.iter().take(6).map(shown).collect::<Vec<_>>().join(", "))),
    }
}

/// Roles worth listing: what can be clicked or typed into.
pub const CONTROL_ROLES: &[&str] = &[
    "AXButton",
    "AXMenuButton",
    "AXPopUpButton",
    "AXCheckBox",
    "AXRadioButton",
    "AXTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "AXLink",
    "AXMenuItem",
    "AXMenuBarItem",
    "AXTab",
    "AXCell",
    "AXRow",
    "AXSlider",
    "AXIncrementor",
    "AXDisclosureTriangle",
];

impl AxQuery {
    pub fn name_fits(&self, title: &str) -> bool {
        self.title.as_ref().is_none_or(|t| if self.exact { title.trim().to_lowercase() == t.trim().to_lowercase() } else { has(title, t) })
    }

    pub fn id_fits(&self, id: &str) -> bool {
        self.id.as_ref().is_none_or(|want| !want.is_empty() && want == id)
    }

    pub fn inside_fits(&self, inside: &str) -> bool {
        // the list cuts a container's name: both sides are cut the same way
        let name = |t: &str| short_title(t).to_lowercase();
        self.inside.as_ref().is_none_or(|want| !want.trim().is_empty() && name(want) == name(inside))
    }

    /// Does the element under the point fit what the step expects?
    pub fn fits(&self, h: &AxHit) -> bool {
        if !self.inside_fits(&h.inside) {
            return false;
        }
        // the hit is often a label or an icon inside the control the step names
        let mut titled = self.title.is_none();
        std::iter::once((&h.role, &h.title, &h.id)).chain(h.around.iter().map(|(r, t, id)| (r, t, id))).any(|(role, title, id)| {
            titled |= self.title.is_some() && self.name_fits(title);
            // the id is the control's own, not its label's
            titled && self.id_fits(id) && self.role.as_ref().is_none_or(|r| role.eq_ignore_ascii_case(r))
        })
    }
}

/// Controls `AXPress` handles well: native AppKit ones.
/// Text fields, web content and Electron get a pointer click.
pub const NATIVE_PRESS: &[&str] =
    &["AXButton", "AXCheckBox", "AXRadioButton", "AXPopUpButton", "AXMenuButton", "AXMenuItem", "AXMenuBarItem", "AXDisclosureTriangle"];

/// Also pressed without the pointer on Windows, where UI Automation selects tabs, list
/// and tree items and follows links through patterns of their own.
pub const UIA_PRESS: &[&str] = &["AXTab", "AXCell", "AXRow", "AXLink"];

/// Controls whose click opens a menu. While a menu bar menu is open macOS reports
/// another app in front (UserNotificationCenter), so that is no surprise after them.
pub const MENU_OPENERS: &[&str] = &["AXMenuBarItem", "AXMenuButton", "AXPopUpButton", "AXMenuExtra"];

/// The element under a point, as Accessibility sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AxHit {
    pub role: String,
    /// Title, else description, else value.
    pub title: String,
    pub frame: Option<Rect>,
    /// `AXEnabled`; true when the element does not say.
    pub enabled: bool,
    /// Lists `AXPress` among its actions.
    pub pressable: bool,
    /// Inside an `AXWebArea`: a browser page or an Electron app.
    pub in_web: bool,
    /// Bundle id of the app the element belongs to (exe name on Windows); empty when unknown.
    pub bundle: String,
    /// What it is inside of, nearest first: (role, title, id) of a few parents.
    pub around: Vec<(String, String, String)>,
    /// The app's own id for it (`AXIdentifier`, UI Automation's AutomationId: a web
    /// page's `id`); empty when it has none.
    pub id: String,
    /// Nearest named container; kept separate from the short label/control ancestry.
    pub inside: String,
}

impl AxHit {
    /// A control that does something when clicked, or a part of one.
    pub fn acts(&self) -> bool {
        let one = |r: &str| NATIVE_PRESS.contains(&r) || r == "AXLink";
        one(&self.role) || self.around.iter().any(|(r, ..)| one(r))
    }

    /// Pressed through Accessibility instead of the pointer.
    pub fn native_button(&self) -> bool {
        let role = self.role.as_str();
        self.pressable && !self.in_web && (NATIVE_PRESS.contains(&role) || cfg!(target_os = "windows") && UIA_PRESS.contains(&role))
    }
    pub fn opens_menu(&self) -> bool {
        MENU_OPENERS.contains(&self.role.as_str())
    }
    pub fn describe(&self) -> String {
        if self.title.is_empty() {
            self.role.clone()
        } else {
            format!("{} «{}»", self.role, self.title)
        }
    }
}

pub trait AxProbe: Send {
    fn snapshot(&mut self) -> Result<AxSnapshot, String>;
    /// Controls of the focused window, at most `limit`, in reading order. The
    /// default knows none: a probe without a tree to walk.
    fn elements(&mut self, _limit: usize) -> Result<Listing, String> {
        Ok(Listing::default())
    }
    /// The topmost element of another app under `pt` (desktop points). The
    /// default cannot tell (an error), which is not «nothing there».
    fn element_at(&mut self, _pt: (f64, f64)) -> Result<Option<AxHit>, String> {
        Err("no hit test on this system".into())
    }
    /// Is the control `q` under `pt` although the hit test stopped at something else: the
    /// page or pane it is in, or a picture inside it? Not for what lies over the control.
    fn is_under(&mut self, _q: &AxQuery, _pt: (f64, f64)) -> bool {
        false
    }
    /// Does a list of the browser itself (what it kept from other forms) hang under this
    /// field of a page? It covers the fields below.
    fn list_under(&mut self, _field: &Rect) -> bool {
        false
    }
    /// Brings the one control of this name that is out of view into it, without the pointer.
    /// `false`: there is none, or more than one.
    fn reveal(&mut self, _name: &str) -> Result<bool, String> {
        Ok(false)
    }
    /// Are the words on something that is in view now? `None`: this probe cannot tell.
    fn in_view(&mut self, _words: &str) -> Option<bool> {
        None
    }
    /// Is there an element matching `q` in the focused window?
    fn has_element(&mut self, q: &AxQuery) -> Result<Found, String>;
    /// A known enabled/disabled state, not an assumed default when the provider omits it.
    fn has_enabled(&mut self, _q: &AxQuery, _enabled: bool) -> Result<Found, String> {
        Err("This probe cannot read an element's enabled state.".into())
    }
}

pub trait OcrProbe: Send {
    /// Text lines found inside `region` (desktop points) on the screen now.
    fn read(&mut self, region: Rect) -> Result<Vec<String>, String>;
    /// The lines of text in a picture and their boxes in its pixels.
    fn places(&mut self, _picture: image::RgbImage) -> Result<Vec<super::print::Line>, String> {
        Err("no text recognition on this screen".into())
    }
    /// Where the window in front is, desktop points. None: the picture is of one window.
    fn window(&self) -> Option<Rect> {
        None
    }
}

pub trait Actuator: Send {
    /// Run one command; coordinates are picture pixels of `map` (the decision frame).
    fn run(&mut self, cmd: &Command, map: &PictureMap) -> Result<(), ExecError>;
    fn release_all(&mut self) -> Result<(), ExecError>;
    fn held(&self) -> Vec<String>;
    /// Pointer position, desktop points.
    fn cursor_pt(&self) -> (f64, f64);
    /// `AXPress` on the control of `role` under `pt`; the pointer stays where it is.
    fn press(&mut self, pt: (f64, f64), role: &str) -> Result<(), ExecError>;
    /// Bring the control under `pt` to a state through Accessibility; says what it is now.
    /// `None`: a text field left as it was, since text written so would not reach its
    /// program (a web page, a program's own controls). It is filled by a click and typing.
    fn set(&mut self, pt: (f64, f64), to: To) -> Result<Option<String>, ExecError>;
    /// An item of the front app's menu bar pressed by its names (`File`, `New`); says
    /// what was pressed. No pointer, no picture.
    fn menu(&mut self, path: &[String]) -> Result<String, ExecError> {
        Err(ExecError::Failed(format!("The menu «{}» cannot be reached here.", path.join(" > "))))
    }
    /// Work at a pace the person can follow (when it shows what it is doing).
    fn visible(&mut self, _on: bool) {}
    /// Does the real pointer go to every target, also of a press through Accessibility? Then it
    /// is the only cursor: the drop stays at it and has no arrow of its own.
    fn one_cursor(&self) -> bool {
        false
    }
    /// The agent's cursor has already flown to the target: the pointer goes there at once.
    fn flown(&mut self, _on: bool) {}
    /// The pointer goes to `to`, so that it can be followed by eye. Programs learn of it only
    /// with the press: nothing on the way there lights up or opens.
    fn glide(&mut self, _to: (f64, f64)) -> Result<(), ExecError> {
        Ok(())
    }
}

/// The real hands: the existing executor.
impl Actuator for Executor {
    fn run(&mut self, cmd: &Command, map: &PictureMap) -> Result<(), ExecError> {
        self.map = *map;
        // The runner has already checked the person's input up to now (freshness);
        // from here on it interrupts the command.
        self.arm(std::time::Instant::now());
        Executor::run(self, cmd)
    }
    fn release_all(&mut self) -> Result<(), ExecError> {
        Executor::release_all(self)
    }
    fn held(&self) -> Vec<String> {
        self.held_modifiers()
    }
    fn cursor_pt(&self) -> (f64, f64) {
        let (x, y) = self.cursor_in_picture();
        self.map.to_points(x, y)
    }
    fn press(&mut self, pt: (f64, f64), role: &str) -> Result<(), ExecError> {
        // a stop asked for while the agent's cursor was on its way
        self.arm(std::time::Instant::now());
        self.poll_stop()?;
        if self.settings.dry_run {
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        return super::macos::press_at(pt, role).map_err(ExecError::Failed);
        #[cfg(target_os = "windows")]
        return super::windows::press_at(pt, role).map_err(ExecError::Failed);
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        return Err(ExecError::Failed(format!("Pressing {} at {:?} without the pointer needs macOS or Windows.", role, pt)));
    }
    fn set(&mut self, pt: (f64, f64), to: To) -> Result<Option<String>, ExecError> {
        self.arm(std::time::Instant::now());
        self.poll_stop()?;
        if self.settings.dry_run {
            return Ok(Some(String::new()));
        }
        #[cfg(target_os = "macos")]
        use super::macos::set_at;
        #[cfg(target_os = "windows")]
        use super::windows::set_at;
        set_at(pt, to).map_err(ExecError::Failed)
    }
    fn menu(&mut self, path: &[String]) -> Result<String, ExecError> {
        self.arm(std::time::Instant::now());
        self.poll_stop()?;
        if self.settings.dry_run {
            return Ok(format!("pressed «{}»", path.join(" > ")));
        }
        #[cfg(target_os = "macos")]
        return super::macos::menu_at(path).map_err(ExecError::Failed);
        #[cfg(target_os = "windows")]
        return super::windows::menu_at(path).map_err(ExecError::Failed);
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        return Err(ExecError::Failed(format!("The menu «{}» needs macOS or Windows.", path.join(" > "))));
    }
    fn visible(&mut self, on: bool) {
        self.visible = on;
    }
    fn one_cursor(&self) -> bool {
        cfg!(target_os = "macos") && !self.settings.dry_run
    }
    fn flown(&mut self, on: bool) {
        self.flown = on;
    }
    fn glide(&mut self, to: (f64, f64)) -> Result<(), ExecError> {
        // the first thing a step does: an Esc pressed before it stopped something else
        self.arm(std::time::Instant::now());
        self.slide(to, crate::overlay::flight::time(self.cursor_now(), to).as_secs_f64())
    }
}

/// The answer of a search for an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Yes,
    No,
    /// Not met, but a part of the window was not searched (too large or too slow
    /// to answer): neither «there» nor «absent» holds.
    Unsure,
}

impl Found {
    pub fn new(found: bool, whole: bool) -> Self {
        match (found, whole) {
            (true, _) => Found::Yes,
            (false, true) => Found::No,
            (false, false) => Found::Unsure,
        }
    }
}

/// `expect` conditions: an AX predicate or OCR text in a region.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Expect {
    Ax(AxPredicate),
    Ocr(OcrPredicate),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AxPredicate {
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub window_title: Option<String>,
    #[serde(default)]
    pub focused_role: Option<String>,
    #[serde(default)]
    pub focused_title: Option<String>,
    #[serde(default)]
    pub element: Option<AxQuery>,
    /// With `element`: the element must be absent.
    #[serde(default)]
    pub absent: bool,
    /// With `element`: require the provider to report this enabled state.
    #[serde(default)]
    pub enabled: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OcrPredicate {
    pub text: String,
    /// Region in the decision frame's picture pixels; whole display when omitted.
    #[serde(default)]
    pub region: Option<[f64; 4]>,
    #[serde(default)]
    pub absent: bool,
}

pub fn has(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(&needle.to_lowercase())
}

/// OCR text match that also ignores spaces: apps group digits («1 000») and
/// OCR splits or joins words.
pub fn has_text(hay: &str, needle: &str) -> bool {
    let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    has(hay, needle) || has(&squash(hay), &squash(needle))
}

impl AxPredicate {
    pub fn eval(&self, ax: &mut dyn AxProbe) -> Result<(Found, String), String> {
        if self.enabled.is_some() && self.element.is_none() {
            return Err("An enabled predicate requires an element selector.".into());
        }
        let needs_snapshot = self.app.is_some() || self.window_title.is_some() || self.focused_role.is_some() || self.focused_title.is_some();
        let mut seen = String::new();
        if needs_snapshot {
            let s = ax.snapshot()?;
            seen = format!("app «{}», window «{}», focused {}", s.app, s.window_title, s.focused_role);
            let ok = self.app.as_ref().map(|a| has(&s.app, a) || has(&s.bundle, a)).unwrap_or(true)
                && self.window_title.as_ref().map(|t| has(&s.window_title, t)).unwrap_or(true)
                && self.focused_role.as_ref().map(|r| s.focused_role.eq_ignore_ascii_case(r)).unwrap_or(true)
                && self.focused_title.as_ref().map(|t| has(&s.focused_title, t)).unwrap_or(true);
            if !ok {
                return Ok((Found::No, seen));
            }
        }
        if let Some(q) = &self.element {
            let found = match self.enabled { Some(enabled) => ax.has_enabled(q, enabled)?, None => ax.has_element(q)? };
            let verdict = match (found, self.absent) {
                (Found::Unsure, _) => Found::Unsure,
                (Found::Yes, false) | (Found::No, true) => Found::Yes,
                _ => Found::No,
            };
            let said = match found {
                Found::Yes => "found",
                Found::No => "not found",
                Found::Unsure => "not found, but the window was too large or slow to search whole",
            };
            let what = format!("element {:?} {}", q.title.as_deref().or(q.role.as_deref()).unwrap_or("?"), said);
            seen = if seen.is_empty() { what } else { format!("{}; {}", seen, what) };
            return Ok((verdict, seen));
        }
        Ok((Found::Yes, seen))
    }
}

#[cfg(test)]
mod menu_tests {
    use super::{menu_item, shortcut, shortcut_is};

    #[test]
    fn a_shortcut_is_matched_with_the_item_that_shows_it() {
        let s = shortcut("cmd+shift+n").unwrap();
        assert!(shortcut_is(&s, "N", 1));
        assert!(!shortcut_is(&s, "N", 0));
        assert!(!shortcut_is(&s, "N", 1 | 8));
        assert!(shortcut_is(&shortcut("cmd+b").unwrap(), "b", 0));
        assert!(shortcut_is(&shortcut("cmd+alt+ctrl+t").unwrap(), "T", 6));
        for no in ["return", "cmd+return", "shift+n", "n", "cmd+shift+delete"] {
            assert_eq!(shortcut(no), None, "{no}");
        }
    }
    fn p(s: &str) -> Vec<String> {
        s.split(" > ").map(str::to_string).collect()
    }

    #[test]
    fn a_menu_item_is_found_by_its_path_or_its_last_name() {
        let items: Vec<Vec<String>> = ["File > New Presentation", "File > New from Template…", "File > Save As…", "Insert > New Slide", "Edit > Undo", "Format > Font > Bold", "Edit > Find > Find…"].iter().map(|s| p(s)).collect();
        assert_eq!(menu_item(&items, &p("File > New Presentation")), Ok(0));
        assert_eq!(menu_item(&items, &p("file > save as")), Ok(2));
        assert_eq!(menu_item(&items, &p("New Slide")), Ok(3));
        assert_eq!(menu_item(&items, &p("Font > Bold")), Ok(5));
        // a whole path wins over the same name deeper down
        assert_eq!(menu_item(&items, &p("Find > Find")), Ok(6));
        let no = menu_item(&items, &p("File > Print")).unwrap_err();
        assert!(no.contains("«New Presentation»") && no.contains("«File»"), "{}", no);
        assert!(menu_item(&items, &p("Bookmarks")).unwrap_err().contains("«Insert»"));
    }
}

#[cfg(test)]
mod text_tests {
    #[test]
    fn ocr_text_ignores_digit_grouping() {
        assert!(super::has_text("1 000", "1000"));
        assert!(super::has_text("TOTAL: 1000", "total"));
        assert!(!super::has_text("1 001", "1000"));
    }
}

#[cfg(test)]
mod hit_tests {
    use super::*;

    #[test]
    fn scoped_identity_rejects_a_reused_name_and_preserves_legacy_matching() {
        let mut hit = AxHit { role: "AXButton".into(), title: "Save".into(), id: "save-document".into(), inside: "Document".into(),
            around: vec![("AXGroup".into(), "Document".into(), String::new())], ..Default::default() };
        let q = AxQuery { role: Some("AXButton".into()), title: Some("Save".into()), id: Some("save-document".into()),
            inside: Some("Document".into()), exact: true };
        assert!(q.fits(&hit));
        hit.id = "save-template".into();
        assert!(!q.fits(&hit));
        hit.id = "save-document".into();
        hit.inside = "Template".into();
        assert!(!q.fits(&hit));
        hit.title = "Save As".into();
        let legacy: AxQuery = serde_json::from_str(r#"{"role":"AXButton","title":"Save"}"#).unwrap();
        assert!(legacy.fits(&hit));
        assert!(!AxQuery { exact: true, ..legacy }.fits(&hit));
    }

    #[test]
    fn a_window_not_searched_whole_proves_nothing() {
        struct Page(bool, bool);
        impl AxProbe for Page {
            fn snapshot(&mut self) -> Result<AxSnapshot, String> {
                Ok(AxSnapshot::default())
            }
            fn has_element(&mut self, _: &AxQuery) -> Result<Found, String> {
                Ok(Found::new(self.0, self.1))
            }
        }
        let holds = |absent: bool, mut page: Page| AxPredicate { element: Some(AxQuery::default()), absent, ..Default::default() }.eval(&mut page).unwrap().0;
        assert_eq!((holds(false, Page(true, false)), holds(true, Page(true, false))), (Found::Yes, Found::No));
        assert_eq!((holds(true, Page(false, true)), holds(false, Page(false, true))), (Found::Yes, Found::No));
        assert_eq!((holds(true, Page(false, false)), holds(false, Page(false, false))), (Found::Unsure, Found::Unsure));
    }

    #[test]
    fn a_label_inside_a_button_is_the_button() {
        let s = |r: &str, t: &str| (r.to_string(), t.to_string(), String::new());
        let hit = AxHit { role: "AXStaticText".into(), title: "Apply to All".into(), around: vec![s("AXButton", ""), s("AXGroup", "Transitions")], ..Default::default() };
        let q = |r: &str, t: &str| AxQuery { role: Some(r.into()), title: Some(t.into()), ..Default::default() };
        assert!(q("AXButton", "Apply to All").fits(&hit));
        assert!(!q("AXButton", "Delete").fits(&hit));
        assert!(!q("AXButton", "Transitions").fits(&hit), "a pane's name is not the button's");
        assert!(hit.acts());
        let icon = AxHit { role: "AXImage".into(), around: vec![s("AXButton", "Background Styles")], ..Default::default() };
        assert!(q("AXButton", "Background Styles").fits(&icon));
    }

    #[test]
    fn a_label_inside_a_button_with_an_id_is_that_button() {
        let p = |r: &str, t: &str, id: &str| (r.to_string(), t.to_string(), id.to_string());
        let mut hit = AxHit { role: "AXStaticText".into(), title: "Save".into(), id: "label".into(),
            around: vec![p("AXGroup", "", ""), p("AXGroup", "", ""), p("AXButton", "Save", "save")], ..Default::default() };
        let q = AxQuery { role: Some("AXButton".into()), title: Some("Save".into()), id: Some("save".into()), exact: true, ..Default::default() };
        assert!(q.fits(&hit));
        hit.around[2].2 = "save-as".into();
        assert!(!q.fits(&hit), "another button of the same name");
        // the id of one element and the role of another are not one control
        hit.around[1].2 = "save".into();
        assert!(!q.fits(&hit));
    }

    #[test]
    fn a_container_is_the_same_as_the_list_named_it() {
        let q = |inside: String| AxQuery { inside: Some(inside), ..Default::default() };
        let long = "A very long name of a pane ".repeat(4);
        assert!(q(short_title(" Main ")).inside_fits(" Main ") && q(" main ".into()).inside_fits("Main"));
        assert!(q(short_title(&long)).inside_fits(&long) && q(long.clone()).inside_fits(&long));
        assert!(!q("Main".into()).inside_fits("Main menu") && !q(" ".into()).inside_fits(" ") && !q("Main".into()).inside_fits(""));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slider_says_where_it_came_to() {
        assert_eq!(range_words(0.1 + 0.2, 0.0, 1.0), "0.3 of 0–1");
        assert_eq!(range_words(7.0, 0.0, 0.0), "7");
        assert_eq!(set_value_words(10.0, 42.0, 42.0, 0.0, 100.0).unwrap(), "it is 42 of 0–100");
        assert!(set_value_words(0.0, 50.0, 40.0, 0.0, 100.0).unwrap().contains("the nearest it takes to 40"));
        assert!(set_value_words(10.0, 10.0, 40.0, 0.0, 100.0).is_err());
        assert!(set_value_words(10.0, 0.0, 40.0, 0.0, 100.0).is_err(), "it went the other way");
    }

    #[test]
    fn a_panel_of_another_program_is_told_from_a_part_of_this_one() {
        assert!(other_program("com.example.panel", "com.example.notes") && other_program("com.example.note", "com.example.notes"));
        assert!(!other_program("com.example.notes", "com.example.notes"));
        assert!(!other_program("com.example.browser.helper", "com.example.browser") && !other_program("com.example.browser", "com.example.browser.app.mail"));
        assert!(!other_program("com.apple.dock", "com.example.notes") && !other_program("", "com.example.notes") && !other_program("com.example.panel", ""));
    }

    #[test]
    fn a_long_text_is_not_lost_to_set() {
        assert!(may_fill("AXTextField", "old", "new").is_ok() && may_fill("AXTextArea", " ", "a\nb").is_ok());
        assert!(may_fill("AXTextArea", "a letter", "new").is_err() && may_fill("AXTextArea", "a letter", "").is_err());
        assert!(may_fill("AXTextField", "one\ntwo", "new").is_err(), "a page's editor may call itself a field");
        assert!(may_fill("AXTextField", "", "a\nb").is_err());
        assert!(may_fill("AXTextArea", "as it is", "as  it is").is_ok());
        assert!(lost_letters("raft", "Draft") && lost_letters("Drft", "Draft"));
        assert!(!lost_letters("Draft", "Draft") && !lost_letters("", "Draft") && !lost_letters("Draft 2", "Draft") && !lost_letters("75", "75.0"));
    }

    #[test]
    fn a_list_item_is_found_by_its_name() {
        let names = ["A4", "Letter", "", "letter", "A5", "A5"].map(String::from);
        assert_eq!(item_called(&names, "Letter"), Ok(1));
        assert_eq!(item_called(&names, "a4"), Ok(0));
        assert!(item_called(&names, "LETTER").is_err() && item_called(&names, "A5").is_err());
        assert!(item_called(&names, "B5").unwrap_err().contains("«A4», «Letter»"));
    }

    #[test]
    fn a_cut_name_shows_that_it_is_cut() {
        assert_eq!(short_title("  Report "), "Report");
        let long = short_title(&"é".repeat(80));
        assert!(long.ends_with('…') && long.chars().count() == 60);
    }
}
