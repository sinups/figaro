//! Windows side of `desktop`: GDI screen capture, `SendInput` mouse and keyboard,
//! low-level hooks for the person's input. Coordinates are physical pixels of the
//! virtual desktop (the process is per-monitor DPI aware), with the primary display
//! at (0, 0) — the same role points play on macOS.
//!
//! Key codes stay the macOS virtual codes from `keys.rs` everywhere else; they are
//! translated here. `cmd` is Ctrl on Windows (cmd+c → Ctrl+C), `win` is the Windows key.

use super::{Frame, Permissions};
use crate::dsl::Button;
use crate::{tr, trf};
use std::sync::Once;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_KEYBOARD, INPUT_MOUSE, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

#[path = "unfilmed_win.rs"]
pub mod unfilmed;

/// Physical pixels everywhere: without this a scaled display reports and takes
/// logical coordinates, and the picture would not line up with the clicks.
pub(crate) fn dpi_aware() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    });
}

/// Primary display bounds: (x, y, width, height).
pub fn main_bounds() -> (f64, f64, f64, f64) {
    dpi_aware();
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    (0.0, 0.0, w as f64, h as f64)
}

/// How many displays show something.
pub fn displays() -> usize {
    unsafe { GetSystemMetrics(windows_sys::Win32::UI::WindowsAndMessaging::SM_CMONITORS) }.max(1) as usize
}

/// The display with the window in front (x, y, width, height); the primary one without a window.
fn front_display() -> (f64, f64, f64, f64) {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
    dpi_aware();
    if displays() < 2 {
        return main_bounds();
    }
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(front_window(), MONITOR_DEFAULTTOPRIMARY), &mut info) == 0 {
            return main_bounds();
        }
        let r = info.rcMonitor;
        (r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64)
    }
}

/// Windows asks for no permission to capture the screen or send input.
pub fn permissions() -> Permissions {
    Permissions { accessibility: true, screen: true }
}

pub fn request_screen_access() -> bool {
    true
}

pub fn request_accessibility() -> bool {
    true
}

/// The virtual-key code Windows has for one of `keys::keycode`.
pub fn virtual_key(code: u16) -> Option<u16> {
    vk(code).map(|(v, _)| v)
}

pub fn key_down_now(code: u16) -> bool {
    match vk(code) {
        Some((v, _)) => unsafe { (GetAsyncKeyState(v as i32) as u16 & 0x8000) != 0 },
        None => false,
    }
}

pub fn cursor() -> (f64, f64) {
    dpi_aware();
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x as f64, p.y as f64)
}

/// The display in use (`front_display`) through GDI, reduced like on macOS: k×k blocks averaged
/// while converting BGRA → RGB when the display is at least twice `max_w` wide.
pub fn capture_scaled(max_w: u32) -> Result<Frame, String> {
    let (xf, yf, wf, hf) = front_display();
    let (w, h) = (wf as i32, hf as i32);
    if w <= 0 || h <= 0 {
        return Err(tr!("Could not get the screen's size.").into());
    }
    let bgra = pixels(xf as i32, yf as i32, w, h)?;
    let rgb = super::downscale_bgra(&bgra, w as usize, h as usize, (w * 4) as usize, max_w)?;
    Ok(Frame { rgb, origin: (xf, yf), size_pts: (wf, hf) })
}

/// A part of the desktop (physical pixels) as sharp as it is on the screen.
pub fn capture_part(x: f64, y: f64, w: f64, h: f64) -> Result<image::RgbImage, String> {
    let (w, h) = (w.round().max(1.0) as i32, h.round().max(1.0) as i32);
    let bgra = grab_bgra(x.round() as i32, y.round() as i32, w, h)?;
    super::downscale_bgra(&bgra, w as usize, h as usize, (w * 4) as usize, w as u32)
}

/// The desktop's pixels as BGRA rows, without our own cursor and plate.
fn pixels(x: i32, y: i32, w: i32, h: i32) -> Result<Vec<u8>, String> {
    unfilmed::picture((x, y, w, h), || blit(x, y, w, h))
}

/// What anybody's capture has: GDI through DWM.
pub(crate) fn blit(x: i32, y: i32, w: i32, h: i32) -> Result<Vec<u8>, String> {
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return Err(tr!("Could not capture the screen (GetDC).").into());
        }
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp);
        // no CAPTUREBLT: it hides the person's pointer for every frame, so the pointer
        // blinks while Figaro works; DWM puts layered windows in the frame without it
        let copied = BitBlt(mem, 0, 0, w, h, screen, x, y, SRCCOPY);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down rows
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let lines = GetDIBits(mem, bmp, 0, h as u32, bgra.as_mut_ptr() as *mut _, &mut info, DIB_RGB_COLORS);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), screen);
        if copied == 0 || lines == 0 {
            return Err(tr!("Could not capture the screen (BitBlt).").into());
        }
    }
    Ok(bgra)
}

/// A region of the desktop (x, y, w, h in physical pixels) as BGRA rows, for OCR.
pub(crate) fn grab_bgra(x: i32, y: i32, w: i32, h: i32) -> Result<Vec<u8>, String> {
    dpi_aware();
    let (w, h) = (w.max(1), h.max(1));
    let mut bgra = pixels(x, y, w, h)?;
    // GDI leaves alpha at 0; OCR wants an opaque picture
    for p in bgra.chunks_exact_mut(4) {
        p[3] = 255;
    }
    Ok(bgra)
}

fn send(inputs: &[INPUT]) -> Result<(), String> {
    let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        // UIPI: a window of an elevated (administrator) app does not take input from us
        return Err(tr!("Windows did not take the input: the window probably runs as administrator.").into());
    }
    Ok(())
}

fn mouse(dx: i32, dy: i32, data: i32, flags: u32) -> INPUT {
    let mut i: INPUT = unsafe { std::mem::zeroed() };
    i.r#type = INPUT_MOUSE;
    i.Anonymous.mi.dx = dx;
    i.Anonymous.mi.dy = dy;
    i.Anonymous.mi.mouseData = data as u32;
    i.Anonymous.mi.dwFlags = flags;
    i.Anonymous.mi.dwExtraInfo = super::OWN_MARK as usize;
    i
}

/// An absolute move to (x, y) on the virtual desktop, in SendInput's 0..65535 units.
fn absolute(x: f64, y: f64) -> INPUT {
    dpi_aware();
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN) as f64,
            GetSystemMetrics(SM_YVIRTUALSCREEN) as f64,
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2) as f64,
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2) as f64,
        )
    };
    let nx = ((x - vx) * 65535.0 / (vw - 1.0)).round() as i32;
    let ny = ((y - vy) * 65535.0 / (vh - 1.0)).round() as i32;
    mouse(nx, ny, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)
}

