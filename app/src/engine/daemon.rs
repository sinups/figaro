//! `figaro engine …`: the engine as a background process and a thin CLI.
//!
//! The engine keeps state between calls: the frame history (a `frame_id` from
//! `observe` must still exist at `run`), learned noise masks, held keys, our own
//! changed regions, the repeat guard and the event tap. So it lives in one
//! background process (`engine serve`) on a unix socket, and every other command
//! is a short client that talks to it.
//!
//! Socket protocol, one JSON object per line. The client's first line is the
//! request: `{"cmd":"observe"|"zoom"|"run"|"status"|"stop"|"shutdown"|"watch"}`
//! (`zoom` with `"area":[x0,y0,x1,y1]`). For `run` the
//! next lines are engine events (protocol.rs), then `{"cmd":"end"}`; the client
//! keeps the connection open, the server answers with engine events and closes
//! when the run is done. A connection lost before that means the caller is gone
//! (Ctrl-C, a killed agent): the run is stopped.
//!
//! `watch` is for the window: the server answers with `status`, then copies every
//! engine event to it, plus `request` / `request_done` around each observe and
//! run and `queued` for each step a client sends. Watching does not keep the
//! engine from its idle exit.

use super::guard::{Guard, Input, Why};
use super::protocol::{Inbound, Outbound, Words};
use std::io::{BufRead, BufReader, Write};
use crate::ipc::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};


pub(crate) use crate::datadir::dir as support_dir;

pub fn socket_path() -> PathBuf {
    std::env::var_os("FIGARO_ENGINE_SOCK").map(PathBuf::from).unwrap_or_else(|| match window() {
        Some(id) => support_dir().join(format!("engine-window-{}.sock", id)),
        None => support_dir().join("engine.sock"),
    })
}

/// The one window this engine works in, in the background (`FIGARO_ENGINE_WINDOW`), on macOS.
pub fn window() -> Option<u32> {
    std::env::var("FIGARO_ENGINE_WINDOW").ok().and_then(|v| v.trim().parse().ok()).filter(|_| cfg!(target_os = "macos"))
}

fn out_dir() -> PathBuf {
    support_dir().join("engine")
}

fn log_path() -> PathBuf {
    support_dir().join("engine-serve.log")
}

/// A serve log past this is cut to its newest half before the next start.
const LOG_MOST: u64 = 4 << 20;

fn now_s() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub(crate) fn line(v: &serde_json::Value) -> String {
    let mut s = v.to_string();
    s.push('\n');
    s
}

// ---------------------------------------------------------------- server

/// Lines for every `watch` connection; a watcher that is gone is dropped.
#[derive(Clone, Default)]
struct Watchers(Arc<Mutex<Vec<Sender<String>>>>);

impl Watchers {
    fn send(&self, v: &serde_json::Value) {
        let mut w = self.0.lock().unwrap();
        if w.is_empty() {
            return;
        }
        let l = line(v);
        w.retain(|tx| tx.send(l.clone()).is_ok());
    }
}

struct Ctx {
    tx: Mutex<Sender<Inbound>>,
    /// Where engine events go while a client runs something.
    subscriber: Arc<Mutex<Option<Sender<Outbound>>>>,
    /// Windows that show what the engine does.
    watchers: Watchers,
    /// One observe or run at a time: the engine executes strictly in order.
    busy: Mutex<()>,
    stop: Arc<AtomicBool>,
    hub: Arc<super::frames::FrameHub>,
    /// The frame a client was last shown: a drawing that names none is meant for it.
    looked: Mutex<Option<Arc<super::frames::FrameMeta>>>,
    /// The fields and buttons of that frame, in its pixels.
    fields: Mutex<Vec<[f64; 4]>>,
    next_token: AtomicU64,
    last_activity: AtomicU64,
    started: Instant,
    out_dir: PathBuf,
    watch: bool,
    dry_run: bool,
    idle_exit_min: u64,
    /// The engine's `show_ms`, set before every run from the settings.
    show_ms: Arc<AtomicU64>,
    /// The agent's cursor has a window in this process.
    overlay: bool,
    /// Who is in control, and whether the person said stop.
    guard: Mutex<Guard>,
    /// The person speaks to the task: see `speech`.
    speech: Arc<super::speech::Speech>,
    /// Open `task` connections: they hear of a stop at once.
    tasks: Mutex<Vec<(u64, UnixStream)>>,
}

impl Ctx {
    /// Ends whatever the agent does. False when it was doing nothing.
    fn halt(&self, why: Why) -> bool {
        let mut g = self.guard.lock().unwrap();
        g.stop(why, Instant::now()) && {
            self.halted(why);
            true
        }
    }

    /// The guard has just stopped the work (its lock is held): cut the step short,
    /// let go of the keys, tell everybody.
    fn halted(&self, why: Why) {
        self.stop.store(true, Ordering::SeqCst);
        // after the step under way, if there is one
        let _ = self.tx.lock().unwrap().send(Inbound::Release);
        let ev = stopped_line(why);
        for (_, s) in self.tasks.lock().unwrap().iter_mut() {
            let _ = s.write_all(line(&ev).as_bytes());
        }
        self.watchers.send(&ev);
        let by = ev["by"].as_str().map(|b| format!(" ({})", b)).unwrap_or_default();
        eprintln!("stopped by the person: {}{}", why.name(), by);
    }

    fn touch(&self) {
        self.last_activity.store(now_s(), Ordering::Relaxed);
        LAST_TOUCH.store(now_s(), Ordering::Relaxed);
    }

    fn status(&self) -> serde_json::Value {
        let p = crate::desktop::permissions();
        let latest = self.hub.latest();
        let now = self.hub.clock().now_us();
        serde_json::json!({
            "type": "status",
            "running": true,
            "pid": std::process::id(),
            "uptime_s": self.started.elapsed().as_secs(),
            "busy": self.busy.try_lock().is_err(),
            "tasks": self.tasks.lock().unwrap().len(),
            "frame_id": latest.as_ref().map(|f| f.meta.id),
            "frame_age_ms": latest.as_ref().map(|f| now.saturating_sub(f.meta.captured_us) / 1000),
            "permissions": {"accessibility": p.accessibility, "screen": p.screen},
            "input_watch": self.watch,
            "dry_run": self.dry_run,
            "socket": socket_path(),
            "out_dir": self.out_dir,
            "idle_exit_min": self.idle_exit_min,
            "settings": super::prefs::path(),
        })
    }
}

