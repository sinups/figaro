//! Windows: Figaro's icon by the clock and the panel that a click on it opens, as the
//! menu bar icon and its panel on macOS. The icon is the logo with a coloured dot that
//! says whether it hears, thinks, acts, is done or has a problem; its tip says the same
//! in words. The panel has the line of what goes on now, the rows "Aloud" and
//! "Who thinks", the limit once it is known, "Send a report", and "Open", "Settings", "Turn off".
//! It belongs to the ear's process, so it is there exactly while the ear is.

use super::dots::Dots;
use super::hand::Wish;
use super::pet_win::{self, Pet};
use crate::brain::{Brain, ClaudeModel, Thinker};
use crate::usage::Usage;
use crate::{tr, trf};
use cpui::{App, AppControl, Appearance, Bitmap, Color, IconName, Options, Theme, Ui, Waker, Window};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWMWINDOWATTRIBUTE};
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, GetDC, GetMonitorInfoW, MonitorFromPoint, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT,
    NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, CreateWindowExW, DefWindowProcW, DestroyIcon, DispatchMessageW, FindWindowExW, GetClassNameW, PeekMessageW,
    RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, ShowWindow, TranslateMessage, HICON, ICONINFO, MSG, PM_REMOVE, SW_RESTORE,
    WM_APP, WM_CONTEXTMENU, WM_HOTKEY, WM_LBUTTONUP, WNDCLASSW, WS_POPUP,
};

/// What the icon and the panel's first line say.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub look: Dots,
    /// How loud the voice is, 0..1.
    pub level: f32,
    pub text: String,
}

/// What the panel shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Content {
    pub state: State,
    /// The agent is in control: the panel offers to stop it.
    pub control: bool,
    pub speak: bool,
    pub brain: usize,
    pub limits: Vec<Usage>,
    /// Nobody carries out commands: the panel offers to turn the pilot on.
    pub pilot_off: bool,
}

/// What a click in the panel asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Did {
    /// The face comes with its line to type in.
    Write,
    Pilot,
    Open,
    Settings,
    Report,
    Off,
    Stop,
    Speak(bool),
    Brain(usize),
}

/// Who thinks, as the menu on macOS offers it: each Claude, then the rest.
const BRAINS: [(Thinker, Option<ClaudeModel>); 5] = [
    (Thinker::Claude, Some(ClaudeModel::Haiku)),
    (Thinker::Claude, Some(ClaudeModel::Sonnet)),
    (Thinker::Claude, Some(ClaudeModel::Opus)),
    (Thinker::Codex, None),
    (Thinker::Ollama, None),
];

fn brain_title((t, m): (Thinker, Option<ClaudeModel>)) -> String {
    match m {
        Some(m) => format!("Claude {}", m.title()),
        None => t.title().to_string(),
    }
}

fn brain_index(b: &Brain) -> usize {
    BRAINS.iter().position(|(t, m)| *t == b.planner && m.is_none_or(|m| m == b.claude_model)).unwrap_or(1)
}

const WIDTH: f32 = 340.0;
/// Between the blocks of the panel, and inside a card.
const GAP: f32 = 12.0;
/// A row of a card, and one with a second line.
const ROW: f32 = 44.0;
const TALL: f32 = 56.0;
/// A limit: its words, the bar and what is said about it, two lines and one.
const LIMIT: f32 = 114.0;
/// Width of a limit's bar: the panel without its padding and the card's.
const BAR: f32 = WIDTH - 2.0 * 16.0 - 2.0 * 12.0;

/// The colour of the dot on the icon; None: the plain logo.
fn dot(look: Dots) -> Option<u32> {
    match look {
        Dots::Ready => None,
        Dots::Off => Some(0x8E8E93),
        _ => look.color(false),
    }
}

/// The panel is as tall as what is in it, so nothing is cut and no hole is left.
fn height(c: &Content) -> f32 {
    let blocks = [
        Some(40.0),
        Some(32.0),
        c.pilot_off.then_some(TALL),
        c.control.then_some(TALL),
        Some(2.0 * ROW),
        (!c.limits.is_empty()).then_some(LIMIT * c.limits.len() as f32),
        Some(TALL),
        Some(32.0),
    ];
    let all: Vec<f32> = blocks.into_iter().flatten().collect();
    all.iter().sum::<f32>() + GAP * (all.len() - 1) as f32 + 32.0
}

