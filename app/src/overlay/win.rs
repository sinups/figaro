//! The overlay window on Windows: a layered, click-through, top-most tool window
//! that never takes the focus. Screen capture leaves it out, unless the person films
//! Figaro at work; the engine's frames never have it (`desktop::unfilmed`). It follows
//! the pointer, like on macOS. The words are in a
//! window of their own, beside the drop or the octopus.

use super::draw::{self, Look, Scene};
use super::{flight, octo, words, Visual};
use crate::activity::Activity;
use crate::desktop::unfilmed;
use crate::engine::prefs::{CursorLook, EnginePrefs};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW, RegisterClassW, ShowWindow, TranslateMessage,
    UpdateLayeredWindow, GetCursorPos, MsgWaitForMultipleObjectsEx, PostThreadMessageW, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_NULL, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// A window with soft edges over everything, which clicks go through.
pub struct Layered {
    hwnd: HWND,
    shown: bool,
    filmed: bool,
}

impl Layered {
    /// `filmed`: a capture of the screen has it.
    pub fn new(filmed: bool) -> Result<Layered, String> {
        crate::desktop::dpi_aware();
        // SAFETY: the class name and title are NUL-terminated UTF-16 strings that live
        // through the calls; the system's DefWindowProcW is the window's procedure.
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: module, lpszClassName: unfilmed::CURSOR, ..std::mem::zeroed() };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                unfilmed::CURSOR,
                wide("Figaro").as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                module,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return Err("CreateWindowExW failed".into());
            }
            if !filmed {
                unfilmed::share(hwnd, false);
            }
            Ok(Layered { hwnd, shown: false, filmed })
        }
    }

    /// Shows it to recorders or hides it from them.
    pub fn film(&mut self, on: bool) {
        if self.filmed != on {
            self.filmed = on;
            unfilmed::share(self.hwnd, on);
        }
    }

    pub fn show(&mut self) {
        if !self.shown {
            // SAFETY: our own window's handle.
            unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            self.shown = true;
        }
    }

    pub fn hide(&mut self) {
        if self.shown {
            // SAFETY: our own window's handle.
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.shown = false;
        }
    }

    /// Move the window to `at` and, when given, put a new picture in it, `alpha` of 255 solid.
    pub fn put(&self, at: POINT, picture: Option<(usize, usize, Vec<u8>)>, alpha: u8) {
        // SAFETY: the section is w×h at 32 bits, so `bits` points at the w*h*4 bytes
        // written; `rgba` has as many. Every GDI object made here is released before the
        // block ends, and the pointers passed are to locals that outlive the calls.
        unsafe {
            let Some((w, h, rgba)) = picture else {
                // only the position changes
                UpdateLayeredWindow(self.hwnd, std::ptr::null_mut(), &at, std::ptr::null(), std::ptr::null_mut(), std::ptr::null(), 0, std::ptr::null(), 0);
                return;
            };
            let screen = GetDC(std::ptr::null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if !bmp.is_null() && !bits.is_null() {
                // premultiplied RGBA → premultiplied BGRA, as UpdateLayeredWindow wants
                let dst = std::slice::from_raw_parts_mut(bits as *mut u8, w * h * 4);
                for (d, s) in dst.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
                    d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
                }
                let old = SelectObject(mem, bmp);
                let size = SIZE { cx: w as i32, cy: h as i32 };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
                UpdateLayeredWindow(self.hwnd, screen, &at, &size, mem, &src, 0, &blend, ULW_ALPHA);
                SelectObject(mem, old);
                DeleteObject(bmp);
            }
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);
        }
    }
}

impl Drop for Layered {
    fn drop(&mut self) {
        // SAFETY: our own window, made on this thread.
        unsafe { DestroyWindow(self.hwnd) };
    }
}

struct Overlay {
    window: Layered,
    /// What was drawn last, to skip identical frames.
    drawn: Option<(Look, u32, u32)>,
    scale: f32,
    /// The person chose the octopus; and it itself, made when it is first shown.
    octopus: bool,
    figure: Option<octo::win::Figure>,
    /// How many times it could not be drawn: after a few it is not tried again.
    broken: u8,
    /// Drawn by the engine, whose frames can leave it out in any case.
    engine: bool,
    /// Recorders have it.
    filmed: bool,
    /// The words beside it, and what they were last.
    said: Layered,
    text: Option<(String, bool, u32, u8)>,
    size: (usize, usize),
    /// The person wants to read what the octopus does.
    tells: bool,
}

