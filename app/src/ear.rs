//! The ear: a small background process that holds the dictation key in any app
//! (`crates/dictation`) and hands what was said to the agent, not into a field.
//!
//! It is apart from the engine on purpose: it never captures the screen, so it
//! can run all the time without the screen-recording indicator, and the engine
//! still starts only when an agent has work for it.
//!
//! ```text
//! hold the key, speak, let go → ear (speech → text) → `engine listen` → agent (planner) → `engine run`
//! ```
//!
//! - `figaro ear serve` — the process itself (started on demand);
//! - `figaro ear start|status|shutdown` — its clients;
//! - `figaro ear say TEXT` — a typed command or answer, taken as if it was said;
//! - `figaro engine listen [--timeout S]` — waits for the next spoken command.
//!
//! A spoken command nobody took within [`HEARD_TTL`] is dropped: an old phrase
//! must not turn into clicks much later.

use crate::pilot::Kind;
use crate::tr;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::trf;
use crate::engine::daemon::{line, spawn_background, support_dir};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::ipc::UnixListener;
use crate::ipc::UnixStream;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::sync::Arc;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// How long a spoken command waits for an agent to take it.
pub const HEARD_TTL: Duration = Duration::from_secs(30);
/// How many spoken commands wait at most; older ones go first.
const QUEUE_MAX: usize = 16;
const DEFAULT_LISTEN_S: u64 = 600;
/// An ear without the key and the microphone.
const NO_VOICE: &str = "--no-voice";

pub fn socket_path() -> PathBuf {
    std::env::var_os("FIGARO_EAR_SOCK").map(PathBuf::from).unwrap_or_else(|| support_dir().join("ear.sock"))
}

fn log_path() -> PathBuf {
    support_dir().join("ear-serve.log")
}

/// The dictation's own folder: settings (`dictation.json`) and Whisper models.
#[cfg(target_os = "macos")]
pub fn dictation_dir() -> PathBuf {
    support_dir().join("dictation")
}

/// The dictation settings file the ear and the window share.
#[cfg(target_os = "macos")]
pub fn dictation_file() -> PathBuf {
    dictation_dir().join("dictation.json")
}

/// The ear's settings: the file, or the defaults with the left ⌥, so it does not
/// share a key with another dictation app that takes the right one or either.
#[cfg(target_os = "macos")]
fn load_settings() -> Result<dictation::Settings, String> {
    let file = dictation_file();
    if !file.exists() {
        let mut s = dictation::Settings::default();
        s.shortcut.side = dictation::shortcut::Side::Left;
        return Ok(s);
    }
    dictation::Settings::load(&file).map_err(|e| format!("{}: {}", file.display(), e))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use crate::holdkey::HoldKey;

/// The set-up or the page “Dictation” waits for the keys to be pressed.
#[cfg(target_os = "windows")]
fn choosing_file() -> PathBuf {
    crate::datadir::dir().join("choosing-key")
}

/// Said again and again while the person chooses the key: the ear does not listen to it then.
#[cfg(target_os = "windows")]
pub fn choosing() {
    let _ = std::fs::write(choosing_file(), "");
}

#[cfg(target_os = "windows")]
fn being_chosen() -> bool {
    std::fs::metadata(choosing_file()).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d < Duration::from_secs(3)))
}

/// The key held to speak on Windows: `FIGARO_EAR_KEY`, else the settings (right Alt by default).
#[cfg(target_os = "windows")]
pub fn load_key() -> HoldKey {
    std::env::var("FIGARO_EAR_KEY").ok().and_then(|k| HoldKey::of(&k)).unwrap_or_else(|| HoldKey::of(&crate::settings::Settings::load().ear_key).unwrap_or(HoldKey::RIGHT_ALT))
}

/// Saves the key; a running ear takes it up within a second.
#[cfg(target_os = "windows")]
pub fn save_key(k: HoldKey) -> Result<(), String> {
    crate::settings::Settings::change(|s| s.ear_key = k.id())
}

/// What the tray icon says while it waits: which key to hold.
#[cfg(target_os = "windows")]
pub fn ready_words() -> String {
    if crate::voice::recognizer(&crate::settings::Settings::load()).is_none() {
        return tr!("Type what to do").into();
    }
    trf!("Hold {} and speak", load_key().name().replace(' ', "\u{a0}"))
}

/// Some other key went down along with the one held: a shortcut such as Ctrl+C or an
/// AltGr letter, not a command to the voice. Modifiers and mouse buttons do not count.
#[cfg(target_os = "windows")]
fn another_key_down(held: HoldKey) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    // Shift, Ctrl, Alt, the Windows keys and Esc (which cancels) are not other keys
    let own = held.key.and_then(crate::desktop::virtual_key);
    const SKIP: [i32; 7] = [0x10, 0x11, 0x12, 0x5B, 0x5C, 0x1B, 0xFF];
    (0x08..0xFF)
        .filter(|v| Some(*v as u16) != own && !SKIP.contains(v) && !(0xA0..=0xA5).contains(v))
        .any(|v| unsafe { (GetAsyncKeyState(v) as u16 & 0x8000) != 0 })
}

/// What the settings page changes: which key is held and how it is pressed, and what
/// turns speech into text (the program's own recognition, Apple's or a Whisper model, all on this Mac).
#[cfg(target_os = "macos")]
#[derive(Clone, Debug, PartialEq)]
pub struct EarKey {
    pub key: HoldKey,
    pub mode: dictation::gesture::Mode,
    pub engine: dictation::settings::EngineChoice,
    pub model: String,
    /// The language spoken, as `ru-RU`; None: Whisper hears which, Apple takes the program's.
    pub language: Option<String>,
    /// Names and rare words to expect, with commas between them.
    pub words: String,
}

#[cfg(target_os = "macos")]
pub fn load_key() -> EarKey {
    let s = load_settings().unwrap_or_default();
    EarKey { key: s.shortcut.into(), mode: s.mode, engine: s.engine, model: s.whisper_model, language: s.locale, words: s.vocabulary }
}

/// What the menu bar says while it waits: which key to hold, as it is set now.
#[cfg(target_os = "macos")]
pub fn ready_words() -> String {
    if !voice_on() {
        return tr!("Type what to do").into();
    }
    trf!("Hold {} and speak", load_key().key.name().replace(' ', "\u{a0}"))
}

/// Does this ear hold the key? Not when it was started only for typed commands of somebody
/// who turned the voice down.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn voice_on() -> bool {
    !std::env::args().any(|a| a == NO_VOICE)
}

/// Points the dictation crate at the ear's folder (settings, models); call
/// before looking at models from another process, such as the window.
#[cfg(target_os = "macos")]
pub fn use_ear_folder() {
    dictation::settings::set_data_dir(dictation_dir());
}

/// The Whisper models lie in `models` of the program's own folder there.
#[cfg(target_os = "windows")]
pub fn use_ear_folder() {
    dictation::models::set_data_dir(crate::datadir::dir());
}

