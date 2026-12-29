mod activity;
#[cfg(target_os = "macos")]
mod allow;
mod brain;
mod cli;
mod circles;
mod desktop;
#[cfg(target_os = "macos")]
mod dragout;
mod dsl;
mod ear;
mod engine;
mod compare;
mod datadir;
mod debug;
#[cfg(not(target_os = "windows"))]
mod tabs;
mod usage;
mod watchdog;
mod exec;
mod files;
mod forbidden;
mod ground;
mod identity;
mod ipc;
mod keys;
mod logo;
mod memory;
mod motion;
mod notes;
mod onpath;
#[cfg(target_os = "macos")]
mod ownapp;
mod chat;
mod overlay;
mod permhelper;
mod pilot;
mod recipes;
mod install;
mod report;
mod review;
#[cfg(target_os = "macos")]
mod home;
mod holdkey;
mod instant;
mod launch;
mod licences;
mod secret;
mod settings;
mod sketch;
mod setup;
mod update;
mod voice;
mod win;

pub(crate) use lang::{tr, trf};
use std::path::PathBuf;

const USAGE: &str = "\
Figaro: does what you ask on this computer's screen, by voice, by text or from a program.

  figaro                        the window and the menu bar icon
  figaro pilot --task \"…\"       carry out a task or a whole scenario, then exit:
                                Figaro looks, plans, clicks and types until it is done
  figaro pilot --answer \"…\"     answer the question a task stopped on, and go on with it
  figaro engine guide           how another program or an AI agent drives the screen
                                step by step: observe, run, stop
  figaro allow                  give it the right to see the screen and use the keyboard:
                                needed once, before the first task
  figaro update [--install]     is there a newer version on figaro.md, and put it in place
  figaro report [--send]        what goes to us when it works badly: shown first,
                                without keys, mail or your name; see figaro report --help
  figaro licences               the libraries inside and their licences
  figaro version                the version of this copy
  figaro help                   this text

Each command has its own: figaro pilot --help, figaro engine help.

Examples:
  figaro pilot --task \"Open the calculator and add 12 and 30\"
  figaro pilot --task \"Make a presentation of five slides about Mars and save it in Documents\"
  figaro engine observe          # what is on the screen now, as JSON

Esc stops it at once. Questions: hello@figaro.md";