/// Run the engine in the background until `shutdown` or the idle timeout.
pub fn serve(args: &[String]) -> i32 {
    let prefs = super::prefs::EnginePrefs::load();
    let dry_run = prefs.dry_run || args.iter().any(|a| a == "--dry-run");
    let idle_exit_min = args
        .iter()
        .position(|a| a == "--idle-min")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(prefs.idle_min);
    let path = socket_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if UnixStream::connect(&path).is_ok() {
        eprintln!("The engine is already running ({}).", path.display());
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
    // only this user may talk to the engine: it moves the mouse and types
    crate::ipc::owner_only(&path);
    let _ = std::fs::write(pid_path(), std::process::id().to_string());
    let subscriber: Arc<Mutex<Option<Sender<Outbound>>>> = Arc::new(Mutex::new(None));
    let sink_sub = subscriber.clone();
    let watchers = Watchers::default();
    // the agent's cursor follows the same events as a watching window
    let activity = Arc::new(Mutex::new(crate::activity::Activity::default()));
    {
        activity.lock().unwrap().connected(true);
        let (atx, arx) = mpsc::channel::<String>();
        watchers.0.lock().unwrap().push(atx);
        let act = activity.clone();
        std::thread::spawn(move || {
            for l in arx.iter() {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) {
                    let mut a = act.lock().unwrap();
                    let before = a.phase;
                    a.apply(&v);
                    if a.phase != before {
                        match lang::with(false, || a.problem()).filter(|_| a.phase == crate::activity::Phase::Error) {
                            Some(why) => eprintln!("cursor: Error: {}", why),
                            None => eprintln!("cursor: {:?}", a.phase),
                        }
                    }
                }
            }
        });
    }
    let sink_w = watchers.clone();
    let sink = Box::new(move |o: &Outbound| {
        if !matches!(o, Outbound::Synced { .. }) {
            if let Ok(v) = serde_json::to_value(o) {
                sink_w.send(&v);
            }
        }
        if let Some(tx) = sink_sub.lock().unwrap().as_ref() {
            let _ = tx.send(o.clone());
        }
    });
    let stop = Arc::new(AtomicBool::new(false));
    let out = out_dir();
    let started = match window() {
        #[cfg(target_os = "macos")]
        Some(id) => super::background::window_engine_with_stop(id, Some(out.clone()), dry_run, sink, stop.clone()),
        _ => super::real_engine_with_stop(Some(out.clone()), dry_run, sink, stop.clone()),
    };
    let (mut eng, hub) = match started {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}", e);
            let _ = std::fs::remove_file(&path);
            forget_pid();
            return 2;
        }
    };
    // the first reading after a long rest may take the system half a minute to load its model:
    // start it now, on the frame already here
    #[cfg(target_os = "macos")]
    if let Some(f) = hub.latest() {
        std::thread::spawn(move || super::macos::picture_places((*f.rgb).clone()));
    }
    let watch = crate::desktop::watch::active();
    eng.cfg.log_steps = true;
    let (show_ms, speech) = (eng.show_ms(), eng.speech());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || eng.run(rx));
    let ctx = Arc::new(Ctx {
        tx: Mutex::new(tx),
        subscriber,
        watchers,
        busy: Mutex::new(()),
        looked: Mutex::default(),
        fields: Mutex::default(),
        stop,
        hub,
        next_token: AtomicU64::new(1),
        last_activity: AtomicU64::new(now_s()),
        started: Instant::now(),
        out_dir: out,
        watch,
        dry_run,
        idle_exit_min,
        show_ms,
        overlay: prefs.overlay,
        speech,
        guard: Mutex::new(Guard::default()),
        tasks: Mutex::new(Vec::new()),
    });
    // in one window in the background the person works in others: only Esc stops it
    watch_person(ctx.clone(), prefs.pause_on_user_input && !dry_run && window().is_none());
    eprintln!("Engine listening on {} (pid {}, idle exit {} min).", path.display(), std::process::id(), idle_exit_min);
    // idle timeout: the background capture keeps the screen-recording indicator on
    if idle_exit_min > 0 {
        let c = ctx.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(15));
            let idle = now_s().saturating_sub(c.last_activity.load(Ordering::Relaxed));
            // a drawing the person looks at would go with the engine
            if idle >= c.idle_exit_min * 60 && !crate::overlay::ink::sheet().shown() && c.busy.try_lock().is_ok() {
                eprintln!("Idle for {} min, exiting.", c.idle_exit_min);
                shutdown(&c);
            }
        });
    }
    #[cfg(target_os = "macos")]
    let stop_button = {
        let c = ctx.clone();
        move || {
            c.halt(Why::Button);
        }
    };
    #[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(unused_variables))]
    let accept = std::thread::spawn(move || {
        for conn in listener.incoming() {
            match conn {
                Ok(s) => {
                    let c = ctx.clone();
                    std::thread::spawn(move || handle(s, c));
                }
                Err(e) => eprintln!("accept: {}", e),
            }
        }
    });
    // AppKit wants the main thread: the overlay takes it, the socket works on another
    // (it also says in the menu bar how to stop, when there is no ear to say it)
    #[cfg(target_os = "macos")]
    {
        let apart = prefs.overlay && crate::overlay::mac::start_cursor();
        crate::overlay::mac::run(activity, prefs.overlay, apart, stop_button);
    }
    #[cfg(target_os = "windows")]
    crate::overlay::win::run(activity, prefs.overlay);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = accept.join();
        0
    }
}

/// Looks for the person's Esc, clicks and keys while the agent is in control.
fn watch_person(ctx: Arc<Ctx>, touch_too: bool) {
    use crate::desktop::{self, watch};
    std::thread::spawn(move || {
        let mut last = Instant::now();
        let mut esc_was = false;
        loop {
            std::thread::sleep(Duration::from_millis(15));
            let since = std::mem::replace(&mut last, Instant::now());
            let tap = watch::active();
            let down = !tap && desktop::key_down_now(crate::keys::ESCAPE);
            let esc = if tap { watch::escape_since(since) } else { down && !esc_was && !watch::own_escape_recent() };
            esc_was = down;
            let touched = tap && matches!(watch::foreign_since(since), Some(watch::Kind::Click | watch::Kind::Keyboard));
            let mut g = ctx.guard.lock().unwrap();
            if esc && g.esc_is_free(Instant::now()) {
                crate::overlay::ink::wipe_seen();
            }
            if let Some(why) = g.poll(Input { esc, touched }, touch_too, Instant::now()) {
                ctx.halted(why);
            }
        }
    });
}

/// Release whatever is held, then exit.
fn shutdown(ctx: &Arc<Ctx>) -> ! {
    if let Ok(_guard) = ctx.busy.try_lock() {
        let token = ctx.next_token.fetch_add(1, Ordering::Relaxed);
        let (otx, orx) = mpsc::channel();
        *ctx.subscriber.lock().unwrap() = Some(otx);
        let tx = ctx.tx.lock().unwrap().clone();
        let _ = tx.send(Inbound::Start { scenario: "shutdown".into(), ignore: vec![] });
        let _ = tx.send(Inbound::Ready(super::protocol::StepSpec {
            step: 1,
            frame_id: None,
            cmd: Some("release".into()),
            target: None,
            expect: vec![],
            wait_for: vec![],
            until: None,
            still_ms: None,
            timeout_ms: None,
            barrier: Some(false),
            allow_no_effect: true,
            element: None,
            pointer: false,
        }));
        let _ = tx.send(Inbound::Sync { token });
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match orx.recv_timeout(Duration::from_millis(100)) {
                Ok(Outbound::Synced { token: t }) if t == token => break,
                _ => {}
            }
        }
    } else {
        ctx.stop.store(true, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(300));
    }
    ctx.hub.shutdown();
    let _ = std::fs::remove_file(socket_path());
    forget_pid();
    crate::ipc::exit_now(0)
}

/// The last line of an answer to `observe`, `zoom` and `run`. A client stops reading at
/// it: on Windows it sometimes never hears that the connection was closed, and would
/// wait for the rest of a finished answer.
const ANSWER_END: &str = "end";

/// Is this line the end of the answer?
pub(crate) fn is_end(v: &serde_json::Value) -> bool {
    v["type"] == ANSWER_END
}

