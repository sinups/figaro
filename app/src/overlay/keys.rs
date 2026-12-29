//! Return and Esc while a question with buttons is on the screen. They are taken as
//! system-wide hotkeys, so the press does not reach the program in front: there
//! Return might send a message.
//!
//! Somebody typing elsewhere must not say "yes" by accident: the keys are taken a
//! moment after the question appears, and given up while other keys are being pressed.
//! After the answer they stay ours for a second: an impatient second Return must not
//! send somebody's message.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// Time to notice the question before Return means "yes".
const NOTICE: Duration = Duration::from_millis(400);
/// Without other keys for this long, nobody is typing any more.
const QUIET: f64 = 1.0;
/// How long the keys stay ours after the answer.
const AFTER: Duration = Duration::from_secs(1);
/// Command, Control: a shortcut (a screenshot, say) is not typing.
const SHORTCUT: u64 = 0x10_0000 | 0x4_0000;
pub const RETURN: u32 = 1;
pub const ESC: u32 = 2;
/// The numeric pad's Enter.
const ENTER: u32 = 3;
/// ⌥⇧Space: the line to type in, at the pointer (`pet`).
const SUMMON: u32 = 4;

#[repr(C)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}

type Ref = *mut c_void;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetEventDispatcherTarget() -> Ref;
    fn InstallEventHandler(target: Ref, handler: extern "C" fn(Ref, Ref, Ref) -> i32, n: usize, types: *const EventType, user: Ref, out: *mut Ref) -> i32;
    fn RegisterEventHotKey(code: u32, modifiers: u32, id: HotKeyId, target: Ref, options: u32, out: *mut Ref) -> i32;
    fn UnregisterEventHotKey(key: Ref) -> i32;
    fn GetEventParameter(event: Ref, name: u32, kind: u32, actual: *mut u32, size: usize, actual_size: *mut usize, data: Ref) -> i32;
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
}

/// The last key went down on the keyboard: the hardware's own record is not behind the
/// session's, which also counts the keys programs post.
fn from_keyboard() -> bool {
    // SAFETY: plain queries; 1: the hardware, 0: the whole session, 10: key down.
    let (hardware, session) = unsafe { (CGEventSourceSecondsSinceLastEventType(1, 10), CGEventSourceSecondsSinceLastEventType(0, 10)) };
    hardware <= session + 0.05
}

const fn four(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

static PRESSED: AtomicU32 = AtomicU32::new(0);
static SUMMONED: AtomicBool = AtomicBool::new(false);
static SUMMON_KEY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

extern "C" fn on_key(_: Ref, event: Ref, _: Ref) -> i32 {
    let mut id = HotKeyId { signature: 0, id: 0 };
    // SAFETY: the system passes a live event; `id` is as large as the size given.
    let err = unsafe { GetEventParameter(event, four(b"----"), four(b"hkid"), std::ptr::null_mut(), size_of::<HotKeyId>(), std::ptr::null_mut(), &raw mut id as Ref) };
    if err == 0 && id.id == SUMMON {
        SUMMONED.store(true, Ordering::Relaxed);
    } else if err == 0 {
        PRESSED.store(if id.id == ENTER { RETURN } else { id.id }, Ordering::Relaxed);
    }
    0
}

/// Has the system call `on_key`; once for the whole process.
fn handler() -> bool {
    static THERE: AtomicBool = AtomicBool::new(false);
    if !THERE.load(Ordering::Relaxed) {
        let pressed = EventType { class: four(b"keyb"), kind: 5 };
        // SAFETY: called on the main thread; the handler is a plain function that lives forever.
        let err = unsafe { InstallEventHandler(GetEventDispatcherTarget(), on_key, 1, &pressed, std::ptr::null_mut(), std::ptr::null_mut()) };
        THERE.store(err == 0, Ordering::Relaxed);
    }
    THERE.load(Ordering::Relaxed)
}

fn register(code: u32, modifiers: u32, id: u32) -> Option<Ref> {
    let mut key = std::ptr::null_mut();
    // SAFETY: called on the main thread; `key` outlives the call.
    let err = unsafe { RegisterEventHotKey(code, modifiers, HotKeyId { signature: four(b"SkyD"), id }, GetEventDispatcherTarget(), 0, &mut key) };
    (err == 0).then_some(key)
}

/// Takes ⌥⇧Space in every program, or gives it back.
pub fn summon_by_keys(on: bool) {
    const SPACE: u32 = 49;
    const SHIFT_OPTION: u32 = 0x0200 | 0x0800;
    let new = if on && handler() { register(SPACE, SHIFT_OPTION, SUMMON).unwrap_or(std::ptr::null_mut()) } else { std::ptr::null_mut() };
    let old = SUMMON_KEY.swap(new, Ordering::Relaxed);
    if !old.is_null() {
        // SAFETY: registered above and not yet released.
        unsafe { UnregisterEventHotKey(old) };
    }
}

/// ⌥⇧Space was pressed since the last question.
pub fn summoned() -> bool {
    SUMMONED.swap(false, Ordering::Relaxed)
}

/// What Return would answer now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Asks {
    #[default]
    Nothing,
    /// The agent waits for a yes: the keys come back once nobody is typing.
    Confirm,
    /// Only an offer: the person may have stopped the agent to do something themselves. One
    /// other key, and Return is theirs for as long as the offer stands.
    GoOn,
}

