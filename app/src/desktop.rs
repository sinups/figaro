//! Low-level desktop access: screen capture, synthetic mouse and keyboard events,
//! permission checks. macOS uses CoreGraphics (CGEvent, CGDisplay);
//! Windows uses GDI and SendInput (`desktop_win.rs`); other systems get
//! a stub that reports the action as unavailable.

#[cfg(not(target_os = "windows"))]
use crate::dsl::Button;
use crate::tr;

pub struct Frame {
    pub rgb: image::RgbImage,
    /// Display bounds in global desktop points.
    pub origin: (f64, f64),
    pub size_pts: (f64, f64),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Permissions {
    pub accessibility: bool,
    pub screen: bool,
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use core_graphics::display::CGDisplay;
    use core_graphics::event::{
        CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton, EventField, ScrollEventUnit,
    };
    use crate::engine::Rect;
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    use core_graphics::geometry::{CGPoint, CGRect};

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
        fn CGPreflightPostEventAccess() -> bool;
    }
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn AXIsProcessTrustedWithOptions(options: core_foundation::dictionary::CFDictionaryRef) -> bool;
    }

    const HID_SYSTEM_STATE: i32 = 1;

    /// The program's own tests do not look at the real screen: macOS would ask the person to
    /// let whatever started them record it. Those made for it (`--ignored`) set the variable.
    pub fn hands_off() -> bool {
        cfg!(test) && std::env::var_os("FIGARO_TEST_SCREEN").is_none()
    }

    /// Post one of our synthetic events, stamped with [`super::OWN_MARK`] in the
    /// event-source user-data field, so the input watch can tell it from the person's.
    fn post(e: &CGEvent) {
        e.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, super::OWN_MARK);
        e.post(CGEventTapLocation::HID);
    }

    /// Main display bounds in global points: (x, y, width, height).
    pub fn main_bounds() -> (f64, f64, f64, f64) {
        let b = CGDisplay::main().bounds();
        (b.origin.x, b.origin.y, b.size.width, b.size.height)
    }

    fn rect_of(d: &CGDisplay) -> Rect {
        let b = d.bounds();
        Rect::new(b.origin.x, b.origin.y, b.origin.x + b.size.width, b.origin.y + b.size.height)
    }

    /// How many displays show something.
    pub fn displays() -> usize {
        CGDisplay::active_displays().map_or(1, |d| d.len().max(1))
    }

    /// The display with the window in front; the main one when there is no window.
    /// With one display nothing is asked.
    fn front_display() -> CGDisplay {
        use std::time::Instant;
        static LAST: std::sync::Mutex<Option<(Instant, u32)>> = std::sync::Mutex::new(None);
        let ids = CGDisplay::active_displays().unwrap_or_default();
        if ids.len() < 2 {
            return CGDisplay::main();
        }
        let mut last = LAST.lock().unwrap();
        if let Some((_, id)) = last.filter(|(t, id)| t.elapsed().as_millis() < 100 && ids.contains(id)) {
            return CGDisplay::new(id);
        }
        let all: Vec<Rect> = ids.iter().map(|id| rect_of(&CGDisplay::new(*id))).collect();
        let id = front_window().and_then(|w| super::display_of(&w, &all)).map_or(CGDisplay::main().id, |i| ids[i]);
        *last = Some((Instant::now(), id));
        CGDisplay::new(id)
    }

    /// The display a place is on; the main one for a place outside them all.
    pub fn display_at(r: &Rect) -> CGDisplay {
        let ids = CGDisplay::active_displays().unwrap_or_default();
        let all: Vec<Rect> = ids.iter().map(|id| rect_of(&CGDisplay::new(*id))).collect();
        super::display_of(r, &all).map_or(CGDisplay::main(), |i| CGDisplay::new(ids[i]))
    }

    /// Held while our cursor is drawn, and while the system is asked for its windows. It answers
    /// once the last picture of this process is on the screen, and the next picture waits for that
    /// answer: begun at the same moment, the two stood still for half a second.
    static WINDOWS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    pub fn drawing() -> std::sync::MutexGuard<'static, ()> {
        WINDOWS.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The windows, as the system lists them.
    pub fn list(option: u32, relative_to: u32) -> Option<core_foundation::array::CFArray> {
        // the drawing thread does one thing at a time anyway, and may hold it already
        let _one = objc2::MainThreadMarker::new().is_none().then(drawing);
        core_graphics::window::copy_window_info(option, relative_to)
    }

    /// Where the ordinary window in front is. The system gives windows front to back;
    /// menus, panels and our own cursor are on other layers.
    pub fn front_window() -> Option<Rect> {
        use core_foundation::base::{CFType, TCFType};
        use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
        use core_foundation::number::CFNumber;
        use core_foundation::string::CFString;
        use core_graphics::window as cw;
        let all = list(cw::kCGWindowListOptionOnScreenOnly | cw::kCGWindowListExcludeDesktopElements, cw::kCGNullWindowID)?;
        all.iter().find_map(|w| {
            let w: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(*w as CFDictionaryRef) };
            let n = |key| w.find(unsafe { CFString::wrap_under_get_rule(key) }).and_then(|v| v.downcast::<CFNumber>()?.to_f64());
            let seen = unsafe { n(cw::kCGWindowLayer) == Some(0.0) && n(cw::kCGWindowAlpha) != Some(0.0) && n(cw::kCGWindowOwnerPID) != Some(std::process::id() as f64) };
            if !seen {
                return None;
            }
            let b = w.find(unsafe { CFString::wrap_under_get_rule(cw::kCGWindowBounds) })?.downcast::<CFDictionary>()?;
            let b = core_graphics::geometry::CGRect::from_dict_representation(&b)?;
            (b.size.width >= 60.0 && b.size.height >= 40.0).then(|| Rect::new(b.origin.x, b.origin.y, b.origin.x + b.size.width, b.origin.y + b.size.height))
        })
    }

    pub fn windows() -> Vec<super::Window> {
        use core_graphics::window as cw;
        let own = std::process::id() as i32;
        let mut all = window_info(cw::kCGWindowListOptionOnScreenOnly | cw::kCGWindowListExcludeDesktopElements, cw::kCGNullWindowID);
        all.retain(|w| w.pid != own && w.frame.width() >= 60.0 && w.frame.height() >= 40.0);
        all
    }

    pub fn window(id: u32) -> Option<super::Window> {
        window_info(core_graphics::window::kCGWindowListOptionIncludingWindow, id).into_iter().find(|w| w.id == id)
    }

    fn window_info(option: u32, relative_to: u32) -> Vec<super::Window> {
        use core_foundation::base::{CFType, TCFType};
        use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
        use core_foundation::number::CFNumber;
        use core_foundation::string::CFString;
        use core_graphics::window as cw;
        let Some(all) = list(option, relative_to) else { return Vec::new() };
        all.iter()
            .filter_map(|w| {
                let w: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(*w as CFDictionaryRef) };
                let get = |key| w.find(unsafe { CFString::wrap_under_get_rule(key) });
                let n = |key| get(key).and_then(|v| v.downcast::<CFNumber>()?.to_f64());
                let text = |key| get(key).and_then(|v| v.downcast::<CFString>()).map(|t| t.to_string()).unwrap_or_default();
                let b = get(unsafe { cw::kCGWindowBounds })?.downcast::<CFDictionary>()?;
                let b = CGRect::from_dict_representation(&b)?;
                let ordinary = unsafe { n(cw::kCGWindowLayer) == Some(0.0) && n(cw::kCGWindowAlpha) != Some(0.0) };
                ordinary.then_some(super::Window {
                    id: n(unsafe { cw::kCGWindowNumber })? as u32,
                    pid: n(unsafe { cw::kCGWindowOwnerPID })? as i32,
                    app: text(unsafe { cw::kCGWindowOwnerName }),
                    title: text(unsafe { cw::kCGWindowName }),
                    frame: Rect::new(b.origin.x, b.origin.y, b.origin.x + b.size.width, b.origin.y + b.size.height),
                    shown: get(unsafe { cw::kCGWindowIsOnscreen }).and_then(|v| v.downcast::<core_foundation::boolean::CFBoolean>()).is_some_and(bool::from),
                })
            })
            .collect()
    }

    pub fn window_image(id: u32, area: &Rect) -> Result<core_graphics::image::CGImage, String> {
        if hands_off() {
            return Err("a test does not look at the real screen".into());
        }
        use core_foundation::base::TCFType;
        use core_graphics::geometry::CGSize;
        use core_graphics::window as cw;
        let area = CGRect::new(&CGPoint::new(area.x0, area.y0), &CGSize::new(area.width(), area.height()));
        let ids = [id as usize as *const std::ffi::c_void];
        let ids = unsafe {
            let a = core_foundation::array::CFArrayCreate(std::ptr::null(), ids.as_ptr(), 1, std::ptr::null());
            core_foundation::array::CFArray::<*const std::ffi::c_void>::wrap_under_create_rule(a)
        };
        let img = cw::create_image_from_array(area, ids.to_untyped(), cw::kCGWindowImageBestResolution).filter(|i| i.width() > 1 && i.height() > 1);
        img.ok_or_else(|| tr!("Could not capture the window: allow Screen & System Audio Recording in System Settings.").into())
    }

    pub fn capture_window(id: u32, area: &Rect, max_w: u32) -> Result<image::RgbImage, String> {
        let img = window_image(id, area)?;
        if img.bits_per_pixel() != 32 {
            return Err(tr!("Unexpected frame format.").into());
        }
        super::downscale_bgra(img.data().bytes(), img.width(), img.height(), img.bytes_per_row(), max_w)
    }

    pub mod aside {
        use super::*;

        const WINDOW_UNDER_POINTER: u32 = 91;
        const WINDOW_THAT_TAKES_IT: u32 = 92;

        fn own_source() -> Result<CGEventSource, String> {
            CGEventSource::new(CGEventSourceStateID::Private).map_err(|_| "macOS could not create an event source.".to_string())
        }

        fn send(e: &CGEvent, pid: i32, flags: u64) {
            e.set_flags(CGEventFlags::from_bits_truncate(flags));
            e.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, super::super::OWN_MARK);
            e.post_to_pid(pid);
        }

        pub fn key(pid: i32, code: u16, down: bool, flags: u64) -> Result<(), String> {
            let e = CGEvent::new_keyboard_event(own_source()?, code, down).map_err(|_| "macOS could not create a keyboard event.".to_string())?;
            send(&e, pid, flags);
            Ok(())
        }

        pub fn type_char(pid: i32, c: &str, down: bool) -> Result<(), String> {
            let e = CGEvent::new_keyboard_event(own_source()?, 0, down).map_err(|_| "macOS could not create a keyboard event.".to_string())?;
            e.set_string(c);
            send(&e, pid, 0);
            Ok(())
        }

        pub fn button(pid: i32, window: u32, button: Button, down: bool, at: (f64, f64), click_state: i64) -> Result<(), String> {
            let (d, u, _, btn) = mouse_types(button);
            let e = CGEvent::new_mouse_event(own_source()?, if down { d } else { u }, CGPoint::new(at.0, at.1), btn).map_err(|_| "macOS could not create a mouse event.".to_string())?;
            e.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, click_state);
            e.set_integer_value_field(WINDOW_UNDER_POINTER, window as i64);
            e.set_integer_value_field(WINDOW_THAT_TAKES_IT, window as i64);
            send(&e, pid, 0);
            Ok(())
        }
    }

    fn source() -> Result<CGEventSource, String> {
        CGEventSource::new(CGEventSourceStateID::HIDSystemState).map_err(|_| "macOS could not create an event source.".to_string())
    }

    pub fn permissions() -> Permissions {
        unsafe {
            Permissions {
                accessibility: AXIsProcessTrusted() || CGPreflightPostEventAccess(),
                screen: CGPreflightScreenCaptureAccess(),
            }
        }
    }

    pub fn key_down_now(code: u16) -> bool {
        unsafe { CGEventSourceKeyState(HID_SYSTEM_STATE, code) }
    }

    /// Ask macOS to list this exact build under Screen Recording (with its current
    /// signature) and show its prompt. A record added by dragging an older build
    /// keeps the old signature and is silently ignored.
    pub fn request_screen_access() -> bool {
        unsafe { CGRequestScreenCaptureAccess() }
    }

    /// Same for Accessibility: macOS adds this build to the list and shows its prompt.
    pub fn request_accessibility() -> bool {
        use core_foundation::base::TCFType;
        use core_foundation::boolean::CFBoolean;
        use core_foundation::dictionary::CFDictionary;
        use core_foundation::string::CFString;
        let d = CFDictionary::from_CFType_pairs(&[(CFString::new("AXTrustedCheckOptionPrompt"), CFBoolean::true_value())]);
        unsafe { AXIsProcessTrustedWithOptions(d.as_concrete_TypeRef()) }
    }

    pub fn cursor() -> (f64, f64) {
        match source().and_then(|s| CGEvent::new(s).map_err(|_| String::new())) {
            Ok(e) => {
                let p = e.location();
                (p.x, p.y)
            }
            Err(_) => (0.0, 0.0),
        }
    }

    /// What is on `display`, or on a part of it, without what we show over it ourselves:
    /// the agent's cursor, the panel, a question. Anybody else's recording has them, so
    /// that a person can film the program at work.
    fn picture(display: &CGDisplay, part: Option<CGRect>) -> Option<core_graphics::image::CGImage> {
        if hands_off() {
            return None;
        }
        let Some(others) = others_when_ours_show() else {
            return part.map_or_else(|| display.image(), |p| display.image_for_rect(p));
        };
        use core_foundation::base::TCFType;
        use core_graphics::window as cw;
        let b = display.bounds();
        let area = part.map_or(b, |p| CGRect::new(&CGPoint::new(b.origin.x + p.origin.x, b.origin.y + p.origin.y), &p.size));
        let ids: Vec<*const std::ffi::c_void> = others.iter().map(|id| *id as usize as *const _).collect();
        // SAFETY: window numbers as values, not objects: that is what the call below takes,
        // so the array has no callbacks to keep or free them.
        let ids = unsafe {
            let a = core_foundation::array::CFArrayCreate(std::ptr::null(), ids.as_ptr(), ids.len() as isize, std::ptr::null());
            core_foundation::array::CFArray::<*const std::ffi::c_void>::wrap_under_create_rule(a)
        };
        cw::create_image_from_array(area, ids.to_untyped(), cw::kCGWindowImageBestResolution)
    }

    /// The windows on the screen that are not ours, front to back; None while none of ours
    /// is there, which is most of the time and the quicker way to a picture.
    fn others_when_ours_show() -> Option<Vec<u32>> {
        use core_foundation::base::{CFType, TCFType};
        use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
        use core_foundation::number::CFNumber;
        use core_foundation::string::CFString;
        use core_graphics::window as cw;
        let all = list(cw::kCGWindowListOptionOnScreenOnly, cw::kCGNullWindowID)?;
        let (mut others, mut ours) = (Vec::new(), false);
        for w in all.iter() {
            let w: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(*w as CFDictionaryRef) };
            let get = |key| w.find(unsafe { CFString::wrap_under_get_rule(key) });
            let n = |key| get(key).and_then(|v| v.downcast::<CFNumber>()?.to_i64());
            let (id, layer, owner) = unsafe { (n(cw::kCGWindowNumber), n(cw::kCGWindowLayer), get(cw::kCGWindowOwnerName).and_then(|v| v.downcast::<CFString>())) };
            if super::over_the_screen(&owner.map(|o| o.to_string()).unwrap_or_default(), layer.unwrap_or(0)) {
                ours = true;
            } else if let Some(id) = id {
                others.push(id as u32);
            }
        }
        ours.then_some(others)
    }

    /// The display in use (`front_display`), reduced on the fly: when the display is at least twice as wide
    /// as `max_w` (Retina), k×k pixel blocks are averaged while converting
    /// BGRA → RGB, so a 2880-px frame never has to be resized whole.
    pub fn capture_scaled(max_w: u32) -> Result<Frame, String> {
        let display = front_display();
        let b = display.bounds();
        let img = picture(&display, None).ok_or(tr!("Could not capture the screen: allow Screen & System Audio Recording in System Settings."))?;
        let w = img.width();
        let h = img.height();
        let bpr = img.bytes_per_row();
        let data = img.data();
        let bytes = data.bytes();
        let bpp = img.bits_per_pixel() / 8;
        if bpp < 4 {
            return Err(tr!("Unexpected frame format.").into());
        }
        let k = ((w as u32) / max_w.max(1)).max(1) as usize;
        let (ow, oh) = (w / k, h / k);
        let mut out = vec![0u8; ow * oh * 3];
        let area = (k * k) as u32;
        for oy in 0..oh {
            for ox in 0..ow {
                let (mut r, mut g, mut bl) = (0u32, 0u32, 0u32);
                for dy in 0..k {
                    let row = (oy * k + dy) * bpr;
                    for dx in 0..k {
                        let i = row + (ox * k + dx) * bpp;
                        // BGRA, little-endian 32-bit
                        bl += bytes[i] as u32;
                        g += bytes[i + 1] as u32;
                        r += bytes[i + 2] as u32;
                    }
                }
                let o = (oy * ow + ox) * 3;
                out[o] = (r / area) as u8;
                out[o + 1] = (g / area) as u8;
                out[o + 2] = (bl / area) as u8;
            }
        }
        let rgb = image::RgbImage::from_raw(ow as u32, oh as u32, out).ok_or(tr!("Could not put the frame together."))?;
        Ok(Frame { rgb, origin: (b.origin.x, b.origin.y), size_pts: (b.size.width, b.size.height) })
    }

    /// A part of a display (desktop points) as sharp as it is on the screen.
    pub fn capture_part(x: f64, y: f64, w: f64, h: f64) -> Result<image::RgbImage, String> {
        use core_graphics::geometry::CGSize;
        let display = display_at(&Rect::new(x, y, x + w, y + h));
        let b = display.bounds();
        let part = CGRect::new(&CGPoint::new(x - b.origin.x, y - b.origin.y), &CGSize::new(w, h));
        let img = picture(&display, Some(part)).ok_or(tr!("Could not capture the screen: allow Screen & System Audio Recording in System Settings."))?;
        if img.bits_per_pixel() != 32 {
            return Err(tr!("Unexpected frame format.").into());
        }
        super::downscale_bgra(img.data().bytes(), img.width(), img.height(), img.bytes_per_row(), img.width() as u32)
    }

    fn mouse_types(button: Button) -> (CGEventType, CGEventType, CGEventType, CGMouseButton) {
        match button {
            Button::Left => (CGEventType::LeftMouseDown, CGEventType::LeftMouseUp, CGEventType::LeftMouseDragged, CGMouseButton::Left),
            Button::Right => (CGEventType::RightMouseDown, CGEventType::RightMouseUp, CGEventType::RightMouseDragged, CGMouseButton::Right),
            Button::Middle => (CGEventType::OtherMouseDown, CGEventType::OtherMouseUp, CGEventType::OtherMouseDragged, CGMouseButton::Center),
        }
    }

    /// Puts the pointer there without telling any program: for the way to a target.
    pub fn put_pointer(x: f64, y: f64) -> Result<(), String> {
        CGDisplay::warp_mouse_cursor_position(CGPoint::new(x, y)).map_err(|_| "macOS did not move the pointer.".to_string())?;
        // or the person's mouse stays dead for a quarter of a second
        let _ = CGDisplay::associate_mouse_and_mouse_cursor_position(true);
        Ok(())
    }

    pub fn move_to(x: f64, y: f64, held: Option<Button>, flags: u64) -> Result<(), String> {
        let (ty, btn) = match held {
            Some(b) => {
                let (_, _, drag, btn) = mouse_types(b);
                (drag, btn)
            }
            None => (CGEventType::MouseMoved, CGMouseButton::Left),
        };
        let e = CGEvent::new_mouse_event(source()?, ty, CGPoint::new(x, y), btn)
            .map_err(|_| "macOS could not create a mouse event.".to_string())?;
        // always set: otherwise a ⌘ or ⇧ the person holds at this moment joins our click
        e.set_flags(CGEventFlags::from_bits_truncate(flags));
        post(&e);
        Ok(())
    }

    pub fn button(button: Button, down: bool, x: f64, y: f64, click_state: i64, flags: u64) -> Result<(), String> {
        let (d, u, _, btn) = mouse_types(button);
        let e = CGEvent::new_mouse_event(source()?, if down { d } else { u }, CGPoint::new(x, y), btn)
            .map_err(|_| "macOS could not create a mouse event.".to_string())?;
        e.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, click_state);
        // always set: otherwise a ⌘ or ⇧ the person holds at this moment joins our click
        e.set_flags(CGEventFlags::from_bits_truncate(flags));
        post(&e);
        Ok(())
    }

    pub fn key(code: u16, down: bool, flags: u64) -> Result<(), String> {
        if code == crate::keys::ESCAPE {
            super::watch::record_escape(true);
        }
        let e = CGEvent::new_keyboard_event(source()?, code, down)
            .map_err(|_| "macOS could not create a keyboard event.".to_string())?;
        e.set_flags(CGEventFlags::from_bits_truncate(flags));
        post(&e);
        Ok(())
    }

    pub fn type_char(c: &str, down: bool) -> Result<(), String> {
        let e = CGEvent::new_keyboard_event(source()?, 0, down)
            .map_err(|_| "macOS could not create a keyboard event.".to_string())?;
        e.set_string(c);
        // a modifier the person holds is not part of the text
        e.set_flags(CGEventFlags::empty());
        post(&e);
        Ok(())
    }

    pub fn scroll(dy: i32, dx: i32, flags: u64) -> Result<(), String> {
        // Positive DY scrolls down (content moves up). Sign is estimated.
        let e = CGEvent::new_scroll_event(source()?, ScrollEventUnit::PIXEL, 2, -dy, -dx, 0)
            .map_err(|_| "macOS could not create a scroll event.".to_string())?;
        e.set_flags(CGEventFlags::from_bits_truncate(flags));
        post(&e);
        Ok(())
    }

    pub fn flag_bits(code: u16) -> u64 {
        match code {
            55 | 54 => CGEventFlags::CGEventFlagCommand.bits(),
            56 | 60 => CGEventFlags::CGEventFlagShift.bits(),
            58 | 61 => CGEventFlags::CGEventFlagAlternate.bits(),
            59 | 62 => CGEventFlags::CGEventFlagControl.bits(),
            63 => CGEventFlags::CGEventFlagSecondaryFn.bits(),
            57 => CGEventFlags::CGEventFlagAlphaShift.bits(),
            _ => 0,
        }
    }
}