/// There is no way to put the pointer somewhere that programs do not see.
pub fn put_pointer(x: f64, y: f64) -> Result<(), String> {
    move_to(x, y, None, 0)
}

pub fn move_to(x: f64, y: f64, _held: Option<Button>, _flags: u64) -> Result<(), String> {
    // a held button stays down by itself: the move becomes a drag
    send(&[absolute(x, y)])
}

/// When the first press of the latest click went in (`GetTickCount`).
static CLICK_BASE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// The time between the presses of a double click, as the stamps say.
const CLICK_GAP_MS: u32 = 60;

/// The `time` stamp of a press: the first press of a click is now, the n-th of a
/// double or triple click is the first plus n-1 gaps. Windows counts double clicks
/// from these stamps, and a program's mouse hook that holds the events up a little
/// would otherwise make two single clicks of them. A release, a drag's or a lone
/// press's, keeps the system's own time.
fn click_stamp(down: bool, click_state: i64) -> u32 {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    let now = unsafe { GetTickCount() };
    let base = CLICK_BASE.load(Ordering::Relaxed);
    match (down, click_state) {
        (true, 1) => {
            CLICK_BASE.store(now, Ordering::Relaxed);
            now
        }
        // a later press of the same click, while it still is one
        (_, n) if n > 1 && now.wrapping_sub(base) < 1000 => {
            let press = base.wrapping_add(CLICK_GAP_MS * (n as u32 - 1));
            if down { press } else { press.wrapping_add(12) }
        }
        _ => 0,
    }
}

pub fn button(button: Button, down: bool, x: f64, y: f64, click_state: i64, _flags: u64) -> Result<(), String> {
    // Windows counts double clicks itself from timing and place
    let flag = match (button, down) {
        (Button::Left, true) => MOUSEEVENTF_LEFTDOWN,
        (Button::Left, false) => MOUSEEVENTF_LEFTUP,
        (Button::Right, true) => MOUSEEVENTF_RIGHTDOWN,
        (Button::Right, false) => MOUSEEVENTF_RIGHTUP,
        (Button::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
        (Button::Middle, false) => MOUSEEVENTF_MIDDLEUP,
    };
    let time = click_stamp(down, click_state);
    let (mut at, mut press) = (absolute(x, y), mouse(0, 0, 0, flag));
    at.Anonymous.mi.time = time;
    press.Anonymous.mi.time = time;
    send(&[at, press])
}

fn keyboard(vk: u16, scan: u16, flags: u32) -> INPUT {
    let mut i: INPUT = unsafe { std::mem::zeroed() };
    i.r#type = INPUT_KEYBOARD;
    i.Anonymous.ki.wVk = vk;
    i.Anonymous.ki.wScan = scan;
    i.Anonymous.ki.dwFlags = flags;
    i.Anonymous.ki.dwExtraInfo = super::OWN_MARK as usize;
    i
}

pub fn key(code: u16, down: bool, _flags: u64) -> Result<(), String> {
    if code == crate::keys::ESCAPE {
        crate::desktop::watch::record_escape(true);
    }
    // modifiers are pressed as keys of their own, so the flags are not needed here
    let (v, extended) = vk(code).ok_or_else(|| trf!("There is no {} key on Windows.", code))?;
    let (v, shifts) = match symbol(code).and_then(in_layout) {
        Some((v, shifts)) => (v, shifts),
        None => (v, Vec::new()),
    };
    let mut f = if down { 0 } else { KEYEVENTF_KEYUP };
    if extended {
        f |= KEYEVENTF_EXTENDEDKEY;
    }
    let shift = |(m, ext): (u16, bool), down: bool| keyboard(m, 0, if down { 0 } else { KEYEVENTF_KEYUP } | if ext { KEYEVENTF_EXTENDEDKEY } else { 0 });
    let mut held = LAYOUT_SHIFTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut inputs = Vec::new();
    if down {
        // only the shifts nobody holds yet; they come up with the key
        let added: Vec<(u16, bool)> = shifts.into_iter().filter(|(m, _)| unsafe { GetAsyncKeyState(*m as i32) as u16 & 0x8000 } == 0).collect();
        inputs.extend(added.iter().map(|m| shift(*m, true)));
        inputs.push(keyboard(v, 0, f));
        held.retain(|(c, _)| *c != code);
        if !added.is_empty() {
            held.push((code, added));
        }
    } else {
        inputs.push(keyboard(v, 0, f));
        if let Some(i) = held.iter().position(|(c, _)| *c == code) {
            let (_, added) = held.remove(i);
            inputs.extend(added.iter().rev().map(|m| shift(*m, false)));
        }
    }
    send(&inputs)
}

/// Shifts a symbol key pressed itself (on its press), to let go on its release.
static LAYOUT_SHIFTS: std::sync::Mutex<Vec<(u16, Vec<(u16, bool)>)>> = std::sync::Mutex::new(Vec::new());

/// The character of a punctuation key, by its macOS code. Letters, digits and the
/// other keys have the same virtual key in every layout and are not here.
fn symbol(code: u16) -> Option<char> {
    Some(match code {
        24 => '=',
        27 => '-',
        30 => ']',
        33 => '[',
        39 => '\'',
        41 => ';',
        42 => '\\',
        43 => ',',
        44 => '/',
        47 => '.',
        50 => '`',
        _ => return None,
    })
}

/// The key that types `c` in the keyboard layout of the window in front, and the
/// shifts it needs: (virtual key, extended). Shift+0 is `=` on a German keyboard,
/// AltGr+8 is `[`. None: the layout has no key for it (the US key is pressed then).
fn in_layout(c: char) -> Option<(u16, Vec<(u16, bool)>)> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, VkKeyScanExW};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let hwnd = front_window();
    let thread = if hwnd.is_null() { 0 } else { unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) } };
    let layout = unsafe { GetKeyboardLayout(thread) };
    // A layout without Latin letters (Russian, Greek) keeps the US keys for shortcuts:
    // apps read Ctrl+. there by the key, not by the character it types.
    if unsafe { VkKeyScanExW('a' as u16, layout) } == -1 {
        return None;
    }
    let r = unsafe { VkKeyScanExW(c as u16, layout) };
    if r == -1 {
        return None;
    }
    let (v, state) = ((r as u16) & 0xFF, ((r as u16) >> 8) & 0xFF);
    let mut shifts = Vec::new();
    if state & 1 != 0 {
        shifts.push((0xA0, false)); // left shift
    }
    if state & 6 == 6 {
        // AltGr: left Ctrl with right Alt, as the keyboard sends it
        shifts.push((0xA2, false));
        shifts.push((0xA5, true));
    } else if state & 2 != 0 {
        shifts.push((0xA2, false));
    } else if state & 4 != 0 {
        shifts.push((0xA4, false));
    }
    // Kana and the like: not a key Figaro presses
    if state & !7 != 0 {
        return None;
    }
    Some((v, shifts))
}

