//! Real probes on Windows: UI Automation instead of macOS Accessibility. Roles are
//! reported with the macOS names (`AXButton`, `AXTextField`…) so the engine, the
//! `expect` checks and the planner see one vocabulary on both systems. The app's
//! "bundle" is its executable name, lower case (`notepad.exe`).
//!
//! OCR is Windows.Media.Ocr (the user's languages plus Russian and English).

use super::probes::{item_called, may_fill, range_words, same_text, set_value_words, has_text, short_title, state_words, AxElement, AxHit, AxProbe, AxQuery, AxSnapshot, Found, Listing, OcrProbe, BEYOND_MOST, CONTROL_ROLES};
use super::Rect;
use crate::dsl::To;
use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};
use uiautomation::core::UICacheRequest;
use uiautomation::types::UIProperty;
use uiautomation::{UIAutomation, UIElement};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowTextW};

/// UI Automation control type id → the macOS role name.
fn role(id: i32) -> &'static str {
    match id {
        50000 | 50031 => "AXButton",
        50002 => "AXCheckBox",
        50003 => "AXComboBox",
        50004 => "AXTextField",
        50005 => "AXLink",
        50006 => "AXImage",
        50007 | 50029 => "AXCell",
        50008 | 50028 | 50036 => "AXList",
        50009 => "AXMenu",
        50010 => "AXMenuBar",
        50011 => "AXMenuItem",
        50013 => "AXRadioButton",
        50015 => "AXSlider",
        50016 => "AXIncrementor",
        50018 => "AXTabGroup",
        50019 => "AXTab",
        50020 => "AXStaticText",
        50021 => "AXToolbar",
        50023 => "AXOutline",
        50024 => "AXRow",
        50026 => "AXGroup",
        50030 => "AXTextArea",
        50032 => "AXWindow",
        _ => "AXUnknown",
    }
}

// Properties are read from the cache the walk filled in when it has them (one call
// for many), else from the app.

fn rect(e: &UIElement) -> Option<Rect> {
    let r = e.get_cached_bounding_rectangle().or_else(|_| e.get_bounding_rectangle()).ok()?;
    Some(Rect::new(r.get_left() as f64, r.get_top() as f64, r.get_right() as f64, r.get_bottom() as f64))
}

fn type_id(e: &UIElement) -> i32 {
    e.get_cached_control_type().or_else(|_| e.get_control_type()).map(|t| t as i32).unwrap_or(0)
}

fn role_of(e: &UIElement) -> &'static str {
    role(type_id(e))
}

fn name_of(e: &UIElement) -> String {
    e.get_cached_name().or_else(|_| e.get_name()).unwrap_or_default()
}

fn id_of(e: &UIElement) -> String {
    e.get_cached_automation_id().or_else(|_| e.get_automation_id()).unwrap_or_default()
}

fn offscreen(e: &UIElement) -> bool {
    e.is_cached_offscreen().or_else(|_| e.is_offscreen()).unwrap_or(false)
}

fn flag(e: &UIElement, p: UIProperty) -> bool {
    let v = e.get_cached_property_value(p).or_else(|_| e.get_property_value(p));
    v.ok().and_then(|v| TryInto::<bool>::try_into(v).ok()).unwrap_or(false)
}

/// A page's field of several lines. UI Automation calls it a field like any other; only what
/// the browser passes on from the page tells them apart.
fn several_lines(e: &UIElement) -> bool {
    let told = e.get_property_value(UIProperty::AriaProperties).ok().and_then(|v| TryInto::<String>::try_into(v).ok());
    told.is_some_and(|t| t.split(';').any(|p| p.trim() == "multiline=true"))
}

/// Patterns that do what a click on the control does.
const PRESS_PATTERNS: [UIProperty; 4] =
    [UIProperty::IsInvokePatternAvailable, UIProperty::IsTogglePatternAvailable, UIProperty::IsSelectionItemPatternAvailable, UIProperty::IsExpandCollapsePatternAvailable];

/// Does a pattern of it act like a click?
fn actionable(e: &UIElement) -> bool {
    PRESS_PATTERNS.iter().any(|p| flag(e, *p))
}

/// A row of a list or a tree that can be both selected and opened, such as a file in a folder:
/// opening it through a pattern is what a double click does there, and in other lists what one
/// click does. Only a real click does the right thing in both.
fn selects_and_opens(kind: i32, invoke: bool, select: bool) -> bool {
    // ListItem, TreeItem, DataItem
    matches!(kind, 50007 | 50024 | 50029) && invoke && select
}

/// Can a pattern press it exactly as a click would?
fn presses(e: &UIElement) -> bool {
    actionable(e) && !selects_and_opens(type_id(e), flag(e, UIProperty::IsInvokePatternAvailable), flag(e, UIProperty::IsSelectionItemPatternAvailable))
}

/// A group, pane or custom element with nothing of its own: no name, no value,
/// no id, nothing to press. Web pages and Electron apps nest dozens of them.
fn wrapper(e: &UIElement) -> bool {
    // Custom, Group, Pane
    matches!(type_id(e), 50025 | 50026 | 50033)
        && name_of(e).trim().is_empty()
        && id_of(e).is_empty()
        && !flag(e, UIProperty::IsValuePatternAvailable)
        && !actionable(e)
}

/// A container whose name tells where a control is: two «Home» in two toolbars.
fn groups(e: &UIElement) -> bool {
    // List, TabGroup, ToolBar, Tree, Group, DataGrid, Pane, Table
    matches!(type_id(e), 50008 | 50018 | 50021 | 50023 | 50026 | 50028 | 50033 | 50036)
}

/// A control further along the page or the pane, which can be scrolled to. A browser's own tabs
/// that do not fit are not that.
fn out_of_view(e: &UIElement, role: &str) -> bool {
    matches!(role, "AXButton" | "AXLink" | "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox" | "AXPopUpButton" | "AXCheckBox" | "AXSlider")
        && offscreen(e)
        && flag(e, UIProperty::IsScrollItemPatternAvailable)
}

/// What the walk asks of every element in one go.
fn cache_request(ui: &UIAutomation) -> Option<UICacheRequest> {
    let req = ui.create_cache_request().ok()?;
    let props = [
        UIProperty::ControlType,
        UIProperty::Name,
        UIProperty::AutomationId,
        UIProperty::BoundingRectangle,
        UIProperty::IsOffscreen,
        UIProperty::IsEnabled,
        UIProperty::IsPassword,
        UIProperty::HelpText,
        UIProperty::IsValuePatternAvailable,
        UIProperty::IsScrollItemPatternAvailable,
    ];
    for p in props.into_iter().chain(PRESS_PATTERNS) {
        req.add_property(p).ok()?;
    }
    Some(req)
}