#[cfg(target_os = "windows")]
#[path = "desktop_win.rs"]
mod imp;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod imp {
    use super::*;
    fn na() -> &'static str {
        tr!("Controlling the computer works only on macOS in this version.")
    }
    pub fn permissions() -> Permissions {
        Permissions::default()
    }
    pub fn request_screen_access() -> bool {
        false
    }
    pub fn request_accessibility() -> bool {
        false
    }
    pub fn key_down_now(_: u16) -> bool {
        false
    }
    pub fn cursor() -> (f64, f64) {
        (0.0, 0.0)
    }
    pub fn capture_scaled(_: u32) -> Result<Frame, String> {
        Err(na().into())
    }
    pub fn capture_part(_: f64, _: f64, _: f64, _: f64) -> Result<image::RgbImage, String> {
        Err(na().into())
    }
    pub fn put_pointer(_: f64, _: f64) -> Result<(), String> {
        Err(na().into())
    }
    pub fn move_to(_: f64, _: f64, _: Option<Button>, _: u64) -> Result<(), String> {
        Err(na().into())
    }
    pub fn button(_: Button, _: bool, _: f64, _: f64, _: i64, _: u64) -> Result<(), String> {
        Err(na().into())
    }
    pub fn key(_: u16, _: bool, _: u64) -> Result<(), String> {
        Err(na().into())
    }
    pub fn type_char(_: &str, _: bool) -> Result<(), String> {
        Err(na().into())
    }
    pub fn scroll(_: i32, _: i32, _: u64) -> Result<(), String> {
        Err(na().into())
    }
    pub fn flag_bits(_: u16) -> u64 {
        0
    }
    pub fn main_bounds() -> (f64, f64, f64, f64) {
        (0.0, 0.0, 0.0, 0.0)
    }
    pub fn displays() -> usize {
        1
    }
}