/// The panel itself; returns what was clicked.
pub fn panel(ui: &mut Ui<'_>, c: &Content) -> Option<Did> {
    let mut did = None;
    let t = ui.theme().clone();
    ui.column().w_fill().h_fill().p(16).gap(GAP).bg_surface().children(|ui| {
        ui.row().w_fill().h(40).gap(12).items_center().children(|ui| {
            ui.image(&logo()).size(36, 36);
            ui.column().gap(2).children(|ui| {
                ui.row().gap(6).items_center().children(|ui| {
                    ui.text("Figaro").font_semibold();
                    if let Some(d) = dot(c.state.look) {
                        ui.container(cpui::Style::default().w(8).h(8).rounded(4.0).bg(Color::hex(d)));
                    }
                });
                ui.text(&c.state.text).text_sm().muted();
            });
        });
        // a command in words: for a computer without a microphone, or a quiet room
        if ui.button(tr!("Type to Figaro")).primary().w_fill().disabled(c.control).clicked() {
            did = Some(Did::Write);
        }
        if c.pilot_off {
            ui.row().w_fill().h(TALL).px(12).gap(8).items_center().rounded(12).bg(t.muted).children(|ui| {
                ui.column().w(BAR - 96.0).children(|ui| {
                    ui.text(tr!("The pilot is off: commands are not carried out")).text_sm();
                });
                ui.spacer();
                if ui.button(tr!("Turn on")).outline().small().clicked() {
                    did = Some(Did::Pilot);
                }
            });
        }
        if c.control {
            ui.row().w_fill().h(TALL).px(12).gap(8).items_center().rounded(12).bg(t.warning.alpha(0.12)).children(|ui| {
                ui.text(tr!("The agent is in control")).text_sm();
                ui.spacer();
                if ui.button(tr!("Stop (Esc)")).icon(IconName::Stop).outline().small().clicked() {
                    did = Some(Did::Stop);
                }
            });
        }
        ui.column().w_fill().rounded(12).bg_muted().children(|ui| {
            // the switch keeps a place for a label after it
            ui.row().w_fill().h(ROW).pl(12).pr(4).gap(8).items_center().children(|ui| {
                ui.icon(if c.speak { IconName::VolumeHigh } else { IconName::VolumeOff }).size(16);
                ui.text(tr!("Aloud")).text_sm().font_medium();
                ui.spacer();
                let mut on = c.speak;
                if ui.switch(&mut on, "").aria_label(tr!("Aloud")).changed() {
                    did = Some(Did::Speak(on));
                }
            });
            ui.row().w_fill().h(ROW).px(12).gap(8).items_center().children(|ui| {
                ui.icon(IconName::Sparkle).size(16);
                ui.text(tr!("Who thinks")).text_sm().font_medium();
                ui.spacer();
                let options: Vec<(usize, String)> = BRAINS.iter().enumerate().map(|(n, b)| (n, brain_title(*b))).collect();
                let mut pick = c.brain;
                if ui.select(&mut pick, &options).small().w(148).changed() {
                    did = Some(Did::Brain(pick));
                }
            });
        });
        // nothing is said of a limit until there is one to show
        if !c.limits.is_empty() {
            ui.column().w_fill().rounded(12).bg_muted().children(|ui| {
                for u in &c.limits {
                    ui.column().w_fill().h(LIMIT).px(12).py(10).gap(5).children(|ui| {
                        ui.row().w_fill().items_center().children(|ui| {
                            ui.text(&trf!("Figaro used {}", u.ours_words())).text_sm().font_medium();
                            ui.spacer();
                            ui.text(&trf!("{:.0}%", u.limit.used * 100.0)).text_sm().muted();
                        });
                        let ours = (u.ours.clamp(0.0, 1.0) as f32 * BAR).max(3.0);
                        let others = ((u.limit.used - u.ours).clamp(0.0, 1.0) as f32 * BAR).min(BAR - ours);
                        ui.row().w(BAR).h(8).rounded(4.0).bg(t.border).children(|ui| {
                            ui.container(cpui::Style::default().w(ours).h(8).bg(t.accent));
                            ui.container(cpui::Style::default().w(others).h(8).bg(t.muted_foreground.alpha(0.5)));
                        });
                        ui.text(&trf!("{}: {}", u.title(), u.limit.words())).text_sm().muted();
                        ui.text(&u.counted()).text_sm().muted();
                    });
                }
            });
        }
        ui.row().w_fill().h(TALL).px(12).gap(10).items_center().rounded(12).bg_muted().children(|ui| {
            ui.icon(IconName::Bug).size(16);
            ui.column().gap(2).children(|ui| {
                ui.text(tr!("Send a report")).text_sm().font_medium();
                ui.text(tr!("It helps us a lot")).text_sm().muted();
            });
            ui.spacer();
            if ui.button(tr!("Send")).outline().small().clicked() {
                did = Some(Did::Report);
            }
        });
        ui.row().w_fill().h(32).gap(8).items_center().children(|ui| {
            if ui.button(tr!("Open")).icon(IconName::ExternalLink).small().clicked() {
                did = Some(Did::Open);
            }
            if ui.button(tr!("Settings")).icon(IconName::Gear).small().clicked() {
                did = Some(Did::Settings);
            }
            ui.spacer();
            if ui.button(tr!("Turn off")).icon(IconName::Power).ghost().small().clicked() {
                did = Some(Did::Off);
            }
        });
    });
    did
}