/// Put `text` in through the clipboard and Ctrl+V, then give the clipboard its
/// text or picture back. The new Notepad and other WinUI apps drop and repeat Unicode key
/// events, pasting does not. Ok(false), nothing done: the clipboard holds files
/// or a drawing, which must not be lost — type the text instead.
///
/// The app reads the clipboard a little after the keys, so the old text goes back in the
/// background; `clipboard_back` waits for that.
pub fn paste_text(text: &str) -> Result<bool, String> {
    clipboard_back();
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
        SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
    const CF_UNICODETEXT: u32 = 13;
    // metafile, enhanced metafile, files: not given back as they were
    const KEPT_OUT: [u32; 3] = [3, 14, 15];
    // a picture is a DIB; the system makes the bitmap and its palette from it
    const DIB: [u32; 2] = [8, 17];
    const MADE_OF_DIB: [u32; 2] = [2, 9];
    /// A larger picture is left where it is.
    const MOST: usize = 64 << 20;
    unsafe fn bytes_of(f: u32) -> Option<Vec<u8>> {
        let h = unsafe { GetClipboardData(f) };
        if h.is_null() {
            return None;
        }
        let n = unsafe { GlobalSize(h) };
        if n == 0 || n > MOST {
            return None;
        }
        let p = unsafe { GlobalLock(h) } as *const u8;
        if p.is_null() {
            return None;
        }
        let v = unsafe { std::slice::from_raw_parts(p, n) }.to_vec();
        unsafe { GlobalUnlock(h) };
        Some(v)
    }
    /// Into the open clipboard, beside what is there.
    unsafe fn put_bytes(f: u32, b: &[u8]) {
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, b.len());
            let p = GlobalLock(h) as *mut u8;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
                GlobalUnlock(h);
                SetClipboardData(f, h as _);
            }
        }
    }
    unsafe fn open() -> bool {
        for _ in 0..10 {
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        false
    }
    unsafe fn read_text() -> Option<Vec<u16>> {
        if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } == 0 {
            return None;
        }
        let h = unsafe { GetClipboardData(CF_UNICODETEXT) };
        let p = unsafe { GlobalLock(h) } as *const u16;
        if p.is_null() {
            return None;
        }
        let mut n = 0;
        while unsafe { *p.add(n) } != 0 {
            n += 1;
        }
        let v = unsafe { std::slice::from_raw_parts(p, n) }.to_vec();
        unsafe { GlobalUnlock(h) };
        Some(v)
    }
    /// Our text, kept out of the clipboard history and cloud clipboard.
    unsafe fn write_text(w: &[u16]) -> Result<(), String> {
        unsafe { EmptyClipboard() };
        let h = unsafe { GlobalAlloc(GMEM_MOVEABLE, (w.len() + 1) * 2) };
        let p = unsafe { GlobalLock(h) } as *mut u16;
        if p.is_null() {
            return Err(tr!("Could not get memory for the clipboard.").into());
        }
        unsafe {
            std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
            *p.add(w.len()) = 0;
            GlobalUnlock(h);
            SetClipboardData(CF_UNICODETEXT, h as _);
        }
        let name: Vec<u16> = "ExcludeClipboardContentFromMonitorProcessing\0".encode_utf16().collect();
        let fmt = unsafe { RegisterClipboardFormatW(name.as_ptr()) };
        if fmt != 0 {
            let h = unsafe { GlobalAlloc(GMEM_MOVEABLE, 4) };
            unsafe { SetClipboardData(fmt, h as _) };
        }
        Ok(())
    }
    let (saved, picture, ours);
    unsafe {
        if !open() {
            return Ok(false);
        }
        let mut f = 0;
        let (mut keep_out, mut dib, mut made) = (false, None, false);
        loop {
            f = EnumClipboardFormats(f);
            if f == 0 {
                break;
            }
            keep_out |= KEPT_OUT.contains(&f);
            made |= MADE_OF_DIB.contains(&f);
            // the first is the one it was copied as, the other is made from it
            if DIB.contains(&f) && dib.is_none() {
                dib = Some(f);
            }
        }
        picture = match dib {
            Some(f) if !keep_out => {
                let b = bytes_of(f);
                keep_out = b.is_none();
                b.map(|b| (f, b))
            }
            None if made => {
                keep_out = true;
                None
            }
            _ => None,
        };
        if keep_out {
            CloseClipboard();
            return Ok(false);
        }
        saved = read_text();
        let w: Vec<u16> = text.encode_utf16().collect();
        let r = write_text(&w);
        CloseClipboard();
        r?;
        ours = GetClipboardSequenceNumber();
    }
    let ctrl = crate::keys::keycode("ctrl").ok_or("no ctrl key")?;
    let v = crate::keys::keycode("v").ok_or("no v key")?;
    // both keys come up whatever fails; the clipboard is put back below in any case
    let sent = key(ctrl, true, 0).and_then(|_| key(v, true, 0));
    let sent = sent.and(key(v, false, 0));
    // An app still busy with the key before (the Return between two lines) looks at Ctrl when
    // it gets to V: let go at once, it typed a «v» instead of the line, 12 times of 16 in the
    // new Notepad; held for 20 ms, never.
    std::thread::sleep(std::time::Duration::from_millis(80));
    let sent = sent.and(key(ctrl, false, 0));
    let back = move || {
        // the app reads the clipboard when it handles Ctrl+V, a little later
        std::thread::sleep(std::time::Duration::from_millis(170));
        unsafe {
            // something copied meanwhile is newer than what was there before
            if GetClipboardSequenceNumber() == ours && open() {
                match saved {
                    Some(w) => {
                        let _ = write_text(&w);
                    }
                    None => {
                        EmptyClipboard();
                    }
                }
                if let Some((f, b)) = picture {
                    put_bytes(f, &b);
                }
                CloseClipboard();
            }
        }
    };
    *CLIPBOARD_BACK.lock().unwrap() = Some(std::thread::spawn(back));
    sent?;
    Ok(true)
}

static CLIPBOARD_BACK: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(None);

/// Until the clipboard holds the person's text again: before anything that may copy or paste.
pub fn clipboard_back() {
    if let Some(t) = CLIPBOARD_BACK.lock().unwrap().take() {
        let _ = t.join();
    }
}