fn handle(stream: UnixStream, ctx: Arc<Ctx>) {
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut out = stream;
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    let req: serde_json::Value = serde_json::from_str(first.trim()).unwrap_or_default();
    let cmd = req.get("cmd").and_then(|v| v.as_str()).unwrap_or("").to_string();
    // asking how the engine is, or watching it, does not keep it from its idle exit
    if cmd != "status" && cmd != "watch" {
        ctx.touch();
    }
    match cmd.as_str() {
        "status" => {
            let _ = out.write_all(line(&ctx.status()).as_bytes());
        }
        "stop" => {
            // interrupts the action under way; the failure path skips the rest and releases holds
            let why = if req.get("why").and_then(|w| w.as_str()) == Some("button") { Why::Button } else { Why::Command };
            let stopped = ctx.halt(why);
            ctx.stop.store(true, Ordering::SeqCst);
            let _ = out.write_all(line(&serde_json::json!({"type":"ok","stopped": stopped})).as_bytes());
        }
        "resume" => {
            ctx.guard.lock().unwrap().resume();
            let _ = out.write_all(line(&serde_json::json!({"type":"ok"})).as_bytes());
        }
        "watch" => {
            let (wtx, wrx) = mpsc::channel::<String>();
            let _ = wtx.send(line(&ctx.status()));
            {
                // under the lock a task is announced with: each one is heard of exactly once
                let tasks = ctx.tasks.lock().unwrap();
                for _ in tasks.iter() {
                    let _ = wtx.send(line(&serde_json::json!({"type":"task","on":true})));
                }
                ctx.watchers.0.lock().unwrap().push(wtx);
            }
            // ends when the window goes: the next write fails and the sender is dropped
            for l in wrx.iter() {
                if out.write_all(l.as_bytes()).is_err() {
                    break;
                }
            }
        }
        // the ear's: the person speaks. Until the connection closes, a line at each change
        "speech" => {
            for l in reader.lines().map_while(Result::ok) {
                let v = serde_json::from_str::<serde_json::Value>(&l).unwrap_or_default();
                let look = v["look"].as_str().unwrap_or("");
                ctx.speech.now(matches!(look, "listening" | "recognizing"), v["waits"] == true);
                ctx.watchers.send(&serde_json::json!({"type":"speech","look":look,"level":v["level"]}));
            }
            ctx.speech.now(false, false);
            ctx.watchers.send(&serde_json::json!({"type":"speech","look":""}));
        }
        // a whole task (the pilot's): in control until the connection closes, also
        // between runs, while the model thinks
        "task" => {
            let id = ctx.next_token.fetch_add(1, Ordering::Relaxed);
            // the click, the Return or the paste that sent the task, and the release that
            // follows, are not the person taking over; Esc still stops it
            crate::desktop::watch::settle(SENT_GRACE);
            {
                let mut g = ctx.guard.lock().unwrap();
                g.begin_task();
                match out.try_clone() {
                    Ok(s) => {
                        let mut tasks = ctx.tasks.lock().unwrap();
                        tasks.push((id, s));
                        ctx.watchers.send(&serde_json::json!({"type":"task","on":true}));
                    }
                    Err(_) => return g.end_task(),
                }
            }
            let hears = req.get("hears").and_then(|h| h.as_bool()) == Some(true);
            if hears {
                ctx.speech.begin_task();
            }
            let _ = out.write_all(line(&serde_json::json!({"type":"task","on":true})).as_bytes());
            let mut well = false;
            for l in reader.lines().map_while(Result::ok) {
                // a question to the person: their mouse and keys are theirs for now
                let v = serde_json::from_str::<serde_json::Value>(&l).unwrap_or_default();
                match v.get("hands").and_then(|h| h.as_str()) {
                    Some("free") => {
                        let mut g = ctx.guard.lock().unwrap();
                        g.hands_free(true);
                        drop(g);
                        // the agent's cursor waits on what the question is about
                        ctx.watchers.send(&serde_json::json!({"type":"asking","on":true,"frame":v.get("frame")}));
                    }
                    Some("watch") => {
                        // the click or the key that answered, or a second press of it, must not stop the task
                        crate::desktop::watch::settle(Duration::from_millis(1500));
                        ctx.guard.lock().unwrap().hands_free(false);
                        ctx.watchers.send(&serde_json::json!({"type":"asking","on":false}));
                    }
                    // not its turn yet: the person is in the program it works in
                    Some("waits") => ctx.watchers.send(&serde_json::json!({"type":"leaving","app":v.get("app")})),
                    // work without the mouse and the keys: only to be shown, nobody waits for it
                    Some("does") => ctx.watchers.send(&serde_json::json!({"type":"does","act":v.get("act"),"text":v.get("text")})),
                    // the task is over; its connection may not say so on Windows
                    Some("off") => {
                        well = v["well"] == true;
                        break;
                    }
                    _ => {}
                }
                ctx.touch();
            }
            if hears {
                ctx.speech.end_task();
            }
            {
                let mut tasks = ctx.tasks.lock().unwrap();
                tasks.retain(|(i, _)| *i != id);
                ctx.watchers.send(&serde_json::json!({"type":"task","on":false,"well":well}));
            }
            ctx.guard.lock().unwrap().end_task();
            let _ = ctx.tx.lock().unwrap().send(Inbound::Release);
            ctx.touch();
        }
        "shutdown" => {
            ctx.watchers.send(&serde_json::json!({"type":"shutdown"}));
            let _ = out.write_all(line(&serde_json::json!({"type":"ok"})).as_bytes());
            let _ = out.flush();
            shutdown(&ctx);
        }
        // rings, arrows and words over the screen; nothing under them is touched
        "draw" => {
            let wipes = req["marks"].as_array().is_some_and(|m| m.is_empty());
            let stopped = ctx.guard.lock().unwrap().stopped().filter(|_| !wipes);
            let answer = match stopped {
                Some(why) => serde_json::json!({"type":"stopped","why":why.name(),"message":STOPPED}),
                None => match draw(&req, &ctx) {
                    Ok(changed) => {
                        if !wipes && ctx.guard.lock().unwrap().answered() {
                            ctx.watchers.send(&serde_json::json!({"type":"answered"}));
                        }
                        serde_json::json!({"type":"ok","changed":changed})
                    }
                    Err(why) => serde_json::json!({"type":"error","message":why}),
                },
            };
            let _ = out.write_all(line(&answer).as_bytes());
        }
        "observe" | "zoom" | "run" => {
            let area = req.get("area").and_then(|a| serde_json::from_value::<[f64; 4]>(a.clone()).ok());
            if cmd == "zoom" && area.is_none() {
                let _ = out.write_all(line(&serde_json::json!({"type":"protocol_error","scenario":"","message":"zoom needs an area: [x0,y0,x1,y1]"})).as_bytes());
                return;
            }
            let _guard = match ctx.busy.try_lock() {
                Ok(g) => g,
                Err(_) => {
                    let _ = out.write_all(line(&serde_json::json!({"type":"busy","message":"Another observe or run is in progress."})).as_bytes());
                    return;
                }
            };
            {
                // under the guard's lock: a stop that comes now is not lost
                let mut g = ctx.guard.lock().unwrap();
                if let Err(why) = g.begin(cmd == "run", Instant::now()) {
                    let mut said = stopped_line(why);
                    said["message"] = STOPPED.into();
                    let _ = out.write_all(line(&said).as_bytes());
                    return;
                }
                // a stop from an earlier run (Esc, ⌘⇧., `engine stop`) ends with that run
                ctx.stop.store(false, Ordering::SeqCst);
            }
            if cmd == "run" {
                // the agent goes to work: what was drawn for the person is behind them
                crate::overlay::ink::wipe();
                // the mode is switched in the window while the engine runs
                ctx.show_ms.store(if ctx.overlay { super::prefs::EnginePrefs::load().show_ms() } else { 0 }, Ordering::Relaxed);
            }
            let token = ctx.next_token.fetch_add(1, Ordering::Relaxed);
            ctx.watchers.send(&serde_json::json!({"type":"request","cmd":cmd,"token":token}));
            let done = Arc::new(AtomicBool::new(false));
            let (otx, orx) = mpsc::channel::<Outbound>();
            *ctx.subscriber.lock().unwrap() = Some(otx.clone());
            let tx = ctx.tx.lock().unwrap().clone();
            if cmd != "run" {
                if let Some(name) = req["reveal"].as_str().filter(|_| cmd == "observe") {
                    let _ = tx.send(Inbound::Reveal { name: name.into() });
                }
                if let Some(ms) = req.get("settle_ms").and_then(|m| m.as_u64()).filter(|_| cmd == "observe") {
                    let _ = tx.send(Inbound::Settle { ms, changed: req["changed"] == true });
                }
                let text = req.get("text").and_then(|t| serde_json::from_value(t.clone()).ok()).unwrap_or_default();
                let _ = tx.send(area.map_or(Inbound::Observe { text }, |area| Inbound::Zoom { area }));
                let _ = tx.send(Inbound::Sync { token });
            } else {
                // events from the client until `end`, then the marker
                let errs = otx.clone();
                let watchers = ctx.watchers.clone();
                let (stop, done_r) = (ctx.stop.clone(), done.clone());
                std::thread::spawn(move || {
                    let mut started = false;
                    let mut ended = false;
                    for l in reader.lines().map_while(Result::ok) {
                        if l.trim() == r#"{"cmd":"end"}"# {
                            if !ended {
                                ended = true;
                                let _ = tx.send(Inbound::Sync { token });
                            }
                            continue;
                        }
                        if ended {
                            continue;
                        }
                        match super::parse_script(&l) {
                            Ok(evs) => {
                                for ev in evs {
                                    if !started && !matches!(ev, Inbound::Start { .. }) {
                                        let _ = tx.send(Inbound::Start { scenario: format!("cli-{}", token), ignore: vec![] });
                                    }
                                    started = true;
                                    match &ev {
                                        Inbound::Start { scenario, .. } => {
                                            watchers.send(&serde_json::json!({"type":"queued","start":scenario}));
                                        }
                                        Inbound::Ready(s) => {
                                            watchers.send(&serde_json::json!({"type":"queued","step":s.step,"cmd":s.cmd.as_deref().map(crate::secret::mask),"target":s.target,"expect":s.expect}));
                                        }
                                        _ => {}
                                    }
                                    let _ = tx.send(ev);
                                }
                            }
                            Err(e) => {
                                let _ = errs.send(Outbound::ProtocolError { scenario: String::new(), message: format!("Not an engine event: {}", e) });
                            }
                        }
                    }
                    // connection closed: before the run finished, nobody watches it any more
                    if !done_r.load(Ordering::SeqCst) {
                        stop.store(true, Ordering::SeqCst);
                    }
                    if !ended {
                        let _ = tx.send(Inbound::Sync { token });
                    }
                });
            }
            drop(otx);
            let mut client_gone = false;
            for o in orx.iter() {
                if let Outbound::Synced { token: t } = o {
                    if t == token {
                        done.store(true, Ordering::SeqCst);
                        break;
                    }
                    continue;
                }
                if client_gone {
                    continue;
                }
                if let Outbound::Frame { frame_id, elements, .. } = &o {
                    *ctx.looked.lock().unwrap() = ctx.hub.meta(*frame_id);
                    *ctx.fields.lock().unwrap() = elements.iter().filter(|e| FIELDS.contains(&e.role.as_str())).map(|e| e.box_px).collect();
                }
                if let Ok(s) = serde_json::to_string(&o) {
                    if out.write_all(format!("{}\n", s).as_bytes()).is_err() {
                        // the caller is gone (Ctrl-C): nobody watches the run any more, stop it
                        client_gone = true;
                        ctx.stop.store(true, Ordering::SeqCst);
                    }
                }
            }
            *ctx.subscriber.lock().unwrap() = None;
            ctx.guard.lock().unwrap().end(cmd != "run", Instant::now());
            ctx.watchers.send(&serde_json::json!({"type":"request_done","cmd":cmd,"token":token}));
            if !client_gone {
                let _ = out.write_all(line(&serde_json::json!({"type": ANSWER_END})).as_bytes());
            }
            // close both directions for every copy of the socket: the thread reading the
            // client's events sees the end too
            let _ = out.shutdown(std::net::Shutdown::Both);
            ctx.touch();
        }
        other => {
            let _ = out.write_all(line(&serde_json::json!({"type":"error","message": format!("Unknown request «{}».", other)})).as_bytes());
        }
    }
}