/// One UI Automation client, set up so that one app cannot hold Figaro: a hung app
/// gives up after `UIA_WAIT`, and a pattern call does not bring the control's window
/// to the front by itself.
fn client() -> Result<UIAutomation, String> {
    use windows::core::Interface;
    use windows::Win32::UI::Accessibility::{IUIAutomation, IUIAutomation2};
    let ui = UIAutomation::new().map_err(|e| format!("UI Automation: {}", e))?;
    let raw: &IUIAutomation = ui.as_ref();
    // Windows 8.1 and later
    if let Ok(two) = raw.cast::<IUIAutomation2>() {
        unsafe {
            let _ = two.SetAutoSetFocus(false);
            let _ = two.SetConnectionTimeout(UIA_WAIT.as_millis() as u32);
            let _ = two.SetTransactionTimeout(UIA_WAIT.as_millis() as u32);
        }
    }
    Ok(ui)
}

/// The longest one UI Automation call may wait for an app.
const UIA_WAIT: Duration = Duration::from_secs(2);
/// A slow app gives the controls it had time for, as on macOS.
const LIST_TIME: Duration = Duration::from_millis(700);
/// Chromium describes its page only once someone asks: this few elements and no
/// document is a tree still being built.
const SPARSE: usize = 32;
const WAKE_WAITS: [u64; 5] = [25, 50, 100, 200, 400];

fn value(e: &UIElement) -> Option<String> {
    e.get_pattern::<uiautomation::patterns::UIValuePattern>().ok()?.get_value().ok()
}

/// A slider's value and its ends.
fn range(e: &UIElement) -> Option<(f64, f64, f64)> {
    let p = e.get_pattern::<uiautomation::patterns::UIRangeValuePattern>().ok()?;
    Some((p.get_value().ok()?, p.get_minimum().ok()?, p.get_maximum().ok()?))
}

fn state(e: &UIElement, role: &str) -> String {
    use uiautomation::patterns::{UISelectionItemPattern, UITogglePattern};
    if let Some((v, min, max)) = matches!(role, "AXSlider" | "AXIncrementor").then(|| range(e)).flatten() {
        let rest = state_words(e.is_enabled().ok(), None, None);
        return range_words(v, min, max) + if rest.is_empty() { "" } else { ", " } + &rest;
    }
    // the switches of Windows' own Settings are listed as buttons that can be turned on and off
    let turns = role == "AXCheckBox" || (role == "AXButton" && flag(e, UIProperty::IsTogglePatternAvailable));
    let toggled = turns.then(|| e.get_pattern::<UITogglePattern>().ok()?.get_toggle_state().ok()).flatten().map(|t| t as i64);
    let selected = matches!(role, "AXRadioButton" | "AXTab" | "AXCell" | "AXRow").then(|| e.get_pattern::<UISelectionItemPattern>().ok()?.is_selected().ok()).flatten();
    state_words(e.is_enabled().ok(), toggled, selected)
}

fn wide(buf: &[u16], n: i32) -> String {
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub struct WinAx {
    ui: Option<UIAutomation>,
    cache: Option<UICacheRequest>,
    /// Depth in elements that have something of their own: empty wrappers do not count.
    pub max_depth: usize,
    pub max_nodes: usize,
    /// Chromium windows already given the time to describe their pages.
    woken: HashSet<isize>,
}

impl WinAx {
    pub fn new() -> Self {
        WinAx { ui: None, cache: None, max_depth: 12, max_nodes: 3000, woken: HashSet::new() }
    }

    /// Created on first use, on the engine's own thread (COM is per thread).
    fn ui(&mut self) -> Result<&UIAutomation, String> {
        if self.ui.is_none() {
            let ui = client()?;
            self.cache = cache_request(&ui);
            self.ui = Some(ui);
        }
        Ok(self.ui.as_ref().unwrap())
    }

    /// The foreground window as a UI Automation element, with its handle.
    fn window(&mut self) -> Result<(isize, UIElement), String> {
        let hwnd = crate::desktop::front_window();
        if hwnd.is_null() {
            return Err("no foreground window".into());
        }
        self.ui()?;
        let ui = self.ui.as_ref().ok_or("UI Automation")?;
        let el = match &self.cache {
            Some(c) => ui.element_from_handle_build_cache((hwnd as isize).into(), c),
            None => ui.element_from_handle((hwnd as isize).into()),
        };
        Ok((hwnd as isize, el.map_err(|e| format!("UI Automation: {}", e))?))
    }

    /// A Chromium window (Chrome, Edge, an Electron app) asked for the first time
    /// shows a nearly empty tree while it builds the real one: wait for it a little.
    fn wake(&mut self, hwnd: isize, root: &UIElement, walker: &uiautomation::UITreeWalker) {
        if self.woken.contains(&hwnd) || class_of(hwnd) != "Chrome_WidgetWin_1" {
            return;
        }
        if self.woken.len() > 64 {
            self.woken.clear();
        }
        self.woken.insert(hwnd);
        for ms in WAKE_WAITS {
            if !sparse(walker, root) {
                return;
            }
            std::thread::sleep(Duration::from_millis(ms));
        }
    }

    /// Controls of the foreground window in reading order (breadth first), each with the
    /// name of the nearest named group, toolbar or pane it is in.
    /// `false`: a part of the window was left out by the limits.
    fn walk(&mut self, mut keep: impl FnMut(&UIElement, &'static str, &str) -> bool) -> Result<bool, String> {
        let (hwnd, root) = self.window()?;
        let walker = self.ui()?.get_control_view_walker().map_err(|e| format!("UI Automation: {}", e))?;
        self.wake(hwnd, &root, &walker);
        let (max_depth, max_nodes) = (self.max_depth, self.max_nodes);
        let cache = self.cache.as_ref();
        let first = |el: &UIElement| match cache {
            Some(c) => walker.get_first_child_build_cache(el, c),
            None => walker.get_first_child(el),
        };
        let next = |el: &UIElement| match cache {
            Some(c) => walker.get_next_sibling_build_cache(el, c),
            None => walker.get_next_sibling(el),
        };
        let begun = Instant::now();
        let mut queue = VecDeque::from([(root, 0usize, std::rc::Rc::<str>::from(""))]);
        let mut seen = 0;
        let mut whole = true;
        while let Some((el, depth, inside)) = queue.pop_front() {
            seen += 1;
            if seen > max_nodes || begun.elapsed() > LIST_TIME {
                whole = false;
                break;
            }
            let kind = type_id(&el);
            let role = role(kind);
            whole &= kind != 0;
            if !keep(&el, role, &inside) {
                return Ok(whole);
            }
            let mut child = tree_edge(first(&el), &mut whole);
            // an empty wrapper adds no depth: web content sits under many of them
            let below = if depth > 0 && wrapper(&el) { depth } else { depth + 1 };
            if below > max_depth {
                whole &= child.is_none();
                continue;
            }
            let kids_in = if depth > 0 && groups(&el) { Some(name_of(&el)).filter(|n| !n.trim().is_empty()).map(|n| short_title(&n).as_str().into()) } else { None }.unwrap_or(inside);
            while let Some(c) = child {
                child = tree_edge(next(&c), &mut whole);
                queue.push_back((c, below, kids_in.clone()));
            }
        }
        Ok(whole)
    }
}

/// The binding represents a successful null COM element (end of a branch) as
/// an empty error with code zero. Actual provider errors make the walk partial.
fn tree_edge(result: uiautomation::Result<UIElement>, whole: &mut bool) -> Option<UIElement> {
    match result {
        Ok(element) => Some(element),
        Err(error) => {
            if error.code() != 0 { *whole = false; }
            None
        }
    }
}

fn class_of(hwnd: isize) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd as _, buf.as_mut_ptr(), buf.len() as i32) };
    wide(&buf, n)
}