/// `figaro allow`: says what is missing and opens the program, which shows where to switch it on.
fn allow_from_terminal(args: &[String]) -> i32 {
    // macOS asks about whoever started this one (a terminal) unless it answers for itself
    #[cfg(target_os = "macos")]
    if let Some(code) = identity::become_responsible(args) {
        return code;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = args;
    let p = desktop::permissions();
    if p.accessibility && p.screen {
        println!("{}", tr!("Allowed: Figaro can see the screen and use the keyboard."));
        return 0;
    }
    let missing: Vec<&str> = [(!p.accessibility).then(|| tr!("Accessibility")), (!p.screen).then(|| tr!("Screen Recording"))].into_iter().flatten().collect();
    println!("{}", trf!("Not allowed yet: {}. System Settings opens with Figaro beside it: switch it on there, then run `figaro allow` again.", missing.join(", ")));
    #[cfg(target_os = "macos")]
    if let Some(app) = identity::bundle_path() {
        let _ = std::process::Command::new("/usr/bin/open").arg(app).status();
    }
    1
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if matches!(args.get(1).map(String::as_str), Some("help" | "--help" | "-h")) {
        println!("{}", USAGE);
        std::process::exit(0);
    }
    if matches!(args.get(1).map(String::as_str), Some("version" | "--version" | "-V")) {
        println!("figaro {}", env!("CARGO_PKG_VERSION"));
        std::process::exit(0);
    }
    match (args.get(1).map(String::as_str), args.get(2).map(String::as_str)) {
        (Some("pilot"), _) => watchdog::start("pilot", pilot::working),
        (Some("engine"), Some("serve")) => watchdog::start("engine", engine::daemon::worked_lately),
        // recognizing a long phrase can take more than a core for minutes on a Mac without Metal
        (Some("ear"), Some("serve")) => watchdog::start("ear", || crate::overlay::hand::VOICE.load(std::sync::atomic::Ordering::Relaxed)),
        _ => {}
    }
    lang::init(datadir::dir().join("language"));
    // a bare program (`cargo install`) runs everything from the Figaro.app it makes of itself
    #[cfg(target_os = "macos")]
    ownapp::forward(&args);
    if let Some(i) = args.iter().position(|a| a == "--make-icon") {
        let out = args.get(i + 1).cloned().unwrap_or_else(|| "icon.png".into());
        std::process::exit(if make_icon(&out) { 0 } else { 1 });
    }
    // `engine observe|run|stop|status|shutdown`: thin clients of the background
    // engine; they need no permissions of their own, so no re-start.
    let engine_sub = (args.get(1).map(|a| a == "engine").unwrap_or(false)).then(|| args.get(2).cloned().unwrap_or_default());
    if let Some(sub) = &engine_sub {
        if sub != "serve" {
            quit(engine::daemon::client(&args[2..]));
        }
    }
    // `pilot`: voice → planner → engine; a client of the ear and the engine
    if args.get(1).map(|a| a == "pilot").unwrap_or(false) {
        quit(pilot::run(&args[2..]));
    }
    // `update [--install]`: a newer version on the site
    if args.get(1).map(|a| a == "update").unwrap_or(false) {
        quit(update::run(&args[2..]));
    }
    // `report`: what goes to us when Figaro works badly, shown or sent
    if args.get(1).map(|a| a == "report").unwrap_or(false) {
        quit(match report::run(&args[2..]) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{}", e);
                1
            }
        });
    }
    // `allow`: the rights to see the screen and use the keyboard, for whoever uses only the command line
    if args.get(1).map(|a| a == "allow").unwrap_or(false) {
        quit(allow_from_terminal(&args));
    }
    // `licences`: the libraries inside the program
    if args.get(1).map(|a| a == "licences").unwrap_or(false) {
        quit(licences::print());
    }
    // `ear start|status|shutdown`: clients of the dictation process
    let ear_sub = (args.get(1).map(|a| a == "ear").unwrap_or(false)).then(|| args.get(2).cloned().unwrap_or_default());
    if let Some(sub) = &ear_sub {
        if sub != "serve" {
            quit(ear::client(&args[2..]));
        }
    }
    // the window drawn into a PNG, no screen and no permissions needed
    #[cfg(target_os = "macos")]
    if let Some(i) = args.iter().position(|a| a == "--cursor-demo") {
        overlay::mac::demo(args.get(i + 1).is_some_and(|a| a == "octopus"));
    }
    #[cfg(target_os = "windows")]
    if args.iter().any(|a| a == "--cursor-demo") {
        quit(overlay::win::demo());
    }
    if let Some(i) = args.iter().position(|a| a == "--overlay-snapshot") {
        quit(overlay::snapshot(&args[i + 1..]));
    }
    #[cfg(target_os = "macos")]
    if let Some(i) = args.iter().position(|a| a == "--menubar-snapshot") {
        quit(overlay::menubar::snapshot(&args[i + 1..]));
    }
    #[cfg(target_os = "windows")]
    if let Some(i) = args.iter().position(|a| a == "--tray-snapshot") {
        quit(overlay::tray::snapshot(&args[i + 1..]));
    }
    #[cfg(target_os = "macos")]
    if args.iter().any(|a| a == "--confirm-demo") {
        overlay::mac::confirm_demo(args.iter().any(|a| a == "--by-program"), args.iter().any(|a| a == "--stopped"));
    }
    // `--hit X Y`: what a click there would hit, without clicking
    if let Some(i) = args.iter().position(|a| a == "--hit") {
        let n = |k: usize| args.get(i + k).and_then(|v| v.parse::<f64>().ok());
        match (n(1), n(2)) {
            (Some(x), Some(y)) => match engine::hit_test((x, y)) {
                Ok(line) => {
                    println!("{}", line);
                    quit(0);
                }
                Err(e) => {
                    eprintln!("{}", e);
                    quit(1);
                }
            },
            _ => {
                eprintln!("usage: --hit X Y (desktop points; physical pixels on Windows)");
                quit(2);
            }
        }
    }
    // `--say TEXT`: one reply in the voice from "Who thinks", to hear and time it
    if let Some(i) = args.iter().position(|a| a == "--say") {
        let text = args.get(i + 1).cloned().unwrap_or_else(|| tr!("Done.").into());
        let t0 = std::time::Instant::now();
        voice::speak(&text);
        voice::wait_quiet();
        // the player starts about when the sound does (on Windows plus PowerShell's start)
        let first = voice::FIRST_SOUND.lock().unwrap().map(|t| t.duration_since(t0).as_secs_f64()).unwrap_or(-1.0);
        println!("{{\"player_started_s\": {:.2}, \"spoken_s\": {:.2}}}", first, t0.elapsed().as_secs_f64());
        quit(0);
    }
    if let Some(i) = args.iter().position(|a| a == "--window-snapshot") {
        quit(win::snapshot(&args[i + 1..]));
    }
    // Permissions belong to the responsible process: when another app started us,
    // re-start as our own so the Accessibility / Screen Recording toggles apply.
    if !args.iter().any(|a| a == "--make-icon" || a == "--engine-selftest" || a == "--engine-ocr-file" || a == "--check-agents") {
        if let Some(code) = identity::become_responsible(&args) {
            std::process::exit(code);
        }
    }
    if engine_sub.is_some() {
        // `engine serve`: the engine in the background (its own responsible process)
        quit(engine::daemon::serve(&args[3..]));
    }
    if ear_sub.is_some() {
        // `ear serve`: the dictation hotkey in the background (its own responsible process)
        quit(ear::serve());
    }
    if args.iter().any(|a| a == "--check-permissions") {
        let p = desktop::permissions();
        println!(
            "{{\"accessibility\": {}, \"screen\": {}, \"microphone\": \"{}\", \"self_responsible\": {}, \"exe\": {:?}}}",
            p.accessibility,
            p.screen,
            permhelper::microphone_status(),
            identity::responsible_pid().map(|p| p == std::process::id() as i32).unwrap_or(false),
            std::env::current_exe().map(|e| e.display().to_string()).unwrap_or_default()
        );
        std::process::exit(0);
    }
    #[cfg(target_os = "macos")]
    if args.iter().any(|a| a == "--windows") {
        quit(engine::background::print_windows());
    }
    #[cfg(target_os = "macos")]
    if let Some(i) = args.iter().position(|a| a == "--window-look") {
        quit(engine::background::look(&args[i + 1..]));
    }
    #[cfg(target_os = "macos")]
    if let Some(i) = args.iter().position(|a| a == "--controls-count") {
        quit(engine::macos::count_controls(&args[i + 1..]));
    }
    if args.iter().any(|a| a == "--input-selftest") {
        std::process::exit(input_selftest());
    }
    if let Some(i) = args.iter().position(|a| a == "--engine-selftest") {
        // Engine v0 on the synthetic desktop: every rule of the slice, no permissions needed.
        let dir = args.get(i + 1).filter(|a| !a.starts_with("--")).map(PathBuf::from);
        let rep = engine::selftest::run(dir);
        for l in &rep.lines {
            println!("{}", l);
        }
        println!("{} passed, {} failed", rep.passed, rep.failed);
        quit(if rep.failed == 0 { 0 } else { 1 });
    }
    #[cfg(target_os = "macos")]
    if let Some(i) = args.iter().position(|a| a == "--engine-ocr-file") {
        // Vision OCR on an image file: checks the OCR used by `expect` without screen access.
        let path = args.get(i + 1).cloned().unwrap_or_default();
        let t = std::time::Instant::now();
        match engine::macos::ocr_places(&path) {
            Ok(lines) => {
                println!("{} lines in {:.0} ms", lines.len(), t.elapsed().as_secs_f64() * 1000.0);
                // as `engine observe --text` gives them
                for l in engine::print::told(lines, None).0 {
                    println!("{}", l);
                }
                quit(0);
            }
            Err(e) => {
                eprintln!("{}", e);
                quit(1);
            }
        }
    }
    if let Some(i) = args.iter().position(|a| a == "--engine-run") {
        // Engine v0 on the real screen: JSON-lines events from a file or stdin (-),
        // JSON-lines results to stdout, journal and frames to --out DIR.
        let input = args.get(i + 1).cloned().unwrap_or_else(|| "-".into());
        let out = args.iter().position(|a| a == "--out").and_then(|j| args.get(j + 1)).map(PathBuf::from);
        let dry = args.iter().any(|a| a == "--dry-run");
        let sink = Box::new(|o: &engine::protocol::Outbound| {
            if let Ok(l) = serde_json::to_string(o) {
                println!("{}", l);
            }
        });
        let window = args.iter().position(|a| a == "--window").map(|j| args.get(j + 1).and_then(|v| v.parse::<u32>().ok()));
        if window == Some(None) {
            eprintln!("usage: --engine-run FILE --window ID (ID from --windows)");
            quit(2);
        }
        let started = match window.flatten() {
            #[cfg(target_os = "macos")]
            Some(id) => engine::background::window_engine(id, out, dry, sink),
            #[cfg(not(target_os = "macos"))]
            Some(_) => Err("Work in one window in the background is for macOS only so far.".into()),
            None => engine::real_engine(out, dry, sink),
        };
        let (mut eng, hub) = match started {
            Ok(v) => v,
            Err(e) => {
                eprintln!("{}", e);
                quit(2);
            }
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use std::io::BufRead;
            let reader: Box<dyn BufRead> = if input == "-" {
                Box::new(std::io::BufReader::new(std::io::stdin()))
            } else {
                match std::fs::File::open(&input) {
                    Ok(f) => Box::new(std::io::BufReader::new(f)),
                    Err(e) => {
                        eprintln!("{}: {}", input, e);
                        return;
                    }
                }
            };
            for line in reader.lines().map_while(Result::ok) {
                match engine::parse_script(&line) {
                    Ok(evs) => {
                        for ev in evs {
                            if tx.send(ev).is_err() {
                                return;
                            }
                        }
                    }
                    Err(e) => eprintln!("{}", e),
                }
            }
        });
        eng.run(rx);
        hub.shutdown();
        quit(0);
    }
    if args.iter().any(|a| a == "--check-agents") {
        // Which command-line agents are on this Mac and how they are signed in.
        let (codex, claude) = cli::accounts_now();
        for (n, a) in [("codex", codex), ("claude", claude)] {
            println!(
                "{{\"agent\": {:?}, \"path\": {:?}, \"logged_in\": {}, \"subscription\": {}, \"method\": {:?}, \"model_instead\": {}}}",
                n,
                a.tool.map(|p| p.display().to_string()).unwrap_or_default(),
                a.logged_in,
                a.subscription,
                a.method,
                serde_json::json!(a.instead)
            );
        }
        quit(0);
    }
    if let Some(i) = args.iter().position(|a| a == "--re-register") {
        // Drop this app's stale record for a permission and let macOS add this build again.
        let service = args.get(i + 1).cloned().unwrap_or_else(|| "ScreenCapture".into());
        let granted = desktop::re_register(&service);
        println!("{{\"service\": {:?}, \"granted_now\": {}}}", service, granted);
        quit(0);
    }
    if let Some(i) = args.iter().position(|a| a == "--capture-test") {
        // Saves one screen grab: without Screen Recording macOS returns only the wallpaper.
        let out = args.get(i + 1).cloned().unwrap_or_else(|| "capture.png".into());
        match desktop::capture_scaled(1280) {
            Ok(f) => {
                let _ = f.rgb.save(&out);
                println!("{{\"saved\": {:?}, \"preflight\": {}}}", out, desktop::permissions().screen);
            }
            Err(e) => println!("{{\"error\": {:?}}}", e),
        }
        quit(0);
    }
    if args.iter().any(|a| a == "--selftest-input") {
        // Moves the pointer 40 pt right and back with real CGEvents and checks it moved.
        let (x, y) = desktop::cursor();
        let moved = desktop::move_to(x + 40.0, y, None, 0).is_ok() && {
            std::thread::sleep(std::time::Duration::from_millis(60));
            (desktop::cursor().0 - (x + 40.0)).abs() < 2.0
        };
        let _ = desktop::move_to(x, y, None, 0);
        println!("{{\"input_works\": {}, \"accessibility\": {}}}", moved, desktop::permissions().accessibility);
        std::process::exit(if moved { 0 } else { 2 });
    }
    if let Some(i) = args.iter().position(|a| a == "--transcribe") {
        // Dictation check on a 16-bit mono WAV file, with the same local Whisper.
        let path = args.get(i + 1).cloned().unwrap_or_default();
        let bytes = std::fs::read(&path).unwrap_or_default();
        if bytes.len() < 44 {
            println!("no wav");
            std::process::exit(1);
        }
        let rate = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
        let data = bytes.windows(4).position(|w| w == b"data").map(|p| p + 8).unwrap_or(44);
        let samples: Vec<i16> = bytes[data..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        let s = settings::Settings::load();
        let t = std::time::Instant::now();
        match voice::dictate(&s, &samples, rate) {
            Ok(text) => println!("[{:.1} s] {}", t.elapsed().as_secs_f64(), text),
            Err(e) => println!("error: {}", e),
        }
        quit(0);
    }
    if args.len() == 1 {
        install::offer();
    }
    quit(win::run())
}