/// The limits worth a line: the week's, and the fullest if it is another.
fn worth_showing(all: Vec<Usage>) -> Vec<Usage> {
    let first = crate::usage::fullest(&all);
    all.into_iter().filter(|u| u.is_week() || first.as_ref() == Some(u)).collect()
}

/// This program's window with this title, and not a folder called so; the drops at the pointer
/// and the icon's own window share the name with the program's, so their classes are passed by.
fn titled(title: &str) -> Option<HWND> {
    let title = wide(title);
    let own = std::env::current_exe().ok()?.file_name()?.to_string_lossy().to_lowercase();
    let mut after: HWND = std::ptr::null_mut();
    // SAFETY: `title` is a NUL-terminated UTF-16 string that outlives the calls; the
    // handles come from the system and are only passed back to it.
    unsafe {
        loop {
            after = FindWindowExW(std::ptr::null_mut(), after, std::ptr::null(), title.as_ptr());
            if after.is_null() {
                return None;
            }
            let mut class = [0u16; 64];
            let n = GetClassNameW(after, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
            if !String::from_utf16_lossy(&class[..n]).starts_with("Figaro") && crate::desktop::window_exe(after).as_ref() == Some(&own) {
                return Some(after);
            }
        }
    }
}

/// Paints the title bar of the program's window as its page. Only Windows 11 does it; before,
/// the bar stays the system's. False: the window is not there yet.
pub fn frame(page: &[u8; 4], text: &[u8; 4]) -> bool {
    let Some(hwnd) = titled("Figaro") else { return false };
    let colour = |c: &[u8; 4]| u32::from_le_bytes([c[0], c[1], c[2], 0]);
    dwm(hwnd, DWMWA_CAPTION_COLOR, colour(page));
    dwm(hwnd, DWMWA_TEXT_COLOR, colour(text));
    true
}

fn dwm(hwnd: HWND, what: DWMWINDOWATTRIBUTE, value: u32) {
    // SAFETY: the pointer is to a u32 on the stack, and 4 is its size.
    unsafe { DwmSetWindowAttribute(hwnd, what as u32, &value as *const u32 as *const _, 4) };
}

/// Raises the program's own window. False: it is not open.
pub fn raise_window() -> bool {
    let Some(hwnd) = titled("Figaro") else { return false };
    // SAFETY: a window handle the system just gave; a stale one only makes the calls fail.
    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
    }
    true
}

/// The program's own window, raised; started when it is not open.
fn open_window() {
    if raise_window() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Err(e) = std::process::Command::new(exe).spawn() {
            eprintln!("tray: {}", e);
        }
    }
}

/// Hands a written command to the ear; set by `run`.
static SAY: OnceLock<Box<dyn Fn(String) + Send + Sync>> = OnceLock::new();
/// Starts (true) or ends a recording without the key; set by `run`.
static MIC: OnceLock<Box<dyn Fn(bool) + Send + Sync>> = OnceLock::new();
/// Throws away what is being recorded; set by `run`.
static FORGET: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// The face is on the screen: it lives there, or was called, or has something to ask.
static AT_HAND: AtomicBool = AtomicBool::new(false);

fn act(did: Did) {
    match did {
        Did::Write => super::hand::call(super::hand::Call::Line(String::new())),
        Did::Pilot => drop(std::thread::spawn(|| {
            let _ = crate::pilot::want(true);
            if let Err(e) = crate::pilot::start() {
                eprintln!("tray: {}", e);
            }
        })),
        Did::Open => open_window(),
        Did::Settings => {
            crate::setup::ask_settings();
            open_window();
        }
        Did::Report => {
            crate::setup::ask_report();
            open_window();
        }
        Did::Off => {
            remove();
            std::thread::spawn(|| {
                crate::pilot::stop();
                crate::ear::stop();
            });
        }
        Did::Stop => drop(std::thread::spawn(crate::engine::daemon::press_stop)),
        Did::Speak(on) => change(|b| b.speak = on),
        Did::Brain(n) => change(|b| {
            if let Some((t, m)) = BRAINS.get(n) {
                b.planner = *t;
                if let Some(m) = m {
                    b.claude_model = *m;
                }
            }
        }),
    }
}