/// Does Apple recognize the speech, so that macOS has to allow it? Whisper and the recognition
/// that comes with the program ask for nothing.
#[cfg(target_os = "macos")]
pub fn by_apple(k: &EarKey) -> bool {
    use dictation::settings::EngineChoice;
    match k.engine {
        EngineChoice::Apple => true,
        EngineChoice::Quick | EngineChoice::Whisper => false,
        // as `dictation::engine::plan` chooses
        EngineChoice::Automatic => dictation::models::MODELS.last().is_none_or(|m| m.installed().is_none()) && !dictation::engine::quick_hears(k.language.as_deref()),
    }
}

/// Why the chosen engine cannot hear yet, in words for the person; `None` when it can.
#[cfg(target_os = "macos")]
pub fn engine_problem(k: &EarKey) -> Option<String> {
    use dictation::mac::permissions::Access;
    use dictation::settings::EngineChoice;
    let whisper = dictation::models::model(&k.model).installed().is_some();
    let any_whisper = dictation::models::MODELS.iter().any(|m| m.installed().is_some());
    let apple = match dictation::mac::speech::authorization() {
        Access::Granted => None,
        Access::NotAsked => Some(tr!("Apple's recognition needs a permission")),
        Access::Denied => Some(tr!("Apple's recognition is turned off in System Settings → Privacy & Security → Speech Recognition")),
    };
    let quick = dictation::engine::quick_hears(k.language.as_deref());
    match k.engine {
        EngineChoice::Quick => (!quick).then(|| format!("{}.", dictation::quick::missing())),
        EngineChoice::Automatic if quick => None,
        EngineChoice::Whisper if !whisper => Some(tr!("Cannot recognize speech: the chosen Whisper model is not downloaded yet.").into()),
        EngineChoice::Apple => apple.map(|a| trf!("Cannot recognize speech: {}.", a)),
        EngineChoice::Automatic if !any_whisper => apple.map(|a| trf!("Cannot recognize speech: there is no Whisper model, and {}.", a)),
        _ => None,
    }
}

/// Saves the key and restarts a running ear so it takes effect.
#[cfg(target_os = "macos")]
pub fn save_key(k: EarKey) -> Result<(), String> {
    let mut s = load_settings()?;
    s.shortcut = k.key.into();
    s.mode = k.mode;
    s.engine = k.engine;
    s.whisper_model = k.model;
    s.locale = k.language;
    s.vocabulary = k.words;
    let file = dictation_file();
    s.save(&file).map_err(|e| format!("{}: {}", file.display(), e))?;
    if is_running() {
        let _ = request(&serde_json::json!({"cmd": "shutdown"}), false).map(reply);
        std::thread::sleep(Duration::from_millis(300));
        request(&serde_json::json!({"cmd": "status"}), true).map(reply)?;
    }
    Ok(())
}

/// When this process's program was built, as it was at the first call: tells an
/// ear of another build from this one's.
pub fn build() -> u64 {
    static BUILD: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *BUILD.get_or_init(|| {
        let made = std::env::current_exe().and_then(std::fs::metadata).and_then(|m| m.modified());
        made.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
    })
}

/// Starts the ear in the background if it is not running.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn start() -> Result<(), String> {
    request(&serde_json::json!({"cmd": "status"}), true).map(|_| ())
}

/// Windows asks for no permissions: what listens, with its icon by the clock and the face at
/// hand, starts with the window, as soon as the first set-up is over. The pilot too, unless
/// it was turned off.
#[cfg(target_os = "windows")]
pub fn start_when_set_up() {
    std::thread::spawn(|| {
        while !crate::setup::Setup::load().done {
            std::thread::sleep(Duration::from_secs(1));
        }
        // one left from another build would not know what this window expects
        if status().is_some_and(|s| s["build"].as_u64() != Some(build())) {
            crate::pilot::stop();
            stop();
            std::thread::sleep(Duration::from_millis(400));
        }
        if let Err(e) = start().and_then(|()| if crate::pilot::wanted() { crate::pilot::start() } else { Ok(()) }) {
            eprintln!("ear: {}", e);
        }
    });
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn stop() {
    let _ = request(&serde_json::json!({"cmd": "shutdown"}), false).map(reply);
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn is_running() -> bool {
    UnixStream::connect(socket_path()).is_ok()
}

/// Does it run and hold the key? Not when it is there for typed commands only.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn hears() -> bool {
    status().is_some_and(|s| s["voice"] != false)
}

/// Starts (true) or ends a dictation without the key, as the microphone of the panel does.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn record(on: bool) -> Result<(), String> {
    let v = reply(request(&serde_json::json!({"cmd": "record", "on": on}), false)?);
    match v["type"].as_str() {
        Some("ok") => Ok(()),
        _ => Err(v["message"].as_str().unwrap_or("the ear did not take it").into()),
    }
}

/// The ear's own status, if it runs.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn status() -> Option<serde_json::Value> {
    request(&serde_json::json!({"cmd": "status"}), false).ok().map(reply)
}

struct Heard {
    n: u64,
    text: String,
    at: Instant,
    /// Sent over the socket (`figaro ear say`, the window), so maybe by another program: a
    /// command, but never the person's answer to a confirmation.
    program: bool,
}

/// Too old to be carried out. What is said during a task waits for its next step, however long
/// that takes.
fn stale(h: &Heard) -> bool {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let busy = crate::overlay::hand::work().busy;
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let busy = false;
    !busy && h.at.elapsed() >= HEARD_TTL
}

/// Spoken commands not yet taken by an agent.
#[derive(Default)]
struct Inbox {
    queue: Mutex<VecDeque<Heard>>,
    ready: Condvar,
    /// How many there were so far.
    caught: std::sync::atomic::AtomicU64,
    /// When the person last said a kind word.
    praised: Mutex<Option<Instant>>,
}

impl Inbox {
    fn push(&self, h: Heard) {
        let mut q = self.queue.lock().unwrap();
        self.caught.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let kind = if h.program { Kind::No } else { crate::pilot::praise(&h.text) };
        if kind != Kind::No {
            *self.praised.lock().unwrap() = Some(Instant::now());
        }
        // no command: nobody has to stop or to think about it
        if kind == Kind::Only {
            return;
        }
        q.push_back(h);
        while q.len() > QUEUE_MAX {
            q.pop_front();
        }
        self.ready.notify_all();
    }