/// One character as a press and a release in a single SendInput batch (on the
/// press; the release call is a no-op): split apart while the screen is being
/// captured, the new Notepad drops and repeats characters.
pub fn type_char(c: &str, down: bool) -> Result<(), String> {
    if !down {
        return Ok(());
    }
    let mut inputs: Vec<INPUT> = c.encode_utf16().map(|u| keyboard(0, u, KEYEVENTF_UNICODE)).collect();
    inputs.extend(c.encode_utf16().map(|u| keyboard(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)));
    send(&inputs)
}

/// DY > 0 scrolls down (content moves up), as on macOS; about 120 wheel units per 60 px.
pub fn scroll(dy: i32, dx: i32, _flags: u64) -> Result<(), String> {
    let mut v = Vec::new();
    if dy != 0 {
        v.push(mouse(0, 0, -dy * 2, MOUSEEVENTF_WHEEL));
    }
    if dx != 0 {
        v.push(mouse(0, 0, dx * 2, MOUSEEVENTF_HWHEEL));
    }
    if v.is_empty() {
        return Ok(());
    }
    send(&v)
}

/// Modifier state travels as key presses on Windows, not as event flags.
pub fn flag_bits(_code: u16) -> u64 {
    0
}

/// macOS virtual key code → Windows virtual key and whether it is an extended key.
fn vk(code: u16) -> Option<(u16, bool)> {
    let letter = |c: u8| Some(((c as u16), false));
    Some(match code {
        0 => return letter(b'A'),
        1 => return letter(b'S'),
        2 => return letter(b'D'),
        3 => return letter(b'F'),
        4 => return letter(b'H'),
        5 => return letter(b'G'),
        6 => return letter(b'Z'),
        7 => return letter(b'X'),
        8 => return letter(b'C'),
        9 => return letter(b'V'),
        11 => return letter(b'B'),
        12 => return letter(b'Q'),
        13 => return letter(b'W'),
        14 => return letter(b'E'),
        15 => return letter(b'R'),
        16 => return letter(b'Y'),
        17 => return letter(b'T'),
        18 => return letter(b'1'),
        19 => return letter(b'2'),
        20 => return letter(b'3'),
        21 => return letter(b'4'),
        22 => return letter(b'6'),
        23 => return letter(b'5'),
        24 => (0xBB, false), // =
        25 => return letter(b'9'),
        26 => return letter(b'7'),
        27 => (0xBD, false), // -
        28 => return letter(b'8'),
        29 => return letter(b'0'),
        30 => (0xDD, false), // ]
        31 => return letter(b'O'),
        32 => return letter(b'U'),
        33 => (0xDB, false), // [
        34 => return letter(b'I'),
        35 => return letter(b'P'),
        36 => (0x0D, false), // return
        37 => return letter(b'L'),
        38 => return letter(b'J'),
        39 => (0xDE, false), // '
        40 => return letter(b'K'),
        41 => (0xBA, false), // ;
        42 => (0xDC, false), // \
        43 => (0xBC, false), // ,
        44 => (0xBF, false), // /
        45 => return letter(b'N'),
        46 => return letter(b'M'),
        47 => (0xBE, false), // .
        48 => (0x09, false), // tab
        49 => (0x20, false), // space
        50 => (0xC0, false), // `
        51 => (0x08, false), // backspace
        53 => (0x1B, false), // escape
        54 => (0x5B, true),  // right_cmd / win → Windows key
        55 => (0xA2, false), // cmd → left Ctrl
        56 => (0xA0, false), // shift
        57 => (0x14, false), // caps lock
        58 => (0xA4, false), // alt
        59 => (0xA2, false), // ctrl
        60 => (0xA1, false), // right shift
        61 => (0xA5, true),  // right alt
        62 => (0xA3, true),  // right ctrl
        72 => (0xAF, true),  // volume up
        73 => (0xAE, true),  // volume down
        74 => (0xAD, true),  // mute
        114 => (0x2D, true), // help → insert
        115 => (0x24, true), // home
        116 => (0x21, true), // page up
        117 => (0x2E, true), // forward delete
        119 => (0x23, true), // end
        121 => (0x22, true), // page down
        123 => (0x25, true), // left
        124 => (0x27, true), // right
        125 => (0x28, true), // down
        126 => (0x26, true), // up
        // F keys: macOS codes in key-table order → VK_F1 (0x70) + n - 1
        122 => (0x70, false),
        120 => (0x71, false),
        99 => (0x72, false),
        118 => (0x73, false),
        96 => (0x74, false),
        97 => (0x75, false),
        98 => (0x76, false),
        100 => (0x77, false),
        101 => (0x78, false),
        109 => (0x79, false),
        103 => (0x7A, false),
        111 => (0x7B, false),
        105 => (0x7C, false),
        107 => (0x7D, false),
        113 => (0x7E, false),
        106 => (0x7F, false),
        64 => (0x80, false),
        79 => (0x81, false),
        80 => (0x82, false),
        90 => (0x83, false),
        _ => return None,
    })
}