/// The controls no words of a drawing go into: there they would look like the control's own.
const FIELDS: [&str; 6] = ["AXTextField", "AXTextArea", "AXSearchField", "AXComboBox", "AXPopUpButton", "AXButton"];

/// Why the work ended; for the person's input also what it was: a click, a scroll or a key.
fn stopped_line(why: Why) -> serde_json::Value {
    let mut v = serde_json::json!({"type": "stopped", "why": why.name()});
    if why == Why::UserInput {
        v["by"] = crate::desktop::watch::latest().into();
    }
    v
}

const STOPPED: &str = "The person stopped the work. Do not go on unless they ask.";

/// Puts up the marks of a `draw` request, given in the pixels of its frame, in place of the
/// drawing before; none: wipes it, with `seen` only one that is not hidden now. False: there was
/// nothing to wipe.
fn draw(req: &serde_json::Value, ctx: &Ctx) -> Result<bool, String> {
    use crate::overlay::{follow, ink};
    let marks: Vec<ink::Mark> = serde_json::from_value(req["marks"].clone()).map_err(|e| format!("Not a drawing: {}", e))?;
    if marks.is_empty() {
        return Ok(if req["seen"] == true { ink::wipe_seen() } else { ink::wipe() });
    }
    if let Some(m) = marks.iter().find(|m| !m.whole()) {
        return Err(format!("{:?} has not the numbers it needs: a box is [x0,y0,x1,y1], a point [x,y]", m.kind));
    }
    let hub = &ctx.hub;
    let looked = ctx.looked.lock().unwrap().clone();
    let of = looked.as_ref().map(|m| m.id);
    let now = hub.fresh(hub.clock().now_us().saturating_sub(150_000), Duration::from_millis(500))?;
    let seen = match req["frame_id"].as_u64() {
        Some(id) => looked.filter(|m| m.id == id).or_else(|| hub.meta(id)).ok_or("that frame is too old: look again")?,
        None => looked.unwrap_or_else(|| now.meta.clone()),
    };
    let point = |x: f64, y: f64| seen.map.to_points(x, y);
    let marks: Vec<ink::Mark> = marks
        .into_iter()
        .take(ink::MOST)
        .map(|m| {
            let at = m.at.chunks(2).flat_map(|p| { let q = point(p[0], p[1]); [q.0, q.1] }).collect();
            ink::Mark { at, from: m.from.map(|p| point(p[0], p[1]).into()), ..m }
        })
        .collect();
    let shown = seen.display_rect();
    let marks = marks.iter().map(|m| m.within(&shown).ok_or_else(|| format!("{:?} is outside the screenshot", m.kind))).collect::<Result<Vec<_>, _>>()?;
    // the screen may have gone on while the model thought
    if !still_there(&marks, &seen, &now.meta) {
        return Err(MOVED.into());
    }
    let screen = now.meta.display_rect();
    // a large text area is a page to write on, not a field
    let fields = if of == Some(seen.id) { ctx.fields.lock().unwrap().clone() } else { Vec::new() };
    let fields = fields.iter().map(|b| { let (a, z) = (point(b[0], b[1]), point(b[2], b[3])); super::Rect::new(a.0, a.1, z.0, z.1) }).filter(|r| r.height() < 90.0 * ink::unit()).collect();
    let busy = ink::Busy::new(&now.rgb, screen).with_fields(fields);
    let layout = ink::lay(&marks, screen, &busy, ink::unit(), crate::tr!("Esc: wipe it off"));
    if layout.crowded {
        return Err("there is no room for so many words: fewer marks or shorter words".into());
    }
    let number = ink::put_up(layout);
    follow::begin(number, now, hub.clone());
    Ok(true)
}