    /// The oldest command still fresh, waiting up to `timeout` for one.
    fn take(&self, timeout: Duration) -> Option<Heard> {
        let deadline = Instant::now() + timeout;
        let mut q = self.queue.lock().unwrap();
        loop {
            q.retain(|h| !stale(h));
            if let Some(h) = q.pop_front() {
                return Some(h);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            q = self.ready.wait_timeout(q, left).unwrap().0;
        }
    }

    /// A command whose listener left before it could be told: it waits for the next one.
    fn put_back(&self, h: Heard) {
        self.queue.lock().unwrap().push_front(h);
        self.ready.notify_all();
    }

    fn pending(&self) -> usize {
        let mut q = self.queue.lock().unwrap();
        q.retain(|h| !stale(h));
        q.len()
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn praised(&self) -> bool {
        self.praised.lock().unwrap().is_some_and(|t| t.elapsed() < crate::activity::PRAISED)
    }

    fn caught(&self) -> u64 {
        self.caught.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Does one of them only say stop? The pilot asks while it works, and leaves it here.
    fn calls_off(&self) -> bool {
        self.queue.lock().unwrap().iter().any(|h| !stale(h) && crate::pilot::calls_off(&h.text))
    }
}

// ---------------------------------------------------------------- server

/// What hears: the dictation crate on macOS, a hold-to-talk recorder on Windows.
struct Hearing {
    /// Fields for the `status` reply.
    status: Box<dyn Fn() -> serde_json::Value + Send + Sync>,
    /// Gives back muted sound and drops anything still being recognized.
    cancel: Mutex<Box<dyn Fn() + Send>>,
    /// The dictation's own state, for the drop at the pointer.
    #[cfg(target_os = "macos")]
    watch: Arc<dyn Fn() -> dictation::Status + Send + Sync>,
    /// Starts (true) or ends a recording without the key.
    record: Arc<dyn Fn(bool) + Send + Sync>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn serve() -> i32 {
    build();
    let path = socket_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if UnixStream::connect(&path).is_ok() {
        eprintln!("The ear is already running ({}).", path.display());
        return 0;
    }
    let _ = std::fs::remove_file(&path); // a socket left by a process that died
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Cannot listen on {}: {}", path.display(), e);
            return 2;
        }
    };
    // only this user may hand commands to the agent
    crate::ipc::owner_only(&path);
    let inbox = Arc::new(Inbox::default());
    let hearing = match hear(inbox.clone()) {
        Ok(h) => Arc::new(h),
        Err(e) => {
            eprintln!("{}", e);
            let _ = std::fs::remove_file(&path);
            return 2;
        }
    };
    eprintln!("Ear listening on {} (pid {}).", path.display(), std::process::id());
    let accept = {
        let (hearing, inbox) = (hearing.clone(), inbox.clone());
        move || {
            for conn in listener.incoming() {
                match conn {
                    Ok(s) => {
                        let (hearing, inbox) = (hearing.clone(), inbox.clone());
                        std::thread::spawn(move || handle(s, &hearing, &inbox));
                    }
                    Err(e) => eprintln!("accept: {}", e),
                }
            }
        }
    };
    // the menu bar icon and the drop at the pointer need the main thread
    #[cfg(target_os = "macos")]
    {
        std::thread::spawn(accept);
        show_hearing(hearing, inbox);
    }
    #[cfg(target_os = "windows")]
    {
        std::thread::spawn(accept);
        show_hearing(hearing, inbox)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        accept();
        0
    }
}

/// Windows: the icon by the clock with its panel, and the drop at the pointer while
/// the key is held: it hears, then recognizes, then says whether it caught anything.
#[cfg(target_os = "windows")]
fn show_hearing(hearing: Arc<Hearing>, inbox: Arc<Inbox>) -> i32 {
    use crate::overlay::dots::Dots;
    use crate::overlay::draw::Look;
    use crate::overlay::tray::State;
    use crate::overlay::Visual;
    let phase = {
        let hearing = hearing.clone();
        move || {
            let v = (hearing.status)();
            (v["phase"].as_str().unwrap_or("idle").to_string(), v["message"].as_str().unwrap_or("").to_string(), v["level"].as_f64().unwrap_or(0.0) as f32)
        }
    };
    let record = hearing.record.clone();
    // the engine's work, whoever started it: the panel then offers to stop it
    let act = Arc::new(Mutex::new(crate::activity::Activity::default()));
    crate::engine::daemon::follow(act.clone());
    {
        let (phase, inbox) = (phase.clone(), inbox.clone());
        crate::engine::daemon::tell_speech(move || {
            let (now, _, level) = phase();
            crate::engine::daemon::Ear { listens: now == "recording", recognizes: now == "transcribing", level, caught: inbox.caught(), waits: inbox.pending() > 0, praised: inbox.praised() }
        });
    }
    let control = {
        let act = act.clone();
        // there are no bubbles here: the line tells an answer and offers to go on
        let log = Mutex::new(LogNote::default());
        move || {
            let mut a = act.lock().unwrap();
            a.tick();
            *crate::overlay::hand::WORK.lock().unwrap() = crate::overlay::work(&a);
            crate::overlay::tells::set_note(log.lock().unwrap().note());
            crate::overlay::banner(&a) == Some(crate::overlay::Banner::Active)
        }
    };
    {
        let (phase, inbox) = (phase.clone(), inbox.clone());
        std::thread::spawn(move || {
            let drop_on = crate::engine::prefs::EnginePrefs::load().overlay;
            let mut was = String::new();
            let mut told = Told::default();
            let mut look: Option<(Look, Instant)> = None;
            crate::overlay::win::run_with(false, move || {
                let (now, message, level) = phase();
                let after = std::mem::replace(&mut was, now.clone());
                let (listens, recognizes) = (now == "recording", now == "transcribing");
                if listens {
                    told = Told::default();
                } else if after == "transcribing" && !recognizes && !message.is_empty() {
                    told.failed(message);
                }
                if let Some(text) = crate::overlay::hand::understood() {
                    told.heard(&text);
                }
                told.over();
                let (next, label) = told.show(listens, recognizes, &inbox);
                let praised = matches!(next, None | Some(Look::Done)) && inbox.praised();
                let next = next.or(praised.then_some(Look::Done));
                match next {
                    Some(l) if look.map(|(o, _)| o) != Some(l) => look = Some((l, Instant::now())),
                    None => look = None,
                    _ => {}
                }
                use crate::overlay::hand::{HERE, RECORDING, VOICE};
                VOICE.store(voice(next) || praised, std::sync::atomic::Ordering::Relaxed);
                RECORDING.store(listens, std::sync::atomic::Ordering::Relaxed);
                // the line on the screen, when it is there, shows it itself
                let shown = look.filter(|_| drop_on && !HERE.load(std::sync::atomic::Ordering::Relaxed) && !crate::overlay::hand::SHUT.load(std::sync::atomic::Ordering::Relaxed)).map(|(l, t)| Visual { look: l, phase_t: t.elapsed().as_secs_f32(), label, doing: false, opacity: 1.0 });
                shown.map(|visual| {
                    let step = crate::overlay::octo::Step::hears(visual.look, praised, level, crate::overlay::hand::work());
                    crate::overlay::win::Shown { visual, click_age: None, step: Some(step) }
                })
            })
        });
    }
    // whether there is a microphone at all: looked at now and then, not at every frame
    let mic = Arc::new(Mutex::new(crate::voice::microphone_problem()));
    {
        let mic = mic.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(5));
            *mic.lock().unwrap() = crate::voice::microphone_problem();
        });
    }
    let state = move || {
        let st = |look, text: &str| State { look, level: 0.0, text: text.to_string() };
        let (now, message, level) = phase();
        match now.as_str() {
            "recording" => return State { level, ..st(Dots::Listening, tr!("Listening…")) },
            "transcribing" => return st(Dots::Thinking, tr!("Recognizing…")),
            _ => {}
        }
        if let Some(p) = mic.lock().unwrap().clone() {
            return st(Dots::Problem, &trf!("{}: write the command in the panel", p));
        }
        if !message.is_empty() {
            return st(Dots::Problem, &message);
        }
        if !crate::pilot::is_running() {
            return st(Dots::Off, tr!("Listening, but not acting: the pilot is off"));
        }
        let told = crate::pilot::last_event().map(short);
        tell_going(&told);
        match told {
            Some((kind, text)) if kind != "listening" => {
                let look = match kind.as_str() {
                    "task" => Dots::Thinking,
                    "plan" => Dots::Working,
                    "confirm" | "ask" => Dots::Question,
                    "done" => Dots::Done,
                    _ => Dots::Ready,
                };
                st(look, &text)
            }
            _ => st(Dots::Ready, &ready_words()),
        }
    };
    // a command written in the panel waits for the pilot like a spoken one
    let say = move |text: String| {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        inbox.push(Heard { n: 0, text, at: Instant::now(), program: false });
        std::thread::spawn(|| {
            if let Err(e) = crate::pilot::start() {
                eprintln!("tray: {}", e);
            }
        });
    };
    crate::overlay::tray::run(state, control, say, move |on| record(on), move || (hearing.cancel.lock().unwrap())())
}