pub use imp::*;

/// Which of the displays `r` is on: the one with the largest part of it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn display_of(r: &crate::engine::Rect, displays: &[crate::engine::Rect]) -> Option<usize> {
    let part = |d: &crate::engine::Rect| (r.x1.min(d.x1) - r.x0.max(d.x0)).max(0.0) * (r.y1.min(d.y1) - r.y0.max(d.y0)).max(0.0);
    displays.iter().map(part).enumerate().filter(|(_, p)| *p > 0.0).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
}

/// BGRA rows → RGB picture at most about `max_w` wide: when the source is at least
/// twice as wide, k×k pixel blocks are averaged on the way.
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub(crate) fn downscale_bgra(bytes: &[u8], w: usize, h: usize, bpr: usize, max_w: u32) -> Result<image::RgbImage, String> {
    let k = (w / max_w.max(1) as usize).max(1);
    let (ow, oh) = (w / k, h / k);
    let mut out = vec![0u8; ow * oh * 3];
    let area = (k * k) as u32;
    for oy in 0..oh {
        for ox in 0..ow {
            let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
            for dy in 0..k {
                let row = (oy * k + dy) * bpr;
                for dx in 0..k {
                    let i = row + (ox * k + dx) * 4;
                    b += bytes[i] as u32;
                    g += bytes[i + 1] as u32;
                    r += bytes[i + 2] as u32;
                }
            }
            let o = (oy * ow + ox) * 3;
            out[o] = (r / area) as u8;
            out[o + 1] = (g / area) as u8;
            out[o + 2] = (b / area) as u8;
        }
    }
    image::RgbImage::from_raw(ow as u32, oh as u32, out).ok_or_else(|| tr!("Could not put the frame together.").to_string())
}

