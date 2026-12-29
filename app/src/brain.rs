//! Who plans the pilot's steps (Claude Code, Codex or a model in Ollama), and a server of one's own
//! for spoken replies and for finding a button on the screenshot (server/README.md).
//!
//! Kept in `brain.json` in this user's support folder, readable by this user
//! only. The program knows no server: each person enters an address and a token
//! (How it works → "Your own server") or sets `FIGARO_GPU_URL` and `FIGARO_GPU_TOKEN`.
//! The token is not printed, logged or put into error messages.

use crate::engine::daemon;
use crate::{tr, trf};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Thinker {
    /// "gpu" in a file of an older version: a model on the server planned, badly.
    #[serde(alias = "gpu")]
    Claude,
    Codex,
    /// A model in Ollama, on this computer or another one of the person's
    Ollama,
}

impl Thinker {
    pub fn name(self) -> &'static str {
        match self {
            Thinker::Claude => "claude",
            Thinker::Codex => "codex",
            Thinker::Ollama => "ollama",
        }
    }

    /// For the person: the program and its model.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn title(self) -> &'static str {
        match self {
            Thinker::Claude => "Claude Code",
            Thinker::Codex => "Codex",
            Thinker::Ollama => "Ollama",
        }
    }
}

/// Which Claude plans, when Claude Code does. All three run on the same plan limit:
/// Opus takes about twice as much of it as Sonnet, Haiku a small part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClaudeModel {
    Haiku,
    #[default]
    Sonnet,
    Opus,
}

impl ClaudeModel {
    pub const ALL: [ClaudeModel; 3] = [ClaudeModel::Haiku, ClaudeModel::Sonnet, ClaudeModel::Opus];

    /// What Claude Code's `--model` takes: always the newest of the family.
    pub fn cli(self) -> &'static str {
        match self {
            ClaudeModel::Haiku => "haiku",
            ClaudeModel::Sonnet => "sonnet",
            ClaudeModel::Opus => "opus",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            ClaudeModel::Haiku => "Haiku",
            ClaudeModel::Sonnet => "Sonnet",
            ClaudeModel::Opus => "Opus",
        }
    }

    /// For the person: what the choice is good for and what it costs of the plan.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn about(self) -> &'static str {
        match self {
            ClaudeModel::Haiku => tr!("The fastest and cheapest, but makes more mistakes. For simple commands"),
            ClaudeModel::Sonnet => tr!("Fast and accurate. Uses the plan's limit moderately"),
            ClaudeModel::Opus => tr!("Smarter on hard tasks, but slower and uses the limit about twice as fast as Sonnet"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Full,
    /// The default: full access is something the person gives.
    #[default]
    Careful,
}

/// Whose voice speaks the replies: the system's, or a model on the person's server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplyVoice {
    #[serde(rename = "system")]
    System,
    /// Supertonic-3: 31 languages, ru, en and ro among them
    #[serde(rename = "supertonic")]
    Supertonic,
    /// Qwen3-TTS: 10 languages, no Romanian (that goes to Supertonic)
    #[serde(rename = "qwen-tts")]
    QwenTts,
    /// Any service that speaks by OpenAI's request, `POST /v1/audio/speech`
    #[serde(rename = "other")]
    Other,
}

/// Where a reply is turned into sound, when it is not the system that speaks.
#[derive(Clone, Debug, PartialEq)]
pub struct Speech {
    pub url: String,
    pub key: String,
    pub model: String,
    /// Empty: the service's own.
    pub voice: String,
    /// A Figaro server: it takes the language too.
    pub ours: bool,
}