/// What the pilot said, in plain words; a question stays as it is.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn short((kind, words): (String, String)) -> (String, String) {
    use crate::overlay::tells::{plain, tidy};
    let words = match kind.as_str() {
        "confirm" | "ask" => words,
        "done" | "task" | "task_done" => tidy(&words),
        _ => plain(&words),
    };
    (kind, words)
}

/// What the last recording came to, for as long as the person is told of it.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Default)]
struct Told {
    heard: Option<(String, Instant)>,
    failed: Option<(String, Instant)>,
    /// Nobody took the phrase: the pilot is off.
    nobody: Option<bool>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl Told {
    const HEARD: Duration = Duration::from_millis(2500);
    /// Whoever waits for a phrase takes it at once; one still here by then has nobody.
    const TAKEN_BY: Duration = Duration::from_millis(400);
    const NOBODY: Duration = Duration::from_secs(6);

    /// The phrase, unless it only says thanks.
    fn heard(&mut self, text: &str) {
        *self = Told { heard: (crate::pilot::praise(text) != Kind::Only).then(|| (text.trim().to_string(), Instant::now())), ..Told::default() };
    }

    fn failed(&mut self, why: String) {
        self.failed = Some((why, Instant::now()));
    }

    #[cfg(target_os = "macos")]
    fn has_failed(&self) -> bool {
        self.failed.is_some()
    }

    /// The trouble is told to its end.
    fn over(&mut self) {
        self.failed.take_if(|(_, at)| at.elapsed() >= crate::overlay::ERROR_HOLD);
    }

    fn now(&mut self, off: impl Fn() -> bool) -> Option<(bool, String, Instant)> {
        if let Some((text, at)) = &self.heard {
            let since = at.elapsed();
            if since > Told::TAKEN_BY && since < Told::NOBODY && *self.nobody.get_or_insert_with(off) {
                return Some((true, tr!("Heard you, but the pilot is off: see Settings").into(), *at));
            }
            if since < Told::HEARD {
                return Some((false, text.clone(), *at));
            }
        }
        self.failed.as_ref().filter(|(_, at)| at.elapsed() < crate::overlay::ERROR_HOLD).map(|(why, at)| (true, why.clone(), *at))
    }

    /// Tells the line on the screen, and says what is to be shown at the pointer without it.
    fn show(&mut self, listens: bool, recognizes: bool, inbox: &Inbox) -> (Option<crate::overlay::draw::Look>, Option<String>) {
        use crate::overlay::tells;
        let told = self.now(|| inbox.pending() > 0 && !crate::pilot::is_running()).filter(|_| !listens && !recognizes);
        tells::set_ear(tells::Ear { listens, recognizes, told });
        tells::pointer_now().map_or((None, None), |(look, words)| (Some(look), words))
    }
}

/// The voice is what is shown at the pointer, and not the work or its end.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn voice(shown: Option<crate::overlay::draw::Look>) -> bool {
    use crate::overlay::tells::{now, Said};
    shown.is_some() && matches!(now(&crate::overlay::hand::work(), ""), Some(Said::Listens | Said::Recognizes | Said::Phrase(_) | Said::Missed(_)))
}

/// The plate says which task goes on and what it asks, for as long as it does.
fn tell_going(told: &Option<(String, String)>) {
    let goes = told.as_ref().is_some_and(|(kind, _)| !matches!(kind.as_str(), "listening" | "done" | "task_done" | "error"));
    crate::overlay::hand::set_going(goes.then(crate::pilot::going));
}

/// What the menu bar says about the voice.
#[cfg(target_os = "macos")]
fn menu_state(s: &dictation::Status) -> crate::overlay::menubar::State {
    use crate::overlay::dots::{loudness, Dots};
    use crate::overlay::menubar::State;
    use dictation::Phase;
    let st = |look, text: &str| State { look, level: 0.0, task: 0, text: text.to_string() };
    match s.phase {
        Phase::Listening => return State { level: loudness(s.level_db), ..st(Dots::Listening, tr!("Listening…")) },
        Phase::Transcribing => return st(Dots::Thinking, tr!("Recognizing…")),
        _ => {}
    }
    if !s.hotkey_active && voice_on() {
        return st(Dots::Problem, tr!("The key does not work: Accessibility is needed"));
    }
    if !crate::pilot::is_running() {
        return st(Dots::Off, tr!("Listening, but not acting: the pilot is off"));
    }
    let told = crate::pilot::last_event().map(short);
    tell_going(&told);
    match told {
        Some((kind, text)) if kind != "listening" => {
            let look = match kind.as_str() {
                "task" => Dots::Thinking,
                "plan" => Dots::Working,
                "confirm" | "ask" => Dots::Question,
                "done" => return State { task: crate::pilot::done_tasks(), ..st(Dots::Done, &text) },
                _ => Dots::Ready,
            };
            st(look, &text)
        }
        _ => st(Dots::Ready, &ready_words()),
    }
}