#[derive(Default)]
pub struct Keys {
    /// The offer was passed over.
    given_up: bool,
    asked: Option<Instant>,
    /// Another key was pressed a moment ago, for a confirmation also before the question: no keys
    /// until it is quiet.
    typing: bool,
    /// The last other key was a part of a shortcut.
    shortcut: bool,
    answered: Option<Instant>,
    /// Return was down at the last look.
    down: bool,
    held: Vec<Ref>,
}

impl Keys {
    /// Called on every turn of the main loop. Which key was pressed: `RETURN` or `ESC`.
    pub fn poll(&mut self, asks: Asks) -> Option<u32> {
        if self.answered.is_some_and(|t| t.elapsed() < AFTER) {
            PRESSED.store(0, Ordering::Relaxed);
            self.asked = None;
            return None;
        }
        if asks == Asks::Nothing || self.answered.take().is_some() {
            self.given_up = false;
            self.release();
            self.asked = None;
            return None;
        }
        // should the hotkey itself not arrive, the key is still seen to go down
        let down = [36, 76].into_iter().any(crate::desktop::key_down_now);
        let fell = down && !std::mem::replace(&mut self.down, down);
        let pressed = match PRESSED.swap(0, Ordering::Relaxed) {
            0 if fell => RETURN,
            p => p,
        };
        // Return is "yes": only from the keyboard, not from a program pressing it
        if pressed != 0 && !self.held.is_empty() && (pressed != RETURN || from_keyboard()) {
            self.answered = Some(Instant::now());
            return Some(pressed);
        }
        let since = match self.asked {
            Some(t) => t.elapsed(),
            None => {
                self.asked = Some(Instant::now());
                self.typing = false;
                return None;
            }
        };
        // a moment later than the press, for our own keys arrive as presses first
        // SAFETY: plain queries; 0: the whole session, 10: key down.
        let (last, flags) = unsafe { (CGEventSourceSecondsSinceLastEventType(0, 10), CGEventSourceFlagsState(0)) };
        if last <= 0.05 {
            self.shortcut = flags & SHORTCUT != 0;
        } else if (asks == Asks::Confirm || last < since.as_secs_f64()) && last < QUIET && !self.shortcut {
            self.typing = true;
            self.given_up |= asks == Asks::GoOn;
            self.release();
        } else {
            self.typing = false;
        }
        if !self.typing && !self.given_up && self.held.is_empty() && since > NOTICE && !down {
            self.take();
        }
        None
    }

    fn take(&mut self) {
        if !handler() {
            return;
        }
        self.held.extend([(36, RETURN), (76, ENTER), (53, ESC)].into_iter().filter_map(|(code, id)| register(code, 0, id)));
        PRESSED.store(0, Ordering::Relaxed);
    }

    fn release(&mut self) {
        for k in self.held.drain(..) {
            // SAFETY: registered above and not yet released.
            unsafe { UnregisterEventHotKey(k) };
        }
    }

    /// The person types something of their own: the offer has no key any more.
    pub fn given_up(&self) -> bool {
        self.given_up
    }

    /// Are the keys ours now? For `--confirm-demo`.
    pub fn taken(&self) -> bool {
        self.held.len() == 3
    }
}