#[cfg(target_os = "macos")]
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Window {
    pub id: u32,
    pub pid: i32,
    pub app: String,
    pub title: String,
    pub frame: crate::engine::Rect,
    pub shown: bool,
}

/// Marker in `kCGEventSourceUserData` of every event we post ('FIGA'), so our own
/// input is never mistaken for the person's.
pub const OWN_MARK: i64 = 0x4649_4741;

/// The person's input, seen by a listen-only event tap: every mouse, button,
/// scroll and key event that does not carry [`OWN_MARK`].
pub mod watch {
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Kind {
        Pointer,
        Click,
        Keyboard,
    }

    impl Kind {
        /// Scope names: pointer, click, keyboard.
        pub fn name(self) -> &'static str {
            match self {
                Kind::Pointer => "pointer",
                Kind::Click => "click",
                Kind::Keyboard => "keyboard",
            }
        }
    }

    /// What the latest of it was, for the log and a report: never which key, and never where.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum What {
        Press,
        LetGo,
        Scroll,
        Key,
    }

    /// 0: nothing yet; else `What` + 1, and `BY_PROGRAM` when no hand did it.
    static LATEST: AtomicU8 = AtomicU8::new(0);
    const BY_PROGRAM: u8 = 0x80;

    /// `by_program`: another program sent it (a remote desktop, a key remapper).
    pub(crate) fn note(what: What, by_program: bool) {
        LATEST.store((what as u8 + 1) | if by_program { BY_PROGRAM } else { 0 }, Ordering::Relaxed);
    }

    /// The latest click, scroll or key of the person, in words for the log.
    pub fn latest() -> &'static str {
        let v = LATEST.load(Ordering::Relaxed);
        let program = v & BY_PROGRAM != 0;
        match v & !BY_PROGRAM {
            1 => if program { "click by a program" } else { "click" },
            2 => if program { "button let go by a program" } else { "button let go" },
            3 => if program { "scroll by a program" } else { "scroll" },
            4 => if program { "key by a program" } else { "key" },
            _ => "",
        }
    }

    static EPOCH: OnceLock<Instant> = OnceLock::new();
    static STARTED: AtomicBool = AtomicBool::new(false);
    static ACTIVE: AtomicBool = AtomicBool::new(false);
    // microseconds since EPOCH + 1 (0 = never)
    static LAST_POINTER: AtomicU64 = AtomicU64::new(0);
    static LAST_CLICK: AtomicU64 = AtomicU64::new(0);
    static LAST_KEY: AtomicU64 = AtomicU64::new(0);
    static LAST_ESC: AtomicU64 = AtomicU64::new(0);
    static LAST_OWN_ESC: AtomicU64 = AtomicU64::new(0);
    static OWN: AtomicU64 = AtomicU64::new(0);
    static FOREIGN: AtomicU64 = AtomicU64::new(0);

    fn epoch() -> Instant {
        *EPOCH.get_or_init(Instant::now)
    }

    /// Input up to here is settled: it answered our question, it did not take over.
    static SETTLED: AtomicU64 = AtomicU64::new(0);

    /// The person has answered: what they pressed for that, and the release that still
    /// follows within `more`, is not an interruption. Esc is not forgiven.
    pub fn settle(more: std::time::Duration) {
        SETTLED.fetch_max(stamp(Instant::now() + more), Ordering::Relaxed);
    }

    fn stamp(at: Instant) -> u64 {
        at.saturating_duration_since(epoch()).as_micros() as u64 + 1
    }

    pub(crate) fn record(kind: Kind, own: bool) {
        if own {
            OWN.fetch_add(1, Ordering::Relaxed);
            return;
        }
        FOREIGN.fetch_add(1, Ordering::Relaxed);
        let slot = match kind {
            Kind::Pointer => &LAST_POINTER,
            Kind::Click => &LAST_CLICK,
            Kind::Keyboard => &LAST_KEY,
        };
        slot.fetch_max(stamp(Instant::now()), Ordering::Relaxed);
    }

    /// Escape is the stop key, not just any input: kept apart.
    pub(crate) fn record_escape(own: bool) {
        (if own { &LAST_OWN_ESC } else { &LAST_ESC }).fetch_max(stamp(Instant::now()), Ordering::Relaxed);
    }

    /// The person pressed Escape after `since` (only with the tap).
    pub fn escape_since(since: Instant) -> bool {
        LAST_ESC.load(Ordering::Relaxed) > stamp(since)
    }

    /// We pressed Escape a moment ago: without the tap the key's state alone
    /// does not say whose press it is.
    pub fn own_escape_recent() -> bool {
        let t = LAST_OWN_ESC.load(Ordering::Relaxed);
        t > 0 && stamp(Instant::now()).saturating_sub(t) < 300_000
    }

    /// The tap is installed and delivering events.
    pub fn active() -> bool {
        ACTIVE.load(Ordering::Relaxed)
    }

    /// The person's latest input after `since`, if any (clicks and keys first:
    /// they matter more than a nudge of the mouse).
    pub fn foreign_since(since: Instant) -> Option<Kind> {
        let t = stamp(since).max(SETTLED.load(Ordering::Relaxed));
        for (slot, k) in [(&LAST_CLICK, Kind::Click), (&LAST_KEY, Kind::Keyboard), (&LAST_POINTER, Kind::Pointer)] {
            if slot.load(Ordering::Relaxed) > t {
                return Some(k);
            }
        }
        None
    }

    /// Events seen so far: (ours, the person's).
    pub fn counts() -> (u64, u64) {
        (OWN.load(Ordering::Relaxed), FOREIGN.load(Ordering::Relaxed))
    }

    /// Install the tap once, on its own thread. Returns whether it is active.
    /// Without the right permission macOS refuses the tap; then callers fall
    /// back to comparing the pointer with where we put it.
    pub fn start() -> bool {
        epoch();
        // for testing the fallback detector
        if std::env::var_os("FIGARO_NO_TAP").is_some() {
            return false;
        }
        if STARTED.swap(true, Ordering::SeqCst) {
            let t = Instant::now();
            while !ACTIVE.load(Ordering::Relaxed) && t.elapsed() < Duration::from_millis(500) {
                std::thread::sleep(Duration::from_millis(5));
            }
            return active();
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("input-watch".into())
            .spawn(move || super::imp_watch::run(tx))
            .ok();
        let ok = rx.recv_timeout(Duration::from_millis(1000)).unwrap_or(false);
        ACTIVE.store(ok, Ordering::SeqCst);
        ok
    }
}