/// The person's input through low-level hooks; our events carry `OWN_MARK` in
/// `dwExtraInfo`. Escape is recorded apart: it is the stop key.
pub mod watch {
    use crate::desktop::watch::{note, record, record_escape, Kind, What};
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT,
        WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_XBUTTONUP,
    };

    unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        if code >= 0 && l != 0 {
            let m = &*(l as *const MSLLHOOKSTRUCT);
            let kind = if w as u32 == WM_MOUSEMOVE { Kind::Pointer } else { Kind::Click };
            let own = m.dwExtraInfo == crate::desktop::OWN_MARK as usize;
            if kind == Kind::Click && !own {
                let what = match w as u32 {
                    WM_MOUSEWHEEL | WM_MOUSEHWHEEL => What::Scroll,
                    WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => What::LetGo,
                    _ => What::Press,
                };
                note(what, m.flags & LLMHF_INJECTED != 0);
            }
            record(kind, own);
        }
        CallNextHookEx(std::ptr::null_mut(), code, w, l)
    }

    /// UI Automation sends this key itself when it presses or focuses a control for us, so
    /// that Windows lets the app come to the front. No keyboard has it (the code is
    /// reserved), and it is always sent by a program: it is not the person.
    fn by_ui_automation(vk: u32, flags: u32) -> bool {
        const RESERVED: u32 = 0xB9;
        vk == RESERVED && flags & LLKHF_INJECTED != 0
    }

    /// The key held to speak: speaking to Figaro is not taking over from it.
    static TALK: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];

    /// `scan` tells the left Ctrl Windows adds by itself to the right Alt (AltGr).
    fn speaking(vk: u32, scan: u32, talk: &[u32]) -> bool {
        const RIGHT_ALT: u32 = 0xA5;
        const LEFT_CTRL: u32 = 0xA2;
        const ADDED_BY_ALTGR: u32 = 0x21D;
        vk != 0 && (talk.contains(&vk) || (talk.contains(&RIGHT_ALT) && vk == LEFT_CTRL && scan == ADDED_BY_ALTGR))
    }

    /// Shift, Ctrl and Alt, left and right, as a bit each: alone they do nothing in a program.
    /// They begin a change of the keyboard's language, or are held by a resting hand. A Mac
    /// does not count them either. The Windows key does something alone: it opens Start.
    fn modifier(vk: u32) -> u32 {
        const FIRST: u32 = 0xA0;
        const LAST: u32 = 0xA5;
        if (FIRST..=LAST).contains(&vk) { 1 << (vk - FIRST) } else { 0 }
    }

    /// Volume and media keys, Caps, Num and Scroll Lock, and the code laptops send for keys of
    /// their own (brightness, Fn): the program in front gets nothing of them.
    fn elsewhere(vk: u32) -> bool {
        matches!(vk, 0xAD..=0xB3 | 0x14 | 0x90 | 0x91 | 0xFF)
    }

    /// The modifiers the person holds now, by `modifier`.
    static HELD: AtomicU32 = AtomicU32::new(0);

    /// The person holds Shift, Ctrl or Alt: a click of ours would become Ctrl+click.
    pub fn holds_modifier() -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        let held = HELD.load(Ordering::Relaxed);
        // a release on the lock screen is not told to us: the key's own state is asked too
        // SAFETY: the call takes a plain number.
        (0xA0..=0xA5).any(|vk| held & modifier(vk) != 0 && unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0)
    }

    unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        if code >= 0 && l != 0 {
            let k = &*(l as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != crate::desktop::OWN_MARK as usize && !matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
                HELD.fetch_and(!modifier(k.vkCode), Ordering::Relaxed);
            }
        }
        if code >= 0 && l != 0 && matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
            let k = &*(l as *const KBDLLHOOKSTRUCT);
            let own = k.dwExtraInfo == crate::desktop::OWN_MARK as usize;
            if k.vkCode == 0x1B {
                record_escape(own);
            } else if !by_ui_automation(k.vkCode, k.flags) && !speaking(k.vkCode, k.scanCode, &TALK.each_ref().map(|t| t.load(Ordering::Relaxed))) {
                if !own && modifier(k.vkCode) != 0 {
                    HELD.fetch_or(modifier(k.vkCode), Ordering::Relaxed);
                } else if !elsewhere(k.vkCode) {
                    if !own {
                        note(What::Key, k.flags & LLKHF_INJECTED != 0);
                    }
                    record(Kind::Keyboard, own);
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, w, l)
    }

    pub fn run(tx: std::sync::mpsc::Sender<bool>) {
        // read apart: a hook must answer at once
        std::thread::spawn(|| loop {
            let keys = crate::ear::load_key().every_code();
            for (n, slot) in TALK.iter().enumerate() {
                slot.store(keys.get(n).and_then(|c| super::virtual_key(*c)).unwrap_or(0) as u32, Ordering::Relaxed);
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        });
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let m = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0);
            let k = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0);
            let ok = !m.is_null() && !k.is_null();
            let _ = tx.send(ok);
            if !ok {
                return;
            }
            // low-level hooks are called on this thread while it pumps messages
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn the_key_ui_automation_sends_is_not_the_person() {
            assert!(super::by_ui_automation(0xB9, 0x10));
            // from a real keyboard, or any other key a program sends (a remote desktop)
            assert!(!super::by_ui_automation(0xB9, 0));
            assert!(!super::by_ui_automation(0x41, 0x10));
        }

        #[test]
        fn a_modifier_alone_and_the_volume_are_not_taking_over() {
            // Alt+Shift changes the keyboard's language
            assert!((0xA0..=0xA5).all(|vk| super::modifier(vk) != 0));
            assert!([0xAE, 0xB3, 0x14, 0xFF].into_iter().all(super::elsewhere));
            // Tab, Return, a letter, F5 and the Windows key do something
            for vk in [0x09, 0x0D, 0x41, 0x74, 0x5B, 0x5C] {
                assert!(super::modifier(vk) == 0 && !super::elsewhere(vk), "{:#x}", vk);
            }
        }

        #[test]
        fn the_key_held_to_speak_is_not_taking_over() {
            assert!(super::speaking(0x78, 0x43, &[0x78]));
            assert!(super::speaking(0xA5, 0x138, &[0xA5]) && super::speaking(0xA2, 0x21D, &[0xA5]));
            // a left Ctrl of the person's own, and any other key
            assert!(!super::speaking(0xA2, 0x1D, &[0xA5]) && !super::speaking(0x41, 0x1E, &[0x78, 0]) && !super::speaking(0x41, 0x1E, &[0; 8]));
        }
    }
}