/// At most `SPARSE` elements and no document among them.
fn sparse(walker: &uiautomation::UITreeWalker, root: &UIElement) -> bool {
    let mut queue = VecDeque::from([root.clone()]);
    let mut n = 0;
    while let Some(el) = queue.pop_front() {
        n += 1;
        // Document
        if n > SPARSE || type_id(&el) == 50030 {
            return false;
        }
        let mut child = walker.get_first_child(&el).ok();
        while let Some(c) = child {
            child = walker.get_next_sibling(&c).ok();
            queue.push_back(c);
        }
    }
    true
}

impl Default for WinAx {
    fn default() -> Self {
        Self::new()
    }
}

// UI Automation runs in the multithreaded apartment: its objects may move between threads.
unsafe impl Send for WinAx {}

impl WinAx {
    fn search(&mut self, q: &AxQuery, enabled: Option<bool>) -> Result<Found, String> {
        let mut found = false;
        let mut unknown = false;
        let whole = self.walk(|el, role, inside| {
            if !q.role.as_ref().is_none_or(|r| r.eq_ignore_ascii_case(role)) { return true; }
            let mut read = |result: uiautomation::Result<String>| match result {
                Ok(value) => value,
                Err(_) => { unknown = true; String::new() }
            };
            let title_ok = q.title.is_none() || q.name_fits(&read(el.get_name()))
                || q.name_fits(&read(el.get_help_text()))
                || (!el.is_password().unwrap_or(false) && value(el).is_some_and(|v| q.name_fits(&v)));
            let id_ok = q.id.is_none() || q.id_fits(&read(el.get_automation_id()));
            if title_ok && id_ok {
                if q.inside.is_some() && inside.is_empty() { unknown = true; }
                if !q.inside_fits(inside) { return true; }
                match enabled {
                    None => found = true,
                    Some(want) => match el.is_enabled() {
                        Ok(now) => found = now == want,
                        Err(_) => unknown = true,
                    }
                }
            }
            !found
        })?;
        Ok(Found::new(found, whole && !unknown))
    }
}

impl AxProbe for WinAx {
    fn snapshot(&mut self) -> Result<AxSnapshot, String> {
        let hwnd = crate::desktop::front_window();
        if hwnd.is_null() {
            return Err("no foreground window".into());
        }
        let mut s = AxSnapshot::default();
        let mut buf = [0u16; 512];
        unsafe {
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            s.window_title = wide(&buf, n);
            // #32770 is the class of standard dialog boxes
            let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if wide(&buf, n) == "#32770" {
                s.window_kind = "dialog".into();
            }
        }
        s.bundle = crate::desktop::window_exe(hwnd).unwrap_or_default();
        s.app = s.bundle.strip_suffix(".exe").unwrap_or(&s.bundle).to_string();
        let focused = self.ui()?.get_focused_element().ok();
        if let Some(f) = focused {
            s.focused_role = role_of(&f).to_string();
            s.several_lines = in_web(&f) && several_lines(&f);
            s.focused_title = f.get_name().unwrap_or_default();
            s.focused_frame = rect(&f);
            s.secure_field = f.is_password().unwrap_or(false);
            if s.secure_field {
                s.focused_role = "AXSecureTextField".into();
            } else if s.text_role() {
                s.focused_value = value(&f);
                s.focused_filled = s.focused_value.as_deref().is_some_and(|v| !v.trim().is_empty());
            }
        }
        Ok(s)
    }

    fn elements(&mut self, limit: usize) -> Result<Listing, String> {
        let mut out = Vec::new();
        let mut full = false;
        let mut beyond: Vec<String> = Vec::new();
        let whole = self.walk(|el, role, inside| {
            if beyond.len() < BEYOND_MOST && out_of_view(el, role) {
                let name = short_title(&title_of(el));
                if !name.is_empty() && !name.ends_with('…') && !beyond.contains(&name) {
                    beyond.push(name);
                }
            }
            if CONTROL_ROLES.contains(&role) && !offscreen(el) {
                if let Some(frame) = rect(el).filter(|r| r.x1 - r.x0 >= 2.0 && r.y1 - r.y0 >= 2.0) {
                    out.push(AxElement { role: role.to_string(), title: short_title(&title_of(el)), state: state(el, role), frame, inside: inside.to_string(), id: id_of(el) });
                }
            }
            full = out.len() >= limit;
            !full
        })?;
        // a name that is in view as well would leave open which one is meant
        beyond.retain(|n| !out.iter().any(|e| &e.title == n));
        Ok(Listing { items: out, more: full || !whole, beyond })
    }

    fn reveal(&mut self, name: &str) -> Result<bool, String> {
        let mut found: Vec<UIElement> = Vec::new();
        self.walk(|el, role, _| {
            if out_of_view(el, role) && short_title(&title_of(el)) == name.trim() {
                found.push(el.clone());
            }
            found.len() < 2
        })?;
        let [el] = found.as_slice() else { return Ok(false) };
        let item = el.get_pattern::<uiautomation::patterns::UIScrollItemPattern>().map_err(|e| e.to_string())?;
        item.scroll_into_view().map_err(|e| e.to_string())?;
        Ok(true)
    }

    fn in_view(&mut self, words: &str) -> Option<bool> {
        let whole = rect(&self.window().ok()?.1)?;
        let mut found = false;
        let all = self.walk(|el, _, _| {
            // a pane or a page called so says nothing of where in it the words are
            found = has_text(&name_of(el), words) && !offscreen(el) && rect(el).is_some_and(|r| r.height() >= 2.0 && r.height() < whole.height() / 3.0 && r.y0 >= whole.y0 && r.y1 <= whole.y1);
            !found
        });
        if found { Some(true) } else { all.ok().filter(|a| *a).map(|_| false) }
    }

    /// The element under `pt` (screen pixels, the same space as `elements`' frames),
    /// as UI Automation sees it: what a click there would hit.
    fn element_at(&mut self, pt: (f64, f64)) -> Result<Option<AxHit>, String> {
        let ui = self.ui()?;
        // None: nothing there UI Automation can see (a bare desktop, a game's surface)
        Ok(target_at(ui, pt).map(|el| hit_of(ui, &el)))
    }

    fn has_element(&mut self, q: &AxQuery) -> Result<Found, String> {
        self.search(q, None)
    }

    fn has_enabled(&mut self, q: &AxQuery, enabled: bool) -> Result<Found, String> {
        self.search(q, Some(enabled))
    }