#[cfg(target_os = "macos")]
mod imp_watch {
    use super::watch::{note, record, record_escape, Kind, What};
    use core_foundation::base::TCFType;
    use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
    use core_graphics::event::{CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType, CallbackResult, EventField};
    use std::sync::atomic::{AtomicPtr, Ordering};

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventTapEnable(tap: *mut std::ffi::c_void, enable: bool);
    }

    static PORT: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
    const ESCAPE: i64 = 53;

    pub fn run(tx: std::sync::mpsc::Sender<bool>) {
        use CGEventType::*;
        let types = vec![
            MouseMoved, LeftMouseDragged, RightMouseDragged, OtherMouseDragged,
            LeftMouseDown, LeftMouseUp, RightMouseDown, RightMouseUp, OtherMouseDown, OtherMouseUp,
            ScrollWheel, KeyDown,
        ];
        let tap = CGEventTap::new(
            CGEventTapLocation::Session,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::ListenOnly,
            types,
            |_proxy, ty, ev| {
                let kind = match ty {
                    MouseMoved | LeftMouseDragged | RightMouseDragged | OtherMouseDragged => Kind::Pointer,
                    LeftMouseDown | LeftMouseUp | RightMouseDown | RightMouseUp | OtherMouseDown | OtherMouseUp | ScrollWheel => Kind::Click,
                    KeyDown => {
                        if ev.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) == ESCAPE {
                            record_escape(ev.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA) == super::OWN_MARK);
                            return CallbackResult::Keep;
                        }
                        Kind::Keyboard
                    }
                    TapDisabledByTimeout | TapDisabledByUserInput => {
                        let p = PORT.load(Ordering::Relaxed);
                        if !p.is_null() {
                            unsafe { CGEventTapEnable(p, true) };
                        }
                        return CallbackResult::Keep;
                    }
                    _ => return CallbackResult::Keep,
                };
                let own = ev.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA) == super::OWN_MARK;
                if std::env::var_os("FIGARO_WATCH_DEBUG").is_some() {
                    let l = ev.location();
                    eprintln!(
                        "watch {:?} own={} ud={:#x} pid={} state={} at {:.0},{:.0}",
                        ty as u32,
                        own,
                        ev.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA),
                        ev.get_integer_value_field(EventField::EVENT_SOURCE_UNIX_PROCESS_ID),
                        ev.get_integer_value_field(EventField::EVENT_SOURCE_STATE_ID),
                        l.x,
                        l.y
                    );
                }
                let what = match ty {
                    LeftMouseDown | RightMouseDown | OtherMouseDown => Some(What::Press),
                    LeftMouseUp | RightMouseUp | OtherMouseUp => Some(What::LetGo),
                    ScrollWheel => Some(What::Scroll),
                    KeyDown => Some(What::Key),
                    _ => None,
                };
                if let Some(w) = what.filter(|_| !own) {
                    note(w, ev.get_integer_value_field(EventField::EVENT_SOURCE_UNIX_PROCESS_ID) != 0);
                }
                record(kind, own);
                CallbackResult::Keep
            },
        );
        let tap = match tap {
            Ok(t) => t,
            Err(_) => {
                let _ = tx.send(false);
                return;
            }
        };
        let src = match tap.mach_port().create_runloop_source(0) {
            Ok(s) => s,
            Err(_) => {
                let _ = tx.send(false);
                return;
            }
        };
        CFRunLoop::get_current().add_source(&src, unsafe { kCFRunLoopCommonModes });
        tap.enable();
        PORT.store(tap.mach_port().as_concrete_TypeRef() as *mut std::ffi::c_void, Ordering::SeqCst);
        let _ = tx.send(true);
        CFRunLoop::run_current();
        drop(tap);
    }
}