fn change(f: impl FnOnce(&mut Brain)) {
    let mut b = Brain::load();
    f(&mut b);
    if let Err(e) = b.save() {
        eprintln!("tray: {}", e);
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The icon's window, for taking it away when the process ends.
static ICON_WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Where the icon was clicked, physical pixels: the panel opens there.
static CLICKED: Mutex<Option<(i32, i32)>> = Mutex::new(None);
static WAKER: OnceLock<Waker> = OnceLock::new();
/// Explorer started again and lost the icon.
static LOST: AtomicBool = AtomicBool::new(false);
const CALLBACK: u32 = WM_APP + 1;
/// NIN_SELECT | NINF_KEY: the icon chosen with the keyboard.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const ID: u32 = 1;

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    // SAFETY: a plain C struct for which all zeros is a valid, empty value.
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = ID;
    d
}

/// Takes the icon away from beside the clock; a process that ends without it leaves a
/// ghost there until the pointer passes over it.
pub fn remove() {
    let hwnd = ICON_WINDOW.swap(0, Ordering::SeqCst) as HWND;
    if !hwnd.is_null() {
        let d = icon_data(hwnd);
        // SAFETY: `d` is a filled NOTIFYICONDATAW that lives through the call.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &d) };
    }
}

fn taskbar_created() -> u32 {
    static MSG: OnceLock<u32> = OnceLock::new();
    // SAFETY: the name is a NUL-terminated UTF-16 string that lives through the call.
    *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) })
}

/// The icon window's procedure. It must not panic: a panic cannot unwind into the system.
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == CALLBACK {
        let event = (l as u32) & 0xFFFF;
        if matches!(event, NIN_SELECT | NIN_KEYSELECT | WM_CONTEXTMENU | WM_LBUTTONUP) {
            // version 4: the anchor point comes in wParam
            let at = ((w & 0xFFFF) as u16 as i16 as i32, ((w >> 16) & 0xFFFF) as u16 as i16 as i32);
            if let Ok(mut clicked) = CLICKED.lock() {
                *clicked = Some(at);
            }
            if let Some(k) = WAKER.get() {
                k.wake();
            }
        }
        return 0;
    }
    if msg == taskbar_created() {
        LOST.store(true, Ordering::SeqCst);
        return 0;
    }
    // SAFETY: the arguments are the ones the system passed to this procedure.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// The logo at `n`×`n` with the state's dot in its corner, as an icon.
fn make_icon(look: Dots, n: u32) -> HICON {
    let mut img = crate::logo::icon_image(n);
    if look == Dots::Off {
        for p in img.pixels_mut() {
            let g = ((p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32) / 10) as u8;
            *p = image::Rgba([g, g, g, p[3]]);
        }
    }
    if let Some(c) = dot(look) {
        let (r, g, b) = ((c >> 16) as u8, (c >> 8) as u8, c as u8);
        let rad = n as f32 * 0.24;
        let (cx, cy) = (n as f32 - rad - 0.5, n as f32 - rad - 0.5);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            if d <= rad + 1.2 {
                // a white ring keeps it apart from the logo
                let inside = (rad + 0.5 - d).clamp(0.0, 1.0);
                let ring = (rad + 1.7 - d).clamp(0.0, 1.0);
                let mix = |o: u8, c: u8| (c as f32 * inside + 255.0 * (ring - inside) + o as f32 * (1.0 - ring)).round() as u8;
                *p = image::Rgba([mix(p[0], r), mix(p[1], g), mix(p[2], b), (p[3] as f32 * (1.0 - ring) + 255.0 * ring).round() as u8]);
            }
        }
    }
    // SAFETY: the bitmap is n×n at 32 bits, so `bits` points at n*n*4 bytes the system
    // owns until the section is deleted, after the icon has copied it; the mask buffer
    // lives through CreateBitmap.
    unsafe {
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: n as i32,
            biHeight: -(n as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let screen = GetDC(std::ptr::null_mut());
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let color = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        ReleaseDC(std::ptr::null_mut(), screen);
        if color.is_null() || bits.is_null() {
            return std::ptr::null_mut();
        }
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (n * n * 4) as usize);
        for (d, s) in dst.chunks_exact_mut(4).zip(img.pixels()) {
            d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
        }
        let mask_bits = vec![0u8; (n.div_ceil(16) * 2 * n) as usize];
        let mask = CreateBitmap(n as i32, n as i32, 1, 1, mask_bits.as_ptr() as *const _);
        let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&ii);
        DeleteObject(mask);
        DeleteObject(color);
        icon
    }
}

/// Puts the tip's words into the fixed field, cut to fit.
fn set_tip(d: &mut NOTIFYICONDATAW, text: &str) {
    let w: Vec<u16> = text.encode_utf16().take(d.szTip.len() - 1).collect();
    d.szTip = [0; 128];
    d.szTip[..w.len()].copy_from_slice(&w);
}

