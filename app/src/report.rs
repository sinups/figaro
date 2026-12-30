//! A report for us when Figaro works badly: what the person chose to send, cleaned of keys,
//! mail addresses and their name, shown to them before it goes. Nothing is sent by itself.
//!
//! Beside it, `tasks.jsonl`: a line for every task, always kept, never sent unasked. It has
//! how long each round took and how the steps ended, and why a task failed in a line
//! (what the planner or the engine answered); not the task or the screen.
use crate::{tr, trf};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Where reports go: a Worker on the site keeps each one 30 days.
const URL: &str = "https://figaro.md/api/report";
/// Larger is not taken by the site.
pub const MOST: usize = 20 << 20;
/// Of every log, its end: the last this many bytes.
const TAIL: u64 = 256 << 10;
/// Tasks kept in `tasks.jsonl`.
const TASKS_KEPT: usize = 300;

// ------------------------------------------------------------ the line for each task

struct Brief {
    started: Instant,
    at: u64,
    planner: String,
    rounds: Vec<Value>,
    /// A recipe run before the first round: its steps, how many went, whether it stopped.
    recipe: Option<Value>,
    learned: bool,
    /// Questions put to the person, and a task done with no model at all.
    asked: u32,
    quick: bool,
}

static BRIEF: Mutex<Option<Brief>> = Mutex::new(None);

fn secs(i: Instant) -> f64 {
    (i.elapsed().as_secs_f64() * 10.0).round() / 10.0
}

fn tasks_file() -> PathBuf {
    crate::datadir::dir().join("tasks.jsonl")
}

