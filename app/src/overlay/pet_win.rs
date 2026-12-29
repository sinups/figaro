//! Figaro at hand on Windows: a small field with a microphone over every program, in the ear's
//! process. It lives above, in the middle of the screen, unless it is put elsewhere. A click on it, or Ctrl+Alt+Space, opens the line, which has the
//! keyboard and grows with what is typed. While it hears or works, a word or two and a stop button
//! are in the small field. It does what `pet` does on macOS, and `pet_view` draws it.
//!
//! The window is see-through and always of one size, so that only its picture changes; where
//! nothing is drawn, clicks go through to what is behind. It takes the keyboard only for the
//! line, gives it back to the program that had it, and screen captures leave it out, so the
//! agent never sees it. While the agent works it says what the task is and has a button to stop
//! it; the agent's own clicks go through it. With a question it unfolds: the words, the buttons
//! of a confirmation and the line to answer in.

use super::dots::Dots;
use super::hand::{self, go, plate_at, sides, Area, Far, Form, Home, Rests, Wish, AWAY, DRAFT, GUEST, MARGIN, OPEN, TOLD, Turn, VOICE, Work};
use super::pet_view::{self, Asks, Choice, Press, Show, Tall, WINDOW};
use super::tells::{self, Said};
use super::tray::State;
use crate::desktop::{answer_key, unfilmed};
use crate::tr;
use cpui::{Options, Ui, Window};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, SetFocus, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_SPACE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsHungAppWindow, SetForegroundWindow, SetWindowLongW, SetWindowPos, SystemParametersInfoW, GUITHREADINFO, GWL_EXSTYLE, HWND_TOPMOST, SPI_GETCLIENTAREAANIMATION,
    SWP_NOACTIVATE, SWP_NOSIZE, WS_EX_NOACTIVATE,
};

/// `unfilmed::PLATE` finds the window by it.
const TITLE: &str = "Figaro at hand";
/// From one picture to the next: while something moves, while it only breathes, and out of sight.
const FAST: Duration = Duration::from_millis(16);
const SLOW: Duration = Duration::from_millis(33);
const UNSEEN: Duration = Duration::from_millis(250);

pub const HOTKEY: i32 = 1;
static SUMMONED: AtomicBool = AtomicBool::new(false);

/// Takes Ctrl+Alt+Space in every program, or gives it back; Alt+Shift+Space if another program
/// has that one. It is the second choice, as Alt+Shift changes the keyboard's language. The
/// messages come to the thread that calls this.
pub fn summon_by_keys(on: bool) {
    // SAFETY: plain values; a null window ties the keys to this thread.
    unsafe {
        if !on {
            UnregisterHotKey(std::ptr::null_mut(), HOTKEY);
        } else if ![MOD_CONTROL | MOD_ALT, MOD_ALT | MOD_SHIFT].iter().any(|with| RegisterHotKey(std::ptr::null_mut(), HOTKEY, with | MOD_NOREPEAT, VK_SPACE as u32) != 0) {
            eprintln!("pet: Ctrl+Alt+Space and Alt+Shift+Space belong to other programs");
        }
    }
}

/// The keys were pressed.
pub fn summon() {
    GUEST.store(true, Ordering::Relaxed);
    SUMMONED.store(true, Ordering::Relaxed);
}

pub fn window() -> Window {
    Window::named("pet")
}

pub fn options() -> Options {
    Options::new(TITLE).size(WINDOW.0 as f32, WINDOW.1 as f32).decorations(false).resizable(false).transparent(true).always_on_top(true).skip_taskbar(true).focused(false)
}

/// A screen: what of it windows may use, in its own points, and how many pixels a point has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    monitor: HMONITOR,
    pub area: Area,
    pub k: f64,
}

/// The pointer, in pixels.
fn pointer() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: `p` is a POINT on the stack that the call fills in.
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

pub fn screen_at((x, y): (i32, i32)) -> Option<Screen> {
    // SAFETY: `mi` has its size set and `dx`, `dy` live on the stack, as the calls ask;
    // the monitor handle comes from the system.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut mi) == 0 {
            return None;
        }
        let (mut dx, mut dy) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let k = dx.max(96) as f64 / 96.0;
        let r = mi.rcWork;
        Some(Screen { monitor, area: Area { x: r.left as f64 / k, y: r.top as f64 / k, w: (r.right - r.left) as f64 / k, h: (r.bottom - r.top) as f64 / k }, k })
    }
}