    fn list_under(&mut self, field: &Rect) -> bool {
        let Ok(ui) = self.ui() else { return false };
        let at = |x: f64, y: f64| ui.element_from_point(uiautomation::types::Point::new(x.round() as i32, y.round() as i32)).ok();
        // it is narrower than a wide field and hangs under the middle
        let x = field.center().0;
        let (Some(own), Some(below)) = (at(x, field.center().1), at(x, field.y1 + field.height() * 0.7)) else { return false };
        in_web(&own) && in_web(&below) && own.get_process_id().ok() == below.get_process_id().ok() && in_page(ui, &own) && !in_page(ui, &below)
    }

    fn is_under(&mut self, q: &AxQuery, pt: (f64, f64)) -> bool {
        if q.title.is_none() && q.id.is_none() { return false; }
        let Ok(ui) = self.ui() else { return false };
        let point = uiautomation::types::Point::new(pt.0.round() as i32, pt.1.round() as i32);
        let (Ok(hit), Ok(walker)) = (ui.element_from_point(point), ui.get_control_view_walker()) else { return false };
        if in_open_menu(ui, q, &hit, pt) {
            return true;
        }
        // Only descend into the hit container. A different button covering the target
        // must never authorize a click on a sibling behind it.
        if !matches!(role_of(&hit), "AXTextArea" | "AXWindow" | "AXGroup" | "AXUnknown" | "AXList" | "AXToolbar") {
            return false;
        }
        let begun = Instant::now();
        let mut el = hit;
        let mut visited = 1;
        loop {
            if begun.elapsed() >= LIST_TIME || el.is_offscreen().unwrap_or(true) {
                return false;
            }
            if !rect(&el).is_some_and(|b| pt.0 >= b.x0 && pt.0 < b.x1 && pt.1 >= b.y0 && pt.1 < b.y1) {
                return false;
            }
            let role = role_of(&el);
            if q.fits(&hit_of(ui, &el)) {
                return true;
            }
            if PRESS_ROLES.contains(&role) { return false; }
            let mut next = None;
            let mut child = walker.get_first_child(&el).ok();
            while let Some(c) = child {
                if visited >= 400 || begun.elapsed() >= LIST_TIME { return false; }
                visited += 1;
                child = walker.get_next_sibling(&c).ok();
                if !c.is_offscreen().unwrap_or(true) && rect(&c).is_some_and(|b| pt.0 >= b.x0 && pt.0 < b.x1 && pt.1 >= b.y0 && pt.1 < b.y1) {
                    if next.is_some() { return false; } // overlapping siblings: the top one is uncertain
                    next = Some(c);
                }
            }
            let Some(child) = next else { return false };
            el = child;
        }
    }
}

/// The name a person reads on a control: its name, else its help text, else its value
/// (never a password field's), as in `elements`.
fn title_of(el: &UIElement) -> String {
    let mut title = name_of(el);
    if title.trim().is_empty() && !el.is_password().unwrap_or(false) {
        title = el.get_help_text().ok().filter(|t| !t.trim().is_empty()).or_else(|| value(el)).unwrap_or_default();
    }
    short_title(&title)
}

/// The control under `pt` brought to a state through its UI Automation pattern, without
/// the pointer. What it says afterwards decides whether that worked.
/// `None`: a field only the pointer and the keys can fill.
pub fn set_at(pt: (f64, f64), to: To) -> Result<Option<String>, String> {
    use uiautomation::patterns::{UIExpandCollapsePattern, UIRangeValuePattern, UISelectionItemPattern, UITogglePattern, UIValuePattern};
    use uiautomation::types::{ExpandCollapseState, ToggleState};
    let mut ax = WinAx::new();
    let ui = ax.ui()?;
    let el = ui.element_from_point(uiautomation::types::Point::new(pt.0.round() as i32, pt.1.round() as i32)).map_err(|_| format!("No element under {:.0},{:.0}.", pt.0, pt.1))?;
    let walker = ui.get_control_view_walker().map_err(|e| e.to_string())?;
    /// The element or what it is a part of, the nearest with the pattern.
    fn nearest<P>(walker: &uiautomation::UITreeWalker, el: &UIElement, get: impl Fn(&UIElement) -> uiautomation::Result<P>) -> Option<P> {
        let mut at = el.clone();
        for _ in 0..6 {
            if role_of(&at) == "AXWindow" {
                return None;
            }
            if let Ok(p) = get(&at) {
                return Some(p);
            }
            at = walker.get_parent(&at).ok()?;
        }
        None
    }
    let comes_to = |holds: &dyn Fn() -> bool| {
        let begun = std::time::Instant::now();
        while !holds() && begun.elapsed() < std::time::Duration::from_millis(600) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        holds()
    };
    let none = |what: &str| format!("{} under the point is no {}; click it instead.", role_of(&el), what);
    let e = |e: uiautomation::Error| e.to_string();
    let to = match to {
        To::Text(t) => {
            let p = nearest(&walker, &el, |e| match role_of(e) {
                "AXTextField" | "AXTextArea" | "AXComboBox" => Ok((e.clone(), e.get_pattern::<UIValuePattern>().ok())),
                _ => Err(uiautomation::Error::new(0, "not a field")),
            });
            let Some((c, p)) = p else {
                // «to 40» for a slider
                return match To::parse(&t) {
                    Ok(to) if !matches!(to, To::Text(_)) => set_at(pt, to),
                    _ => Err(none("text field or pop-up list")),
                };
            };
            if c.is_password().unwrap_or(false) && !crate::secret::may_type(&t) {
                return Err("Refused: a password field; the engine fills in only a made-up password for a new account (<password>new</password>). Ask the person for theirs.".into());
            }
            // it does not tell its text, so nothing could be compared here
            if c.is_password().unwrap_or(false) {
                return Ok(None);
            }
            if !c.is_enabled().unwrap_or(true) {
                return Err("It is disabled.".into());
            }
            let typed_into = p.as_ref().is_some_and(|p| !p.is_readonly().unwrap_or(true));
            // a page's drop-down list says it can be written, but takes no text
            let list_only = in_web(&c) && c.get_pattern::<uiautomation::patterns::UITextPattern>().is_err();
            if role_of(&c) == "AXComboBox" && (!typed_into || list_only) {
                return choose(&ui.create_true_condition().map_err(e)?, &c, &t).map(Some);
            }
            let Some(p) = p.filter(|_| typed_into) else { return Ok(None) };
            let lines = t.contains('\n') && in_web(&c) && several_lines(&c);
            may_fill(if lines { "AXTextArea" } else { role_of(&c) }, &p.get_value().unwrap_or_default(), &t)?;
            // a file dialog shows a name set this way and saves under the one it had before
            if in_web(&c) || class_of(crate::desktop::front_window() as isize) == "#32770" {
                return Ok(None);
            }
            p.set_value(&t).map_err(e)?;
            let there = || p.get_value().is_ok_and(|v| same_text(&v, &t));
            return if comes_to(&there) { Ok(Some("the field has the text".into())) } else { Err("The field did not keep the text as given; look at it before you go on.".into()) };
        }
        to => to,
    };
    match to {
        To::Text(_) => Err(none("text field")),
        To::Value(want) => {
            let p = nearest(&walker, &el, |e| e.get_pattern::<UIRangeValuePattern>()).ok_or_else(|| none("slider or stepper"))?;
            let (before, min, max) = (p.get_value().map_err(e)?, p.get_minimum().map_err(e)?, p.get_maximum().map_err(e)?);
            if min < max && !(min..=max).contains(&want) {
                return Err(format!("It takes {} to {}, not {}.", min, max, want));
            }
            p.set_value(want).map_err(e)?;
            let now = || p.get_value().unwrap_or(before);
            comes_to(&|| set_value_words(before, now(), want, min, max).is_ok());
            set_value_words(before, now(), want, min, max)
        }
        To::On(on) => {
            let p = nearest(&walker, &el, |e| e.get_pattern::<UITogglePattern>()).ok_or_else(|| none("check box or switch"))?;
            let want = if on { ToggleState::On } else { ToggleState::Off };
            let is = || p.get_toggle_state().is_ok_and(|s| s == want);
            // a box of three states may need two turns
            for _ in 0..2 {
                if !is() {
                    p.toggle().map_err(e)?;
                    comes_to(&is);
                }
            }
            let word = if on { "on" } else { "off" };
            if is() { Ok(format!("it is {}", word)) } else { Err(format!("It did not turn {}; look again before you click it.", word)) }
        }
        To::Open(open) => {
            let p = nearest(&walker, &el, |e| e.get_pattern::<UIExpandCollapsePattern>()).ok_or_else(|| none("section that opens"))?;
            let want = if open { ExpandCollapseState::Expanded } else { ExpandCollapseState::Collapsed };
            let is = || p.get_state().is_ok_and(|s| s == want);
            if !is() {
                if open { p.expand() } else { p.collapse() }.map_err(e)?;
            }
            let word = if open { "open" } else { "closed" };
            if comes_to(&is) { Ok(format!("it is {}", word)) } else { Err(format!("It did not become {}; it may have nothing inside, or needs a click.", word)) }
        }
        To::Selected => {
            let p = nearest(&walker, &el, |e| e.get_pattern::<UISelectionItemPattern>()).ok_or_else(|| none("row of a list"))?;
            p.select().map_err(e)?;
            if comes_to(&|| p.is_selected().unwrap_or(false)) { Ok("it is selected".into()) } else { Err("It was not selected; click it instead.".into()) }
        }
    }
    .map(Some)
}