/// Keeps the icon by the clock in step with `state`, on this thread, forever.
fn keep_icon(state: Arc<Mutex<State>>) {
    // SAFETY: the class name and title are NUL-terminated UTF-16 strings that live
    // through the calls, and `proc` has the signature a window procedure needs.
    let hwnd = unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let class = wide("FigaroTray");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        CreateWindowExW(0, class.as_ptr(), wide("Figaro").as_ptr(), WS_POPUP, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null())
    };
    if hwnd.is_null() {
        eprintln!("tray: no window for the icon");
        return;
    }
    let mut tried = 0;
    taskbar_created();
    // SAFETY: no arguments.
    let size = (unsafe { GetDpiForSystem() } * 16 / 96).max(16);
    let mut shown: Option<(Dots, String)> = None;
    let mut keys = false;
    let mut icon: HICON = std::ptr::null_mut();
    let mut added = false;
    loop {
        // SAFETY: `msg` is a zeroed MSG on the stack that the system fills in.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_HOTKEY && msg.wParam == pet_win::HOTKEY as usize {
                    pet_win::summon();
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if LOST.swap(false, Ordering::SeqCst) {
            added = false;
            shown = None;
        }
        // the keys' messages come to this thread, so they are taken here
        if !std::mem::replace(&mut keys, true) {
            pet_win::summon_by_keys(true);
        }
        let now = {
            let s = state.lock().unwrap();
            (s.look, s.text.clone())
        };
        if shown.as_ref() != Some(&now) {
            let new = make_icon(now.0, size);
            let mut d = icon_data(hwnd);
            d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
            d.uCallbackMessage = CALLBACK;
            d.hIcon = new;
            set_tip(&mut d, &format!("Figaro: {}", now.1));
            // SAFETY: `d` lives through the calls, and the old icon is ours and no longer shown.
            unsafe {
                if added {
                    Shell_NotifyIconW(NIM_MODIFY, &d);
                } else if Shell_NotifyIconW(NIM_ADD, &d) != 0 {
                    eprintln!("tray: the icon is by the clock");
                    added = true;
                    ICON_WINDOW.store(hwnd as isize, Ordering::SeqCst);
                    d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                    Shell_NotifyIconW(NIM_SETVERSION, &d);
                } else if tried == 0 {
                    // no taskbar yet, as just after signing in: tried again below
                    eprintln!("tray: the taskbar did not take the icon yet");
                }
                tried += 1;
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
            icon = new;
            // without the icon in place, the next turn tries again
            shown = added.then_some(now);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The panel's top left corner, logical pixels: above the click, inside its screen's work area.
fn place(at: (i32, i32), scale: f32, height: f32) -> (f32, f32) {
    let (w, h) = ((WIDTH * scale) as i32, (height * scale) as i32);
    let gap = (12.0 * scale) as i32;
    // SAFETY: `mi` is a MONITORINFO on the stack with its size set, as the call asks.
    let area = unsafe {
        let mon = MonitorFromPoint(POINT { x: at.0, y: at.1 }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        mi.rcWork
    };
    let x = (at.0 - w / 2).clamp(area.left + gap, (area.right - w - gap).max(area.left + gap));
    // the taskbar is mostly at the bottom; at the top the panel drops below it
    let y = if at.1 > (area.top + area.bottom) / 2 { area.bottom - h - gap } else { area.top + gap };
    (x as f32 / scale, y as f32 / scale)
}

struct Tray {
    state: Arc<Mutex<State>>,
    control: Arc<dyn Fn() -> bool + Send + Sync>,
    started: bool,
    /// Where the icon was clicked, the screen's scale there, and how tall the open panel is.
    open: ((i32, i32), f32, f32),
    /// The panel got the keyboard once: losing it later closes it.
    focused: bool,
    /// The limits, and when they were read.
    limits: (Option<Instant>, Vec<Usage>),
    brain: Brain,
    /// When a click elsewhere put the panel away: a click on the icon does that too, and
    /// must not open it again at once.
    lost: Option<Instant>,
    /// The face at hand over every program.
    pet: Pet,
}

impl Tray {
    fn content(&mut self) -> Content {
        if self.limits.0.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.limits = (Some(Instant::now()), worth_showing(crate::usage::current()));
            self.brain = Brain::load();
        }
        Content {
            state: self.state.lock().unwrap().clone(),
            control: (self.control)(),
            speak: self.brain.speak,
            brain: brain_index(&self.brain),
            limits: self.limits.1.clone(),
            pilot_off: !crate::pilot::is_running(),
        }
    }
}

const PANEL: &str = "panel";

/// The colours of the panel.
fn theme(dark: bool) -> Theme {
    let t = if dark { Theme::dark() } else { Theme::light() }.with_accent(Color::hex(0xC9480F));
    let (background, surface, border, muted) = if dark { (0x141416, 0x1c1c1f, 0x2c2c31, 0x29292e) } else { (0xf7f7f8, 0xffffff, 0xe7e7ea, 0xebebee) };
    Theme { background: Color::hex(background), surface: Color::hex(surface), border: Color::hex(border), muted: Color::hex(muted), ..t }
}

fn logo() -> Bitmap {
    static ICON: OnceLock<Bitmap> = OnceLock::new();
    ICON.get_or_init(|| Bitmap::from_rgba(96, 96, crate::logo::icon_image(96).into_raw()).expect("96×96 RGBA")).clone()
}

impl App for Tray {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if ui.window() == pet_win::window() {
            let now = self.state.lock().unwrap().clone();
            let _ = (self.control)(); // looks at the engine, which sets `WORK`
            let wish = ui.with_theme(super::pet_view::theme(super::pet_win::dark()), |ui| self.pet.ui(ui, &now));
            match wish {
                Some(Wish::Say(text)) => {
                    if let Some(say) = SAY.get() {
                        say(text);
                    }
                }
                Some(Wish::Mic(on)) => {
                    if let Some(mic) = MIC.get() {
                        mic(on);
                    }
                }
                Some(Wish::Forget) => {
                    if let Some(forget) = FORGET.get() {
                        forget();
                    }
                }
                Some(Wish::Stop) => act(Did::Stop),
                None => {}
            }
            return;
        }
        let c = self.content();
        if !self.focused {
            ui.focus_window();
            // Windows 11 rounds its own panels and gives them a shadow, but not a bare window
            if let Some(hwnd) = titled("Figaro panel") {
                dwm(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND as u32);
            }
        }
        // a task that begins or ends while it is open adds and takes away lines
        let (at, scale, was) = self.open;
        let tall = height(&c);
        if tall != was {
            self.open.2 = tall;
            let (x, y) = place(at, scale, tall);
            ui.set_window_size(WIDTH, tall);
            ui.set_window_position(x, y);
        }
        let focused = ui.window_focused();
        if let Some(did) = panel(ui, &c) {
            let close = matches!(did, Did::Write | Did::Open | Did::Settings | Did::Report | Did::Off);
            act(did);
            self.limits.0 = None;
            if close {
                ui.close_window();
            }
        } else if self.focused && !focused {
            // a click elsewhere puts it away, as menus do
            ui.close_window();
            self.lost = Some(Instant::now());
        }
        self.focused |= focused;
        // the line and the limits stay current while it is open
        ui.request_repaint_after(Duration::from_millis(500));
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if !self.started {
            self.started = true;
            let _ = WAKER.set(app.waker());
            eprintln!("tray: the panel is ready");
        }
        let there = app.windows().contains(&pet_win::window());
        match AT_HAND.load(Ordering::Relaxed) {
            true if !there => app.open_window(pet_win::window(), pet_win::options()),
            false if there => {
                app.close_window(pet_win::window());
                self.pet.closed();
            }
            _ => {}
        }
        let Some(at) = CLICKED.lock().unwrap().take() else { return };
        let panel = Window::named(PANEL);
        if app.windows().contains(&panel) {
            app.close_window(panel);
            return;
        }
        if self.lost.take().is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
            return;
        }
        // SAFETY: no arguments.
        let scale = (unsafe { GetDpiForSystem() } as f32 / 96.0).max(1.0);
        self.focused = false;
        self.limits.0 = None;
        let tall = height(&self.content());
        self.open = (at, scale, tall);
        let (x, y) = place(at, scale, tall);
        let options = Options::new("Figaro panel").size(WIDTH, tall).position(x, y).decorations(false).resizable(false).always_on_top(true).skip_taskbar(true);
        app.open_window(panel, options);
    }
}

/// Runs the icon and its panel on this thread until the process ends. `state` says,
/// whenever asked, what goes on; `control`, whether the agent is in control.
/// `say` takes a command written in the panel or beside the face at hand; `mic` starts or
/// ends a recording, and `forget` throws it away.
pub fn run(state: impl Fn() -> State + Send + 'static, control: impl Fn() -> bool + Send + Sync + 'static, say: impl Fn(String) + Send + Sync + 'static, mic: impl Fn(bool) + Send + Sync + 'static, forget: impl Fn() + Send + Sync + 'static) -> i32 {
    let _ = SAY.set(Box::new(say));
    let _ = MIC.set(Box::new(mic));
    let _ = FORGET.set(Box::new(forget));
    let shared = Arc::new(Mutex::new(state()));
    {
        let shared = shared.clone();
        std::thread::spawn(move || loop {
            let s = state();
            *shared.lock().unwrap() = s;
            std::thread::sleep(Duration::from_millis(100));
        });
    }
    {
        let shared = shared.clone();
        std::thread::spawn(move || keep_icon(shared));
    }
    let control: Arc<dyn Fn() -> bool + Send + Sync> = Arc::new(control);
    let looks = control.clone();
    std::thread::spawn(move || loop {
        use super::hand;
        let stays = crate::engine::prefs::EnginePrefs::load().face_stays();
        let _ = looks(); // looks at the engine, which sets `WORK`
        let on = hand::lives(stays) || hand::GUEST.load(Ordering::Relaxed) || hand::calling() || hand::work().asks || super::tells::note().is_some();
        hand::HERE.store(on, Ordering::Relaxed);
        // the first time the panel may not be ready yet: told again until it is
        if let Some(k) = WAKER.get() {
            if AT_HAND.swap(on, Ordering::Relaxed) != on {
                k.wake();
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    });
    let tray = Tray { state: shared, control, started: false, open: ((0, 0), 1.0, 0.0), focused: false, limits: (None, Vec::new()), brain: Brain::load(), lost: None, pet: Pet::new() };
    let options = Options::new("Figaro").appearance(Appearance::System).themes(theme(false), theme(true));
    let code = match cpui::run_in_background(options, tray) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("tray: {}", e);
            1
        }
    };
    remove();
    code
}

/// `--tray-snapshot OUT_PREFIX [dark]`: the panel and the icon in each state, drawn into
/// PNG files without a window.
pub fn snapshot(args: &[String]) -> i32 {
    let Some(out) = args.first() else {
        eprintln!("usage: --tray-snapshot OUT_PREFIX [dark]");
        return 2;
    };
    let dark = args.iter().any(|a| a == "dark");
    let week = |used, ours| Usage {
        limit: crate::usage::Limit { kind: "seven_day".into(), used, resets_at: crate::usage::in_days(1.2) },
        per_weight: None,
        ours,
        at_most: false,
        from: Some(crate::usage::in_days(-5.8)),
    };
    let ready = State { look: Dots::Ready, level: 0.0, text: trf!("Hold {} and speak", tr!("right\u{a0}Alt")) };
    let cases = [
        ("panel", Content { state: ready.clone(), control: false, speak: true, brain: 1, limits: vec![week(0.77, 0.021)], pilot_off: false }),
        ("panel-new", Content { state: ready.clone(), control: false, speak: false, brain: 3, limits: vec![], pilot_off: true }),
        ("panel-text", Content { state: State { text: tr!("Type what to do").into(), ..ready }, control: false, speak: false, brain: 3, limits: vec![], pilot_off: false }),
        ("panel-working", Content { state: State { look: Dots::Working, level: 0.0, text: tr!("Opening Calculator").into() }, control: true, speak: true, brain: 1, limits: vec![week(0.4, 0.05)], pilot_off: false }),
    ];
    for (name, c) in cases {
        let path = format!("{}-{}{}.png", out, name, if dark { "-dark" } else { "" });
        if let Err(e) = draw(&path, dark, c) {
            eprintln!("{}", e);
            return 1;
        }
        println!("{}", path);
    }
    let long = "Answer Nora: Friday at 7 works, and Tom is coming too. Show me the letter before you send it.";
    let which = "There are two invoices for May in Downloads: from the hosting company and from the phone company. Which one should I rename?";
    let many = [tr!("Presentation made: 6 slides with pictures and a common style. The file is in Documents."); 6].join("\n");
    use super::pet_view::Choice;
    let send = "Send this letter to Nora? “Hi Nora, Friday at 7 works for us, and Tom is coming too.”";
    for (name, look, text, asks, live) in [
        ("pet", Dots::Ready, None, None, None),
        ("pet-near", Dots::Ready, None, None, None),
        ("pet-listens", Dots::Listening, None, None, None),
        ("pet-says", Dots::Listening, None, None, Some("Open Notes and")),
        ("pet-dictates", Dots::Listening, None, None, Some(long)),
        ("pet-recognizes", Dots::Thinking, None, None, Some("Open Notes and")),
        ("pet-works", Dots::Thinking, None, None, None),
        ("pet-told-long", Dots::Ready, None, Some((many.as_str(), Choice::Told)), None),
        ("pet-line", Dots::Ready, Some(""), None, None),
        ("pet-typed", Dots::Ready, Some(tr!("Open Notepad and write hello")), None, None),
        ("pet-long", Dots::Ready, Some(long), None, None),
        ("pet-asks", Dots::Question, None, Some((which, Choice::Words)), None),
        ("pet-answers", Dots::Question, Some("The first one"), Some((which, Choice::Words)), None),
        ("pet-confirms", Dots::Question, None, Some((send, Choice::Confirm)), None),
        ("pet-told", Dots::Ready, None, Some((tr!("Presentation made: 6 slides with pictures and a common style. The file is in Documents."), Choice::Told)), None),
        ("pet-stopped", Dots::Ready, None, Some((tr!("Stopped: you clicked or pressed a key.\nTo go on from here, click below or say “go on”."), Choice::GoOn)), None),
    ] {
        let path = format!("{}-{}.png", out, name);
        if let Err(e) = draw_pet(&path, look, text, asks, live, (name == "pet-near", dark)) {
            eprintln!("{}", e);
            return 1;
        }
        println!("{}", path);
    }
    // the icons, large enough to look at
    for (look, name) in Dots::ALL {
        let path = format!("{}-icon-{}.png", out, name);
        match icon_png(look, 64).save(&path) {
            Ok(()) => println!("{}", path),
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        }
    }
    0
}

/// The icon's picture, as `make_icon` draws it.
fn icon_png(look: Dots, n: u32) -> image::RgbaImage {
    let icon = make_icon(look, n);
    let mut out = image::RgbaImage::new(n, n);
    if icon.is_null() {
        return out;
    }
    // SAFETY: the bitmap the icon is drawn into is n×n at 32 bits, so the n*n*4 bytes
    // read back fit `out`; every object made here is released before the block ends.
    unsafe {
        use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, SelectObject};
        use windows_sys::Win32::UI::WindowsAndMessaging::{DrawIconEx, DI_NORMAL};
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: n as i32,
            biHeight: -(n as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mem = CreateCompatibleDC(std::ptr::null_mut());
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !bmp.is_null() && !bits.is_null() {
            let old = SelectObject(mem, bmp);
            DrawIconEx(mem, 0, 0, icon, n as i32, n as i32, 0, std::ptr::null_mut(), DI_NORMAL);
            let src = std::slice::from_raw_parts(bits as *const u8, (n * n * 4) as usize);
            for (p, s) in out.pixels_mut().zip(src.chunks_exact(4)) {
                *p = image::Rgba([s[2], s[1], s[0], s[3]]);
            }
            SelectObject(mem, old);
            DeleteObject(bmp);
        }
        DeleteDC(mem);
        DestroyIcon(icon);
    }
    out
}

/// The face at hand, its line with `text` or a question, into a PNG.
fn draw_pet(path: &str, look: Dots, text: Option<&str>, asks: Option<(&str, super::pet_view::Choice)>, live: Option<&'static str>, (near, dark): (bool, bool)) -> Result<(), String> {
    use super::hand::Form;
    use super::pet_view::{theme, view, width, Asks, Choice, Show, Tall, WINDOW};
    struct Shot {
        look: Dots,
        text: Option<String>,
        asks: Option<(String, Choice)>,
        tall: Tall,
        dark: bool,
        live: Option<&'static str>,
        near: bool,
    }
    impl App for Shot {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let (hears, works, open) = (self.look == Dots::Listening, self.look == Dots::Thinking, self.text.is_some());
            let words = if works { "Answer Nora about Friday" } else if hears { tr!("Listening") } else { super::hand::at_rest() };
            let form = match &self.asks {
                None if self.live.is_some() => self.tall.open(self.live.unwrap_or_default(), hears),
                Some((_, choice)) => self.tall.form(*choice),
                None if open => self.tall.open(self.text.as_deref().unwrap_or_default(), hears),
                None => Form::pill(width(ui, words), true),
            };
            let asks = self.asks.as_ref().map(|(words, choice)| Asks { words, choice: *choice });
            let show = Show { form, far: (0.5, false), dark: self.dark, live: self.live, focus: if open { 1.0 } else { 0.0 }, hears, recognizes: self.look == Dots::Thinking && self.live.is_some(), works, level: 0.8, t: 0.4, words, asks, open, idle: !hears && !works && !open && self.live.is_none() && self.asks.is_none(), tall: self.tall, near: if self.near || self.text.as_ref().is_some_and(|t| !t.is_empty()) { 1.0 } else { 0.0 }, alpha: 1.0, fresh: true };
            (_, self.tall) = view(ui, &show, self.text.as_mut().unwrap_or(&mut String::new()));
        }
    }
    let target = cpui::Offscreen::new(WINDOW.0 as f32, WINDOW.1 as f32, 2.0).map_err(|e| e.to_string())?.transparent(true);
    save(path, (target, true), theme(dark), Shot { dark, near, live, look, text: text.map(String::from), asks: asks.map(|(w, c)| (w.into(), c)), tall: Tall::ONE })
}