/// What a `draw` answers when the screen is not the one it was decided on.
pub(crate) const MOVED: &str = "The screen has changed since that frame: look again.";

/// Is what the marks are about still where the frame `was` had it?
fn still_there(marks: &[crate::overlay::ink::Mark], was: &super::frames::FrameMeta, now: &super::frames::FrameMeta) -> bool {
    if was.id == now.id {
        return true;
    }
    if !was.same_display(now) {
        return false;
    }
    marks.iter().filter(|m| m.kind != crate::overlay::ink::Kind::Write).filter_map(|m| m.area()).all(|r| {
        let r = r.inflate(20.0);
        let tiles: Vec<usize> = (0..now.tiles.len()).filter(|i| now.tile_rect(*i).intersects(&r)).collect();
        let changed = tiles.iter().filter(|i| was.tiles.tile_differs(&now.tiles, **i, 24)).count();
        changed * 5 <= tiles.len() * 2
    })
}

// ---------------------------------------------------------------- client

/// After a task begins, this long the person's clicks and keys are taken for the ones
/// that sent it.
const SENT_GRACE: Duration = Duration::from_millis(1000);

const USAGE: &str = "\
figaro engine <command>

  guide                how an agent controls this computer: read this first
  observe              fresh frame: frame_id, AX snapshot, path to the PNG
      --text           also the words on the screen with the point of each: for a
                       model that takes no pictures, or an app that names no controls
  zoom X0,Y0,X1,Y1     that part of the last screenshot, enlarged from the screen
                       itself: for text too small to read there
  run [FILE|-]         run engine events (JSON lines) from FILE or stdin;
                       prints results; exit 0 if every step succeeded
      --all            also print fresh/own events (masks, our regions)
  draw MARKS|clear     draw over the screen, for the person to see: JSON such as
                       [{\"circle\":[X0,Y0,X1,Y1],\"text\":\"Press here\"}], in pixels
                       of the last screenshot; also box, underline, highlight,
                       cross, check, arrow, line [X,Y,X,Y…], write [X,Y];
                       touches nothing; stays until Esc or draw clear
  stop                 end what the agent does now (the person: one Esc, or “Stop”)
  resume               go on after the person stopped it: only when they asked for that
  listen [--timeout S] wait for the next spoken command (hold the dictation
                       key, speak, let go) and print it; starts the ear
                       process if needed; exit 1 on timeout (default 600 s)
  status               is the engine running, permissions, latest frame
  watch                print everything the engine does until it exits
  serve [--dry-run] [--idle-min N]
                       run the engine in the foreground (normally started
                       on demand by the other commands; exits after N idle
                       minutes, default 10, 0 = never)
  shutdown             release held keys and stop the background engine

Exit codes: 0 ok, 1 a step failed / escalation / protocol error,
2 the engine cannot start, 3 busy with another run, 4 the person stopped the
work: do not go on unless they ask.";

fn connect() -> Option<UnixStream> {
    UnixStream::connect(socket_path()).ok()
}

/// Start `engine serve` in the background and wait for its socket.
fn start_server() -> Result<UnixStream, String> {
    spawn_background(&["engine", "serve"], &socket_path(), &log_path())
}

/// Start this program with `args` as a background process of its own and wait
/// until it answers on `socket`. Its stderr goes to `log`.
pub(crate) fn spawn_background(args: &[&str], socket: &std::path::Path, log_file: &std::path::Path) -> Result<UnixStream, String> {
    let exe = crate::identity::app_bundle()
        .map(|a| a.join("Contents/MacOS/figaro"))
        .filter(|p| p.exists())
        .or_else(|| std::env::current_exe().ok())
        .ok_or("Cannot find the figaro executable.")?;
    let _ = std::fs::create_dir_all(support_dir());
    crate::datadir::trim_log(log_file, LOG_MOST);
    let log = std::fs::OpenOptions::new().create(true).append(true).open(log_file).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(log);
    crate::ipc::detach(&mut cmd);
    #[cfg(target_os = "macos")]
    if let Some(by_system) = crate::identity::opened_by_system(&exe, args, log_file) {
        cmd = by_system;
    }
    let mut child = cmd.spawn().map_err(|e| format!("{}: {}", exe.display(), e))?;
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut connected = None;
    while Instant::now() < deadline {
        if let Ok(s) = UnixStream::connect(socket) {
            connected = Some(s);
            break;
        }
        if let Ok(Some(st)) = child.try_wait() {
            if !st.success() {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // waited for when it ends, so it does not stay behind as a zombie
    std::thread::spawn(move || child.wait());
    if let Some(s) = connected {
        return Ok(s);
    }
    let tail = std::fs::read_to_string(log_file)
        .map(|t| t.lines().rev().take(5).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"))
        .unwrap_or_default();
    Err(format!("«{}» did not start. Log {}:\n{}", args.join(" "), log_file.display(), tail))
}

fn pid_path() -> std::path::PathBuf {
    match window() {
        Some(id) => support_dir().join(format!("engine-window-{}.pid", id)),
        None => support_dir().join("engine.pid"),
    }
}

fn pid_in_file() -> Option<u32> {
    std::fs::read_to_string(pid_path()).ok().and_then(|p| p.trim().parse::<u32>().ok())
}

/// The pid file goes with this engine, unless a newer engine has already written its own.
fn forget_pid() {
    if pid_in_file() == Some(std::process::id()) {
        let _ = std::fs::remove_file(pid_path());
    }
}

/// Ends an engine that does not answer, so the next request starts a fresh one. The pid
/// in the file is ended only while it is still a Figaro: it may have been given to
/// another program since that engine ended.
pub(crate) fn kill_silent() {
    if let Some(pid) = pid_in_file().filter(|p| crate::ipc::is_figaro(*p)) {
        crate::ipc::kill(pid);
    }
    std::thread::sleep(Duration::from_millis(300));
    let _ = std::fs::remove_file(socket_path());
    let _ = std::fs::remove_file(pid_path());
}

pub(crate) fn request(cmd: &str, autostart: bool) -> Result<UnixStream, String> {
    send_request(&serde_json::json!({ "cmd": cmd }), autostart)
}

/// When this engine last had a request: the watchdog counts only after a quiet minute.
static LAST_TOUCH: AtomicU64 = AtomicU64::new(0);

/// A request came in during the last minute: a task may be going on in this process.
pub(crate) fn worked_lately() -> bool {
    now_s().saturating_sub(LAST_TOUCH.load(Ordering::Relaxed)) < 60
}

/// Is somebody's task or step under way? No engine: no.
#[cfg(any(target_os = "macos", windows))]
pub(crate) fn busy() -> bool {
    let Ok(s) = request("status", false) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let mut l = String::new();
    let _ = BufReader::new(s).read_line(&mut l);
    let v: serde_json::Value = serde_json::from_str(&l).unwrap_or_default();
    v["busy"] == true || v["tasks"].as_u64().unwrap_or(0) > 0
}

/// A look for an agent in a chat, with the words on the screen when it wants them.
fn request_words(text: Words) -> Result<UnixStream, String> {
    send_request(&serde_json::json!({ "cmd": "observe", "text": text }), true)
}

/// In control of the screen until the connection closes. `hears`: it takes what the person says
/// on its way.
pub(crate) fn request_task(hears: bool) -> Result<UnixStream, String> {
    send_request(&serde_json::json!({ "cmd": "task", "hears": hears }), true)
}

/// A look at the screen once it is still, after `settle` at the latest.
pub(crate) fn request_observe(settle: Duration, changed: bool) -> Result<UnixStream, String> {
    if settle.is_zero() {
        return request("observe", true);
    }
    send_request(&serde_json::json!({ "cmd": "observe", "settle_ms": settle.as_millis() as u64, "changed": changed }), true)
}

/// A look at the screen with the control of this name, one of a frame's `beyond`, in view.
pub(crate) fn request_reveal(name: &str) -> Result<UnixStream, String> {
    send_request(&serde_json::json!({ "cmd": "observe", "reveal": name }), true)
}

/// Draws `marks`, in the pixels of frame `frame_id` or of the latest one, over the screen;
/// an empty list wipes the drawing. False: there was none.
pub(crate) fn request_draw(marks: &[crate::overlay::ink::Mark], frame_id: Option<u64>) -> Result<bool, String> {
    draw_request(&serde_json::json!({ "cmd": "draw", "marks": marks, "frame_id": frame_id }), !marks.is_empty())
}

/// Wipes the drawing if the person sees it now; one hidden with its page is not what they mean.
pub(crate) fn request_wipe_seen() -> Result<bool, String> {
    draw_request(&serde_json::json!({ "cmd": "draw", "marks": [], "seen": true }), false)
}

fn draw_request(req: &serde_json::Value, autostart: bool) -> Result<bool, String> {
    let s = send_request(req, autostart)?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut l = String::new();
    BufReader::new(s).read_line(&mut l).map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&l).unwrap_or_default();
    if v["type"] == "ok" { Ok(v["changed"] == true) } else { Err(v["message"].as_str().unwrap_or("the engine did not answer").into()) }
}

/// A part of the last frame, enlarged: `zoom` or `protocol_error` comes back.
pub(crate) fn request_zoom(area: [f64; 4]) -> Result<UnixStream, String> {
    send_request(&serde_json::json!({ "cmd": "zoom", "area": area }), true)
}

fn send_request(req: &serde_json::Value, autostart: bool) -> Result<UnixStream, String> {
    let mut s = match connect() {
        Some(s) => s,
        None if autostart => start_server()?,
        None => return Err("not running".into()),
    };
    s.write_all(line(req).as_bytes()).map_err(|e| e.to_string())?;
    Ok(s)
}

/// Keeps `act` current with the engine's events, whenever there is an engine.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn follow(act: Arc<Mutex<crate::activity::Activity>>) {
    std::thread::spawn(move || loop {
        if let Ok(s) = request("watch", false) {
            act.lock().unwrap().connected(true);
            for l in BufReader::new(s).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str(&l) {
                    act.lock().unwrap().apply(&v);
                }
            }
            act.lock().unwrap().connected(false);
        }
        std::thread::sleep(Duration::from_millis(300));
    });
}

/// What the ear hears now.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Clone, Copy, Default)]
pub(crate) struct Ear {
    pub listens: bool,
    pub recognizes: bool,
    pub level: f32,
    /// How many phrases it has caught so far.
    pub caught: u64,
    /// Words wait for the pilot.
    pub waits: bool,
    /// The last words were kind ones.
    pub praised: bool,
}

/// What of it the engine is told, and when.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Default)]
struct Teller {
    /// How many phrases there were when the person began to speak.
    before: Option<u64>,
    /// The sound is recognized; the words come a moment later.
    ended: Option<Instant>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl Teller {
    const COMES: Duration = Duration::from_millis(200);

    /// None: there is nothing to tell.
    fn next(&mut self, e: Ear, now: Instant) -> Option<serde_json::Value> {
        let look = if e.listens || e.recognizes {
            self.before.get_or_insert(e.caught);
            self.ended = None;
            if e.listens { "listening" } else { "recognizing" }
        } else if let Some(before) = self.before {
            let over = now.duration_since(*self.ended.get_or_insert(now)) >= Self::COMES;
            if over || e.caught > before {
                *self = Teller::default();
            }
            if e.caught > before {
                if e.praised { "praised" } else { "heard" }
            } else if over {
                "missed"
            } else {
                "recognizing"
            }
        } else if e.waits {
            ""
        } else {
            return None;
        };
        let level = if e.listens { (f64::from(e.level) * 50.0).round() / 50.0 } else { 0.0 };
        Some(serde_json::json!({"look": look, "level": level, "waits": e.waits}))
    }
}

/// Tells the engine, when there is one, that the person speaks: the task under way takes heed.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn tell_speech(ear: impl Fn() -> Ear + Send + 'static) {
    std::thread::spawn(move || {
        let mut teller = Teller::default();
        let mut link: Option<UnixStream> = None;
        let mut told = None;
        let mut tried: Option<Instant> = None;
        loop {
            std::thread::sleep(Duration::from_millis(40));
            let next = teller.next(ear(), Instant::now());
            if next == told {
                continue;
            }
            if link.is_none() && next.is_some() && tried.is_none_or(|t| t.elapsed() > Duration::from_millis(300)) {
                tried = Some(Instant::now());
                link = request("speech", false).ok();
            }
            let Some(s) = &mut link else { continue };
            // the end is said aloud: the other side may not notice a closed connection on Windows
            let v = next.clone().unwrap_or_else(|| serde_json::json!({"look": "", "waits": false}));
            let gone = s.write_all(line(&v).as_bytes()).is_err();
            if gone || next.is_none() {
                link = None;
            }
            told = if gone { None } else { next };
        }
    });
}

/// The person clicked “Esc to stop” in the menu bar.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn press_stop() {
    if let Some(mut s) = connect() {
        let _ = s.write_all(line(&serde_json::json!({"cmd": "stop", "why": "button"})).as_bytes());
        let _ = BufReader::new(s).read_line(&mut String::new());
    }
}

fn print_reply(s: UnixStream) -> i32 {
    let mut code = 0;
    for l in BufReader::new(s).lines().map_while(Result::ok) {
        if serde_json::from_str(&l).is_ok_and(|v| is_end(&v)) {
            break;
        }
        if l.contains("\"type\":\"busy\"") {
            code = 3;
        }
        if l.contains("\"type\":\"stopped\"") && l.contains("\"message\"") {
            code = 4;
        }
        println!("{}", l);
    }
    code
}

/// Everything after `engine` on the command line. Returns the exit code.
pub fn client(args: &[String]) -> i32 {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("");
    match sub {
        "status" => match request("status", false) {
            Ok(s) => print_reply(s),
            Err(_) => {
                println!("{}", serde_json::json!({"type":"status","running":false,"socket":socket_path()}));
                1
            }
        },
        "stop" | "shutdown" | "resume" => match request(sub, false) {
            Ok(s) => print_reply(s),
            Err(_) => {
                println!("{}", serde_json::json!({"type":"ok","running":false}));
                0
            }
        },
        "observe" => match request_words(if args[1..].iter().any(|a| a == "--text") { Words::Yes } else { Words::IfBare }) {
            Ok(s) => {
                let code = print_reply(s);
                if code == 0 {
                    0
                } else {
                    code
                }
            }
            Err(e) => {
                eprintln!("{}", e);
                2
            }
        },
        "zoom" => {
            let numbers: Vec<f64> = args[1..].iter().flat_map(|a| a.split(',')).filter_map(|n| n.trim().parse().ok()).collect();
            let Ok(area) = <[f64; 4]>::try_from(numbers) else {
                eprintln!("Four numbers are needed, in pixels of the screenshot: engine zoom X0,Y0,X1,Y1");
                return 2;
            };
            match request_zoom(area) {
                Ok(s) => print_reply(s),
                Err(e) => {
                    eprintln!("{}", e);
                    2
                }
            }
        }
        "run" => run(&args[1..]),
        "draw" => {
            let given = args.get(1).map(String::as_str).unwrap_or("-");
            let text = if given == "-" { std::io::read_to_string(std::io::stdin()).unwrap_or_default() } else { given.to_string() };
            let marks = match text.trim() {
                "clear" => Ok(Vec::new()),
                t => serde_json::from_str::<Vec<serde_json::Value>>(t).map_err(|e| e.to_string()).and_then(|m| m.iter().map(|m| crate::sketch::mark(m, &serde_json::Value::Null)).collect::<Result<Vec<_>, _>>()),
            };
            match marks.and_then(|m| request_draw(&m, None)) {
                Ok(_) => 0,
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        "listen" => crate::ear::listen(&args[1..]),
        "guide" => {
            println!("{}", crate::chat::guide());
            0
        }
        // the engine starts it for itself (`overlay::mac::start_cursor`)
        #[cfg(target_os = "macos")]
        "cursor" => crate::overlay::mac::cursor_process(),
        "watch" => match request("watch", false) {
            Ok(s) => print_reply(s),
            Err(_) => {
                eprintln!("The engine is not running.");
                1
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

fn run(args: &[String]) -> i32 {
    let all = args.iter().any(|a| a == "--all");
    let input = args.iter().find(|a| !a.starts_with("--")).cloned().unwrap_or_else(|| "-".into());
    let reader: Box<dyn BufRead + Send> = if input == "-" {
        Box::new(BufReader::new(std::io::stdin()))
    } else {
        match std::fs::File::open(&input) {
            Ok(f) => Box::new(BufReader::new(f)),
            Err(e) => {
                eprintln!("{}: {}", input, e);
                return 2;
            }
        }
    };
    let s = match request("run", true) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", e);
            return 2;
        }
    };
    // events go out as they are read (a planner can stream steps), results come back meanwhile
    let mut w = match s.try_clone() {
        Ok(w) => w,
        Err(e) => {
            eprintln!("{}", e);
            return 2;
        }
    };
    std::thread::spawn(move || {
        for l in reader.lines().map_while(Result::ok) {
            if w.write_all(format!("{}\n", l).as_bytes()).is_err() {
                break;
            }
        }
        // end of input; the connection stays open until the run is done
        let _ = w.write_all(b"{\"cmd\":\"end\"}\n");
    });
    let mut code = 0;
    for l in BufReader::new(s).lines().map_while(Result::ok) {
        let v: serde_json::Value = serde_json::from_str(&l).unwrap_or_default();
        if is_end(&v) {
            break;
        }
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match ty {
            "busy" => code = 3,
            "stopped" => code = 4,
            "result" if v.get("status").and_then(|s| s.as_str()) != Some("succeeded") => code = code.max(1),
            "escalate" | "protocol_error" => code = code.max(1),
            _ => {}
        }
        if all || !matches!(ty, "fresh" | "own" | "show") {
            println!("{}", l);
        }
    }
    code
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::runner::{Engine, EngineConfig};
    use super::super::world::{Shared, World, WorldAx, WorldHands, WorldOcr, WorldSource};
    use super::super::{frames::FrameHub, Clock};
    use super::*;

    /// The daemon on the synthetic desktop: the real connections, no real input.
    fn daemon() -> (Arc<Ctx>, Shared) {
        let w = World::new();
        let hub = FrameHub::new(Box::new(WorldSource(w.clone())), Clock::new());
        let subscriber: Arc<Mutex<Option<Sender<Outbound>>>> = Arc::new(Mutex::new(None));
        let sub = subscriber.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let mut eng = Engine::new(
            EngineConfig { stop: stop.clone(), frame_interval_ms: 30, ..Default::default() },
            hub.clone(),
            Box::new(WorldHands(w.clone())),
            Box::new(WorldAx(w.clone())),
            Box::new(WorldOcr(w.clone())),
            Box::new(move |o: &Outbound| {
                if let Some(tx) = sub.lock().unwrap().as_ref() {
                    let _ = tx.send(o.clone());
                }
            }),
        );
        let (show_ms, speech) = (eng.show_ms(), eng.speech());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || eng.run(rx));
        let ctx = Arc::new(Ctx {
            tx: Mutex::new(tx),
            subscriber,
            watchers: Watchers::default(),
            busy: Mutex::new(()),
            looked: Mutex::default(),
            fields: Mutex::default(),
            stop,
            hub,
            next_token: AtomicU64::new(1),
            last_activity: AtomicU64::new(0),
            started: Instant::now(),
            out_dir: std::env::temp_dir(),
            watch: false,
            dry_run: true,
            idle_exit_min: 0,
            show_ms,
            overlay: false,
            speech,
            guard: Mutex::new(Guard::default()),
            tasks: Mutex::new(Vec::new()),
        });
        (ctx, w)
    }

    fn ask(ctx: &Arc<Ctx>, lines: &[&str]) -> BufReader<UnixStream> {
        let (mut mine, theirs) = UnixStream::pair().unwrap();
        mine.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let c = ctx.clone();
        std::thread::spawn(move || handle(theirs, c));
        for l in lines {
            mine.write_all(format!("{}\n", l).as_bytes()).unwrap();
        }
        BufReader::new(mine)
    }

    fn next(r: &mut BufReader<UnixStream>) -> serde_json::Value {
        let mut l = String::new();
        r.read_line(&mut l).unwrap();
        serde_json::from_str(&l).unwrap_or_default()
    }

    const RUN: &str = r#"{"cmd":"run"}"#;
    const END: &str = r#"{"cmd":"end"}"#;
    const HOLD_AND_WAIT: [&str; 2] = [
        r#"{"op":"ready","step":1,"do":"hold shift"}"#,
        r#"{"op":"ready","step":2,"do":"key right","expect":[{"ax":{"window_title":"Never"}}],"timeout_ms":8000}"#,
    ];

    #[test]
    fn a_stop_ends_the_run_the_task_and_every_try_to_go_on() {
        let (ctx, w) = daemon();
        let mut task = ask(&ctx, &[r#"{"cmd":"task"}"#]);
        assert_eq!(next(&mut task)["type"], "task");
        let mut run = ask(&ctx, &[RUN, HOLD_AND_WAIT[0], HOLD_AND_WAIT[1], END]);
        while w.lock().unwrap().held.is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let t = Instant::now();
        assert!(ctx.halt(Why::Esc));
        // the pilot hears of it at once, also when it waits for the model
        let said = next(&mut task);
        assert_eq!((said["type"].as_str(), said["why"].as_str()), (Some("stopped"), Some("esc")));
        let mut all = String::new();
        std::io::Read::read_to_string(&mut run, &mut all).unwrap();
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        assert!(all.contains(r#""code":"stop""#), "{}", all);
        assert!(w.lock().unwrap().held.is_empty());
        // neither the halted task nor anybody else goes on
        for cmd in [RUN, r#"{"cmd":"observe"}"#] {
            assert_eq!(next(&mut ask(&ctx, &[cmd, END]))["type"], "stopped");
        }
        drop(task);
        assert_eq!(next(&mut ask(&ctx, &[r#"{"cmd":"observe"}"#, END]))["type"], "stopped", "the task is over, the stop is not");
        assert_eq!(next(&mut ask(&ctx, &[r#"{"cmd":"draw","marks":[{"kind":"circle","at":[1,2,30,40]}]}"#, END]))["type"], "stopped", "nor does it draw");
        assert_eq!(next(&mut ask(&ctx, &[r#"{"cmd":"draw","marks":[]}"#, END]))["type"], "ok", "wiping is no work");
        // a new task does
        let mut again = ask(&ctx, &[r#"{"cmd":"task"}"#]);
        assert_eq!(next(&mut again)["type"], "task");
        assert_eq!(next(&mut ask(&ctx, &[r#"{"cmd":"observe"}"#]))["type"], "frame");
    }

    /// What the run said, and how long it took.
    fn all_of(mut run: BufReader<UnixStream>) -> (String, Duration) {
        let (t, mut all) = (Instant::now(), String::new());
        std::io::Read::read_to_string(&mut run, &mut all).unwrap();
        (all, t.elapsed())
    }

    #[test]
    fn what_the_person_says_cuts_the_steps_short_for_a_task_that_hears() {
        const PAUSE: &str = r#"{"op":"ready","step":1,"do":"sleep 1500"}"#;
        const AFTER: &str = r#"{"op":"ready","step":2,"do":"key right"}"#;
        for (task, cut) in [(r#"{"cmd":"task","hears":true}"#, true), (r#"{"cmd":"task"}"#, false)] {
            let (ctx, _w) = daemon();
            let mut task = ask(&ctx, &[task]);
            next(&mut task);
            let run = ask(&ctx, &[RUN, PAUSE, AFTER, END]);
            std::thread::sleep(Duration::from_millis(200));
            let mut ear = ask(&ctx, &[r#"{"cmd":"speech"}"#, r#"{"look":"listening","level":0.4,"waits":false}"#]);
            std::thread::sleep(Duration::from_millis(100));
            ear.get_mut().write_all(b"{\"look\":\"heard\",\"waits\":true}\n").unwrap();
            let (all, took) = all_of(run);
            assert_eq!(all.contains("person_spoke"), cut, "{}", all);
            assert_eq!(took < Duration::from_millis(900), cut, "{:?}", took);
            // the words are taken, and it goes on
            ear.get_mut().write_all(b"{\"look\":\"\",\"waits\":false}\n").unwrap();
            std::thread::sleep(Duration::from_millis(50));
            let (all, _) = all_of(ask(&ctx, &[RUN, r#"{"op":"ready","step":1,"do":"sleep 20"}"#, END]));
            assert!(all.contains("succeeded"), "{}", all);
        }
    }

    #[test]
    fn a_step_waits_while_the_person_speaks_and_goes_on_when_nothing_was_said() {
        let (ctx, _w) = daemon();
        let mut task = ask(&ctx, &[r#"{"cmd":"task","hears":true}"#]);
        next(&mut task);
        let ear = ask(&ctx, &[r#"{"cmd":"speech"}"#, r#"{"look":"listening","waits":false}"#]);
        while !ctx.speech.holds() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let run = ask(&ctx, &[RUN, r#"{"op":"ready","step":1,"do":"sleep 20"}"#, END]);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            // the ear is gone in the middle of a word
            ear.get_ref().shutdown(std::net::Shutdown::Both).unwrap();
        });
        let (all, took) = all_of(run);
        assert!(took > Duration::from_millis(350) && all.contains("succeeded"), "{:?} {}", took, all);
    }

    #[test]
    fn the_engine_is_told_whether_the_words_were_caught() {
        let (mut t, now) = (Teller::default(), Instant::now());
        let at = |ms| now + Duration::from_millis(ms);
        let look = |v: Option<serde_json::Value>| v.map(|v| v["look"].as_str().unwrap().to_string());
        let quiet = Ear { caught: 3, ..Ear::default() };
        let (loud, slow) = (Ear { listens: true, level: 0.5, ..quiet }, Ear { recognizes: true, ..quiet });
        assert_eq!(t.next(quiet, now), None);
        assert_eq!(look(t.next(loud, at(40))).as_deref(), Some("listening"));
        assert_eq!(look(t.next(slow, at(80))).as_deref(), Some("recognizing"));
        assert_eq!(look(t.next(quiet, at(120))).as_deref(), Some("recognizing"), "the words come a moment later");
        assert_eq!(look(t.next(Ear { caught: 4, waits: true, ..quiet }, at(160))).as_deref(), Some("heard"));
        let v = t.next(Ear { caught: 4, waits: true, ..quiet }, at(200)).unwrap();
        assert!(v["look"] == "" && v["waits"] == true);
        assert_eq!(t.next(Ear { caught: 4, ..quiet }, at(240)), None);
        t.next(Ear { caught: 4, ..loud }, at(300));
        t.next(Ear { caught: 4, ..quiet }, at(340));
        assert_eq!(look(t.next(Ear { caught: 4, ..quiet }, at(600))).as_deref(), Some("missed"));
        t.next(Ear { caught: 4, ..slow }, at(610));
        assert_eq!(look(t.next(Ear { caught: 5, praised: true, ..quiet }, at(620))).as_deref(), Some("praised"));
        assert_eq!(t.next(Ear { caught: 5, ..quiet }, at(640)), None);
    }

    #[test]
    fn keys_held_between_two_runs_are_let_go() {
        let (ctx, w) = daemon();
        let mut task = ask(&ctx, &[r#"{"cmd":"task"}"#]);
        next(&mut task);
        let mut run = ask(&ctx, &[RUN, HOLD_AND_WAIT[0], END]);
        let mut all = String::new();
        std::io::Read::read_to_string(&mut run, &mut all).unwrap();
        assert_eq!(w.lock().unwrap().held, ["shift"], "a hold lasts into the next run");
        assert!(ctx.halt(Why::UserInput));
        let t = Instant::now();
        while !w.lock().unwrap().held.is_empty() {
            assert!(t.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn who_starts_watching_in_the_middle_hears_of_the_task_once() {
        let (ctx, _w) = daemon();
        let mut task = ask(&ctx, &[r#"{"cmd":"task"}"#]);
        next(&mut task);
        let mut watch = ask(&ctx, &[r#"{"cmd":"watch"}"#]);
        let mut a = crate::activity::Activity::default();
        a.connected(true);
        assert_eq!(next(&mut watch)["type"], "status");
        a.apply(&next(&mut watch));
        assert!(a.in_control());
        task.get_ref().shutdown(std::net::Shutdown::Both).unwrap();
        a.apply(&next(&mut watch));
        assert!(!a.in_control() && a.tasks == 0);
    }

    #[test]
    fn an_answer_and_a_task_say_themselves_that_they_are_over() {
        let (ctx, _w) = daemon();
        for lines in [&[r#"{"cmd":"observe"}"#][..], &[RUN, END]] {
            let mut said = String::new();
            std::io::Read::read_to_string(&mut ask(&ctx, lines), &mut said).unwrap();
            assert!(is_end(&serde_json::from_str(said.lines().last().unwrap()).unwrap()), "{}", said);
        }
        let mut task = ask(&ctx, &[r#"{"cmd":"task"}"#]);
        next(&mut task);
        assert_eq!(ctx.tasks.lock().unwrap().len(), 1);
        task.get_mut().write_all(b"{\"hands\":\"off\"}\n").unwrap();
        let t = Instant::now();
        while !ctx.tasks.lock().unwrap().is_empty() {
            assert!(t.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_stop_with_nothing_going_on_changes_nothing() {
        let (ctx, _w) = daemon();
        assert!(!ctx.halt(Why::Esc));
        assert_eq!(next(&mut ask(&ctx, &[r#"{"cmd":"observe"}"#]))["type"], "frame");
    }
}