/// An item of the front window's menu bar pressed by its names: `File > Save As`. Each
/// menu on the way is opened, as Windows lists a menu's items only while it is open;
/// on a failure they are closed again. Says what was pressed.
/// Windows menus show a shortcut in the item's text, read only while the menu is open:
/// not looked up.
pub fn menu_for_keys(_combo: &str) -> Option<Vec<String>> {
    None
}

pub fn menu_at(path: &[String]) -> Result<String, String> {
    use super::probes::menu_name;
    use uiautomation::patterns::{UIExpandCollapsePattern, UIInvokePattern};
    let e = |e: uiautomation::Error| e.to_string();
    let mut ax = WinAx::new();
    let (_, win) = ax.window()?;
    let ui = ax.ui()?;
    let walker = ui.get_control_view_walker().map_err(e)?;
    let kids = |el: &UIElement| -> Vec<UIElement> {
        let mut out = Vec::new();
        let mut c = walker.get_first_child(el).ok();
        while let Some(k) = c {
            c = walker.get_next_sibling(&k).ok();
            out.push(k);
            if out.len() > 300 {
                break;
            }
        }
        out
    };
    // the menu bar: a child of the window, or of a pane in it
    let mut level = vec![win];
    let mut bar = None;
    for _ in 0..3 {
        if let Some(b) = level.iter().find(|k| role_of(k) == "AXMenuBar") {
            bar = Some(b.clone());
            break;
        }
        level = level.iter().flat_map(|k| kids(k)).take(400).collect();
    }
    let mut menu = bar.ok_or("The window in front has no menu bar; use its keys or click.")?;
    let mut opened: Vec<UIExpandCollapsePattern> = Vec::new();
    let close = |opened: &mut Vec<UIExpandCollapsePattern>| opened.drain(..).rev().for_each(|p| drop(p.collapse()));
    let mut went = Vec::new();
    for (n, want) in path.iter().enumerate() {
        let items: Vec<UIElement> = kids(&menu).into_iter().filter(|k| role_of(k) == "AXMenuItem").collect();
        let names: Vec<String> = items.iter().map(|i| i.get_name().unwrap_or_default().replace('&', "")).collect();
        let Some(i) = names.iter().position(|x| menu_name(x) == menu_name(want)) else {
            close(&mut opened);
            let has = names.iter().filter(|x| !x.trim().is_empty()).take(40).map(|x| format!("«{}»", x.trim())).collect::<Vec<_>>().join(", ");
            let hint = if n == 0 && path.len() == 1 { " On Windows name the path from the menu bar: menu File > Save." } else { "" };
            return Err(format!("No «{}» here. There is: {}.{}", want, has, hint));
        };
        went.push(names[i].trim().to_string());
        let item = &items[i];
        if n + 1 == path.len() {
            if !item.is_enabled().unwrap_or(true) {
                close(&mut opened);
                return Err(format!("«{}» is greyed out now: the app does not allow it here.", went.join(" > ")));
            }
            let _ours = crate::desktop::Pressing::begin();
            let pressed = item.get_pattern::<UIInvokePattern>().and_then(|p| p.invoke());
            if pressed.is_err() {
                close(&mut opened);
                return Err(format!("«{}» did not take the press; it may be a menu of its own: name an item in it.", went.join(" > ")));
            }
            return Ok(format!("pressed «{}»", went.join(" > ")));
        }
        let Ok(p) = item.get_pattern::<UIExpandCollapsePattern>() else {
            close(&mut opened);
            return Err(format!("«{}» is no menu; name it last.", went.join(" > ")));
        };
        p.expand().map_err(e)?;
        opened.push(p);
        // the menu opens as a window of its own, or under the item
        let begun = Instant::now();
        let root = ui.get_root_element().map_err(e)?;
        let found = loop {
            let near = kids(item).into_iter().chain(kids(&root)).find(|k| role_of(k) == "AXMenu" && kids(k).iter().any(|i| role_of(i) == "AXMenuItem"));
            if near.is_some() || begun.elapsed() > Duration::from_millis(800) {
                break near;
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        match found {
            Some(m) => menu = m,
            None => {
                close(&mut opened);
                return Err(format!("The menu «{}» did not open; click it instead.", went.join(" > ")));
            }
        }
    }
    Ok(String::new())
}

/// A combo box opened, its item selected, closed again.
fn choose(any: &uiautomation::core::UICondition, c: &UIElement, item: &str) -> Result<String, String> {
    use uiautomation::patterns::{UIExpandCollapsePattern, UISelectionItemPattern};
    use uiautomation::types::TreeScope;
    let e = |e: uiautomation::Error| e.to_string();
    let list = c.get_pattern::<UIExpandCollapsePattern>().map_err(|_| "The list does not open this way; click it instead.")?;
    list.expand().map_err(e)?;
    let begun = std::time::Instant::now();
    let items = loop {
        let items: Vec<UIElement> = c.find_all(TreeScope::Descendants, any).unwrap_or_default().into_iter().filter(|i| i.get_pattern::<UISelectionItemPattern>().is_ok()).collect();
        if !items.is_empty() || begun.elapsed() > std::time::Duration::from_millis(600) {
            break items;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let names: Vec<String> = items.iter().map(|i| i.get_name().unwrap_or_default()).collect();
    let chosen = item_called(&names, item).and_then(|i| {
        let p = items[i].get_pattern::<UISelectionItemPattern>().map_err(e)?;
        p.select().map_err(e)?;
        Ok((p, names[i].trim().to_string()))
    });
    let _ = list.collapse();
    let (p, name) = chosen?;
    // a browser answers a moment later, and a closed list may no longer tell of its items
    let shows = || p.is_selected().unwrap_or(false) || value(c).is_some_and(|v| v.trim() == name);
    let begun = std::time::Instant::now();
    while !shows() && begun.elapsed() < std::time::Duration::from_millis(600) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if shows() { Ok(format!("it is «{}»", name)) } else { Err("It was not chosen; look again.".into()) }
}

/// Is `q` an item of a menu open over the page at `pt`? A browser's hit test goes by the order
/// of the page and tells what lies behind a menu that hangs out of its parent.
fn in_open_menu(ui: &UIAutomation, q: &AxQuery, hit: &UIElement, pt: (f64, f64)) -> bool {
    use uiautomation::types::{TreeScope, UIProperty};
    let Some(name) = q.title.as_deref().filter(|_| q.exact && in_web(hit)) else { return false };
    let holds = |e: &UIElement| rect(e).is_some_and(|b| pt.0 >= b.x0 && pt.0 < b.x1 && pt.1 >= b.y0 && pt.1 < b.y1);
    let hwnd = crate::desktop::front_window();
    if hwnd.is_null() {
        return false;
    }
    let (Ok(win), Ok(walker)) = (ui.element_from_handle((hwnd as isize).into()), ui.get_control_view_walker()) else { return false };
    let Ok(named) = ui.create_property_condition(UIProperty::Name, name.into(), None) else { return false };
    let found = win.find_all(TreeScope::Descendants, &named).unwrap_or_default();
    let mut here = found.iter().filter(|e| holds(e) && !e.is_offscreen().unwrap_or(true) && q.fits(&hit_of(ui, e)));
    let (Some(item), None) = (here.next(), here.next()) else { return false };
    let mut menu = false;
    let mut up = walker.get_parent(item).ok();
    for _ in 0..8 {
        let Some(p) = up else { break };
        if !in_web(&p) {
            break;
        }
        menu |= matches!(role_of(&p), "AXMenu" | "AXList") && holds(&p);
        // it hangs out of what holds it: it is drawn over the page, not a part of its flow
        if menu && !holds(&p) {
            return true;
        }
        up = walker.get_parent(&p).ok();
    }
    false
}

/// A browser page or an Electron app draws this element (Chromium or Gecko).
fn in_web(el: &UIElement) -> bool {
    matches!(el.get_framework_id().unwrap_or_default().as_str(), "Chrome" | "Gecko")
}

/// Is it a part of a page, and not of the browser around it?
fn in_page(ui: &UIAutomation, el: &UIElement) -> bool {
    let Ok(walker) = ui.get_control_view_walker() else { return false };
    let mut at = el.clone();
    for _ in 0..60 {
        if at.get_control_type().is_ok_and(|t| t == uiautomation::types::ControlType::Document) {
            return true;
        }
        let Ok(up) = walker.get_parent(&at) else { return false };
        at = up;
    }
    false
}

/// Controls a click presses that UI Automation can press as well.
const PRESS_ROLES: &[&str] = &["AXButton", "AXCheckBox", "AXRadioButton", "AXMenuItem", "AXLink", "AXTab", "AXCell", "AXRow"];

/// The smallest element under `pt`: the hit test may stop at a container whose
/// children it does not search (a list, a toolbar), so look a few levels further.
fn smallest_at(ui: &UIAutomation, pt: (f64, f64)) -> Option<UIElement> {
    let mut el = ui.element_from_point(uiautomation::types::Point::new(pt.0.round() as i32, pt.1.round() as i32)).ok()?;
    let walker = ui.get_control_view_walker().ok()?;
    let area = |r: &Rect| r.width() * r.height();
    let holds = |r: &Rect| r.x0 <= pt.0 && pt.0 < r.x1 && r.y0 <= pt.1 && pt.1 < r.y1;
    for _ in 0..4 {
        let mut best: Option<(f64, UIElement)> = None;
        let mut child = walker.get_first_child(&el).ok();
        // a long list's rows are not looked through one by one
        for _ in 0..64 {
            let Some(c) = child else { break };
            child = walker.get_next_sibling(&c).ok();
            if let Some(r) = rect(&c).filter(|r| holds(r) && area(r) > 0.0) {
                if best.as_ref().is_none_or(|(a, _)| area(&r) < *a) {
                    best = Some((area(&r), c));
                }
            }
        }
        match best {
            Some((a, c)) if rect(&el).is_none_or(|r| a <= area(&r)) => el = c,
            _ => break,
        }
    }
    Some(el)
}

/// What a click at `pt` hits: the smallest element there, or the control it is a
/// part of (a button's label, a list item's picture).
fn target_at(ui: &UIAutomation, pt: (f64, f64)) -> Option<UIElement> {
    let el = smallest_at(ui, pt)?;
    if PRESS_ROLES.contains(&role_of(&el)) {
        return Some(el);
    }
    let walker = ui.get_control_view_walker().ok()?;
    let mut up = walker.get_parent(&el).ok();
    for _ in 0..2 {
        let Some(p) = up else { break };
        let role = role_of(&p);
        if role == "AXWindow" {
            break;
        }
        if PRESS_ROLES.contains(&role) && actionable(&p) {
            return Some(p);
        }
        up = walker.get_parent(&p).ok();
    }
    Some(el)
}

/// A pattern call that does what a click on the control does.
enum Press {
    Invoke(uiautomation::patterns::UIInvokePattern),
    Toggle(uiautomation::patterns::UITogglePattern),
    Select(uiautomation::patterns::UISelectionItemPattern),
    Open(uiautomation::patterns::UIExpandCollapsePattern),
}

// UI Automation runs in the multithreaded apartment: its objects may move between threads.
unsafe impl Send for Press {}

impl Press {
    fn of(el: &UIElement) -> Option<Press> {
        if !presses(el) {
            return None;
        }
        use uiautomation::patterns::{UIExpandCollapsePattern, UIInvokePattern, UISelectionItemPattern, UITogglePattern};
        use uiautomation::types::ExpandCollapseState;
        if let Ok(p) = el.get_pattern::<UIInvokePattern>() {
            return Some(Press::Invoke(p));
        }
        if let Ok(p) = el.get_pattern::<UITogglePattern>() {
            return Some(Press::Toggle(p));
        }
        if let Ok(p) = el.get_pattern::<UISelectionItemPattern>() {
            return Some(Press::Select(p));
        }
        match el.get_pattern::<UIExpandCollapsePattern>() {
            Ok(p) if p.get_state().is_ok_and(|s| s != ExpandCollapseState::LeafNode) => Some(Press::Open(p)),
            _ => None,
        }
    }

    fn run(&self) -> uiautomation::Result<()> {
        use uiautomation::types::ExpandCollapseState;
        match self {
            Press::Invoke(p) => p.invoke(),
            Press::Toggle(p) => p.toggle(),
            Press::Select(p) => p.select(),
            // a click opens a closed one and closes an open one
            Press::Open(p) => match p.get_state()? {
                ExpandCollapseState::Collapsed => p.expand(),
                _ => p.collapse(),
            },
        }
    }
}

/// How long a press may take before it counts as delivered and maybe still working.
const PRESS_WAIT: Duration = Duration::from_millis(1500);

/// Is it certain that the control was not pressed? A timeout, a busy app or a
/// general failure may come after the press did its work (a dialog it opened
/// holds the call): pressing again would press twice.
fn press_refused(code: i32) -> bool {
    const MAY_HAVE_WORKED: [u32; 6] = [
        0x8013_1505, // UIA_E_TIMEOUT
        0x8000_4005, // E_FAIL
        0x8001_0105, // RPC_E_SERVERFAULT
        0x8001_010A, // RPC_E_SERVERCALL_RETRYLATER
        0x8007_06BA, // RPC_S_SERVER_UNAVAILABLE
        0x8007_06BE, // RPC_S_CALL_FAILED
    ];
    !MAY_HAVE_WORKED.contains(&(code as u32))
}

/// The title of the browser window in front as it is told to a screen reader: Chrome says there
/// that the window is private, and not in the title everybody sees.
pub fn browser_title() -> Option<String> {
    let mut ax = WinAx::new();
    let ui = ax.ui().ok()?;
    let window = ui.element_from_handle((crate::desktop::front_window() as isize).into()).ok()?;
    let walker = ui.get_raw_view_walker().ok()?;
    let mut kid = walker.get_first_child(&window).ok();
    while let Some(k) = kid {
        if k.get_classname().is_ok_and(|c| c == "BrowserRootView") {
            return k.get_name().ok();
        }
        kid = walker.get_next_sibling(&k).ok();
    }
    None
}

/// The control under `pt` pressed through UI Automation, if it still has `role`. The
/// pointer does not move. Ok also when it may have worked: the effect check decides.
pub fn press_at(pt: (f64, f64), role: &str) -> Result<(), String> {
    let mut ax = WinAx::new();
    let ui = ax.ui()?;
    let el = target_at(ui, pt).ok_or_else(|| format!("No element under {:.0},{:.0}.", pt.0, pt.1))?;
    let now = role_of(&el);
    if now != role {
        return Err(format!("The element under {:.0},{:.0} became {} instead of {}.", pt.0, pt.1, now, role));
    }
    let press = Press::of(&el).ok_or_else(|| format!("{} under {:.0},{:.0} has no pattern to press.", role, pt.0, pt.1))?;
    let pid = el.get_process_id().unwrap_or(0);
    let before = crate::desktop::windows_of(pid);
    // A press that opens a modal dialog may not return until the dialog closes: it
    // runs on a thread of its own, and a new window of the app counts as delivered.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        com_here();
        let _ours = crate::desktop::Pressing::begin();
        let _ = tx.send(press.run().map_err(|e| (e.code(), e.to_string())));
    });
    let begun = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(Ok(())) => return Ok(()),
            Ok(Err((code, msg))) if press_refused(code) => return Err(format!("Pressing {} through UI Automation failed ({}).", role, msg)),
            Ok(Err(_)) => return Ok(()),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
        if pid != 0 && crate::desktop::windows_of(pid).iter().any(|w| !before.contains(w)) {
            return Ok(());
        }
        if begun.elapsed() > PRESS_WAIT {
            // no answer and no window: it may still have worked, so it is not pressed
            // again; the effect check tells
            return Ok(());
        }
    }
}

/// What the engine needs to know of the element under a point.
fn hit_of(ui: &UIAutomation, el: &UIElement) -> AxHit {
    const PARENTS: usize = 3;
    let mut around = Vec::new();
    let mut inside = String::new();
    if let Ok(walker) = ui.get_control_view_walker() {
        let begun = Instant::now();
        let mut up = walker.get_parent(el).ok();
        for depth in 0..40 {
            let Some(p) = up else { break };
            if begun.elapsed() > LIST_TIME || role_of(&p) == "AXWindow" { break; }
            if inside.is_empty() && groups(&p) { inside = short_title(&name_of(&p)); }
            if depth < PARENTS { around.push((role_of(&p).to_string(), title_of(&p), id_of(&p))); }
            if depth + 1 >= PARENTS && !inside.is_empty() { break; }
            up = walker.get_parent(&p).ok();
        }
    }
    AxHit {
        role: role_of(el).to_string(),
        title: title_of(el),
        frame: rect(el),
        enabled: el.is_enabled().unwrap_or(true),
        pressable: presses(el),
        in_web: in_web(el),
        bundle: el.get_process_id().ok().and_then(crate::desktop::process_exe).unwrap_or_default(),
        around,
        inside,
        id: id_of(el),
    }
}

// ---------- OCR with Windows.Media.Ocr ----------

use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

/// Engines for the user's languages plus Russian and English where installed.
fn ocr_engines() -> Result<Vec<OcrEngine>, String> {
    let mut out: Vec<(String, OcrEngine)> = Vec::new();
    let mut add = |e: OcrEngine| {
        let tag = e.RecognizerLanguage().and_then(|l| l.LanguageTag()).map(|t| t.to_string().to_lowercase()).unwrap_or_default();
        if !out.iter().any(|(t, _)| *t == tag) {
            out.push((tag, e));
        }
    };
    if let Ok(e) = OcrEngine::TryCreateFromUserProfileLanguages() {
        add(e);
    }
    for tag in ["ru", "en-US"] {
        if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(tag)) {
            if OcrEngine::IsLanguageSupported(&lang).unwrap_or(false) {
                if let Ok(e) = OcrEngine::TryCreateFromLanguage(&lang) {
                    add(e);
                }
            }
        }
    }
    if out.is_empty() {
        return Err("Windows has no OCR language installed (Settings → Time & language → Language: a language with optical character recognition).".into());
    }
    Ok(out.into_iter().map(|(_, e)| e).collect())
}