#[cfg(target_os = "windows")]
use imp::watch as imp_watch;
#[cfg(target_os = "windows")]
pub use imp::watch::holds_modifier;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod imp_watch {
    pub fn run(tx: std::sync::mpsc::Sender<bool>) {
        let _ = tx.send(false);
    }
}

/// Is it something Figaro shows over the person's windows? The engine and the ear are two
/// processes of one name. Its own window lies on layer 0, with everybody's, and the agent
/// may work in it.
#[cfg(target_os = "macos")]
fn over_the_screen(owner: &str, layer: i64) -> bool {
    layer != 0 && owner.eq_ignore_ascii_case("figaro")
}

/// Bundle id and name of the frontmost app, via `lsappinfo` (macOS).
#[cfg(not(target_os = "windows"))]
pub fn frontmost_app() -> Option<(String, String)> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let asn = std::process::Command::new("/usr/bin/lsappinfo").arg("front").output().ok()?;
    let asn = String::from_utf8_lossy(&asn.stdout).trim().to_string();
    if asn.is_empty() {
        return None;
    }
    let info = std::process::Command::new("/usr/bin/lsappinfo")
        .args(["info", "-only", "bundleid", "-only", "name", &asn])
        .output()
        .ok()?;
    let (id, name) = front_of(&String::from_utf8_lossy(&info.stdout));
    if id.is_empty() && name.is_empty() {
        return None;
    }
    Some((id, name))
}