/// The control of this window that has the keyboard.
fn inner_focus(window: HWND) -> HWND {
    // SAFETY: `info` is on the stack with its size set, as the call asks.
    unsafe {
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(GetWindowThreadProcessId(window, std::ptr::null_mut()), &mut info) == 0 {
            return std::ptr::null_mut();
        }
        info.hwndFocus
    }
}

/// Windows Settings → Accessibility → Visual effects → Animation effects is off.
fn calm() -> bool {
    let mut on: i32 = 1;
    // SAFETY: this query writes one BOOL (an i32) to the pointer.
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut i32 as *mut _, 0) };
    on == 0
}

/// Windows Settings → Personalization → Colors: the mode of the programs is dark.
pub fn dark() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name) = (wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), wide("AppsUseLightTheme"));
    let (mut light, mut size) = (1u32, 4u32);
    // SAFETY: both names are NUL-terminated and outlive the call, which writes at most `size`
    // bytes into `light`.
    let done = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut light as *mut u32).cast(), &mut size) };
    done == 0 && light == 0
}

/// Our own window; it is there before it is first shown.
fn find() -> Option<HWND> {
    let title: Vec<u16> = TITLE.encode_utf16().chain([0]).collect();
    let mut after: HWND = std::ptr::null_mut();
    // SAFETY: `title` is NUL-terminated and outlives the calls; `pid` lives on the stack.
    unsafe {
        loop {
            after = FindWindowExW(std::ptr::null_mut(), after, std::ptr::null(), title.as_ptr());
            if after.is_null() {
                return None;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(after, &mut pid);
            if pid == GetCurrentProcessId() {
                return Some(after);
            }
        }
    }
}

pub struct Pet {
    hwnd: Option<HWND>,
    /// The engine's frames leave the window out. On an old Windows they cannot: there it is out
    /// of sight while the agent works.
    secret: bool,
    /// Recorders have it: the person films Figaro at work.
    filmed: bool,
    screen: Screen,
    looked: Option<Instant>,
    /// Since when the pointer is on another screen.
    other: Option<Instant>,
    home: Home,
    /// It lives on the screen, by the settings, and when they were read.
    stays: bool,
    read: Option<Instant>,
    /// The middle of its nearer end, in the points of `screen`: where it is, and its place at home.
    at: (f64, f64),
    base: (f64, f64),
    /// The agent's cursor is shown.
    cursor: bool,
    /// It is an octopus.
    twin: bool,
    /// Since when that octopus is no longer at work; the plate is out of sight until it has left.
    aside: Option<Instant>,
    /// The words of the card that is there: another one is a new question.
    card: Option<String>,
    /// The control of `front` that had the keyboard, and the window it is to get it back in.
    inner: HWND,
    back: Option<(HWND, HWND, Instant)>,
    /// The line has the keyboard, 0..1.
    focus: f64,
    /// The words of the running phrase, after what is typed.
    live: Option<String>,
    far: Far,
    /// Held by the mouse: from its middle to the pointer, and where the pointer was.
    held: Option<((f64, f64), (f64, f64), bool)>,
    /// How fast the hand moves it, points a second.
    speed: (f64, f64),
    form: Form,
    tall: Tall,
    /// The pointer is on the plate, 0..1: the cross is there then.
    near: f64,
    rests: Rests,
    /// Nothing goes on: the small field says what it is for.
    idle: bool,
    /// A command has just been sent: the plate waits for the work to begin.
    sent: Option<Instant>,
    /// How the last look and the last words began.
    look: (Dots, Instant),
    text: (String, Instant),
    turn: Turn,
    level: f64,
    alpha: f64,
    calm: (bool, Option<Instant>),
    dark: bool,
    born: Instant,
    ticked: Instant,
    /// Where the pointer was seen last, and when it moved.
    pointer: ((i32, i32), Instant),
    opened: Instant,
    /// Frames for which the line still asks for the keyboard.
    fresh: u8,
    /// The program the person works in: it has the keyboard again when the line is folded up.
    front: HWND,
    draft: String,
}

impl Pet {
    pub fn new() -> Pet {
        let now = Instant::now();
        let p = pointer();
        let screen = screen_at(p).unwrap_or(Screen { monitor: std::ptr::null_mut(), area: Area { x: 0.0, y: 0.0, w: 1440.0, h: 860.0 }, k: 1.0 });
        let home = Home::load();
        let at = home.middle(screen.area);
        Pet {
            hwnd: None,
            secret: true,
            filmed: false,
            screen,
            looked: None,
            other: None,
            home,
            stays: true,
            read: None,
            at,
            base: at,
            cursor: false,
            twin: false,
            aside: None,
            card: None,
            inner: std::ptr::null_mut(),
            back: None,
            focus: 0.0,
            live: None,
            far: sides(at, screen.area),
            held: None,
            speed: (0.0, 0.0),
            form: Form::rest(0.0),
            tall: Tall::ONE,
            near: 0.0,
            rests: Rests::default(),
            idle: false,
            sent: None,
            look: (Dots::Ready, now),
            text: (String::new(), now),
            turn: Turn::default(),
            level: 0.0,
            alpha: 1.0,
            calm: (false, None),
            dark: dark(),
            born: now,
            ticked: now,
            pointer: (p, now),
            opened: now,
            fresh: 0,
            front: std::ptr::null_mut(),
            draft: String::new(),
        }
    }

    /// The window is closed: the next one is another.
    pub fn closed(&mut self) {
        OPEN.store(false, Ordering::Relaxed);
        (self.hwnd, self.held, self.form) = (None, None, Form::rest(0.0));
    }

    fn spot(&self, (x, y): (i32, i32)) -> (f64, f64) {
        (x as f64 / self.screen.k, y as f64 / self.screen.k)
    }

    fn unfold(&mut self, ui: &mut Ui<'_>) {
        if !OPEN.swap(true, Ordering::Relaxed) {
            self.opened = Instant::now();
        }
        self.fresh = 12;
        self.activating(true);
        ui.focus_window();
    }

    fn fold(&mut self) {
        if OPEN.swap(false, Ordering::Relaxed) {
            // SAFETY: window handles from the system; a stale one only makes the call fail.
            unsafe {
                if self.hwnd == Some(GetForegroundWindow()) && !self.front.is_null() {
                    SetForegroundWindow(self.front);
                    self.back = Some((self.front, self.inner, Instant::now()));
                }
            }
            self.activating(false);
        }
    }

    /// The program is in front again, but some, as File Explorer, do not put the keyboard back in
    /// their list: Delete or an arrow would then do nothing. Where it was is known, so it goes
    /// there. A program that did it by itself is left alone.
    fn give_back(&mut self, front: HWND) {
        let Some((to, inner, since)) = self.back else { return };
        if since.elapsed() > Duration::from_secs(1) || inner.is_null() || inner == to {
            self.back = None;
            return;
        }
        if front != to {
            return;
        }
        let now = inner_focus(to);
        // SAFETY: window handles from the system: a stale one only makes the calls fail. The two
        // threads are joined for this one call, and not with a program that does not answer.
        unsafe {
            if (now.is_null() || now == to) && IsHungAppWindow(to) == 0 {
                let (me, its) = (GetCurrentThreadId(), GetWindowThreadProcessId(to, std::ptr::null_mut()));
                if AttachThreadInput(me, its, 1) != 0 {
                    SetFocus(inner);
                    AttachThreadInput(me, its, 0);
                }
            } else if now != inner {
                // it chose another place itself
                self.back = None;
            }
        }
    }

    /// Whether a click on the window makes it the active one. The library sets the window's
    /// styles anew now and then, so this is looked at on every frame.
    fn activating(&self, on: bool) {
        let Some(hwnd) = self.hwnd else { return };
        // SAFETY: our own window's handle; only its extended style bits change.
        unsafe {
            let was = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let style = if on { was & !WS_EX_NOACTIVATE } else { was | WS_EX_NOACTIVATE };
            if style != was {
                SetWindowLongW(hwnd, GWL_EXSTYLE, style as i32);
            }
        }
    }

    /// One frame of the window.
    pub fn ui(&mut self, ui: &mut Ui<'_>, now: &State) -> Option<Wish> {
        if self.hwnd.is_none() {
            self.hwnd = find();
            if let Some(h) = self.hwnd {
                (self.secret, self.filmed) = (unfilmed::share(h, false), false);
            }
        }
        let dt = self.ticked.elapsed().as_secs_f64().min(0.1);
        self.ticked = Instant::now();
        if self.calm.1.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.calm = (calm(), Some(Instant::now()));
            self.dark = dark();
        }
        if self.read.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            self.read = Some(Instant::now());
            let prefs = crate::engine::prefs::EnginePrefs::load();
            self.stays = prefs.face_stays();
            self.cursor = prefs.overlay;
            self.twin = prefs.overlay && prefs.cursor == crate::engine::prefs::CursorLook::Octopus;
            let film = self.secret && prefs.recorded && unfilmed::sure();
            if let Some(h) = self.hwnd.filter(|_| film != self.filmed) {
                self.filmed = film;
                unfilmed::share(h, film);
            }
            if self.held.is_none() {
                // it may have been sent elsewhere from the settings
                self.home = Home::load();
            }
        }
        if self.text.0 != now.text {
            self.text = (now.text.clone(), Instant::now());
        }
        let work = hand::work();
        // a question is for the person to answer, here as well: the agent touches nothing then
        let works = work.busy && !work.asks;
        let voice = VOICE.load(Ordering::Relaxed) || now.look == Dots::Listening;
        let look = hand::look(now.look, voice && now.look != Dots::Problem, matches!(tells::now(&work, ""), Some(Said::Missed(_))), &work);
        if self.look.0 != look {
            self.look = (look, Instant::now());
        }
        // SAFETY: no arguments.
        let front = unsafe { GetForegroundWindow() };
        self.give_back(front);
        if !front.is_null() && Some(front) != self.hwnd {
            self.front = front;
            self.inner = inner_focus(front);
        }
        let p = pointer();
        if p != self.pointer.0 {
            self.pointer = (p, Instant::now());
        }
        if let Some(said) = hand::said(&self.draft) {
            self.draft.push_str(&said);
        }

        let by_button = self.turn.by_button(voice);
        let hears = now.look == Dots::Listening;
        let on_plate = {
            let (at, (x, y)) = (self.spot(p), plate_at(self.at, self.form.size(), self.far, self.screen.area));
            let w = self.form.w;
            (x..x + w).contains(&at.0) && (y..y + self.form.h).contains(&at.1)
        };
        // the engine counts in pixels
        let agent = work.at.map(|(x, y)| (x / self.screen.k, y / self.screen.k));
        let rests = self.rests.now(self.spot(p), on_plate, agent);
        // while the agent works its clicks are for what is behind
        let aside = works && !rests;

        let mut wish = None;
        let called = hand::called().is_some();
        if called {
            GUEST.store(true, Ordering::Relaxed);
        }
        if (SUMMONED.swap(false, Ordering::Relaxed) || called) && !works {
            if OPEN.load(Ordering::Relaxed) {
                self.fold();
            } else {
                if let Some(s) = screen_at(p).filter(|s| *s != self.screen) {
                    self.change(s);
                }
                self.unfold(ui);
                if voice {
                    // the key to speak with may be one of those that call the line
                    wish = Some(Wish::Forget);
                }
            }
        }
        // the agent may type and click now: none of that is for the line
        if works {
            self.fold();
        }
        ui.set_click_through(aside);
        // up quickly but not at a bound, down slowly
        let loud = now.level as f64;
        self.level = if loud > self.level { self.level + (loud - self.level) * (1.0 - (-dt * 30.0).exp()) } else { loud.max(self.level * 0.9) };
        // what it asks is known a moment after it asks: until then the words say it
        let asks = if hears {
            None
        } else if work.asks {
            hand::going().asks.map(|(words, confirm)| if confirm { (words, Choice::Confirm) } else { (tells::tidy(&words), Choice::Words) })
        } else {
            tells::note().filter(|_| !work.busy).map(|n| (n.text, if n.go_on { Choice::GoOn } else if n.put_back { Choice::PutBack } else { Choice::Told }))
        };
        let was = self.live.is_some();
        let open = OPEN.load(Ordering::Relaxed);
        self.live = match tells::now(&work, if open { &self.draft } else { "" }) {
            // in the line they have joined the text
            Some(Said::Phrase(t)) if asks.is_none() && (!open || hand::heard("").is_some()) => Some(t),
            _ => None,
        };
        if was && self.live.is_none() && OPEN.load(Ordering::Relaxed) {
            // the field is there again and takes the keyboard
            self.fresh = 12;
        }
        let moved = self.settle(ui, &work, asks.as_ref(), hears, dt);

        let open = OPEN.load(Ordering::Relaxed);
        self.activating(open);
        let t = self.born.elapsed().as_secs_f64();
        self.near = go(self.near, if on_plate && !works { 1.0 } else { 0.0 }, 1.0 - (-dt * 14.0).exp(), 0.02);
        // the note does not go while the person reads it or answers
        if on_plate || hears || (open && !self.draft.trim().is_empty()) {
            tells::hold_note();
        }
        self.focus = go(self.focus, if open { 1.0 } else { 0.0 }, if self.calm.0 { 1.0 } else { 1.0 - (-dt * 11.0).exp() }, 0.01);
        // Enter is a click on the first button; with an answer begun in the line it sends that
        let key = match &asks {
            Some((_, Choice::Confirm)) => Some(answer_key::Asks::Confirm),
            Some((_, Choice::GoOn)) => Some(answer_key::Asks::GoOn),
            _ => None,
        };
        let key = key.filter(|_| !open || self.draft.trim().is_empty());
        let card = asks.as_ref().map(|(words, _)| words.clone());
        let pressed = answer_key::shows(key, card != self.card).map(|enter| match key {
            Some(answer_key::Asks::Confirm) => Press::Yes,
            _ if enter => Press::GoOn,
            _ => Press::Fold,
        });
        self.card = card;
        let says = self.says(&work);
        let words = says.as_deref().unwrap_or(hand::at_rest());
        let asks = asks.as_ref().map(|(words, choice)| Asks { words, choice: *choice });
        let show = Show { form: self.form, far: self.far, dark: self.dark, live: self.live.as_deref(), focus: self.focus, hears, recognizes: tells::ear().recognizes, works, level: self.level, t, words, asks, open, idle: self.idle, tall: self.tall, near: self.near, alpha: self.alpha, fresh: self.fresh > 0 };
        self.fresh = self.fresh.saturating_sub(1);
        let (press, tall) = pet_view::view(ui, &show, &mut self.draft);
        self.tall = tall;
        match press.or(pressed) {
            // the command is still being said: Enter ends that, and the next one sends it whole
            Some(Press::Send) if hears => wish = Some(Wish::Mic(false)),
            Some(Press::Send) if tells::ear().recognizes => {}
            Some(Press::Send) => {
                let text = self.draft.trim().to_string();
                if !text.is_empty() {
                    self.draft.clear();
                    tells::close_note();
                    self.fold();
                    self.sent = Some(Instant::now());
                    wish = Some(Wish::Say(text));
                }
            }
            Some(yes @ (Press::Yes | Press::No)) => {
                self.fold();
                wish = Some(Wish::Say(if yes == Press::Yes { tr!("yes") } else { tr!("no") }.into()));
            }
            Some(on @ (Press::GoOn | Press::PutBack)) => {
                tells::close_note();
                wish = Some(Wish::Say(if on == Press::GoOn { tr!("go on") } else { tr!("put the files back") }.into()));
            }
            Some(Press::Stop) => wish = Some(Wish::Stop),
            Some(Press::Fold) => {
                let told = tells::note().is_some();
                tells::close_note();
                self.fold();
                if hears {
                    // closed in the middle of a phrase: it is not to be carried out
                    wish = Some(Wish::Forget);
                } else if !open && !told {
                    hand::SHUT.store(true, Ordering::Relaxed);
                    GUEST.store(false, Ordering::Relaxed);
                }
            }
            Some(Press::Talk) => {
                // with nothing typed it is a command of its own: the pill is enough
                if self.draft.trim().is_empty() {
                    self.fold();
                }
                self.turn.press();
                wish = Some(Wish::Mic(true));
            }
            Some(Press::Hush) => wish = Some(Wish::Mic(false)),
            Some(Press::Grab) if self.held.is_none() && !works => {
                let s = self.spot(p);
                self.held = Some(((self.at.0 - s.0, self.at.1 - s.1), s, false));
                self.speed = (0.0, 0.0);
            }
            // down and up between two frames: nothing was seen to hold it
            Some(Press::Tap) if self.held.is_none() && !works => self.unfold(ui),
            _ => {}
        }
        self.drag(ui, p, dt);
        let empty = self.draft.trim().is_empty();
        DRAFT.store(!empty, Ordering::Relaxed);
        // a click elsewhere: what is typed stays in sight, an empty line has no use
        if OPEN.load(Ordering::Relaxed) && empty && !ui.window_focused() && self.opened.elapsed() > Duration::from_millis(500) {
            self.fold();
        }
        // what it was called for is over, the work too
        let goes = !hand::told_by_cursor(self.stays, self.cursor, &work) && (work.busy || work.end.is_some() || self.sent.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) || (self.sent.is_some() && matches!(now.look, Dots::Thinking | Dots::Working | Dots::Question)));
        if !goes {
            self.sent = None;
        }
        if !goes && !OPEN.load(Ordering::Relaxed) && !voice && !by_button && wish.is_none() && self.held.is_none() && !self.turn.pending() {
            GUEST.store(false, Ordering::Relaxed);
        }
        // beside the octopus at work it is out of sight too, but takes it back without a gap
        let lively = self.look.1.elapsed() < Duration::from_millis(1500) || self.focus != if open { 1.0 } else { 0.0 };
        let quick = moved || hears || lively || self.held.is_some() || self.fresh > 0;
        ui.request_repaint_after(if quick { FAST } else if self.alpha == 0.0 && self.aside.is_none() { UNSEEN } else { SLOW });
        wish
    }

    /// Follows the mouse that holds it; a click without a move unfolds the line.
    fn drag(&mut self, ui: &mut Ui<'_>, p: (i32, i32), dt: f64) {
        let Some((from, start, moved)) = self.held else { return };
        let s = self.spot(p);
        let moved = moved || (s.0 - start.0).hypot(s.1 - start.1) > 4.0;
        if ui.input().down {
            self.held = Some((from, start, moved));
            if moved {
                // near a place it already sticks to it, so letting go changes nothing
                let to = hand::near((s.0 + from.0, s.1 + from.1), self.screen.area).middle(self.screen.area);
                let before = self.base;
                // a little behind the hand, so that it glides into a place instead of jumping
                let k = 1.0 - (-dt * 34.0).exp();
                self.base = (go(before.0, to.0, k, 0.1), go(before.1, to.1, k, 0.1));
                self.at = self.base;
                if dt > 0.0 {
                    let now = ((self.base.0 - before.0) / dt, (self.base.1 - before.1) / dt);
                    self.speed = (self.speed.0 * 0.6 + now.0 * 0.4, self.speed.1 * 0.6 + now.1 * 0.4);
                }
            }
            return;
        }
        self.held = None;
        if !moved {
            return self.unfold(ui);
        }
        // it stays where it was put, also on the other screens
        self.home = hand::near(hand::thrown((s.0 + from.0, s.1 + from.1), self.speed), self.screen.area);
        if !self.stays && !hand::work().asks {
            self.stays = true;
            let prefs = crate::engine::prefs::EnginePrefs { face: Some(true), ..crate::engine::prefs::EnginePrefs::load() };
            if let Err(e) = prefs.save() {
                eprintln!("pet: {}", e);
            }
        }
        if let Err(e) = self.home.keep() {
            eprintln!("pet: {}", e);
        }
    }

    /// Goes to the other screen at once: its points may be of another size.
    fn change(&mut self, to: Screen) {
        let p = self.spot(self.pointer.0);
        (self.screen, self.other) = (to, None);
        match &mut self.held {
            Some((from, start, _)) => {
                let now = (self.pointer.0 .0 as f64 / to.k, self.pointer.0 .1 as f64 / to.k);
                *start = (start.0 - p.0 + now.0, start.1 - p.1 + now.1);
                self.at = (now.0 + from.0, now.1 + from.1);
            }
            None => {
                self.base = self.home.middle(to.area);
                self.at = self.base;
            }
        }
    }

    /// The words on the pill, if it has any now.
    fn says(&self, work: &Work) -> Option<String> {
        Some(match tells::now(work, "") {
            Some(Said::Listens | Said::Phrase(_)) => tr!("Listening").into(),
            Some(Said::Recognizes) => tr!("Recognizing…").into(),
            Some(Said::Asks) => tr!("Waiting for your answer").into(),
            Some(Said::Works(t) | Said::Missed(t) | Said::Ended(_, t)) => t,
            None => {
                let news = matches!(self.look.0, Dots::Thinking | Dots::Problem) && (self.sent.is_some() || self.text.1.elapsed() < TOLD);
                return news.then(|| self.text.0.clone());
            }
        })
    }

    /// Moves and grows a step towards what it has to be now; says whether there is more to do.
    fn settle(&mut self, ui: &mut Ui<'_>, work: &Work, asks: Option<&(String, Choice)>, hears: bool, dt: f64) -> bool {
        let open = OPEN.load(Ordering::Relaxed);
        let dragged = self.held.is_some_and(|(_, _, moved)| moved);
        if dragged || self.looked.is_none_or(|t| t.elapsed() > Duration::from_millis(200)) {
            self.looked = Some(Instant::now());
            if let Some(s) = screen_at(self.pointer.0) {
                if s.monitor == self.screen.monitor {
                    // the taskbar or the scale may have changed
                    (self.screen, self.other) = (s, None);
                } else if dragged || (!open && self.other.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(400)) {
                    // passing through another screen is not yet working there
                    self.change(s);
                }
            }
        }
        let calm = self.calm.0;
        let wanted = open || hears || asks.is_some() || self.live.is_some() || self.held.is_some();
        let away = hand::away_at_work(self.twin, work);
        let aside = hand::steps_aside(&mut self.aside, away, wanted);
        let hint = pet_view::width(ui, tr!("Talk or type"));
        let to = if let Some((_, choice)) = asks {
            self.tall.form(*choice)
        } else if let Some(live) = &self.live {
            self.tall.open(live, hears)
        } else if open {
            self.tall.over(if self.draft.is_empty() { hint } else { 0.0 }).open(&self.draft, hears)
        } else if let Some(says) = self.says(work) {
            Form::pill(pet_view::width(ui, &says), hears || (work.busy && !work.asks))
        } else {
            Form::rest(pet_view::width(ui, hand::at_rest()))
        };
        self.idle = !open && asks.is_none() && self.live.is_none() && self.says(work).is_none();
        if asks.is_none() {
            self.tall.asks = Tall::ONE.asks;
        }
        if !open && self.live.is_none() {
            (self.tall.line, self.tall.wide) = (Tall::ONE.line, Tall::ONE.wide);
        }
        let step = |rate: f64| if calm { 1.0 } else { 1.0 - (-dt * rate).exp() };
        let before = (self.form, self.at, self.alpha);
        self.form = self.form.toward(to, step(24.0));
        if !dragged {
            let home = self.home.middle(self.screen.area);
            let k = step(13.0);
            self.base = (go(self.base.0, home.0, k, 0.5), go(self.base.1, home.1, k, 0.5));
            self.at = self.base;
            let (left, up) = sides(home, self.screen.area);
            self.far = (go(self.far.0, left, k, 0.01), if open { self.far.1 } else { up });
        }
        let quiet = !open && asks.is_none() && self.look.0 == Dots::Ready && work.end.is_none() && self.held.is_none();
        let idle = aside || (work.busy && !work.asks && !self.secret) || (quiet && self.pointer.1.elapsed() > AWAY);
        self.alpha = go(self.alpha, if idle { 0.0 } else { 1.0 }, step(if idle && !aside { 4.0 } else { 18.0 }), 0.02);
        self.place();
        let moves = before != (self.form, self.at, self.alpha) || self.form != to;
        moves
    }

    /// Puts the window where the plate's nearer corner is in the window's own corner.
    fn place(&mut self) {
        let Some(hwnd) = self.hwnd else { return };
        let (w, h) = self.form.size();
        let (x, y) = plate_at(self.at, (w, h), self.far, self.screen.area);
        let corner = |v: f64, own: f64, all: f64, part: f64| v - MARGIN - part * (all - 2.0 * MARGIN - own);
        let px = |v: f64| (v * self.screen.k).round() as i32;
        let to = (px(corner(x, w, WINDOW.0, self.far.0)), px(corner(y, h, WINDOW.1, if self.far.1 { 1.0 } else { 0.0 })));
        // SAFETY: our own window's handle, and `r` is a RECT on the stack the call fills in.
        unsafe {
            // asked every time: the system moves it too, when the scale of the screen changes
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut r) != 0 && (r.left, r.top) != to {
                SetWindowPos(hwnd, HWND_TOPMOST, to.0, to.1, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}