/// The request's address from what was typed: the service's, its `/v1`, or all of it.
fn speech_url(typed: &str) -> String {
    let u = typed.trim().trim_end_matches('/');
    if u.ends_with("/audio/speech") {
        u.into()
    } else if u.ends_with("/v1") {
        format!("{u}/audio/speech")
    } else {
        format!("{u}/v1/audio/speech")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Brain {
    pub planner: Thinker,
    pub gpu_url: String,
    pub gpu_token: String,
    /// A click on a named target that no control's name matches is found on
    /// the screenshot by the server's vision model (needs the address and the token).
    pub ground_with_gpu: bool,
    /// Who speaks the replies when they are spoken (the server's voices need the address and the token).
    pub voice: ReplyVoice,
    /// Another service that speaks (`ReplyVoice::Other`); one on this computer may need no key.
    pub speech_url: String,
    pub speech_key: String,
    pub speech_model: String,
    pub speech_voice: String,
    /// Answer spoken commands aloud: results, questions, what went wrong. Off until the
    /// person turns it on.
    pub speak: bool,
    /// Which Claude, when Claude Code plans.
    pub claude_model: ClaudeModel,
    pub access: Access,
    /// Keep a page about each task (debug.rs). Off: what is on the screen gets into it.
    pub debug: bool,
    /// Where Ollama answers; `FIGARO_OLLAMA_URL` wins.
    pub ollama_url: String,
    /// The model in Ollama that plans; empty: the best recommended one that is installed.
    pub ollama_model: String,
}

impl Default for Brain {
    fn default() -> Brain {
        Brain { planner: Thinker::Claude, gpu_url: String::new(), gpu_token: String::new(), ground_with_gpu: true, voice: ReplyVoice::System, speech_url: String::new(), speech_key: String::new(), speech_model: String::new(), speech_voice: String::new(), speak: false, claude_model: ClaudeModel::Sonnet, access: Access::default(), debug: false, ollama_url: DEFAULT_OLLAMA_URL.into(), ollama_model: String::new() }
    }
}

/// Ollama on this computer, as it is installed.
pub const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";

/// Models in Ollama worth planning with, the best first; each sees the screenshot.
/// With a word on each in both languages. What they did in `pilot compare` on an RTX 3050 (6 GB).
/// None comes near Claude: they are for simple commands, free and offline.
pub const OLLAMA_MODELS: [(&str, &str); 3] = [
    ("qwen3.5:4b", "3.3 GB, the fastest: simple commands, questions, short letters"),
    ("qwen3.5:9b", "6.6 GB, for a graphics card with 8 GB or more"),
    ("gemma4:12b", "8 GB, slow without a strong graphics card"),
];

pub fn path() -> PathBuf {
    daemon::support_dir().join("brain.json")
}

impl Brain {
    pub fn load() -> Brain {
        std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // closed to others before the token goes in
        crate::datadir::write_whole(&p, text.as_bytes(), true).map_err(|e| format!("{}: {}", p.display(), e))
    }

    /// Who plans, for the person: "Claude Code (Sonnet)", "Codex".
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn title(&self) -> String {
        match self.planner {
            Thinker::Claude => format!("Claude Code ({})", self.claude_model.title()),
            t => t.title().to_string(),
        }
    }

    /// The server's address and token, when both are given.
    pub fn server(&self) -> Option<(String, String)> {
        Some((self.url()?, self.token()?))
    }

    /// Who turns the replies into sound; None: the system speaks.
    pub fn speech(&self) -> Option<Speech> {
        let model = match self.voice {
            ReplyVoice::System => return None,
            ReplyVoice::Supertonic => "supertonic",
            ReplyVoice::QwenTts => "qwen-tts",
            ReplyVoice::Other => {
                let t = |s: &String| s.trim().to_string();
                return (!self.speech_url.trim().is_empty()).then(|| Speech { url: speech_url(&self.speech_url), key: t(&self.speech_key), model: t(&self.speech_model), voice: t(&self.speech_voice), ours: false });
            }
        };
        let (url, key) = self.server()?;
        Some(Speech { url: speech_url(&url), key, model: model.into(), voice: String::new(), ours: true })
    }

    /// The server's address without a trailing slash; `FIGARO_GPU_URL` wins.
    pub fn url(&self) -> Option<String> {
        let u = std::env::var("FIGARO_GPU_URL").ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| self.gpu_url.clone());
        let u = u.trim().trim_end_matches('/');
        (!u.is_empty()).then(|| u.to_string())
    }

    /// Ollama's address without a trailing slash; `FIGARO_OLLAMA_URL` wins.
    pub fn ollama(&self) -> String {
        let u = std::env::var("FIGARO_OLLAMA_URL").ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| self.ollama_url.clone());
        let u = u.trim().trim_end_matches('/');
        if u.is_empty() { DEFAULT_OLLAMA_URL.to_string() } else { u.to_string() }
    }

    /// The token; `FIGARO_GPU_TOKEN` wins.
    pub fn token(&self) -> Option<String> {
        std::env::var("FIGARO_GPU_TOKEN").ok().filter(|v| !v.trim().is_empty()).or_else(|| Some(self.gpu_token.clone())).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
    }
}