/// Text lines in a BGRA image (every installed engine's lines, each once).
pub fn recognize(bgra: Vec<u8>, w: u32, h: u32) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    read_lines(bgra, w, h, |t, _, _, _| {
        if !lines.contains(&t) { lines.push(t); }
    })?;
    Ok(lines)
}

pub fn ocr_places(path: &str) -> Result<Vec<(String, [f64; 4])>, String> {
    picture_places(image::open(path).map_err(|e| e.to_string())?.to_rgb8())
}

/// Every installed language reads the picture, so one place may come in several readings.
fn picture_places(picture: image::RgbImage) -> Result<Vec<(String, [f64; 4])>, String> {
    let img = image::DynamicImage::ImageRgb8(picture).to_rgba8();
    let (w, h) = img.dimensions();
    let mut pixels = img.into_raw();
    for p in pixels.chunks_exact_mut(4) { p.swap(0, 2); }
    let mut places = Vec::new();
    read_lines(pixels, w, h, |t, line, sx, sy| {
        let Ok(words) = line.Words() else { return };
        let mut bounds = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for i in 0..words.Size().unwrap_or(0) {
            let Ok(r) = words.GetAt(i).and_then(|word| word.BoundingRect()) else { return };
            bounds[0] = bounds[0].min(f64::from(r.X) * sx);
            bounds[1] = bounds[1].min(f64::from(r.Y) * sy);
            bounds[2] = bounds[2].max(f64::from(r.X + r.Width) * sx);
            bounds[3] = bounds[3].max(f64::from(r.Y + r.Height) * sy);
        }
        let place = (t, bounds);
        if bounds[2] > bounds[0] && bounds[3] > bounds[1] && !places.contains(&place) {
            places.push(place);
        }
    })?;
    Ok(places)
}