/// The system pointer, in pixels of the desktop.
fn pointer() -> POINT {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: `p` is a POINT on the stack that the call fills in.
    unsafe { GetCursorPos(&mut p) };
    p
}

impl Overlay {
    fn new(engine: bool) -> Result<Overlay, String> {
        let window = Layered::new(false)?;
        // SAFETY: no arguments and no pointers.
        let scale = (unsafe { GetDpiForSystem() } as f32 / 96.0).max(1.0);
        Ok(Overlay { window, drawn: None, scale, octopus: false, figure: None, broken: 0, engine, filmed: false, said: Layered::new(false)?, text: None, size: (0, 0), tells: true })
    }

    /// The words under the pointer at `at`, or beside the octopus there; None: there are none.
    fn say(&mut self, label: Option<String>, v: &Visual, at: POINT, bubble: bool) {
        let Some(label) = label else {
            self.said.hide();
            self.text = None;
            return;
        };
        let scale = super::pet_win::screen_at((at.x, at.y)).map_or(self.scale, |s| s.k as f32);
        let now = (label, bubble, super::dot_color(v.look) ^ scale.to_bits(), (v.opacity * 255.0) as u8);
        let picture = if self.text.as_ref() == Some(&now) { None } else { words::pill(&now.0, (!bubble).then(|| super::dot_color(v.look)), scale) };
        if let Some((w, h, _)) = &picture {
            self.size = (*w, *h);
        }
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let far = |points: f32| (points * scale) as i32;
        // under what is pointed at; the octopus is taller than the drop
        let mut to = POINT { x: at.x + if bubble { -w / 2 } else { far(14.0) }, y: at.y + far(if bubble { 34.0 } else { 26.0 }) };
        if let Some(s) = super::pet_win::screen_at((at.x, at.y)) {
            let px = |v: f64| (v * s.k) as i32;
            let (left, right, low) = (px(s.area.x), px(s.area.x + s.area.w), px(s.area.y + s.area.h));
            to.x = to.x.min(right - w - 4).max(left + 4);
            if to.y + h > low {
                to.y = at.y - h - far(if bubble { 72.0 } else { 26.0 });
            }
        }
        self.said.put(to, picture, now.3);
        self.said.show();
        self.text = Some(now);
    }

    fn hide(&mut self) {
        self.window.hide();
        self.said.hide();
        self.text = None;
        self.drawn = None;
        if let Some(f) = &mut self.figure {
            f.hide();
        } else if self.octopus && flight::soon() {
            self.make_figure();
        }
        flight::set_place(self.octopus.then(|| pointer()).map(|p| (p.x as f64, p.y as f64)));
    }

    fn size(&self, prefs: &EnginePrefs) -> f64 {
        prefs.cursor_size.points() * f64::from(self.scale)
    }

    /// The look the person chose; it changes at once, also in the middle of a task.
    fn choose(&mut self, prefs: &EnginePrefs) {
        self.octopus = prefs.cursor == CursorLook::Octopus && self.broken < 3;
        self.filmed = prefs.recorded && (self.engine || unfilmed::sure());
        self.window.film(self.filmed);
        self.said.film(self.filmed);
        self.tells = prefs.cursor_words;
        if let Some(f) = &mut self.figure {
            f.film(self.filmed);
        }
        if !self.octopus {
            self.figure = None;
            // the pointer goes by itself again
            flight::set_place(None);
        } else if self.figure.as_ref().is_some_and(|f| f.size() != self.size(prefs)) {
            self.figure = None;
        } else if let Some(f) = &mut self.figure {
            f.set(prefs.color(), prefs.cursor_sounds);
        }
        flight::set_swift(self.octopus);
    }

    fn make_figure(&mut self) {
        let prefs = EnginePrefs::load();
        self.figure = octo::win::Figure::new(self.filmed, self.size(&prefs));
        match &mut self.figure {
            Some(f) => f.set(prefs.color(), prefs.cursor_sounds),
            None => self.no_figure(),
        }
    }