/// Whether the server answers and takes the token, in words for the window.
pub fn check(url: Option<&str>, token: Option<&str>) -> Result<String, String> {
    let url = url.ok_or(tr!("Enter the server's address."))?;
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).http_status_as_error(false).build().into();
    let mut r = agent.get(&format!("{}/health", url)).call().map_err(|e| trf!("The server {} does not answer: {}", url, e))?;
    let health: serde_json::Value = r.body_mut().read_json().map_err(|_| trf!("{} is not a Figaro server", url))?;
    let token = token.ok_or(tr!("The server works. A token is needed: the server's owner gives it out (server/README.md, Tokens)."))?;
    let r = agent.get(&format!("{}/v1/models", url)).header("Authorization", &format!("Bearer {}", token)).call().map_err(|e| e.to_string())?;
    match r.status().as_u16() {
        200 => {}
        401 => return Err(tr!("The token is wrong or was revoked.").into()),
        429 => return Err(tr!("The token is right, but the limit of requests per minute is used up.").into()),
        s => return Err(trf!("The server answered {}", s)),
    }
    let up = |k: &str| if health[k].as_bool() == Some(true) { tr!("works") } else { tr!("is not loaded") };
    Ok(trf!("Token accepted. The click model {}, speech recognition {}.", up("holo"), up("whisper")))
}

/// A model installed in Ollama.
#[derive(Clone, Debug, PartialEq)]
pub struct OllamaModel {
    pub name: String,
    pub gb: f64,
    /// Takes pictures: only such a model sees the screen.
    pub vision: bool,
}

fn ollama_agent(secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(secs))).http_status_as_error(false).build().into()
}

/// What Ollama at `url` has, and which of it sees pictures.
pub fn ollama_models(url: &str) -> Result<Vec<OllamaModel>, String> {
    let agent = ollama_agent(5);
    let url = url.trim().trim_end_matches('/');
    let mut r = agent.get(&format!("{}/api/tags", url)).call().map_err(|_| trf!("Ollama does not answer at {}: install it from ollama.com and start it.", url))?;
    let tags: serde_json::Value = r.body_mut().read_json().map_err(|_| trf!("What answers at {} is not Ollama.", url))?;
    let mut out = Vec::new();
    for m in tags["models"].as_array().into_iter().flatten() {
        let Some(name) = m["name"].as_str() else { continue };
        let show: serde_json::Value = agent
            .post(&format!("{}/api/show", url))
            .send_json(serde_json::json!({"model": name}))
            .ok()
            .and_then(|mut r| r.body_mut().read_json().ok())
            .unwrap_or_default();
        let vision = show["capabilities"].as_array().is_some_and(|c| c.iter().any(|x| x == "vision"));
        out.push(OllamaModel { name: name.to_string(), gb: m["size"].as_f64().unwrap_or(0.0) / 1e9, vision });
    }
    Ok(out)
}

/// How far a download has come, and the wish to end it.
#[derive(Default)]
pub struct Pulling {
    done: AtomicU64,
    all: AtomicU64,
    pub cancel: AtomicBool,
}

impl Pulling {
    pub fn part(&self) -> f32 {
        (self.done.load(Ordering::Relaxed) as f64 / self.all.load(Ordering::Relaxed).max(1) as f64) as f32
    }
}

/// Has Ollama at `url` download the model. Leaving off reading ends it there as well;
/// what has come is kept and the next try goes on from it.
pub fn pull_ollama(url: &str, name: &str, p: &Pulling) -> Result<(), String> {
    // no limit for the whole: it is gigabytes
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(5))).http_status_as_error(false).build().into();
    let r = agent.post(&format!("{}/api/pull", url)).send_json(serde_json::json!({"model": name, "stream": true})).map_err(|e| e.to_string())?;
    let mut parts = std::collections::HashMap::new();
    for line in BufReader::new(r.into_body().into_reader()).lines() {
        if p.cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let v: serde_json::Value = serde_json::from_str(&line.map_err(|e| e.to_string())?).unwrap_or_default();
        if let Some(e) = v["error"].as_str() {
            return Err(e.to_string());
        }
        if v["status"] == "success" {
            return Ok(());
        }
        if let (Some(d), Some(all)) = (v["digest"].as_str(), v["total"].as_u64()) {
            parts.insert(d.to_string(), (v["completed"].as_u64().unwrap_or(0), all));
            p.done.store(parts.values().map(|x| x.0).sum(), Ordering::Relaxed);
            p.all.store(parts.values().map(|x| x.1).sum(), Ordering::Relaxed);
        }
    }
    Err(tr!("the download broke off").into())
}