/// COM for this thread, and kept for the whole program: without it Windows unloads its text
/// recognition with the last thread that used it, and what is remembered of it points nowhere.
fn com_here() {
    static KEPT: std::sync::Once = std::sync::Once::new();
    KEPT.call_once(|| {
        // SAFETY: the call takes nothing; what it returns is kept until the program ends.
        let _ = unsafe { windows::Win32::System::Com::CoIncrementMTAUsage() };
    });
    // S_FALSE or "changed mode" when this thread already has COM: fine
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
}

fn read_lines(bgra: Vec<u8>, w: u32, h: u32, mut visit: impl FnMut(String, &windows::Media::Ocr::OcrLine, f64, f64)) -> Result<(), String> {
    let original = (w, h);
    com_here();
    let max = OcrEngine::MaxImageDimension().unwrap_or(2600).max(64);
    let (bgra, w, h) = if w > max || h > max {
        let img = image::RgbaImage::from_raw(w, h, bgra).ok_or("Bad image size.")?;
        let k = max as f64 / w.max(h) as f64;
        let (nw, nh) = (((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1));
        (image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle).into_raw(), nw, nh)
    } else {
        (bgra, w, h)
    };
    let err = |e: windows::core::Error| format!("Windows OCR: {}", e);
    let writer = DataWriter::new().map_err(err)?;
    writer.WriteBytes(&bgra).map_err(err)?;
    let buf = writer.DetachBuffer().map_err(err)?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, w as i32, h as i32).map_err(err)?;
    for e in ocr_engines()? {
        let r = e.RecognizeAsync(&bmp).and_then(|op| op.join()).map_err(err)?;
        let ls = r.Lines().map_err(err)?;
        for i in 0..ls.Size().map_err(err)? {
            let Ok(line) = ls.GetAt(i) else { continue };
            if let Ok(t) = line.Text() {
                let text = t.to_string();
                if !text.trim().is_empty() {
                    visit(text, &line, f64::from(original.0) / f64::from(w), f64::from(original.1) / f64::from(h));
                }
            }
        }
    }
    Ok(())
}