    /// It cannot be drawn: the usual cursor comes out instead.
    fn no_figure(&mut self) {
        self.figure = None;
        self.octopus = false;
        self.broken += 1;
        flight::set_place(None);
        flight::set_swift(false);
    }

    /// The octopus in place of the drop; false: it is not chosen, or cannot be drawn.
    fn figure(&mut self, step: Option<octo::Step>, v: &Visual) -> bool {
        let (true, Some(step)) = (self.octopus, step) else { return false };
        if self.figure.as_ref().map_or(!step.called, |f| f.gone(&step)) {
            self.hide();
            if step.says && !step.called && v.label.is_some() {
                // the other one is at work: here are only the words the person says to it
                self.say(v.label.clone(), v, pointer(), false);
            }
            return true;
        }
        if self.figure.is_none() {
            self.make_figure();
            if self.figure.is_none() {
                return false;
            }
        }
        let p = pointer();
        let Some(at) = self.figure.as_mut().and_then(|f| f.show(step, v.opacity, (p.x as f64, p.y as f64))) else {
            self.no_figure();
            return false;
        };
        flight::set_place(Some(at));
        self.window.hide();
        self.drawn = None;
        let label = octo::words(&step, v, self.tells, false).filter(|_| step.called);
        self.say(label, v, POINT { x: at.0 as i32, y: at.1 as i32 }, true);
        true
    }

    fn show(&mut self, s: &Shown) {
        let v = &s.visual;
        if self.figure(s.step, v) {
            return;
        }
        let cur = pointer();
        // the pointer's hotspot at the canvas's `CURSOR` point
        let at = POINT { x: cur.x - (draw::CURSOR.0 * self.scale) as i32, y: cur.y - (draw::CURSOR.1 * self.scale) as i32 };
        let click_age = s.click_age.filter(|a| *a < draw::CLICK_RING_S);
        let anim = v.look.animated(v.phase_t, click_age);
        let key = (
            v.look,
            if anim { (v.phase_t * 60.0) as u32 ^ (click_age.map(|a| (a * 60.0) as u32 + 1).unwrap_or(0) << 16) } else { 0 },
            (v.opacity * 100.0) as u32,
        );
        let picture = if self.drawn != Some(key) {
            self.drawn = Some(key);
            Some(draw::render(Scene { look: v.look, phase_t: v.phase_t, click_age, opacity: v.opacity, arrow: false }, self.scale))
        } else {
            None
        };
        self.window.put(at, picture, 255);
        self.window.show();
        self.say(v.label.clone(), v, cur, false);
    }
}

/// One frame: the drop, seconds since the last click, and what a character plays in place of
/// the drop; None: this is no place for one.
pub struct Shown {
    pub visual: Visual,
    pub click_age: Option<f32>,
    pub step: Option<octo::Step>,
}

/// Runs the overlay on this thread, forever. `act` is kept current by the engine's
/// events from another thread. `cursor`: the agent's cursor is shown, not only a drawing.
pub fn run(act: Arc<Mutex<Activity>>, cursor: bool) -> ! {
    let mut yields = super::Yields::default();
    let mut easel = super::ink::Easel::<super::ink_win::WinPane>::default();
    run_with(true, move || {
        easel.frame();
        if !cursor {
            return None;
        }
        let mut a = act.lock().unwrap();
        a.tick();
        flight::set_soon(a.in_control());
        let visual = super::visual(&a).filter(|_| !yields.now(&a))?;
        Some(Shown { visual, click_age: a.last_click.map(|t| t.elapsed().as_secs_f32()), step: Some(octo::Step::of(&a)) })
    })
}