/// Bundle id and name from `lsappinfo info`. Versions of macOS print it two ways:
/// `"Word" ASN:…` then `bundleID="com.microsoft.Word"`, or
/// `"CFBundleIdentifier"="com.microsoft.Word"` and `"LSDisplayName"="Word"`.
#[cfg(not(target_os = "windows"))]
fn front_of(text: &str) -> (String, String) {
    let value = |keys: &[&str]| {
        text.lines()
            .find_map(|l| {
                let l = l.trim();
                keys.iter().find_map(|k| l.strip_prefix(k)).and_then(|v| v.trim_start().strip_prefix('='))
            })
            .map(|v| v.trim().trim_matches('"').to_string())
            .filter(|v| !v.is_empty() && !v.starts_with("[ NULL"))
            .unwrap_or_default()
    };
    let id = value(&["bundleID", "\"CFBundleIdentifier\"", "CFBundleIdentifier"]);
    let mut name = value(&["\"LSDisplayName\"", "LSDisplayName", "\"CFBundleName\"", "CFBundleName"]);
    if name.is_empty() {
        name = text.lines().next().filter(|l| l.trim_start().starts_with('"') && l.contains("ASN:")).and_then(|l| l.split('"').nth(1)).unwrap_or("").to_string();
    }
    (id, name)
}