/// One frame of the panel with `c` in it, into a PNG.
fn draw(path: &str, dark: bool, c: Content) -> Result<(), String> {
    struct Shot(Content);
    impl App for Shot {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let _ = panel(ui, &self.0);
        }
    }
    save(path, (cpui::Offscreen::new(WIDTH, height(&c), 2.0).map_err(|e| e.to_string())?, false), theme(dark), Shot(c))
}

/// `target`: what to draw on, and whether it is see-through.
fn save(path: &str, (mut target, clear): (cpui::Offscreen, bool), theme: Theme, mut app: impl App) -> Result<(), String> {
    let mut ctx = cpui::Context::new(theme);
    for _ in 0..3 {
        ctx.frame(&mut target, &mut app);
    }
    let s = target.snapshot();
    let mut rgba = Vec::with_capacity(s.pixels.len() * 4);
    for p in &s.pixels {
        // the colours come multiplied by the alpha
        let a = if clear { p >> 24 } else { 255 };
        let whole = |v: u32| ((v & 0xFF) * 255 / a.max(1)).min(255) as u8;
        rgba.extend_from_slice(&[whole(p >> 16), whole(p >> 8), whole(*p), a as u8]);
    }
    image::RgbaImage::from_raw(s.width, s.height, rgba).ok_or("bad size")?.save(path).map_err(|e| e.to_string())
}