/// An ordinary key held to speak, such as F9 or the K of Ctrl+Alt+K, is Figaro's alone: a
/// browser would open its reading mode on F9, a spreadsheet would recalculate. With other
/// modifiers than the chosen ones it stays theirs. Modifiers do nothing by themselves.
pub mod talk_key {
    use crate::holdkey::HoldKey;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
    };

    /// The ordinary key to keep; 0: none.
    static KEEP: AtomicU32 = AtomicU32::new(0);
    /// The modifiers that go with it, as `modifiers` counts them.
    static WITH: AtomicU32 = AtomicU32::new(0);
    static DOWN: AtomicBool = AtomicBool::new(false);
    /// The key `DOWN` is about.
    static HELD: AtomicU32 = AtomicU32::new(0);

    /// The keys to speak with now; None: nothing is kept.
    pub fn keep(k: Option<HoldKey>) {
        let vk = k.and_then(|k| k.key).and_then(super::virtual_key).unwrap_or(0);
        WITH.store(k.map_or(0, |k| k.control as u32 | (k.option as u32) << 1 | (k.shift as u32) << 2), Ordering::Relaxed);
        KEEP.store(vk as u32, Ordering::Relaxed);
    }

    /// Ctrl, Alt, Shift and the Windows keys that are down.
    fn modifiers() -> u32 {
        // SAFETY: the call takes a plain number.
        let down = |v: i32| (unsafe { GetAsyncKeyState(v) } as u16 & 0x8000 != 0) as u32;
        down(0x11) | down(0x12) << 1 | down(0x10) << 2 | (down(0x5B) | down(0x5C)) << 3
    }

    /// The ordinary key is held and was kept from the other programs.
    pub fn down() -> bool {
        DOWN.load(Ordering::Relaxed)
    }

    /// Whether this press or release is kept, and whether the key is held after it. A release
    /// is kept only after a kept press: no program is left with a key that never comes up.
    fn kept(press: bool, held: bool, keep: bool, with_others: bool) -> (bool, bool) {
        if press {
            let mine = held || (keep && !with_others);
            (mine, mine)
        } else {
            (held, false)
        }
    }

    unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        if code >= 0 && l != 0 {
            let k = &*(l as *const KBDLLHOOKSTRUCT);
            if super::answer_key::takes(k, matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN), modifiers()) {
                return 1;
            }
            let keep = KEEP.load(Ordering::Relaxed);
            // a key already held is let go as it was taken, whatever is chosen since
            let ours = if down() { HELD.load(Ordering::Relaxed) } else { keep };
            if ours != 0 && k.vkCode == ours && k.dwExtraInfo != crate::desktop::OWN_MARK as usize {
                let with_others = modifiers() != WITH.load(Ordering::Relaxed);
                let (mine, held) = kept(matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN), down(), keep != 0, with_others);
                HELD.store(ours, Ordering::Relaxed);
                DOWN.store(held, Ordering::Relaxed);
                if mine {
                    return 1;
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, w, l)
    }

    /// Without the hook the key still works, but the program in front gets it too.
    pub fn start() {
        std::thread::spawn(|| unsafe {
            if SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), GetModuleHandleW(std::ptr::null()), 0).is_null() {
                eprintln!("ear: the key to speak with cannot be kept from other programs");
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
    }

    #[cfg(test)]
    mod tests {
        use super::kept;

        #[test]
        fn f9_held_to_speak_is_kept_from_other_programs() {
            // pressed, repeated while held, let go
            assert_eq!(kept(true, false, true, false), (true, true));
            assert_eq!(kept(true, true, true, false), (true, true));
            assert_eq!(kept(false, true, true, false), (true, false));
            // Ctrl+F9, or another key chosen to speak: the program gets both press and release
            assert_eq!(kept(true, false, true, true), (false, false));
            assert_eq!(kept(true, false, false, false), (false, false));
            assert_eq!(kept(false, false, true, false), (false, false));
            // another key chosen while it is held: the release is kept as the press was
            assert_eq!(kept(false, true, false, false), (true, false));
        }
    }
}

/// Enter while a question with buttons is on the screen, and Esc for an offer: the same as a
/// click. The press is kept from the program in front, where Enter might send a message.
///
/// Somebody typing elsewhere must not say "yes" by accident: Enter counts a moment after the
/// question appears and not while other keys are being pressed. After the answer it stays ours
/// for a second, for an impatient second press. A program that presses it answers nothing.
/// `overlay/keys.rs` does the same on a Mac.
pub mod answer_key {
    use std::sync::Mutex;
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::WindowsAndMessaging::{KBDLLHOOKSTRUCT, LLKHF_INJECTED};

    const ENTER: u32 = 0x0D;
    const ESC: u32 = 0x1B;
    /// Time to notice the question.
    const NOTICE: u32 = 400;
    /// Without other keys for this long, nobody is typing any more.
    const QUIET: u32 = 1000;
    /// How long Enter stays ours after the answer.
    const AFTER: u32 = 1000;
    /// Without a word from the card for this long, it is gone.
    const GONE: u32 = 600;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Asks {
        /// The agent waits for a yes.
        Confirm,
        /// Only an offer to go on: one other key, and Enter is the person's again.
        GoOn,
    }

    /// Times are in milliseconds, as the system counts them.
    #[derive(Debug)]
    struct State {
        /// What is asked, since when, and when the card was last there.
        asks: Option<(Asks, u32, u32)>,
        typed: Option<u32>,
        answered: Option<u32>,
        /// Enter (true: yes) or Esc.
        pressed: Option<bool>,
        /// This key went down for us, so its release is ours too.
        held: u32,
    }

    static STATE: Mutex<State> = Mutex::new(State::NEW);

    impl State {
        const NEW: State = State { asks: None, typed: None, answered: None, pressed: None, held: 0 };

        /// The card is on the screen, or not. `new`: it is another one than before.
        fn shows(&mut self, asks: Option<Asks>, new: bool, now: u32) {
            self.asks = asks.map(|a| match self.asks {
                Some((was, since, _)) if was == a && !new => (a, since, now),
                _ => (a, now, now),
            });
            if asks.is_none() {
                self.pressed = None;
            }
        }

        /// Whether this press or release is ours.
        fn key(&mut self, vk: u32, down: bool, plain: bool, by_program: bool, now: u32) -> bool {
            // the card may have been drawn after the press and before we are told of it
            let past = |t: u32| (now.wrapping_sub(t) as i32).max(0) as u32;
            if !down {
                return self.held == vk && std::mem::take(&mut self.held) == vk;
            }
            if by_program {
                return false;
            }
            if self.held == vk {
                // it repeats while it is held
                return true;
            }
            if vk == ENTER && plain && self.answered.is_some_and(|t| past(t) < AFTER) {
                self.held = vk;
                return true;
            }
            let there = self.asks.filter(|(_, _, seen)| past(*seen) < GONE);
            if let Some((asks, since, _)) = there {
                // a phrase begun before the question is ended with Enter too, and that is no "yes"
                let theirs = self.typed.is_some_and(|t| if asks == Asks::GoOn { past(t) < past(since) } else { past(t) < QUIET });
                let ours = vk == ENTER || (vk == ESC && asks == Asks::GoOn);
                if ours && plain && !theirs && past(since) >= NOTICE && self.pressed.is_none() {
                    (self.pressed, self.answered, self.held) = (Some(vk == ENTER), Some(now), vk);
                    return true;
                }
            }
            // a shortcut, or a modifier alone, is not typing
            if plain && vk != ESC && !matches!(vk, 0x10..=0x14 | 0x5B | 0x5C | 0xA0..=0xA5) {
                self.typed = Some(now);
            }
            false
        }
    }

    /// Told with every picture of the card. True: Enter was pressed for it; false: Esc.
    pub fn shows(asks: Option<Asks>, new: bool) -> Option<bool> {
        let mut s = STATE.lock().unwrap();
        // SAFETY: no arguments.
        s.shows(asks, new, unsafe { GetTickCount() });
        s.pressed.take()
    }