/// The agent's drop at the pointer while the ear works, with the dictation
/// indicator under it: its dots follow the voice, then flow while the words are
/// recognized; what was heard shows for a moment. Never returns.
/// The pilot's note, read again from its log only when the log has changed: it is
/// asked for several times a second, and the log grows long.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Default)]
struct LogNote {
    seen: Option<(u64, std::time::SystemTime, lang::Lang)>,
    note: Option<crate::overlay::Note>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl LogNote {
    fn note(&mut self) -> Option<crate::overlay::Note> {
        // the pilot's own log (`pilot.log`), where `pilot::note` reads; and the words
        // change with the language
        let now = std::fs::metadata(support_dir().join("pilot.log")).ok().map(|m| (m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH), lang::now()));
        if now.is_none() || now != self.seen {
            self.seen = now;
            self.note = crate::pilot::note().map(crate::overlay::tells::clear);
        }
        self.note.clone()
    }
}

#[cfg(target_os = "macos")]
fn show_hearing(hearing: Arc<Hearing>, inbox: Arc<Inbox>) -> ! {
    use crate::overlay::draw::Look;
    use crate::overlay::mac::{run_with, Control, Shown, LEVEL};
    use crate::overlay::Visual;
    use dictation::indicator::{DotScope, Stage};
    use dictation::Phase;
    crate::update::watch();
    let (watch, record) = (hearing.watch.clone(), hearing.record.clone());
    let processing = load_settings().map(|s| s.processing_look).unwrap_or_default();
    let mut dots = DotScope::with_tuning(dictation::indicator::load_tuning());
    let mut last = Instant::now();
    let mut handed = watch().handed.map(|(n, _)| n).unwrap_or(0);
    let mut told = Told::default();
    let mut look: Option<(Look, Instant)> = None;
    let drop_on = crate::engine::prefs::EnginePrefs::load().overlay;
    let bar = {
        let watch = watch.clone();
        Box::new(move || menu_state(&watch()))
    };
    // the engine's work, whoever started it: the icon then says how to stop it
    let act = Arc::new(Mutex::new(crate::activity::Activity::default()));
    crate::engine::daemon::follow(act.clone());
    {
        let (watch, inbox) = (watch.clone(), inbox.clone());
        crate::engine::daemon::tell_speech(move || {
            let s = watch();
            let level = crate::overlay::dots::loudness(s.level_db);
            crate::engine::daemon::Ear { listens: s.phase == Phase::Listening, recognizes: s.phase == Phase::Transcribing, level, caught: inbox.caught(), waits: inbox.pending() > 0, praised: inbox.praised() }
        });
    }
    let answers = inbox.clone();
    let typed = inbox.clone();
    let control = Control {
        mic: Some(Box::new(move |on| record(on))),
        forget: Box::new(move || (hearing.cancel.lock().unwrap())()),
        // we are the ear, so the words go straight to whoever listens
        say: Box::new(move |text| {
            let typed = typed.clone();
            std::thread::spawn(move || {
                // the program the person came from is on its way back to the front
                std::thread::sleep(Duration::from_millis(250));
                match crate::pilot::start() {
                    Ok(()) => typed.push(Heard { n: 0, text, at: Instant::now(), program: false }),
                    Err(e) => eprintln!("typed: {}", e),
                }
            });
        }),
        // a click on a button is the same answer as the word said aloud
        answer: Box::new(move |a| {
            let text = match a {
                crate::overlay::Answer::Yes => tr!("yes"),
                crate::overlay::Answer::No => tr!("no"),
                crate::overlay::Answer::GoOn => tr!("go on"),
                crate::overlay::Answer::PutBack => tr!("put the files back"),
            };
            answers.push(Heard { n: 0, text: text.into(), at: Instant::now(), program: false })
        }),
        what: Box::new(move || {
            let mut a = act.lock().unwrap();
            a.tick();
            *crate::overlay::hand::WORK.lock().unwrap() = crate::overlay::work(&a);
            crate::overlay::banner(&a)
        }),
        // not from the main thread: the engine may take a moment
        stop: Box::new(|| drop(std::thread::spawn(crate::engine::daemon::press_stop))),
        note: {
            let mut log = LogNote::default();
            // what was said before this start is old news
            let old = log.note().filter(|n| !n.question && !n.go_on);
            Box::new(move || log.note().filter(|n| old.as_ref() != Some(n)))
        },
    };
    // above the engine's own drop, which may sit at the same spot
    run_with(LEVEL + 1, bar, control, move |scale| {
        let s = watch();
        let dt = last.elapsed().as_secs_f32().min(0.1);
        last = Instant::now();
        if let Some((n, text)) = &s.handed {
            if *n > handed {
                handed = *n;
                told.heard(text);
            }
        }
        if s.phase == Phase::Failed && !told.has_failed() {
            let why = if s.message.trim().is_empty() { tr!("Did not catch that").to_string() } else { s.message.clone() };
            told.failed(why);
        }
        if s.phase == Phase::Listening {
            told = Told::default();
        } else if s.phase != Phase::Failed {
            told.over();
        }
        let (listens, recognizes) = (s.phase == Phase::Listening, s.phase == Phase::Transcribing);
        crate::overlay::hand::hearing(if listens || recognizes { &s.so_far } else { "" });
        let (now, label) = told.show(listens, recognizes, &inbox);
        let stage = match now {
            Some(Look::Listening) => Stage::Listening,
            Some(Look::Thinking) => Stage::Processing(processing),
            Some(Look::Done) => Stage::Done,
            Some(Look::Error) => Stage::Failed,
            _ => Stage::Hidden,
        };
        dots.advance(dt, s.level_db, stage);
        let praised = matches!(now, None | Some(Look::Done)) && inbox.praised();
        let now = now.or(praised.then_some(Look::Done));
        use crate::overlay::hand::{HERE, RECORDING, VOICE};
        VOICE.store(voice(now), std::sync::atomic::Ordering::Relaxed);
        RECORDING.store(listens, std::sync::atomic::Ordering::Relaxed);
        // the line on the screen shows it instead, when it is there
        let here = HERE.load(std::sync::atomic::Ordering::Relaxed) || crate::overlay::hand::SHUT.load(std::sync::atomic::Ordering::Relaxed);
        let now = now.filter(|_| drop_on && !here)?;
        if look.map(|(l, _)| l) != Some(now) {
            look = Some((now, Instant::now()));
        }
        let phase_t = look.map(|(_, t)| t.elapsed().as_secs_f32()).unwrap_or(0.0);
        let picture = dots.visible().then(|| dots.render(scale, true));
        let step = crate::overlay::octo::Step::hears(now, praised, crate::overlay::dots::loudness(s.level_db), crate::overlay::hand::work());
        Some(Shown { visual: Visual { look: now, phase_t, label, doing: false, opacity: 1.0 }, click_age: None, dots: picture, at: None, frame: None, step: Some(step) })
    })
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn serve() -> i32 {
    eprintln!("The ear works on macOS and Windows only.");
    2
}

/// macOS: the dictation crate in hand-over mode, its hotkey (⌥ by default) and engines.
#[cfg(target_os = "macos")]
fn hear(inbox: Arc<Inbox>) -> Result<Hearing, String> {
    dictation::settings::set_data_dir(dictation_dir());
    let file = dictation_file();
    let mut settings = load_settings()?;
    if !file.exists() {
        // written once, so the key, language and engine can be changed by hand
        if let Err(e) = settings.save(&file) {
            eprintln!("{}: {}", file.display(), e);
        }
    }
    // here the words are a command for the agent: never pasted, never typed
    settings.enabled = voice_on();
    settings.hand_over = true;
    settings.copy_only = false;
    settings.type_while_speaking = false;
    settings.show_while_speaking = true;
    let dict = dictation::Dictation::spawn(settings, Arc::new(|| {}));
    let watcher = Arc::new(dict.watcher());
    let cancel: Box<dyn Fn() + Send> = Box::new(dict.canceller());
    let record = Arc::new(dict.recorder());
    // the ear lives until the process ends
    std::mem::forget(dict);
    {
        let watcher = watcher.clone();
        std::thread::spawn(move || {
            let (mut last, mut told) = (0, String::new());
            loop {
                let s = watcher();
                // how long the recognition took, never the words
                if s.report != told {
                    eprintln!("{}", s.report);
                    told = s.report;
                }
                if let Some((n, text)) = s.handed {
                    if n > last {
                        last = n;
                        eprintln!("heard #{} ({} chars)", n, text.chars().count());
                        if !crate::overlay::hand::takes(&text) {
                            inbox.push(Heard { n, text, at: Instant::now(), program: false });
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    }
    let watch = watcher.clone();
    let status = move || {
        let s = watcher();
        serde_json::json!({
            "phase": format!("{:?}", s.phase).to_lowercase(),
            "hotkey_active": s.hotkey_active,
            "microphone": s.microphone,
            "message": s.message,
            "settings": dictation_dir().join("dictation.json"),
        })
    };
    Ok(Hearing { status: Box::new(status), cancel: Mutex::new(cancel), watch, record })
}

/// A recording started with the button ends by itself after this long.
#[cfg(target_os = "windows")]
const BY_BUTTON: Duration = Duration::from_secs(120);

/// Windows: hold the key (chosen in the window under Dictation, right Alt by default; `FIGARO_EAR_KEY` wins),
/// speak, let go. The recording goes to the app's own speech-to-text: a local
/// Whisper model or the service in the settings, whichever [`crate::voice::recognizer`] says.
#[cfg(target_os = "windows")]
fn hear(inbox: Arc<Inbox>) -> Result<Hearing, String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    if let Ok(k) = std::env::var("FIGARO_EAR_KEY") {
        HoldKey::of(&k).ok_or_else(|| format!("Unknown key «{}» in FIGARO_EAR_KEY: right_alt, for example, or ctrl+alt+f8.", k))?;
    }
    let held = Arc::new(Mutex::new(load_key()));
    crate::desktop::talk_key::start();
    crate::desktop::talk_key::keep(voice_on().then(|| *held.lock().unwrap()));
    let state = Arc::new(Mutex::new(("idle".to_string(), String::new())));
    let cancelled = Arc::new(AtomicBool::new(false));
    // a recording asked for with the button beside the line, until it is pressed again
    let asked = Arc::new(AtomicBool::new(false));
    // the button ends a recording begun with the key too
    let ended = Arc::new(AtomicBool::new(false));
    let level = Arc::new(Mutex::new(0f32));
    {
        let (state, cancelled, held, asked, ended, level) = (state.clone(), cancelled.clone(), held.clone(), asked.clone(), ended.clone(), level.clone());
        std::thread::spawn(move || {
            let set = |phase: &str, msg: String| *state.lock().unwrap() = (phase.to_string(), msg);
            let mut n = 0u64;
            let mut read = Instant::now();
            let mut too_long = false;
            let mut quiet = !voice_on() || being_chosen();
            loop {
                std::thread::sleep(Duration::from_millis(20));
                // the key chosen in the settings, taken up while running
                if read.elapsed() > Duration::from_secs(1) {
                    read = Instant::now();
                    *held.lock().unwrap() = load_key();
                    quiet = !voice_on() || being_chosen();
                    crate::desktop::talk_key::keep((!quiet).then(|| *held.lock().unwrap()));
                }
                let key = *held.lock().unwrap();
                // a recording cut at its longest: the key still down does not begin another
                if too_long && key.down() {
                    continue;
                }
                too_long = false;
                let by_button = asked.load(Ordering::SeqCst);
                // held together with another key from the start: a shortcut, wait until it is let go
                if !by_button && (quiet || !key.down() || another_key_down(key)) {
                    continue;
                }
                cancelled.store(false, Ordering::SeqCst);
                ended.store(false, Ordering::SeqCst);
                let pressed = Instant::now();
                let rec = crate::voice::Recorder::start();
                let over = Arc::new(AtomicBool::new(false));
                crate::overlay::hand::hearing("");
                rec.follow(over.clone(), crate::overlay::hand::hearing);
                set("recording", String::new());
                let mut escaped = false;
                let mut other = false;
                // the key ends it too, and nobody leaves the microphone on for good
                while if by_button { asked.load(Ordering::SeqCst) && !key.down() && pressed.elapsed() < BY_BUTTON } else { key.down() && !ended.load(Ordering::SeqCst) && pressed.elapsed() < crate::voice::LONGEST } {
                    escaped |= crate::desktop::key_down_now(crate::keys::ESCAPE) || cancelled.swap(false, Ordering::SeqCst);
                    other |= !by_button && another_key_down(key);
                    *level.lock().unwrap() = crate::overlay::dots::loudness(20.0 * (rec.level.load(Ordering::Relaxed).max(1) as f32 / 1000.0).log10());
                    if by_button && escaped {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                too_long = !by_button && (ended.load(Ordering::SeqCst) || pressed.elapsed() >= crate::voice::LONGEST);
                asked.store(false, Ordering::SeqCst);
                // the press that ended it does not begin another
                while by_button && key.down() {
                    std::thread::sleep(Duration::from_millis(20));
                }
                over.store(true, Ordering::SeqCst);
                let recorded = rec.finish();
                // a short tap or a shortcut (Ctrl+C, AltGr letters) is the key's own use; Esc cancels
                if escaped || other || pressed.elapsed() < Duration::from_millis(400) {
                    crate::overlay::hand::hearing("");
                    set("idle", String::new());
                    continue;
                }
                set("transcribing", String::new());
                let settings = crate::settings::Settings::load();
                let said = recorded.and_then(|(samples, rate)| crate::voice::dictate(&settings, &samples, rate));
                crate::overlay::hand::hearing("");
                match said {
                    Ok(text) if !text.trim().is_empty() => {
                        n += 1;
                        eprintln!("heard #{} ({} chars)", n, text.chars().count());
                        if !crate::overlay::hand::takes(&text) {
                            crate::overlay::hand::understand(&text);
                            inbox.push(Heard { n, text: text.trim().to_string(), at: Instant::now(), program: false });
                        }
                        set("idle", String::new());
                    }
                    Ok(_) => set("idle", tr!("Did not catch anything.").into()),
                    Err(e) => {
                        eprintln!("dictation: {}", e);
                        set("idle", e);
                    }
                }
            }
        });
    }
    let status = move || {
        let (phase, message) = state.lock().unwrap().clone();
        serde_json::json!({
            "phase": phase,
            "hotkey": held.lock().unwrap().id(),
            "hotkey_active": voice_on(),
            "message": message,
            "level": *level.lock().unwrap(),
            "settings": crate::settings::path(),
        })
    };
    let cancel: Box<dyn Fn() + Send> = Box::new(move || cancelled.store(true, Ordering::SeqCst));
    let record = Arc::new(move |on| {
        asked.store(on, Ordering::SeqCst);
        ended.store(!on, Ordering::SeqCst);
    });
    Ok(Hearing { status: Box::new(status), cancel: Mutex::new(cancel), record })
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn handle(stream: UnixStream, hearing: &Hearing, inbox: &Inbox) {
    let mut out = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut first = String::new();
    if BufReader::new(stream).read_line(&mut first).is_err() {
        return;
    }
    let req: serde_json::Value = serde_json::from_str(first.trim()).unwrap_or_default();
    let reply = match req.get("cmd").and_then(|v| v.as_str()).unwrap_or("") {
        "status" => {
            let mut v = serde_json::json!({"type": "status", "running": true, "pending": inbox.pending(), "calls_off": inbox.calls_off(), "build": build(), "voice": voice_on()});
            if let (Some(o), serde_json::Value::Object(extra)) = (v.as_object_mut(), (hearing.status)()) {
                o.extend(extra);
            }
            v
        }
        "listen" => {
            let secs = req.get("timeout_s").and_then(|v| v.as_u64()).unwrap_or(DEFAULT_LISTEN_S);
            match inbox.take(Duration::from_secs(secs)) {
                Some(h) => {
                    let v = serde_json::json!({"type": "heard", "n": h.n, "text": h.text, "age_ms": h.at.elapsed().as_millis() as u64, "by_program": h.program});
                    // a listener killed while waiting (a tool call timed out) must not swallow the phrase
                    if out.write_all(line(&v).as_bytes()).and_then(|_| out.flush()).is_err() {
                        inbox.put_back(h);
                    }
                    return;
                }
                None => serde_json::json!({"type": "timeout", "waited_s": secs}),
            }
        }
        "say" => match req.get("text").and_then(|t| t.as_str()).map(str::trim).filter(|t| !t.is_empty()) {
            Some(t) => {
                inbox.push(Heard { n: 0, text: t.into(), at: Instant::now(), program: true });
                serde_json::json!({"type": "ok"})
            }
            None => serde_json::json!({"type": "error", "message": "nothing to do: the text is empty"}),
        },
        "record" => {
            (hearing.record)(req.get("on").and_then(|v| v.as_bool()).unwrap_or(true));
            serde_json::json!({"type": "ok"})
        }
        "shutdown" => {
            let _ = out.write_all(line(&serde_json::json!({"type": "ok"})).as_bytes());
            let _ = out.flush();
            (hearing.cancel.lock().unwrap())();
            let _ = std::fs::remove_file(socket_path());
            #[cfg(target_os = "windows")]
            crate::overlay::tray::remove();
            // not process::exit: whisper.cpp's Metal device asserts in C++ destructors
            crate::ipc::exit_now(0);
        }
        other => serde_json::json!({"type": "error", "message": format!("Unknown request «{}».", other)}),
    };
    let _ = out.write_all(line(&reply).as_bytes());
}

// ---------------------------------------------------------------- clients

/// Starts the ear without the key and the microphone's watch, for typed commands only: the
/// face at hand belongs to it (`overlay/pet.rs`).
pub fn start_for_typing() -> Result<(), String> {
    if status().is_none() {
        spawn_background(&["ear", "serve", NO_VOICE], &socket_path(), &log_path())?;
    }
    Ok(())
}

/// Carries out a typed command as if it was said, or answers with it what Figaro asks now.
/// Starts what is needed: the ear, without the key if the voice was turned down, and the
/// pilot. `before` runs when everything is up, right before the words are handed over.
pub fn say(text: &str, before: impl FnOnce()) -> Result<(), String> {
    // only on a Mac the first set-up asks about the voice
    let voice = !cfg!(target_os = "macos") || crate::setup::Setup::load().voice;
    if !voice {
        start_for_typing()?;
    } else if status().is_none() {
        spawn_background(&["ear", "serve"], &socket_path(), &log_path())?;
    }
    crate::pilot::start()?;
    before();
    let v = reply(request(&serde_json::json!({"cmd": "say", "text": text}), false)?);
    match v["type"].as_str() {
        Some("ok") => Ok(()),
        _ => Err(v["message"].as_str().unwrap_or("the ear did not take it").into()),
    }
}

fn request(req: &serde_json::Value, autostart: bool) -> Result<UnixStream, String> {
    let mut s = match UnixStream::connect(socket_path()) {
        Ok(s) => s,
        Err(_) if autostart => spawn_background(&["ear", "serve"], &socket_path(), &log_path())?,
        Err(_) => return Err("not running".into()),
    };
    s.write_all(line(req).as_bytes()).map_err(|e| e.to_string())?;
    Ok(s)
}

fn reply(s: UnixStream) -> serde_json::Value {
    let mut l = String::new();
    let _ = BufReader::new(s).read_line(&mut l);
    if l.trim().is_empty() {
        return serde_json::json!({"type": "error", "message": "the ear was shut down before it answered"});
    }
    serde_json::from_str(l.trim()).unwrap_or_default()
}

/// The next spoken command, waiting up to `timeout`; starts the ear if needed.
/// `Ok(None)` — nothing was said in time; otherwise the text and how long ago it was said.
/// The next command: its words, how long ago, and whether a program sent it over the socket.
pub(crate) fn next_heard(timeout: Duration) -> Result<Option<(String, Duration, bool)>, String> {
    let s = request(&serde_json::json!({"cmd": "listen", "timeout_s": timeout.as_secs().max(1)}), true)?;
    let v = reply(s);
    match v.get("type").and_then(|t| t.as_str()) {
        Some("heard") => {
            let age = Duration::from_millis(v.get("age_ms").and_then(|a| a.as_u64()).unwrap_or(0));
            let program = v["by_program"].as_bool().unwrap_or(false);
            Ok(v.get("text").and_then(|t| t.as_str()).map(|t| (t.to_string(), age, program)))
        }
        Some("timeout") => Ok(None),
        _ => Err(format!("The ear answered: {}", v)),
    }
}

/// `figaro engine listen [--timeout S]`: the next spoken command as one JSON
/// line `{"type":"heard","n":…,"text":"…","age_ms":…}`; exit 1 on timeout.
pub fn listen(args: &[String]) -> i32 {
    let secs = args
        .iter()
        .position(|a| a == "--timeout")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_LISTEN_S);
    match request(&serde_json::json!({"cmd": "listen", "timeout_s": secs}), true) {
        Ok(s) => {
            let v = reply(s);
            println!("{}", v);
            if v.get("type").and_then(|t| t.as_str()) == Some("heard") {
                0
            } else {
                1
            }
        }
        Err(e) => {
            eprintln!("{}", e);
            2
        }
    }
}

const USAGE: &str = "\
figaro ear <command>

  start      start the ear in the background (hold the dictation key, speak,
             let go: the words wait for `figaro engine listen`)
  say TEXT   a typed command, or an answer to what Figaro asks now
  status     is it running, the key, the microphone, commands waiting
  shutdown   stop listening for the key
  serve      run it in the foreground (normally started on demand)

Settings: dictation.json in the ear's folder (see `status`).";

/// Everything after `ear` on the command line. Returns the exit code.
pub fn client(args: &[String]) -> i32 {
    match args.first().map(|s| s.as_str()).unwrap_or("") {
        "start" => match request(&serde_json::json!({"cmd": "status"}), true) {
            Ok(s) => {
                println!("{}", reply(s));
                0
            }
            Err(e) => {
                eprintln!("{}", e);
                2
            }
        },
        "say" => match say(&args[1..].join(" "), || {}) {
            Ok(()) => {
                println!("{}", serde_json::json!({"type": "ok"}));
                0
            }
            Err(e) => {
                eprintln!("{}", e);
                2
            }
        },
        "status" => match request(&serde_json::json!({"cmd": "status"}), false) {
            Ok(s) => {
                println!("{}", reply(s));
                0
            }
            Err(_) => {
                println!("{}", serde_json::json!({"type": "status", "running": false, "socket": socket_path()}));
                1
            }
        },
        "shutdown" => match request(&serde_json::json!({"cmd": "shutdown"}), false) {
            Ok(s) => {
                println!("{}", reply(s));
                0
            }
            Err(_) => {
                println!("{}", serde_json::json!({"type": "ok", "running": false}));
                0
            }
        },
        "" | "help" | "--help" | "-h" => {
            println!("{}", USAGE);
            0
        }
        other => {
            eprintln!("Unknown command «{}».\n\n{}", other, USAGE);
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spoken_command_is_taken_once_and_in_order() {
        let inbox = Inbox::default();
        inbox.push(Heard { n: 1, text: "open Notes".into(), at: Instant::now(), program: false });
        inbox.push(Heard { n: 2, text: "write hello".into(), at: Instant::now(), program: false });
        assert_eq!(inbox.pending(), 2);
        assert!(!inbox.praised());
        inbox.push(Heard { n: 3, text: "Well done, Figaro!".into(), at: Instant::now(), program: false });
        assert!(inbox.praised() && inbox.pending() == 2 && inbox.caught() == 3, "a kind word is no command");
        inbox.push(Heard { n: 4, text: "Thanks, now close it".into(), at: Instant::now(), program: false });
        assert_eq!(inbox.pending(), 3, "but what comes with it is");
        assert_eq!(inbox.take(Duration::ZERO).map(|h| h.n), Some(1));
        assert_eq!(inbox.take(Duration::ZERO).map(|h| h.n), Some(2));
        assert_eq!(inbox.take(Duration::ZERO).map(|h| h.n), Some(4));
        assert!(inbox.take(Duration::from_millis(10)).is_none());
    }

    #[test]
    fn a_command_put_back_comes_first() {
        let inbox = Inbox::default();
        inbox.push(Heard { n: 1, text: "first".into(), at: Instant::now(), program: false });
        inbox.push(Heard { n: 2, text: "second".into(), at: Instant::now(), program: false });
        let h = inbox.take(Duration::ZERO).unwrap();
        inbox.put_back(h);
        assert_eq!(inbox.take(Duration::ZERO).map(|h| h.n), Some(1));
    }

    #[test]
    fn a_stop_is_told_of_and_stays_in_the_queue() {
        let inbox = Inbox::default();
        inbox.push(Heard { n: 1, text: "better in Notes".into(), at: Instant::now(), program: false });
        assert!(!inbox.calls_off());
        inbox.push(Heard { n: 2, text: "Stop!".into(), at: Instant::now(), program: false });
        assert!(inbox.calls_off());
        assert_eq!(inbox.pending(), 2);
    }

    #[test]
    fn an_old_command_is_dropped() {
        let inbox = Inbox::default();
        if let Some(old) = Instant::now().checked_sub(HEARD_TTL + Duration::from_secs(1)) {
            inbox.push(Heard { n: 1, text: "old".into(), at: old, program: false });
            assert_eq!(inbox.pending(), 0);
            assert!(inbox.take(Duration::ZERO).is_none());
        }
    }

    /// `figaro ear say` (any program can run it) gives a command, but it is marked, so the
    /// pilot never takes it as the person's "yes" to a confirmation.
    #[cfg(unix)]
    #[test]
    fn words_sent_over_the_socket_are_marked_as_a_program_s() {
        use std::io::{Read, Write};
        let hearing = Hearing {
            status: Box::new(|| serde_json::json!({})),
            cancel: Mutex::new(Box::new(|| {})),
            #[cfg(target_os = "macos")]
            watch: Arc::new(dictation::Status::default),
            record: Arc::new(|_| {}),
        };
        let inbox = Inbox::default();
        let ask = |req: serde_json::Value| {
            let (mut mine, theirs) = UnixStream::pair().unwrap();
            mine.write_all(format!("{}\n", req).as_bytes()).unwrap();
            handle(theirs, &hearing, &inbox);
            let mut reply = String::new();
            mine.read_to_string(&mut reply).unwrap();
            serde_json::from_str::<serde_json::Value>(reply.trim()).unwrap()
        };
        assert_eq!(ask(serde_json::json!({"cmd": "say", "text": "yes"}))["type"], "ok");
        let heard = ask(serde_json::json!({"cmd": "listen", "timeout_s": 1}));
        assert_eq!((heard["text"].as_str(), heard["by_program"].as_bool()), (Some("yes"), Some(true)));
        inbox.push(Heard { n: 1, text: "yes".into(), at: Instant::now(), program: false });
        assert_eq!(ask(serde_json::json!({"cmd": "listen", "timeout_s": 1}))["by_program"], false, "said aloud");
    }

    #[test]
    fn a_waiting_listener_gets_the_next_command() {
        let inbox = Arc::new(Inbox::default());
        let i = inbox.clone();
        let t = std::thread::spawn(move || i.take(Duration::from_secs(5)).map(|h| h.text));
        std::thread::sleep(Duration::from_millis(50));
        inbox.push(Heard { n: 7, text: "search in Safari".into(), at: Instant::now(), program: false });
        assert_eq!(t.join().unwrap().as_deref(), Some("search in Safari"));
    }
}