#[cfg(all(test, not(target_os = "windows")))]
mod front_tests {
    use super::front_of;

    #[test]
    fn both_ways_of_lsappinfo_give_the_bundle_id() {
        let new = "\"Word\" ASN:0x0-0x1: (in front) \n    bundleID=\"com.microsoft.Word\"\n    bundle path=[ NULL ] \n";
        assert_eq!(front_of(new), ("com.microsoft.Word".into(), "Word".into()));
        let old = "\"CFBundleIdentifier\"=\"com.microsoft.Word\"\n\"LSDisplayName\"=\"Microsoft Word\"\n";
        assert_eq!(front_of(old), ("com.microsoft.Word".into(), "Microsoft Word".into()));
        let none = "[ NULL ]  ASN:0x0-0x1: (in front) \n    bundleID=[ NULL ]\n";
        assert_eq!(front_of(none), (String::new(), String::new()));
    }
}

#[cfg(target_os = "macos")]
pub fn open_privacy_settings(pane: &str) {
    let _ = std::process::Command::new("/usr/bin/open").arg(format!("x-apple.systempreferences:com.apple.preference.security?{}", pane)).spawn();
}

/// Remove this app's record for a TCC service ("ScreenCapture" or "Accessibility")
/// and let macOS add the running build again with its current signature.
pub fn re_register(service: &str) -> bool {
    if !cfg!(target_os = "macos") {
        return true;
    }
    let _ = std::process::Command::new("/usr/bin/tccutil").args(["reset", service, crate::identity::BUNDLE]).status();
    std::thread::sleep(std::time::Duration::from_millis(300));
    if service == "ScreenCapture" {
        request_screen_access()
    } else {
        request_accessibility()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn only_what_lies_over_the_screen_is_left_out() {
        // the drop in the engine and the ear, the panel, our menu
        for (owner, layer) in [("Figaro", 1000), ("figaro", 1001), ("Figaro", 25), ("Figaro", 101)] {
            assert!(over_the_screen(owner, layer), "{owner} {layer}");
        }
        // its own window, and everybody else's whatever the layer
        for (owner, layer) in [("Figaro", 0), ("Dock", 20), ("Finder", 0), ("", 1000)] {
            assert!(!over_the_screen(owner, layer), "{owner} {layer}");
        }
    }

    #[test]
    fn a_window_is_on_the_display_with_most_of_it() {
        use crate::engine::Rect;
        // the second one to the left and higher, as macOS and Windows count it
        let d = [Rect::new(0.0, 0.0, 1440.0, 900.0), Rect::new(-1920.0, -180.0, 0.0, 900.0)];
        assert_eq!(display_of(&Rect::new(100.0, 100.0, 900.0, 700.0), &d), Some(0));
        assert_eq!(display_of(&Rect::new(-1800.0, 0.0, -200.0, 800.0), &d), Some(1));
        assert_eq!(display_of(&Rect::new(-600.0, 0.0, 200.0, 800.0), &d), Some(1));
        assert_eq!(display_of(&Rect::new(-200.0, 0.0, 600.0, 800.0), &d), Some(0));
        assert_eq!(display_of(&Rect::new(5000.0, 0.0, 5600.0, 800.0), &d), None);
    }

    /// Reads the list of windows only: no picture, no input.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn the_window_in_front_is_found() {
        println!("{} displays, window in front {:?}", displays(), imp::front_window());
    }
}