/// Twenty commands in a row on the real screen (moves along the cursor curve and
/// pauses, no clicks): none of them may be taken for the person's input.
/// Keep your hands off the mouse while it runs (about 5 s).
fn input_selftest() -> i32 {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    if !desktop::permissions().accessibility {
        eprintln!("No Accessibility permission: our events would not reach the system.");
        return 2;
    }
    let tap = desktop::watch::start();
    let (ox, oy, w, h) = desktop::main_bounds();
    let map = exec::PictureMap { pic_w: w, pic_h: h, origin: (ox, oy), size_pts: (w, h) };
    let settings = exec::ExecSettings { preset: motion::SpeedPreset::Balanced, text_event_ms: 0.25, pause_on_user_input: true, dry_run: false };
    let start = desktop::cursor();
    let mut ex = exec::Executor::new(map, settings, Arc::new(AtomicBool::new(false)), Instant::now());
    let (cx, cy) = (w / 2.0, h / 2.0);
    let offsets = [(-300.0, -150.0), (250.0, -120.0), (280.0, 160.0), (-260.0, 180.0), (0.0, 0.0), (-120.0, 40.0), (40.0, -200.0), (320.0, 20.0), (-320.0, -20.0), (0.0, 0.0)];
    let (own0, foreign0) = desktop::watch::counts();
    let mut interrupts = 0;
    let mut lines = Vec::new();
    for (dx, dy) in offsets {
        lines.push(format!("move {},{}", (cx + dx).round(), (cy + dy).round()));
        lines.push("sleep 150".to_string());
    }
    for l in &lines {
        let cmd = match dsl::parse_line(l) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("{}: {}", l, e);
                return 2;
            }
        };
        let t = Instant::now();
        let r = ex.run(&cmd);
        let verdict = match r {
            Ok(_) => "ok".to_string(),
            Err(exec::ExecError::Interrupted | exec::ExecError::InFront | exec::ExecError::Spoke) => {
                interrupts += 1;
                // as the agent does: start over from a clean state
                ex.arm(Instant::now());
                "INTERRUPTED".to_string()
            }
            Err(exec::ExecError::Stopped) => {
                println!("{:<16} stopped by the person", l);
                return 3;
            }
            Err(exec::ExecError::Failed(m)) => format!("failed: {}", m),
        };
        println!("{:<16} {:>6.0} ms  {}", l, t.elapsed().as_secs_f64() * 1000.0, verdict);
    }
    let _ = ex.release_all();
    let _ = desktop::move_to(start.0, start.1, None, 0);
    std::thread::sleep(Duration::from_millis(50));
    let (own1, foreign1) = desktop::watch::counts();
    println!(
        "detector: {}; our events seen {}, the person's {}; false interrupts {} of {}",
        if tap { "event tap (marked events)" } else { "pointer path (no Input Monitoring)" },
        own1 - own0,
        foreign1 - foreign0,
        interrupts,
        lines.len()
    );
    if interrupts == 0 { 0 } else { 1 }
}

/// Leave without running C++ static destructors: whisper.cpp's Metal device
/// asserts when it is torn down at exit, which macOS would report as a crash.
fn quit(code: i32) -> ! {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    ipc::exit_now(code)
}

/// The app icon into a PNG.
fn make_icon(path: &str) -> bool {
    logo::icon_image(1024).save(path).is_ok()
}