/// OCR of a screen region (desktop pixels on Windows).
pub struct WinOcr;

impl OcrProbe for WinOcr {
    fn read(&mut self, region: Rect) -> Result<Vec<String>, String> {
        let (x0, y0) = (region.x0.floor() as i32, region.y0.floor() as i32);
        let (w, h) = (((region.x1 - region.x0).ceil() as i32).max(1), ((region.y1 - region.y0).ceil() as i32).max(1));
        let bgra = crate::desktop::grab_bgra(x0, y0, w, h)?;
        recognize(bgra, w as u32, h as u32)
    }
    fn places(&mut self, picture: image::RgbImage) -> Result<Vec<super::print::Line>, String> {
        Ok(super::print::one_reading(picture_places(picture)?))
    }
    fn window(&self) -> Option<Rect> {
        crate::desktop::front_frame()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_file_in_a_folder_gets_a_real_click() {
        use super::selects_and_opens;
        assert!(selects_and_opens(50007, true, true), "a file in a folder: a pattern would open it");
        assert!(!selects_and_opens(50007, false, true), "a row that is only selected");
        assert!(!selects_and_opens(50000, true, true), "a button");
    }

    /// Each picture is read in a thread of its own; once the last of them had ended, Windows
    /// unloaded what the next one still pointed at, and the program fell.
    /// `FIGARO_OCR_PNG=frame.png` reads a real picture, which takes longer.
    #[test]
    fn ocr_goes_on_after_the_thread_that_read_before() {
        let own = std::env::temp_dir().join(format!("figaro-ocr-{}.png", std::process::id()));
        image::RgbImage::from_pixel(400, 120, image::Rgb([255, 255, 255])).save(&own).unwrap();
        let path = std::env::var("FIGARO_OCR_PNG").unwrap_or_else(|_| own.to_string_lossy().into_owned());
        for gap in [0, 300, 20, 700, 0, 100] {
            let read = |p: String| std::thread::spawn(move || super::ocr_places(&p).map(|l| l.len()));
            let first = read(path.clone());
            std::thread::sleep(std::time::Duration::from_millis(gap));
            let second = read(path.clone());
            println!("{:?} {:?}", first.join().unwrap(), second.join().unwrap());
        }
        let _ = std::fs::remove_file(&own);
    }
    /// A screenshot with a "Create" label at (100,80) and another at (100,200).
    #[test]
    #[ignore]
    fn ocr_keeps_duplicate_label_positions() {
        let path = std::env::var("FIGARO_DUPLICATE_LABEL_PNG").expect("FIGARO_DUPLICATE_LABEL_PNG");
        let places = super::ocr_places(&path).unwrap();
        for top in [80.0, 200.0] {
            assert!(places.iter().any(|(s, b)| s.eq_ignore_ascii_case("Create")
                && (b[0] - 100.0).abs() < 20.0 && (b[1] - top).abs() < 20.0 && b[2] > b[0] && b[3] > b[1]),
                "missing label near (100,{top}): {places:?}");
        }
    }
    /// `FIGARO_OCR_PNG=frame.png cargo test --release -- --ignored ocr`: Windows OCR on a picture.
    #[test]
    #[ignore]
    fn ocr_reads_a_png() {
        let path = std::env::var("FIGARO_OCR_PNG").expect("FIGARO_OCR_PNG");
        let img = image::open(path).unwrap().to_rgba8();
        let (w, h) = img.dimensions();
        let mut px = img.into_raw();
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        let lines = super::recognize(px, w, h).unwrap();
        println!("{} lines: {:?}", lines.len(), lines.iter().take(8).collect::<Vec<_>>());
        assert!(!lines.is_empty());
    }
}