fn messages() {
    // SAFETY: `msg` is a zeroed MSG on the stack that the system fills in.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Runs a cursor at the pointer on this thread, forever: `next` says, some 60 times a
/// second, what it looks like; None: hidden. `engine`: this is the engine's process.
pub fn run_with(engine: bool, mut next: impl FnMut() -> Option<Shown>) -> ! {
    let mut ov = match Overlay::new(engine) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("overlay: {}", e);
            loop {
                std::thread::park();
            }
        }
    };
    let frame = Duration::from_millis(16);
    let mut chosen: Option<Instant> = None;
    loop {
        let started = Instant::now();
        messages();
        if chosen.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            chosen = Some(started);
            ov.choose(&EnginePrefs::load());
        }
        match next() {
            Some(s) => ov.show(&s),
            None => ov.hide(),
        }
        // an octopus that sits still needs fewer pictures
        let still = ov.octopus && ov.figure.as_ref().is_some_and(|f| !f.quick());
        // and where the processor draws them, half of its time stays with the task
        let took = started.elapsed();
        let rest = if still { (frame * 2).saturating_sub(took).max(took) } else { frame.saturating_sub(took) };
        if !rest.is_zero() {
            if ov.octopus {
                aside(|| std::thread::sleep(rest));
            } else {
                std::thread::sleep(rest);
            }
        }
    }
}

/// `work` on a thread of its own, while the windows of this one answer. Whoever asks Windows
/// what is on the screen asks them too, and would stand still for as long as a picture is
/// drawn or slept over.
pub fn aside<T: Send>(work: impl FnOnce() -> T + Send) -> Option<T> {
    // SAFETY: no arguments and no pointers.
    let me = unsafe { GetCurrentThreadId() };
    std::thread::scope(|s| {
        let t = s.spawn(move || {
            let made = work();
            // SAFETY: an empty message, which only wakes the thread that waits.
            unsafe { PostThreadMessageW(me, WM_NULL, 0, 0) };
            made
        });
        while !t.is_finished() {
            // SAFETY: no handles are given.
            unsafe { MsgWaitForMultipleObjectsEx(0, std::ptr::null(), 5, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
            messages();
        }
        t.join().ok()
    })
}

/// `--cursor-demo octopus`: it goes over the screen by itself, with targets to reach, whatever
/// the settings say. Nothing is pressed and the pointer is not moved. Esc ends it.
pub fn demo() -> i32 {
    crate::desktop::dpi_aware();
    // SAFETY: no arguments and no pointers.
    let dpi = f64::from(unsafe { GetDpiForSystem() }) / 96.0;
    let mut demo = octo::Demo::new(crate::desktop::main_bounds());
    let began = Instant::now();
    let Some(mut figure) = octo::win::Figure::new(true, EnginePrefs::load().cursor_size.points() * dpi) else { return 1 };
    println!("ready in {} ms", began.elapsed().as_millis());
    let prefs = EnginePrefs::load();
    figure.set(prefs.color(), prefs.cursor_sounds);
    let side = (28.0 * dpi) as usize;
    let targets: Vec<Layered> = demo.spots.iter().filter_map(|(x, y)| {
        let mut w = Layered::new(true).ok()?;
        w.put(POINT { x: *x as i32 - side as i32 / 2, y: *y as i32 - side as i32 / 2 }, Some(octo::Demo::target(side)), 255);
        w.show();
        Some(w)
    }).collect();
    // the time each frame took to make, and from one to the next
    let (mut made, mut gaps, mut last) = (Vec::new(), Vec::new(), None);
    demo.start();
    while let Some(step) = demo.now().map(octo::Step::of) {
        let started = Instant::now();
        messages();
        let p = pointer();
        if crate::desktop::key_down_now(crate::keys::ESCAPE) || figure.show(step, 1.0, (p.x as f64, p.y as f64)).is_none() {
            break;
        }
        made.push(started.elapsed().as_secs_f64() * 1000.0);
        gaps.extend(last.replace(started).map(|t: Instant| (started - t).as_secs_f64() * 1000.0));
        if let Some(rest) = Duration::from_millis(16).checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    drop(targets);
    for (name, all) in [("a picture takes", &mut made), ("from one to the next", &mut gaps)] {
        all.sort_by(f64::total_cmp);
        let at = |q: f64| all.get((all.len().saturating_sub(1) as f64 * q) as usize).copied().unwrap_or(0.0);
        println!("{} frames, {}: median {:.1} ms, 95% {:.1} ms, longest {:.1} ms", all.len(), name, at(0.5), at(0.95), at(1.0));
    }
    octo::Demo::report(figure.misses());
    0
}