    /// `modifiers`: those that are down; Shift alone is a part of typing, but not of an answer.
    pub(super) fn takes(k: &KBDLLHOOKSTRUCT, down: bool, modifiers: u32) -> bool {
        const SHIFT: u32 = 4;
        if k.vkCode == ENTER && modifiers == SHIFT {
            return false;
        }
        // the hook must answer at once: nobody holds this for longer than a few assignments
        STATE.lock().unwrap().key(k.vkCode, down, modifiers & !SHIFT == 0, k.flags & LLKHF_INJECTED != 0, k.time)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn asked(a: Asks) -> State {
            let mut s = State::NEW;
            s.shows(Some(a), true, 10_000);
            s
        }

        /// The card is still there at `now`, and the key goes down.
        fn press(s: &mut State, vk: u32, now: u32) -> bool {
            let a = s.asks.map(|(a, _, _)| a);
            s.shows(a, false, now);
            s.key(vk, true, true, false, now)
        }

        #[test]
        fn enter_says_yes_and_reaches_no_program() {
            let mut s = asked(Asks::Confirm);
            assert!(!press(&mut s, ENTER, 10_200) && s.pressed.is_none(), "too early to have read it");
            let mut s = asked(Asks::Confirm);
            assert!(press(&mut s, ENTER, 10_500) && s.pressed == Some(true));
            assert!(s.key(ENTER, false, true, false, 10_550), "the release is kept as the press was");
            s.shows(None, false, 10_600);
            assert!(s.key(ENTER, true, true, false, 10_900), "an impatient second press sends nothing");
            assert!(s.key(ENTER, false, true, false, 10_950));
            assert!(!s.key(ENTER, true, true, false, 11_600), "and then it is theirs again");
        }

        #[test]
        fn who_types_elsewhere_does_not_say_yes() {
            let mut s = asked(Asks::Confirm);
            assert!(!press(&mut s, 0x41, 10_600) && !press(&mut s, ENTER, 10_900));
            assert!(press(&mut s, ENTER, 12_000), "it is quiet again");
            // the message was begun before the question appeared, and Enter is to send it
            let mut s = State::NEW;
            assert!(!s.key(0x41, true, true, false, 9_900));
            s.shows(Some(Asks::Confirm), true, 10_000);
            assert!(!press(&mut s, ENTER, 10_450) && press(&mut s, ENTER, 11_500));
            // with an offer one other key is enough
            let mut s = asked(Asks::GoOn);
            assert!(!press(&mut s, 0x41, 10_600) && !press(&mut s, ENTER, 14_000));
        }

        #[test]
        fn a_program_a_shortcut_and_no_card_answer_nothing() {
            let mut s = asked(Asks::Confirm);
            assert!(!s.key(ENTER, true, true, true, 10_500) && !s.key(ENTER, true, false, false, 10_500));
            assert!(!s.key(ENTER, true, true, false, 11_000), "the card is gone");
            let mut s = asked(Asks::Confirm);
            s.shows(Some(Asks::Confirm), false, 10_510);
            assert!(s.key(ENTER, true, true, false, 10_500), "drawn between the press and the word of it");
            let mut none = State::NEW;
            assert!(!none.key(ENTER, true, true, false, 5));
        }

        #[test]
        fn esc_closes_an_offer_but_a_question_is_the_pilots() {
            let mut s = asked(Asks::GoOn);
            assert!(press(&mut s, ESC, 10_500) && s.pressed == Some(false));
            let mut s = asked(Asks::Confirm);
            assert!(!press(&mut s, ESC, 10_500) && press(&mut s, ENTER, 10_600));
        }
    }
}

/// Start a program by name (`notepad`, `Google Chrome`), or open an http(s) address or a
/// page of Settings (`ms-settings:about`), the way the Run box does, without typing into it.
/// A name is first looked for in the Start menu: most programs are known to Windows only
/// there. No paths, parameters or command chains. Returns the file name of the program that
/// starts, in lower case, when it is known: its window may have to be raised.
pub fn launch(app: &str) -> Result<Option<String>, String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY, SW_SHOWNORMAL};
    let menus = ["ProgramData", "APPDATA"].iter().filter_map(|v| std::env::var_os(v)).map(|d| std::path::Path::new(&d).join(r"Microsoft\Windows\Start Menu\Programs"));
    let shortcut = menus.into_iter().find_map(|d| shortcut(&d, app, 3));
    let inside = shortcut.as_ref().and_then(|s| std::fs::read(s).ok()).unwrap_or_default();
    if let Some(n) = crate::forbidden::started_by(&inside) {
        return Err(format!("{} is a forbidden app", n));
    }
    let bare = !app.is_empty() && app.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if shortcut.is_none() && !bare && !address(app) {
        return Err(format!("«{}» is not a program in the Start menu, a program's file name or a web address", app));
    }
    let file: Vec<u16> = match &shortcut {
        Some(s) => std::os::windows::ffi::OsStrExt::encode_wide(s.as_os_str()).chain(std::iter::once(0)).collect(),
        None => app.encode_utf16().chain(std::iter::once(0)).collect(),
    };
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    unsafe {
        // let the new program take the focus from whoever has it
        may_raise();
        AllowSetForegroundWindow(ASFW_ANY);
        let r = ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
        // values up to 32 are errors (2: not found)
        if (r as isize) <= 32 {
            return Err(format!("Windows could not start «{}» (code {})", app, r as isize));
        }
    }
    Ok(match shortcut {
        Some(_) => target_of(&inside),
        None if app.starts_with("ms-settings:") => Some("systemsettings.exe".into()),
        None if bare => Some(format!("{}.exe", app.to_lowercase().trim_end_matches(".exe"))),
        None => None,
    })
}

/// Windows lets only the program that got the last input put a window in front; for others
/// the icon in the taskbar flashes. A press of a key no keyboard has makes that program us,
/// the way UI Automation does it.
fn may_raise() {
    const RESERVED: u16 = 0xB9;
    let _ = send(&[keyboard(RESERVED, 0, 0), keyboard(RESERVED, 0, KEYEVENTF_KEYUP)]);
}

/// Puts the topmost window of the program `exe` in front, also a minimized one: a program that
/// is open already often only flashes when it is started again. False: it has no window yet.
pub fn raise(exe: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetTopWindow, GetWindow, GetWindowLongW, GetWindowTextLengthW, IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GW_HWNDNEXT, SW_RESTORE, WS_EX_TOOLWINDOW};
    unsafe {
        let mut h = GetTopWindow(std::ptr::null_mut());
        while !h.is_null() {
            let ordinary = IsWindowVisible(h) != 0 && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0 && GetWindowTextLengthW(h) > 0 && !cloaked(h);
            if ordinary && window_exe(h).as_deref() == Some(exe) {
                if IsIconic(h) != 0 {
                    ShowWindow(h, SW_RESTORE);
                }
                may_raise();
                return SetForegroundWindow(h) != 0;
            }
            h = GetWindow(h, GW_HWNDNEXT);
        }
    }
    false
}