/// The model that plans: the chosen one if it is there, else the best recommended
/// one that is installed, else any that sees pictures.
pub fn pick_ollama(installed: &[OllamaModel], chosen: &str) -> Option<String> {
    let has = |n: &str| installed.iter().any(|m| m.name == n || m.name == format!("{}:latest", n));
    if !chosen.trim().is_empty() && has(chosen.trim()) {
        return Some(chosen.trim().to_string());
    }
    OLLAMA_MODELS.iter().map(|(n, ..)| *n).find(|n| has(n)).map(str::to_string).or_else(|| installed.iter().find(|m| m.vision).map(|m| m.name.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An Ollama that answers one request with these lines.
    fn ollama_saying(lines: &'static str) -> String {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let (mut got, mut b) = (Vec::new(), [0u8; 1024]);
            while !got.ends_with(b"}") {
                let n = s.read(&mut b).unwrap();
                got.extend_from_slice(&b[..n]);
            }
            write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", lines.len(), lines).unwrap();
        });
        url
    }

    #[test]
    fn a_model_is_downloaded_with_its_progress() {
        let p = Pulling::default();
        assert_eq!(p.part(), 0.0);
        let going = "{\"status\":\"pulling manifest\"}\n{\"digest\":\"a\",\"total\":100,\"completed\":10}\n{\"digest\":\"b\",\"total\":100}\n{\"digest\":\"a\",\"total\":100,\"completed\":100}\n";
        assert!(pull_ollama(&ollama_saying(going), "m", &p).is_err(), "it broke off");
        assert_eq!(p.part(), 0.5);
        assert_eq!(pull_ollama(&ollama_saying("{\"status\":\"success\"}\n"), "m", &p), Ok(()));
        assert_eq!(pull_ollama(&ollama_saying("{\"error\":\"no space left\"}\n"), "m", &p), Err("no space left".into()));
        p.cancel.store(true, Ordering::Relaxed);
        assert!(pull_ollama(&ollama_saying("{\"status\":\"success\"}\n"), "m", &p).is_err());
    }

    #[test]
    fn ollama_takes_the_chosen_model_then_the_best_installed() {
        let m = |name: &str, vision| OllamaModel { name: name.into(), gb: 1.0, vision };
        let have = [m("llama3:8b", false), m("other:7b", true), m("qwen3.5:9b", true)];
        assert_eq!(pick_ollama(&have, "other:7b").as_deref(), Some("other:7b"));
        assert_eq!(pick_ollama(&have, "gone:1b").as_deref(), Some("qwen3.5:9b"));
        assert_eq!(pick_ollama(&have[..2], "").as_deref(), Some("other:7b"));
        assert_eq!(pick_ollama(&have[..1], ""), None);
    }

    #[test]
    fn another_service_speaks_without_the_server() {
        let b = Brain { voice: ReplyVoice::Other, speech_url: " https://api.example.com/v1/ ".into(), speech_model: "tts-1".into(), speech_voice: "alloy".into(), ..Default::default() };
        let s = b.speech().unwrap();
        assert_eq!((s.url.as_str(), s.model.as_str(), s.voice.as_str(), s.key.as_str(), s.ours), ("https://api.example.com/v1/audio/speech", "tts-1", "alloy", "", false));
        for typed in ["http://localhost:8880", "http://localhost:8880/v1", "http://localhost:8880/v1/audio/speech/"] {
            assert_eq!(speech_url(typed), "http://localhost:8880/v1/audio/speech");
        }
        assert_eq!(Brain { speech_url: " ".into(), ..b }.speech(), None);
        assert_eq!(Brain { gpu_url: "https://x.example".into(), gpu_token: "t".into(), ..Default::default() }.speech(), None);
    }

    #[test]
    fn defaults_know_no_server() {
        let b: Brain = serde_json::from_str("{}").unwrap();
        assert_eq!(b.planner, Thinker::Claude);
        assert!(b.gpu_url.is_empty() && b.gpu_token.is_empty());
        assert!(!b.speak && !b.debug);
        assert_eq!(b.access, Access::Careful, "full access is given, not assumed");
        assert_eq!(serde_json::from_str::<Brain>(r#"{"access":"full"}"#).unwrap().access, Access::Full, "and what was given stays");
        assert_eq!((b.claude_model, b.title().as_str()), (ClaudeModel::Sonnet, "Claude Code (Sonnet)"));
        let b: Brain = serde_json::from_str(r#"{"claude_model":"opus"}"#).unwrap();
        assert_eq!((b.claude_model.cli(), b.title().as_str()), ("opus", "Claude Code (Opus)"));
        // an older file: the planner that is gone becomes Claude, the rest is kept
        let b: Brain = serde_json::from_str(r#"{"planner":"gpu","gpu_url":"https://x.example/ ","gpu_token":"sdk_x"}"#).unwrap();
        assert_eq!((b.planner, b.gpu_token.as_str()), (Thinker::Claude, "sdk_x"));
        if std::env::var("FIGARO_GPU_URL").is_err() && std::env::var("FIGARO_GPU_TOKEN").is_err() {
            assert_eq!(b.server(), Some(("https://x.example".into(), "sdk_x".into())));
            assert_eq!(Brain { gpu_url: " ".into(), ..b.clone() }.server(), None);
            assert_eq!(Brain { gpu_token: String::new(), ..b }.server(), None);
        }
    }
}