/// The pilot's events, as the debug page gets them.
pub fn event(v: &Value) {
    let mut b = BRIEF.lock().unwrap();
    match v["type"].as_str().unwrap_or("") {
        "task" => {
            let planner = [v["planner"].as_str().unwrap_or(""), v["model"].as_str().unwrap_or("")].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(", ");
            let at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            *b = Some(Brief { started: Instant::now(), at, planner, rounds: vec![], recipe: None, learned: false, asked: 0, quick: false });
        }
        "task_done" => {
            if let Some(t) = b.take() {
                let line = json!({
                    "at": t.at,
                    "version": version(),
                    "planner": t.planner,
                    "ok": v["ok"] == true,
                    "seconds": v["seconds"].as_f64().unwrap_or_else(|| secs(t.started)),
                    "rounds": t.rounds,
                    "fault": v["fault"].as_str().map(cut_fault),
                    "recipe": t.recipe,
                    "learned": t.learned,
                    "asked": t.asked,
                    "quick": t.quick,
                });
                keep(&tasks_file(), &line.to_string());
            }
        }
        "recipe" => {
            if let Some(t) = b.as_mut() {
                t.recipe = Some(json!({"steps": v["steps"], "ran": v["ran"], "stopped": v["why"].is_string()}));
            }
        }
        "learned" => {
            if let Some(t) = b.as_mut() {
                t.learned = v["ok"] == true;
            }
        }
        "ask" | "confirm" => {
            if let Some(t) = b.as_mut() {
                t.asked += 1;
            }
        }
        "quick" => {
            if let Some(t) = b.as_mut() {
                t.quick = true;
            }
        }
        "retry" | "stopping" | "check" | "ground" => {
            if let Some(r) = b.as_mut().and_then(|t| t.rounds.last_mut()) {
                let kind = v["type"].as_str().unwrap_or("");
                let failed = v["error"].is_string() || v["refused"].is_string() || kind == "retry" || kind == "stopping";
                if failed {
                    if let Some(n) = r["notes"].as_array_mut() { n.push(json!(kind)) }
                }
                // why the planner was asked again, and what stopped the task
                match kind {
                    "retry" => r["retry_why"] = json!(v["why"].as_str().map(cut_fault)),
                    "stopping" => {
                        r["stopped_by"] = json!(v["why"].as_str().unwrap_or(""));
                        // a click, a scroll or a key; never which key
                        if let Some(by) = v["by"].as_str().filter(|b| !b.is_empty()) {
                            r["input"] = json!(by);
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// What a planner or the engine answered when it failed, short: enough to tell a missing
/// program from a refused sign-in, and never a whole page of its output.
fn cut_fault(e: &str) -> String {
    const MOST_CHARS: usize = 300;
    let one = e.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= MOST_CHARS { one } else { one.chars().take(MOST_CHARS - 1).collect::<String>() + "…" }
}

/// A round went to the model.
pub fn sent(chars: usize, settle_ms: u64, observe_ms: u64) {
    if let Some(t) = BRIEF.lock().unwrap().as_mut() {
        let at = secs(t.started);
        t.rounds.push(json!({ "sent_at": at, "chars": chars, "settle_ms": settle_ms, "observe_ms": observe_ms, "notes": [] }));
    }
}

/// Its answer came back.
pub fn replied(spend: &Value) {
    if let Some(t) = BRIEF.lock().unwrap().as_mut() {
        let at = secs(t.started);
        if let Some(r) = t.rounds.last_mut() {
            r["replied_at"] = json!(at);
            for k in ["input_tokens", "cached_tokens", "output_tokens"] {
                if !spend[k].is_null() {
                    r[k] = spend[k].clone();
                }
            }
        }
    }
}

/// Its steps ended so: how many of each, and the failures with the engine's words.
pub fn ran(results: &[Value]) {
    if let Some(t) = BRIEF.lock().unwrap().as_mut() {
        let at = secs(t.started);
        let Some(r) = t.rounds.last_mut() else { return };
        r["done_at"] = json!(at);
        let mut counts = serde_json::Map::new();
        let mut failed = vec![];
        for res in results {
            let status = res["status"].as_str().unwrap_or("?").to_lowercase();
            *counts.entry(status.clone()).or_insert(json!(0)) = json!(counts.get(&status).and_then(Value::as_u64).unwrap_or(0) + 1);
            if status != "succeeded" && failed.len() < 5 {
                let why: String = res["message"].as_str().unwrap_or("").chars().take(200).collect();
                failed.push(json!({ "status": status, "code": res["reason"].as_str().or(res["code"].as_str()).unwrap_or(""), "why": why }));
            }
        }
        r["steps"] = Value::Object(counts);
        if !failed.is_empty() {
            r["failed"] = json!(failed);
        }
    }
}

/// Adds a line, and keeps only the last lines when the file grows.
fn keep(file: &Path, line: &str) {
    let mut lines: Vec<String> = std::fs::read_to_string(file).unwrap_or_default().lines().map(String::from).collect();
    lines.push(line.to_string());
    let from = lines.len().saturating_sub(TASKS_KEPT);
    let _ = std::fs::write(file, lines[from..].join("\n") + "\n");
}

// ------------------------------------------------------------ the report

/// What the person ticked.
#[derive(Clone, Debug)]
pub struct Choice {
    pub logs: bool,
    /// The page of the last recorded task: what Figaro read on the screen and did.
    pub task: bool,
    pub screenshots: bool,
    pub note: String,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { logs: true, task: true, screenshots: false, note: String::new() }
    }
}

pub struct File {
    pub name: String,
    pub text: Option<String>,
    pub bytes: Option<Vec<u8>>,
}

pub struct Report {
    pub id: String,
    pub files: Vec<File>,
}

fn version() -> String {
    crate::update::mine().unwrap_or_else(|| format!("{} (own build)", env!("CARGO_PKG_VERSION")))
}

/// A short name to quote in a letter: FG-XXXX-XX, without letters that look alike.
fn new_id() -> String {
    const A: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) ^ ((std::process::id() as u128) << 64);
    let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835) >> 32;
    let mut s = String::from("FG-");
    for i in 0..6 {
        if i == 4 {
            s.push('-');
        }
        s.push(A[(x % A.len() as u128) as usize] as char);
        x /= A.len() as u128;
    }
    s
}

fn system() -> String {
    #[cfg(target_os = "macos")]
    let os = std::process::Command::new("/usr/bin/sw_vers").arg("-productVersion").output().ok().map(|o| format!("macOS {}", String::from_utf8_lossy(&o.stdout).trim()));
    #[cfg(target_os = "windows")]
    let os = crate::ipc::no_console(std::process::Command::new("cmd").args(["/c", "ver"])).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let os: Option<String> = None;
    format!(
        "Figaro {}\nSystem: {}\nArchitecture: {}\nLanguage of the program: {}\nSystem language Russian: {}\nCPUs: {}\n",
        version(),
        os.unwrap_or_else(|| std::env::consts::OS.into()),
        std::env::consts::ARCH,
        lang::now().code(),
        lang::system_is_russian(),
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
    )
}

/// Codex and Claude Code as Figaro sees them: found, where, and how signed in. "I cannot
/// connect it" is not answered without this.
fn agents((codex, claude): (crate::cli::Account, crate::cli::Account)) -> String {
    let line = |name: &str, a: crate::cli::Account| match a.tool {
        None => format!("{name}: not found\n"),
        Some(at) => format!("{name}: {} ({})\n", if a.logged_in { format!("signed in, {}", a.method) } else { a.method }, at.display()),
    };
    line("Codex", codex) + &line("Claude Code", claude)
}

/// The end of a file, from its first whole line.
fn tail(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len > TAIL {
        f.seek(SeekFrom::Start(len - TAIL)).ok()?;
    }
    let mut b = Vec::new();
    f.read_to_end(&mut b).ok()?;
    let t = String::from_utf8_lossy(&b).to_string();
    Some(if len > TAIL { t.split_once('\n').map(|(_, r)| r.to_string()).unwrap_or(t) } else { t })
}

/// The values under names like key, token, secret or password, emptied; the rest stays.
fn without_secrets(v: &mut Value, found: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                let k = k.to_lowercase();
                let secret = ["key", "token", "secret", "password", "auth"].iter().any(|w| k.contains(w)) || k == "custom_instructions";
                match x {
                    Value::String(s) if secret && !s.is_empty() => {
                        found.push(s.clone());
                        *x = json!("[removed]");
                    }
                    _ => without_secrets(x, found),
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| without_secrets(x, found)),
        _ => {}
    }
}

/// What can be told about a person or a key by sight, taken out of a text.
pub fn clean(text: &str, secrets: &[String]) -> String {
    let mut t = crate::secret::mask(text);
    for s in secrets.iter().filter(|s| s.len() >= 6) {
        t = t.replace(s.as_str(), "[removed]");
    }
    if let Some(home) = dirs::home_dir() {
        let h = home.display().to_string();
        if h.len() > 3 {
            t = t.replace(&h, "~");
            t = t.replace(&h.replace('\\', "/"), "~");
        }
    }
    let user = dirs::home_dir().and_then(|h| h.file_name().and_then(|n| n.to_str()).map(str::to_lowercase)).filter(|n| n.len() >= 3).unwrap_or_default();
    let mut out = String::with_capacity(t.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        out.push_str(&word_or_mark(word, &user));
        word.clear();
    };
    for c in t.chars() {
        if c.is_alphanumeric() || "-_.@+/=:".contains(c) {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn word_or_mark(w: &str, user: &str) -> String {
    // a word may end with a full stop or a colon that belongs to the sentence
    let core = w.trim_end_matches(['.', ':', ',']);
    let end = &w[core.len()..];
    if !user.is_empty() && core.to_lowercase() == user {
        return format!("[user]{end}");
    }
    let secret_start = ["sk-", "sk_", "ghp_", "gho_", "ghs_", "github_pat_", "xoxb-", "xoxp-", "AIza", "eyJ"].iter().any(|p| core.starts_with(p)) && core.len() >= 16;
    let long = core.len() >= 32 && !core.contains('/') && core.chars().any(|c| c.is_ascii_digit()) && core.chars().any(|c| c.is_ascii_alphabetic()) && core.chars().all(|c| c.is_ascii_alphanumeric() || "-_=+".contains(c));
    if secret_start || long {
        return format!("[key]{end}");
    }
    if let Some((name, host)) = core.split_once('@') {
        if !name.is_empty() && host.contains('.') && !host.starts_with('.') && !host.contains('/') {
            return format!("[mail]{end}");
        }
    }
    w.to_string()
}

/// The newest recorded task's folder, when it is the task the person did last: with the
/// pages turned off since, it is an old one and would mislead.
fn last_task() -> Option<PathBuf> {
    let root = crate::debug::folder();
    let mut v: Vec<PathBuf> = std::fs::read_dir(&root).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.len() == 13 && n.bytes().all(|b| b.is_ascii_digit()))).collect();
    v.sort();
    let newest = v.pop()?;
    let began_ms: u64 = newest.file_name()?.to_str()?.parse().ok()?;
    let last_at = std::fs::read_to_string(tasks_file()).ok().and_then(|t| t.lines().rev().find_map(|l| serde_json::from_str::<Value>(l).ok()?["at"].as_f64()));
    is_the_last(began_ms, last_at).then_some(newest)
}

/// A page begun at `began_ms` belongs to the last task in `tasks.jsonl`, which began at
/// `last_at` seconds: no later task came after it.
fn is_the_last(began_ms: u64, last_at: Option<f64>) -> bool {
    match last_at {
        Some(at) => began_ms as f64 / 1000.0 >= at - 120.0,
        None => true,
    }
}

/// Gathers what was ticked, cleaned. It asks Codex and Claude Code how they are signed in,
/// which takes seconds: not for the thread that draws.
pub fn gather(c: &Choice) -> Report {
    let dir = crate::datadir::dir();
    let mut secrets = vec![];
    let mut files = vec![];
    let text = |name: &str, t: String| File { name: name.into(), text: Some(t), bytes: None };
    let mut configs = String::new();
    for name in ["settings.json", "brain.json", "engine-settings.json", "setup.json"] {
        if let Some(mut v) = std::fs::read_to_string(dir.join(name)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            without_secrets(&mut v, &mut secrets);
            configs += &format!("--- {name}\n{}\n\n", serde_json::to_string_pretty(&v).unwrap_or_default());
        }
    }
    secrets.extend(crate::secret::saved());
    files.push(text("system.txt", system() + &agents(crate::cli::accounts_now())));
    if !c.note.trim().is_empty() {
        files.push(text("note.txt", c.note.trim().to_string()));
    }
    files.push(text("settings.txt", configs));
    if c.logs {
        for name in ["tasks.jsonl", "pilot.log", "engine-serve.log", "ear-serve.log", "usage.jsonl"] {
            if let Some(t) = tail(&dir.join(name)) {
                files.push(text(name, t));
            }
        }
    }
    let task = (c.task || c.screenshots).then(last_task).flatten();
    if let (true, Some(t)) = (c.task, &task) {
        if let Ok(page) = std::fs::read_to_string(t.join("index.html")) {
            files.push(text("last-task.html", page));
        }
    }
    if let (true, Some(t)) = (c.screenshots, &task) {
        let mut shots: Vec<PathBuf> = std::fs::read_dir(t).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png")).collect();
        shots.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
        let mut room = MOST / 2;
        for p in shots.iter().rev().take(6) {
            let Ok(b) = std::fs::read(p) else { continue };
            if b.len() > room {
                break;
            }
            room -= b.len();
            files.push(File { name: format!("screen-{}", p.file_name().unwrap().to_string_lossy()), text: None, bytes: Some(b) });
        }
    }
    for f in files.iter_mut() {
        if let Some(t) = f.text.take() {
            f.text = Some(clean(&t, &secrets));
        }
    }
    Report { id: new_id(), files }
}

impl Report {
    pub fn size(&self) -> usize {
        self.files.iter().map(|f| f.text.as_ref().map_or(0, String::len) + f.bytes.as_ref().map_or(0, |b| b.len() * 4 / 3)).sum()
    }

    /// The report as files in a folder, to look through before it goes.
    pub fn lay_out(&self, root: &Path) -> Result<PathBuf, String> {
        let dir = root.join(format!("Figaro {}", self.id));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for f in &self.files {
            let r = match (&f.text, &f.bytes) {
                (Some(t), _) => std::fs::write(dir.join(&f.name), t),
                (_, Some(b)) => std::fs::write(dir.join(&f.name), b),
                _ => Ok(()),
            };
            r.map_err(|e| e.to_string())?;
        }
        Ok(dir)
    }

    fn body(&self) -> Value {
        use base64::Engine;
        let files: Vec<Value> = self
            .files
            .iter()
            .map(|f| match (&f.text, &f.bytes) {
                (Some(t), _) => json!({ "name": f.name, "text": t }),
                (_, b) => json!({ "name": f.name, "base64": base64::engine::general_purpose::STANDARD.encode(b.as_deref().unwrap_or_default()) }),
            })
            .collect();
        json!({ "id": self.id, "version": version(), "os": std::env::consts::OS, "files": files })
    }

    /// Sends it; the id the site kept it under.
    pub fn send(&self) -> Result<String, String> {
        if self.size() > MOST {
            return Err(trf!("The report is {} MB, more than the site takes: leave out the screenshots.", self.size() >> 20));
        }
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(120))).http_status_as_error(false).build().into();
        let mut r = agent.post(URL).header("User-Agent", format!("Figaro/{}", version())).send_json(self.body()).map_err(|e| trf!("Could not reach figaro.md: {}", e))?;
        let status = r.status().as_u16();
        let answer: Value = r.body_mut().read_json().unwrap_or(Value::Null);
        if status != 200 {
            let why = answer["error"].as_str().map(String::from).unwrap_or_else(|| format!("HTTP {status}"));
            return Err(trf!("The site did not take the report: {}", why));
        }
        Ok(answer["id"].as_str().unwrap_or(&self.id).to_string())
    }
}

// ------------------------------------------------------------ the command line

/// `figaro report [--note TEXT] [--no-logs] [--no-task] [--screenshots] [--show DIR] [--send]`
pub fn run(args: &[String]) -> Result<(), String> {
    let mut c = Choice::default();
    let (mut show, mut send) = (None, false);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--note" => {
                i += 1;
                c.note = args.get(i).cloned().unwrap_or_default();
            }
            "--no-logs" => c.logs = false,
            "--no-task" => c.task = false,
            "--screenshots" => c.screenshots = true,
            "--show" => {
                i += 1;
                show = Some(PathBuf::from(args.get(i).ok_or("--show needs a folder")?));
            }
            "--send" => send = true,
            "-h" | "--help" => {
                println!("{}", tr!(
                    "figaro report: what goes to us when Figaro works badly, cleaned of keys, mail and your name.\n  --show DIR      lay it out as files in DIR, send nothing\n  --send          send it to figaro.md (kept 30 days); prints its id\n  --note TEXT     what went wrong, in your words\n  --no-logs       without the logs\n  --no-task       without the page of the last task\n  --screenshots   with its screenshots (they show all that was on the screen)"
                ));
                return Ok(());
            }
            other => return Err(trf!("Unknown option: {}", other)),
        }
        i += 1;
    }
    let r = gather(&c);
    if let Some(dir) = show {
        let at = r.lay_out(&dir)?;
        println!("{}", at.display());
    }
    if send {
        println!("{}", r.send()?);
    } else {
        for f in &r.files {
            println!("{}  {} KB", f.name, (f.text.as_ref().map_or(0, String::len) + f.bytes.as_ref().map_or(0, Vec::len)).div_ceil(1024));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_mail_do_not_go() {
        let t = "key sk-ant-api03-abcdefghijklmnop1234 and Bearer abcdefABCDEF0123456789abcdefABCDEF01. Write to anna.b@example.com: ok";
        let c = clean(t, &[]);
        assert!(!c.contains("sk-ant"), "{c}");
        assert!(!c.contains("abcdefABCDEF0123456789"), "{c}");
        assert!(!c.contains("example.com"), "{c}");
        assert!(c.contains("[mail]: ok"), "{c}");
        assert!(c.contains("Write to"), "{c}");
    }

    #[test]
    fn a_known_secret_goes_wherever_it_is() {
        assert_eq!(clean("token=hunter2pass;", &["hunter2pass".into()]), "token=[removed];");
    }

    #[test]
    fn values_named_as_secrets_are_emptied() {
        let mut v = json!({"api_key":"abc","model":"x","nested":{"gpu_token":"t"},"custom_instructions":"my notes"});
        let mut found = vec![];
        without_secrets(&mut v, &mut found);
        assert_eq!(v["api_key"], "[removed]");
        assert_eq!(v["nested"]["gpu_token"], "[removed]");
        assert_eq!(v["custom_instructions"], "[removed]");
        assert_eq!(v["model"], "x");
        assert_eq!(found.len(), 3);
    }

    #[test]
    fn paths_and_words_stay() {
        let c = clean("opened /Applications/Microsoft Word.app, round 3 took 4.2 s", &[]);
        assert_eq!(c, "opened /Applications/Microsoft Word.app, round 3 took 4.2 s");
    }

    #[test]
    fn it_tells_how_codex_and_claude_code_are_connected() {
        use crate::cli::Account;
        let codex = Account { tool: Some("/usr/local/bin/codex".into()), checked: true, method: "not signed in: codex login".into(), ..Default::default() };
        assert_eq!(agents((codex, Account::default())), "Codex: not signed in: codex login (/usr/local/bin/codex)\nClaude Code: not found\n");
        let claude = Account { tool: Some("/usr/local/bin/claude".into()), checked: true, logged_in: true, method: "Claude subscription".into(), ..Default::default() };
        assert!(agents((Account::default(), claude)).ends_with("Claude Code: signed in, Claude subscription (/usr/local/bin/claude)\n"));
    }

    #[test]
    fn a_fault_is_one_short_line() {
        assert_eq!(cut_fault("codex:\n  not   found"), "codex: not found");
        let long = cut_fault(&"x".repeat(1000));
        assert_eq!(long.chars().count(), 300);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn an_old_task_page_is_not_taken_for_the_last_task() {
        // a page begun with the last task, or a moment before its line was written
        assert!(is_the_last(1_797_852_505_000, Some(1_797_852_505.0)));
        assert!(is_the_last(1_797_852_450_000, Some(1_797_852_505.0)));
        // a page from hours before, with tasks done since without pages
        assert!(!is_the_last(1_797_830_000_000, Some(1_797_852_505.0)));
        assert!(is_the_last(1_797_830_000_000, None));
    }

    #[test]
    fn an_id_is_easy_to_read_out() {
        let id = new_id();
        assert_eq!(id.len(), 10);
        assert!(id.starts_with("FG-") && id.as_bytes()[7] == b'-');
        assert!(!id.contains('O') && !id.contains('0') && !id.contains('I') && !id.contains('1'));
    }
}