/// The file name, in lower case, of the first program named in a shortcut with this content.
/// The file keeps the path in one-byte letters, in two-byte ones, or both.
fn target_of(shortcut: &[u8]) -> Option<String> {
    let text: String = shortcut.iter().filter(|b| **b != 0).map(|b| b.to_ascii_lowercase() as char).collect();
    // the parts of the path come first one by one, among other bytes: the whole path is after
    text.match_indices(".exe").find_map(|(end, _)| {
        let name = text[..end].rsplit_once('\\')?.1;
        (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || " ._-+()".contains(c))).then(|| format!("{name}.exe"))
    })
}

/// A web address, or the address of a page of Settings.
fn address(app: &str) -> bool {
    let page = app.strip_prefix("ms-settings:").is_some_and(|p| p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    page || app.starts_with("https://") || app.starts_with("http://")
}

/// The shortcut called exactly `name`, in any case, in `dir` or up to `deep` folders below it.
fn shortcut(dir: &std::path::Path, name: &str, deep: usize) -> Option<std::path::PathBuf> {
    let mut below = Vec::new();
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            below.push(p);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) && p.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.to_lowercase() == name.to_lowercase()) {
            return Some(p);
        }
    }
    below.iter().filter(|_| deep > 0).find_map(|d| shortcut(d, name, deep - 1))
}

#[cfg(test)]
mod launch_tests {
    use super::{address, shortcut, target_of};

    #[test]
    fn a_shortcut_tells_its_program() {
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        assert_eq!(target_of(b"L\0\x14C:\\\x001\0Example\x01\0Example Notes.exe\0\x02C:\\Program Files\\Example\\Example Notes.EXE\0..\\x.exe"), Some("example notes.exe".into()));
        assert_eq!(target_of(&wide(r"C:\Example\notes.exe")), Some("notes.exe".into()));
        assert_eq!(target_of(b"C:\\Example\\read me.txt"), None);
    }

    #[test]
    fn a_program_is_found_in_the_start_menu_by_its_whole_name() {
        let menu = std::env::temp_dir().join(format!("figaro-menu-{}", std::process::id()));
        std::fs::create_dir_all(menu.join("Example")).unwrap();
        for f in ["Example Notes.lnk", "Uninstall Example Notes.lnk", "Read me.txt"] {
            std::fs::write(menu.join("Example").join(f), "").unwrap();
        }
        assert_eq!(shortcut(&menu, "example notes", 3), Some(menu.join("Example").join("Example Notes.lnk")));
        for none in ["Notes", "Read me", ""] {
            assert_eq!(shortcut(&menu, none, 3), None, "{none}");
        }
        std::fs::remove_dir_all(menu).unwrap();
    }

    #[test]
    fn only_web_and_settings_addresses_are_opened() {
        for yes in ["https://example.com", "ms-settings:about", "ms-settings:"] {
            assert!(address(yes), "{yes}");
        }
        for no in ["file:///c:/x", "ms-settings:a b", "ms-settings:a?b=c", "shell:startup", "c:\\x"] {
            assert!(!address(no), "{no}");
        }
    }
}

/// The window the person sees in front. Usually the foreground window, but a
/// dialog that just closed (the Run box after Enter) stays foreground while
/// hidden until another window takes the focus, and an app started from it may
/// open behind: then the topmost visible ordinary window.
pub(crate) fn front_window() -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetTopWindow, IsIconic, IsWindowVisible, GWL_EXSTYLE, GW_HWNDNEXT, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    };
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.is_null() && IsWindowVisible(fg) != 0 && !cloaked(fg) {
            return fg;
        }
        let mut h = GetTopWindow(std::ptr::null_mut());
        while !h.is_null() {
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            // skip overlays and always-on-top helpers (ours included), hidden, minimized and untitled windows
            if IsWindowVisible(h) != 0 && IsIconic(h) == 0 && ex & (WS_EX_TOOLWINDOW | WS_EX_TOPMOST) == 0 && GetWindowTextLengthW(h) > 0 && !cloaked(h) {
                return h;
            }
            h = GetWindow(h, GW_HWNDNEXT);
        }
        fg
    }
}

/// Where the window in front is, in physical pixels, without its shadow.
pub(crate) fn front_frame() -> Option<crate::engine::Rect> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let got = unsafe { DwmGetWindowAttribute(front_window(), DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut r as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32) };
    (got >= 0 && r.right > r.left && r.bottom > r.top).then(|| crate::engine::Rect::new(r.left as f64, r.top as f64, r.right as f64, r.bottom as f64))
}

/// Is the window "visible" but not drawn: a suspended Store app (Calculator,
/// Settings) kept for a quick start, or a window on another virtual desktop.
pub(crate) fn cloaked(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    let mut how = 0u32;
    let r = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut how as *mut u32 as *mut _, 4) };
    r >= 0 && how != 0
}

/// The visible top-level windows of process `pid`.
pub(crate) fn windows_of(pid: u32) -> Vec<isize> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible};
    unsafe extern "system" fn add(h: HWND, state: LPARAM) -> i32 {
        let state = unsafe { &mut *(state as *mut (u32, Vec<isize>)) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        if pid == state.0 && unsafe { IsWindowVisible(h) } != 0 && !cloaked(h) {
            state.1.push(h as isize);
        }
        1
    }
    let mut state = (pid, Vec::new());
    unsafe { EnumWindows(Some(add), &mut state as *mut (u32, Vec<isize>) as LPARAM) };
    state.1
}

/// The executable behind a top-level window, lower case. Store apps (Calculator,
/// Settings) live in a frame owned by ApplicationFrameHost: name the app inside.
pub(crate) fn window_exe(hwnd: windows_sys::Win32::Foundation::HWND) -> Option<String> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetWindowThreadProcessId};
    unsafe extern "system" fn other_pid(child: HWND, state: LPARAM) -> i32 {
        let state = unsafe { &mut *(state as *mut (u32, u32)) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(child, &mut pid) };
        if pid != 0 && pid != state.0 {
            state.1 = pid;
            return 0; // found: stop
        }
        1
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    let exe = process_exe(pid)?;
    if exe != "applicationframehost.exe" {
        return Some(exe);
    }
    let mut state = (pid, 0u32);
    unsafe { EnumChildWindows(hwnd, Some(other_pid), &mut state as *mut (u32, u32) as LPARAM) };
    if state.1 != 0 {
        if let Some(inner) = process_exe(state.1) {
            return Some(inner);
        }
    }
    Some(exe)
}

/// The file name of process `pid`'s executable, lower case.
pub(crate) fn process_exe(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit(['\\', '/']).next().map(|s| s.to_lowercase())
    }
}
