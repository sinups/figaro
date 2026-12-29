//! Voice for any engine: dictation (microphone → speech-to-text over an
//! OpenAI-compatible /audio/transcriptions endpoint) and spoken replies (macOS `say`).

use crate::{tr, trf};
use cpal::traits::HostTrait;
#[cfg(target_os = "windows")]
use cpal::traits::{DeviceTrait, StreamTrait};
#[cfg(target_os = "windows")]
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
#[cfg(target_os = "windows")]
use std::sync::Arc;
use std::sync::Mutex;
#[cfg(target_os = "windows")]
use std::thread::JoinHandle;
use std::time::Duration;

/// Why there is no voice input, in words for the person; None: a microphone is there
/// and allowed. On Windows the privacy switches are read too: with them off the
/// microphone records silence or nothing.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn microphone_problem() -> Option<String> {
    #[cfg(target_os = "windows")]
    if let Some(p) = windows_privacy() {
        return Some(p);
    }
    let host = cpal::default_host();
    if host.default_input_device().is_none() {
        return Some(tr!("No microphone found").into());
    }
    None
}

/// Windows Settings → Privacy → Microphone: for all apps, then for desktop apps.
#[cfg(target_os = "windows")]
fn windows_privacy() -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let read = |key: &str| -> Option<String> {
        let key: Vec<u16> = key.encode_utf16().chain([0]).collect();
        let name: Vec<u16> = "Value".encode_utf16().chain([0]).collect();
        let mut buf = [0u16; 32];
        let mut size = (buf.len() * 2) as u32;
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) };
        (r == 0).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
    };
    const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    if read(STORE).as_deref() == Some("Deny") {
        return Some(tr!("Windows does not let apps use the microphone (Settings → Privacy → Microphone)").into());
    }
    if read(&format!(r"{}\NonPackaged", STORE)).as_deref() == Some("Deny") {
        return Some(tr!("Windows does not let desktop apps use the microphone (Settings → Privacy → Microphone)").into());
    }
    None
}

/// One recording is not longer than this, as dictation's `LONGEST_S` on the Mac: past
/// it the microphone's sound is no longer kept, and a held key ends the recording.
#[cfg(any(target_os = "windows", test))]
pub const LONGEST: Duration = Duration::from_secs(10 * 60);

/// What is recorded by now and its samples a second; 0: the microphone is not open yet.
#[cfg(target_os = "windows")]
#[derive(Clone, Default)]
struct Sound {
    samples: Arc<Mutex<Vec<i16>>>,
    rate: Arc<AtomicU32>,
}

#[cfg(target_os = "windows")]
pub struct Recorder {
    stop: Arc<AtomicBool>,
    /// Current input level 0..1000, for the waveform.
    pub level: Arc<AtomicU32>,
    sound: Sound,
    handle: Option<JoinHandle<Result<(Vec<i16>, u32), String>>>,
}

#[cfg(target_os = "windows")]
impl Recorder {
    pub fn start() -> Recorder {
        let stop = Arc::new(AtomicBool::new(false));
        let level = Arc::new(AtomicU32::new(0));
        let (st, lv) = (stop.clone(), level.clone());
        let sound = Sound::default();
        let kept = sound.clone();
        let handle = std::thread::spawn(move || record(st, lv, kept));
        Recorder { stop, level, sound, handle: Some(handle) }
    }

    /// Tells the words of the recording while it goes on, until `over`. Only the program's own
    /// recognition does it: it is quick, and nothing leaves this computer.
    pub fn follow(&self, over: Arc<AtomicBool>, tell: impl Fn(&str) + Send + 'static) {
        let Some(Recognizer::Quick(languages)) = recognizer(&crate::settings::Settings::load()) else { return };
        let sound = self.sound.clone();
        std::thread::spawn(move || {
            let mut pause = 300;
            while !over.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(pause));
                let rate = sound.rate.load(Ordering::Relaxed);
                // the microphone waits for this lock: a long recording is not copied
                let samples = {
                    let all = sound.samples.lock().unwrap();
                    let long = all.len() as f32 / rate.max(1) as f32;
                    if long > *dictation::quick::SHOWN_S.end() {
                        return;
                    }
                    if rate == 0 || long < *dictation::quick::SHOWN_S.start() {
                        continue;
                    }
                    all.clone()
                };
                let started = std::time::Instant::now();
                let said = dictation::quick::transcribe(&languages, &[], &resample_16k(&samples, rate), &over, Duration::from_secs(20));
                pause = dictation::quick::shown_interval_ms(started.elapsed().as_millis() as u64);
                match said {
                    Ok(text) if !over.load(Ordering::SeqCst) => tell(&words_said(&text)),
                    _ => {}
                }
            }
        });
    }

    /// Stop and return mono 16-bit samples with their sample rate.
    pub fn finish(mut self) -> Result<(Vec<i16>, u32), String> {
        self.stop.store(true, Ordering::Relaxed);
        self.handle.take().map(|h| h.join().unwrap_or_else(|_| Err(tr!("The recording failed.").into()))).unwrap_or(Err(tr!("No recording").into()))
    }
}

#[cfg(target_os = "windows")]
fn record(stop: Arc<AtomicBool>, level: Arc<AtomicU32>, sound: Sound) -> Result<(Vec<i16>, u32), String> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or(tr!("No microphone found."))?;
    let cfg = device.default_input_config().map_err(|e| trf!("The microphone is not available: {}", e))?;
    let rate = cfg.sample_rate();
    let channels = cfg.channels() as usize;
    let most = rate as usize * LONGEST.as_secs() as usize;
    let buf = sound.samples;
    sound.rate.store(rate, Ordering::Relaxed);
    let stream = match cfg.sample_format() {
        cpal::SampleFormat::F32 => {
            let (b, l) = (buf.clone(), level.clone());
            device.build_input_stream(
                cfg.config(),
                move |data: &[f32], _: &_| push(&b, &l, most, data.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32)),
                |e| eprintln!("mic: {}", e),
                None,
            )
        }
        cpal::SampleFormat::I16 => {
            let (b, l) = (buf.clone(), level.clone());
            device.build_input_stream(
                cfg.config(),
                move |data: &[i16], _: &_| {
                    push(&b, &l, most, data.chunks(channels).map(|f| f.iter().map(|v| *v as f32 / 32768.0).sum::<f32>() / channels as f32))
                },
                |e| eprintln!("mic: {}", e),
                None,
            )
        }
        other => return Err(trf!("Unsupported microphone format: {:?}", other)),
    }
    .map_err(|e| trf!("Could not open the microphone (check the Microphone permission): {}", e))?;
    stream.play().map_err(|e| e.to_string())?;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(stream);
    let samples = std::mem::take(&mut *buf.lock().unwrap());
    Ok((samples, rate))
}

#[cfg(target_os = "windows")]
fn push(buf: &Arc<Mutex<Vec<i16>>>, level: &Arc<AtomicU32>, most: usize, mono: impl Iterator<Item = f32>) {
    let mut peak = 0f32;
    let mut b = buf.lock().unwrap();
    for v in mono {
        peak = peak.max(v.abs());
        if b.len() < most {
            b.push((v.clamp(-1.0, 1.0) * 32767.0) as i16);
        }
    }
    level.store((peak * 1000.0) as u32, Ordering::Relaxed);
}

/// Mono samples and rate from a 16-bit PCM WAV file (channels are averaged).
pub fn read_wav(b: &[u8]) -> Result<(Vec<i16>, u32), String> {
    let bad = || "not a 16-bit PCM WAV file".to_string();
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err(bad());
    }
    let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let (mut i, mut fmt) = (12usize, None);
    while i + 8 <= b.len() {
        let (id, len) = (&b[i..i + 4], u32_at(i + 4) as usize);
        let body = i + 8;
        let end = body.saturating_add(len).min(b.len());
        if id == b"fmt " && len >= 16 && body + 16 <= b.len() {
            fmt = Some((u16_at(body), u16_at(body + 2).max(1) as usize, u32_at(body + 4), u16_at(body + 14)));
        } else if id == b"data" {
            let (format, ch, rate, bits) = fmt.ok_or_else(bad)?;
            if format != 1 || bits != 16 {
                return Err(bad());
            }
            let all: Vec<i16> = b[body..end].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
            let mono = all.chunks_exact(ch).map(|f| (f.iter().map(|&s| s as i32).sum::<i32>() / ch as i32) as i16).collect();
            return Ok((mono, rate));
        }
        i = body + len + (len & 1);
    }
    Err(bad())
}

pub fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut v = Vec::with_capacity(44 + data_len as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}

/// multipart/form-data body builder (ureq 3 has no multipart helper).
pub struct Multipart {
    pub boundary: String,
    pub body: Vec<u8>,
}

impl Multipart {
    pub fn new() -> Self {
        Multipart { boundary: format!("figaro-{}", std::process::id()), body: Vec::new() }
    }
    pub fn text(&mut self, name: &str, value: &str) {
        self.body.extend_from_slice(format!("--{}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{}\r\n", self.boundary, name, value).as_bytes());
    }
    pub fn file(&mut self, name: &str, filename: &str, mime: &str, data: &[u8]) {
        self.body.extend_from_slice(
            format!("--{}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n", self.boundary, name, filename, mime)
                .as_bytes(),
        );
        self.body.extend_from_slice(data);
        self.body.extend_from_slice(b"\r\n");
    }
    pub fn finish(mut self) -> (String, Vec<u8>) {
        self.body.extend_from_slice(format!("--{}--\r\n", self.boundary).as_bytes());
        (format!("multipart/form-data; boundary={}", self.boundary), self.body)
    }
}

/// Send speech to an OpenAI-compatible transcription endpoint (OpenAI, Groq, local Whisper servers).
pub fn transcribe(base_url: &str, key: &str, model: &str, language: &str, samples: &[i16], rate: u32) -> Result<String, String> {
    if samples.len() < (rate as usize) / 4 {
        return Err(tr!("The recording is too short.").into());
    }
    let mut m = Multipart::new();
    m.text("model", model);
    if !language.trim().is_empty() {
        m.text("language", language.trim());
    }
    m.file("file", "speech.wav", "audio/wav", &wav(samples, rate));
    let (ct, body) = m.finish();
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).http_status_as_error(false).build().into();
    let mut req = agent.post(&format!("{}/audio/transcriptions", base_url.trim_end_matches('/'))).header("Content-Type", &ct);
    if !key.is_empty() {
        req = req.header("Authorization", &format!("Bearer {}", key));
    }
    let mut resp = req.send(&body[..]).map_err(|e| trf!("No connection to speech recognition: {}", e))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    if status >= 400 {
        return Err(trf!("Speech recognition: HTTP {}: {}", status, text.chars().take(200).collect::<String>()));
    }
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(v["text"].as_str().unwrap_or("").trim().to_string())
}

/// Speak a reply aloud (non-blocking): `say` on macOS, the system voice
/// (System.Speech) on Windows.
/// What is being said right now, so it can be cut short.
static SPEAKING: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
/// Bumped by `hush` and by every new reply: an older reply stops between sentences.
static REPLY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Makes `c` what is being said now. The one before, finished or not, is waited for
/// on its own thread, so no ended player stays behind as a zombie.
fn now_speaking(c: std::process::Child) {
    let old = SPEAKING.lock().unwrap().replace(c);
    if let Some(mut old) = old {
        if !matches!(old.try_wait(), Ok(Some(_))) {
            std::thread::spawn(move || old.wait());
        }
    }
}

/// Stops speaking at once.
pub fn hush() {
    // a hushed reply counts as ended: `wait_quiet` does not wait for it
    let n = REPLY.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    DONE.store(n, std::sync::atomic::Ordering::SeqCst);
    if let Some(mut c) = SPEAKING.lock().unwrap().take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// A reply is being made or spoken.
pub fn speaking() -> bool {
    use std::sync::atomic::Ordering;
    SPEAKING.lock().unwrap().as_mut().map(|c| matches!(c.try_wait(), Ok(None))).unwrap_or(false) || DONE.load(Ordering::SeqCst) != REPLY.load(Ordering::SeqCst)
}

/// Waits until the last reply has been spoken to its end (`--say`, and a
/// pilot that exits after one task: a server voice plays in this process).
pub fn wait_quiet() {
    let me = REPLY.load(std::sync::atomic::Ordering::SeqCst);
    let t0 = std::time::Instant::now();
    // a server reply starts after the first sentence is made
    std::thread::sleep(std::time::Duration::from_millis(200));
    while t0.elapsed() < std::time::Duration::from_secs(120) {
        let busy = SPEAKING.lock().unwrap().as_mut().map(|c| matches!(c.try_wait(), Ok(None))).unwrap_or(false);
        if !busy && (DONE.load(std::sync::atomic::Ordering::SeqCst) == me) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// When the latest reply began to sound (for `--say`).
pub static FIRST_SOUND: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The last reply spoken to its end (or given up).
static DONE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Speaks a reply in the voice chosen in "Who thinks" (`brain.json`).
pub fn speak(text: &str) {
    speak_with(&crate::brain::Brain::load(), text);
}

/// Speaks `text` with `brain`'s voice; a server voice falls back to the
/// system's when the server cannot be reached or none is set.
pub fn speak_with(brain: &crate::brain::Brain, text: &str) {
    let text: String = text.trim().chars().take(600).collect();
    if text.is_empty() {
        return;
    }
    let speech = brain.speech();
    hush();
    let me = REPLY.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let Some(speech) = speech else {
        speak_system(&text);
        DONE.store(me, std::sync::atomic::Ordering::SeqCst);
        return;
    };
    std::thread::spawn(move || {
        if let Err(e) = speak_server(&speech, &text, me) {
            eprintln!("voice: the server's voice failed ({}); the system's speaks", e);
            if REPLY.load(std::sync::atomic::Ordering::SeqCst) == me {
                speak_system(&text);
            }
        }
        DONE.store(me, std::sync::atomic::Ordering::SeqCst);
    });
}

/// Speaks with a service and says what went wrong, without the system's voice in its place.
pub fn try_speech(speech: &crate::brain::Speech, text: &str) -> Result<(), String> {
    hush();
    let me = REPLY.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let r = speak_server(speech, text, me);
    DONE.store(me, std::sync::atomic::Ordering::SeqCst);
    r
}

/// A WAV made while it was being sent has no true length in it; players want one.
fn whole_wav(mut b: Vec<u8>) -> Result<Vec<u8>, String> {
    if b.len() < 12 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err(tr!("the answer is not a WAV").into());
    }
    let size = |n: usize| u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes();
    let all = size(b.len() - 8);
    b[4..8].copy_from_slice(&all);
    let mut at = 12;
    while at + 8 <= b.len() {
        let n = u32::from_le_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
        let left = b.len() - at - 8;
        if &b[at..at + 4] == b"data" {
            if n > left || n == 0 {
                b[at + 4..at + 8].copy_from_slice(&size(left));
            }
            break;
        }
        at = at.saturating_add(8).saturating_add(n).saturating_add(n % 2);
    }
    Ok(b)
}

/// The reply as it is said: signs that a voice cannot read become words (`voice.symbols` of the
/// reply's language), or go.
pub fn spoken(text: &str) -> String {
    let language = if reply_language(text) == "ru" { lang::Lang::Russian } else { lang::Lang::English };
    let mut out = String::new();
    for c in text.chars() {
        if let Some(word) = lang::lookup_in(language, "voice.symbols", c.encode_utf8(&mut [0u8; 4])) {
            out.push_str(word);
            continue;
        }
        let word = match c {
            '⌘' => " Command ",
            '⌥' => " Option ",
            '⇧' => " Shift ",
            '⌃' => " Control ",
            '↩' | '⏎' => " Enter ",
            '→' | '←' | '•' | '·' | '|' | '*' | '`' | '#' | '_' | '~' => " ",
            c if c.is_alphanumeric() || c.is_whitespace() || c.is_ascii_punctuation() || "«»“”„‘’—–…".contains(c) => {
                out.push(c);
                continue;
            }
            // emoji and other pictures
            _ => " ",
        };
        out.push_str(word);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The characters a server refused: `Found 1 unsupported character(s): ['₽']`.
fn refused(error: &str) -> Vec<char> {
    let Some((_, list)) = error.split_once("unsupported character") else { return vec![] };
    list.split('\'').skip(1).step_by(2).filter_map(|s| s.chars().next()).collect()
}

/// The language of a reply for the speech model: Romanian letters, Cyrillic, else English.
/// A Romanian name in a Russian text leaves it Russian, and the other way round.
pub fn reply_language(text: &str) -> &'static str {
    let count = |of: &dyn Fn(char) -> bool| text.chars().filter(|c| of(*c)).count();
    let cyrillic = count(&|c| ('\u{0400}'..='\u{04FF}').contains(&c));
    if text.chars().any(|c| "ăâîșțşţĂÂÎȘȚŞŢ".contains(c)) && count(&|c| c.is_alphabetic()) > cyrillic * 2 {
        "ro"
    } else if cyrillic > 0 {
        "ru"
    } else {
        "en"
    }
}

/// A reply cut into sentences, short ones joined to the next, so the first
/// sounds while the next is being made.
pub fn sentences(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        cur.push(c);
        let end = matches!(c, '.' | '!' | '?' | '…' | ';') && chars.get(i + 1).map(|n| n.is_whitespace()).unwrap_or(true);
        if end && cur.trim().chars().count() >= 24 {
            out.push(cur.trim().to_string());
            cur.clear();
        }
    }
    if !cur.trim().is_empty() {
        match out.last_mut() {
            Some(last) if cur.trim().chars().count() < 12 => {
                last.push(' ');
                last.push_str(cur.trim());
            }
            _ => out.push(cur.trim().to_string()),
        }
    }
    out
}

/// Each sentence made by the server and played in turn; the next is made
/// while the one before plays.
fn speak_server(speech: &crate::brain::Speech, text: &str, me: u64) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    let lang = reply_language(text);
    let mut speech = speech.clone();
    if speech.ours && lang == "ro" {
        speech.model = "supertonic".into();
    }
    let parts = sentences(&spoken(text));
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<std::path::PathBuf, String>>(1);
    std::thread::spawn(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(20))).http_status_as_error(false).build().into();
        for (i, part) in parts.iter().enumerate() {
            if REPLY.load(Ordering::SeqCst) != me {
                return;
            }
            let ask = |part: &str| {
                let mut body = serde_json::json!({"model": speech.model, "input": part});
                if speech.ours {
                    body["language"] = lang.into();
                } else {
                    body["response_format"] = "wav".into();
                }
                if !speech.voice.is_empty() {
                    body["voice"] = speech.voice.as_str().into();
                }
                let mut ask = agent.post(&speech.url);
                if !speech.key.is_empty() {
                    ask = ask.header("Authorization", &format!("Bearer {}", speech.key));
                }
                let mut r = ask.send_json(body).map_err(|e| e.to_string())?;
                let body = r.body_mut().with_config().limit(32 << 20).read_to_vec().map_err(|e| e.to_string())?;
                if r.status() != 200 {
                    return Err(format!("HTTP {}: {}", r.status().as_u16(), String::from_utf8_lossy(&body).chars().take(200).collect::<String>()));
                }
                let p = std::env::temp_dir().join(format!("figaro-reply-{}-{}-{}.wav", std::process::id(), me, i));
                std::fs::write(&p, whole_wav(body)?).map_err(|e| e.to_string())?;
                Ok(p)
            };
            // a sign the voice cannot say costs that sign, not the whole reply
            let got = ask(part).or_else(|e| {
                let bad = refused(&e);
                if bad.is_empty() { Err(e) } else { ask(&part.replace(bad.as_slice(), " ")) }
            });
            if tx.send(got).is_err() {
                return;
            }
        }
    });
    let mut first = true;
    for got in rx {
        let p = match got {
            Ok(p) => p,
            // the first sentence failing hands the reply to the system's voice
            Err(e) if first => return Err(e),
            Err(e) => {
                eprintln!("voice: a sentence was lost ({})", e);
                continue;
            }
        };
        first = false;
        if REPLY.load(Ordering::SeqCst) == me {
            play(&p);
        }
        let _ = std::fs::remove_file(&p);
    }
    Ok(())
}

/// Plays a WAV and waits for its end; `hush` stops it.
fn play(p: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let child = std::process::Command::new("/usr/bin/afplay").arg(p).spawn();
    #[cfg(target_os = "windows")]
    let child = {
        // the path goes in an environment variable, never into the script itself
        crate::ipc::no_console(
            std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", "(New-Object System.Media.SoundPlayer $env:FIGARO_WAV).PlaySync()"])
                .env("FIGARO_WAV", p),
        )
        .spawn()
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let child: std::io::Result<std::process::Child> = Err(std::io::Error::other("no player"));
    let Ok(c) = child else { return };
    FIRST_SOUND.lock().unwrap().get_or_insert_with(std::time::Instant::now);
    now_speaking(c);
    // wait outside the lock so that `hush` can kill it
    loop {
        std::thread::sleep(std::time::Duration::from_millis(30));
        let mut g = SPEAKING.lock().unwrap();
        match g.as_mut().map(|c| c.try_wait()) {
            Some(Ok(None)) => continue,
            _ => {
                g.take();
                return;
            }
        }
    }
}

/// A Russian or Romanian reply on a Mac whose voice speaks another language: the first voice
/// of that language installed (Milena, Ioana), so the reply is not read with a foreign
/// accent. None: the system's own voice.
#[cfg(target_os = "macos")]
fn own_voice(text: &str) -> Option<&'static str> {
    static VOICES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    static FOUND: std::sync::OnceLock<[Option<String>; 2]> = std::sync::OnceLock::new();
    let k = if mostly_cyrillic(text) {
        0
    } else if reply_language(text) == "ro" {
        1
    } else {
        return None;
    };
    if lang::system_speaks(["ru", "ro"][k]) {
        return None;
    }
    let found = FOUND.get_or_init(|| {
        let list = VOICES.get_or_init(|| {
            std::process::Command::new("/usr/bin/say").args(["-v", "?"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
        });
        [first_voice(list, "ru_"), first_voice(list, "ro_")]
    });
    found[k].as_deref()
}

/// The name of the first voice of a locale (`ru_`, `ro_`) in the list `say -v ?` prints.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn first_voice(list: &str, prefix: &str) -> Option<String> {
    list.lines().find_map(|l| {
        let (head, _) = l.split_once('#').unwrap_or((l, ""));
        let mut words = head.split_whitespace();
        let locale = words.next_back()?;
        if !locale.starts_with(prefix) {
            return None;
        }
        // the name ends where "(Russian (Russia))" in the system's language or the locale begins
        let name = head.split(" (").next().unwrap_or(head).trim();
        let name = if name.ends_with(locale) { name.trim_end_matches(locale).trim() } else { name };
        (!name.is_empty()).then(|| name.to_string())
    })
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn mostly_cyrillic(text: &str) -> bool {
    let (mut ru, mut latin) = (0, 0);
    for c in text.chars().filter(|c| c.is_alphabetic()) {
        if ('\u{0400}'..='\u{04FF}').contains(&c) {
            ru += 1;
        } else if c.is_ascii_alphabetic() {
            latin += 1;
        }
    }
    ru > latin
}

#[cfg(test)]
mod own_voice_tests {
    use super::{first_voice, mostly_cyrillic, reply_language};

    #[test]
    fn a_russian_or_romanian_reply_finds_its_voice() {
        let list = "Samantha            en_US    # Hello! My name is Samantha.\nMilena (Русский (Россия)) ru_RU    # Здравствуйте!\nYuri                ru_RU    # Привет\nIoana               ro_RO    # Bună! Mă numesc Ioana.\n";
        assert_eq!(first_voice(list, "ru_").as_deref(), Some("Milena"));
        assert_eq!(first_voice(list, "ro_").as_deref(), Some("Ioana"));
        assert_eq!(first_voice("Yuri                ru_RU    # Привет\n", "ru_").as_deref(), Some("Yuri"));
        assert_eq!(first_voice("Samantha            en_US    # Hello\n", "ru_"), None);
        assert!(mostly_cyrillic("Готово: открыл Word и создал документ."));
        assert!(!mostly_cyrillic("Done: opened Word."));
        assert_eq!(reply_language("Gata: am deschis Notițele."), "ro");
    }
}

fn speak_system(text: &str) {
    if text.trim().is_empty() {
        return;
    }
    let t: String = text.chars().take(600).collect();
    #[cfg(target_os = "macos")]
    {
        // after `--` a reply that starts with «-o» is spoken, not taken as an option
        let mut say = std::process::Command::new("/usr/bin/say");
        if let Some(v) = own_voice(&t) {
            say.args(["-v", v]);
        }
        if let Ok(c) = say.arg("--").arg(t).spawn() {
            now_speaking(c);
        }
    }
    #[cfg(target_os = "windows")]
    {
        // the text goes in an environment variable, never into the script itself
        if let Ok(c) = crate::ipc::no_console(&mut std::process::Command::new("powershell.exe"))
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak($env:FIGARO_SAY)",
            ])
            .env("FIGARO_SAY", t)
            .spawn()
        {
            FIRST_SOUND.lock().unwrap().get_or_insert_with(std::time::Instant::now);
            now_speaking(c);
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = t;
}

// ---------------------------------------------------------------------------
// Local Whisper (whisper.cpp, on the Mac with Metal): no key, no internet.

use std::path::PathBuf;
#[cfg(any(target_os = "macos", feature = "local-whisper"))]
use std::sync::OnceLock;

/// Why this program cannot run Whisper on this computer, whatever model there is; None: it can.
fn no_whisper() -> Option<&'static str> {
    if !cfg!(any(target_os = "macos", feature = "local-whisper")) {
        return Some(tr!("This copy of Figaro cannot turn speech into text by itself. The one from figaro.md can, without a key"));
    }
    // the Windows release is built for these (GGML_NATIVE is off): without them the ear would
    // fall at the first phrase
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    if !(is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("f16c") && is_x86_feature_detected!("bmi2")) {
        return Some(tr!("The processor of this computer is too old for Figaro to recognize speech on it"));
    }
    None
}

/// The folder with our own models. On Windows the page “Dictation” downloads them there.
fn models_folder() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        crate::ear::use_ear_folder();
        dictation::models::own_folder()
    }
    #[cfg(not(target_os = "windows"))]
    crate::datadir::dir().join("models")
}

/// The files `*.bin` in our own models folder.
fn own_models() -> Vec<PathBuf> {
    std::fs::read_dir(models_folder())
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "bin")).collect())
        .unwrap_or_default()
}

/// A Whisper model other programs share, best first.
fn shared_model() -> Option<PathBuf> {
    let folder = dirs::home_dir()?.join(".cache/whisper");
    ["ggml-large-v3-turbo-q5_0.bin", "ggml-large-v3-turbo.bin", "ggml-small.bin", "ggml-base.bin"].iter().map(|n| folder.join(n)).find(|p| p.exists())
}

/// What turns speech into text.
#[derive(Clone, Debug, PartialEq)]
pub enum Recognizer {
    /// The one that comes with the program, for these languages.
    Quick(Vec<&'static str>),
    /// A Whisper model on this computer.
    Model(PathBuf),
    /// The transcription service of the settings.
    Service,
}

/// Is a service set: a key for OpenAI, or an address of another one, which may need no key.
fn service_set(s: &crate::settings::Settings) -> bool {
    !s.openai_key().is_empty() || !s.stt_url.contains("api.openai.com")
}

/// What recognizes speech with these settings; None: nothing can.
pub fn recognizer(s: &crate::settings::Settings) -> Option<Recognizer> {
    let quick = dictation::quick::languages(None, &homes(s)).map(Recognizer::Quick);
    if s.stt_quick && quick.is_some() {
        return quick;
    }
    let service = service_set(s);
    if no_whisper().is_some() {
        return service.then_some(Recognizer::Service).or(quick);
    }
    let named = s.stt_local_model.trim();
    if named.is_empty() {
        let own = own_models().into_iter().next();
        // chosen by nobody, it goes before a model of another program
        let shared = if quick.is_none() { shared_model() } else { None };
        let quick_first = own.is_none() && !service;
        quick.filter(|_| quick_first).or_else(|| pick(s.stt_service, service, own, shared))
    } else {
        // the one chosen, or no other Whisper model in its place
        pick(s.stt_service, service, Some(PathBuf::from(named)).filter(|p| p.exists()), None).or(quick)
    }
}

/// The languages the person speaks, the likelier one first: the one set for dictation, the
/// program's if it was picked, the system's and, on Windows, those of the keyboard. Among them may be one that Figaro does not speak:
/// a German's phrase is not to be looked for in English only because the window is in English.
fn homes(s: &crate::settings::Settings) -> Vec<String> {
    let system = lang::system_languages();
    #[cfg(windows)]
    let system = system.into_iter().chain(lang::typed_languages()).collect();
    in_order(&s.stt_language, lang::picked_locale(), system, lang::now())
}

fn in_order(set: &str, picked: Option<&str>, system: Vec<String>, program: lang::Lang) -> Vec<String> {
    let code = |tag: &str| tag.trim().split(['-', '_']).next().unwrap_or("").to_lowercase();
    let mut all: Vec<String> = [set].into_iter().chain(picked).chain(system.iter().map(String::as_str)).map(code).filter(|c| !c.is_empty()).collect();
    if all.is_empty() {
        all.push(program.code().into());
    }
    all
}

/// The model to offer where nothing recognizes speech yet: that of the person's language for the
/// recognition that comes with the program, or a Whisper one.
#[cfg(target_os = "windows")]
pub fn offered() -> &'static dictation::models::Model {
    let first = homes(&crate::settings::Settings::load()).swap_remove(0);
    dictation::quick::to_download(&first).unwrap_or_else(|| dictation::models::model(dictation::models::DEFAULT_MODEL))
}

/// The person's choice, then our own model. On Windows a service already set goes before a model
/// some other program left: the program did not read those there, and must not leave the service unasked.
fn pick(service_chosen: bool, service: bool, own: Option<PathBuf>, shared: Option<PathBuf>) -> Option<Recognizer> {
    if service && (service_chosen || own.is_none() && cfg!(target_os = "windows")) {
        return Some(Recognizer::Service);
    }
    own.or(shared).map(Recognizer::Model).or(service.then_some(Recognizer::Service))
}

#[cfg(any(target_os = "macos", feature = "local-whisper"))]
struct Loaded {
    path: PathBuf,
    ctx: whisper_rs::WhisperContext,
}

#[cfg(any(target_os = "macos", feature = "local-whisper"))]
fn context_for(path: &PathBuf) -> Result<std::sync::MutexGuard<'static, Option<Loaded>>, String> {
    static CTX: OnceLock<Mutex<Option<Loaded>>> = OnceLock::new();
    let mut guard = CTX.get_or_init(|| Mutex::new(None)).lock().map_err(|_| tr!("Whisper is busy.").to_string())?;
    if guard.as_ref().map(|l| &l.path != path).unwrap_or(true) {
        let ctx = whisper_rs::WhisperContext::new_with_params(
            path,
            whisper_rs::WhisperContextParameters::default(),
        )
        .map_err(|e| trf!("Could not open the Whisper model {}: {}", path.display(), e))?;
        *guard = Some(Loaded { path: path.clone(), ctx });
    }
    Ok(guard)
}

#[cfg(any(target_os = "macos", feature = "local-whisper"))]
fn transcribe_local(model: &PathBuf, language: &str, samples: &[i16], rate: u32) -> Result<String, String> {
    if samples.len() < (rate as usize) / 4 {
        return Err(tr!("The recording is too short.").into());
    }
    let pcm = resample_16k(samples, rate);
    let guard = context_for(model)?;
    let loaded = guard.as_ref().ok_or(tr!("The Whisper model is not loaded."))?;
    let mut state = loaded.ctx.create_state().map_err(|e| format!("Whisper: {}", e))?;
    let mut p = whisper_rs::FullParams::new(whisper_rs::SamplingStrategy::Greedy { best_of: 1 });
    let lang = language.trim();
    p.set_language(Some(if lang.is_empty() { "auto" } else { lang }));
    p.set_n_threads(std::thread::available_parallelism().map(|n| n.get().min(8) as i32).unwrap_or(4));
    p.set_audio_ctx(audio_window(pcm.len()));
    p.set_no_context(true);
    p.set_suppress_blank(true);
    p.set_print_progress(false);
    p.set_print_realtime(false);
    p.set_print_special(false);
    p.set_print_timestamps(false);
    state.full(p, &pcm).map_err(|e| format!("Whisper: {}", e))?;
    let mut out = String::new();
    for seg in state.as_iter() {
        if let Ok(t) = seg.to_str_lossy() {
            out.push_str(&t);
        }
    }
    Ok(out.trim().to_string())
}

#[cfg(not(any(target_os = "macos", feature = "local-whisper")))]
fn transcribe_local(_: &PathBuf, _: &str, _: &[i16], _: u32) -> Result<String, String> {
    Err(no_whisper().unwrap_or_default().into())
}

/// How much sound Whisper works through, in its steps of 20 ms; 0: its usual 30 seconds, however
/// short the phrase. On a processor that is most of the wait, so a phrase that fits gets half of
/// it. A smaller window already garbles words. The Mac's graphics chip has no need of this.
#[cfg(any(target_os = "macos", feature = "local-whisper"))]
fn audio_window(samples_16k: usize) -> i32 {
    const HALF: i32 = 768;
    let fits = samples_16k <= 14 * 16_000;
    if cfg!(not(target_os = "macos")) && fits { HALF } else { 0 }
}

fn resample_16k(samples: &[i16], rate: u32) -> Vec<f32> {
    let src: Vec<f32> = samples.iter().map(|v| *v as f32 / 32768.0).collect();
    if rate == 16_000 || src.is_empty() {
        return src;
    }
    let ratio = rate as f64 / 16_000.0;
    let n = (src.len() as f64 / ratio) as usize;
    (0..n)
        .map(|i| {
            let x = i as f64 * ratio;
            let j = x as usize;
            let f = (x - j as f64) as f32;
            let a = src[j.min(src.len() - 1)];
            let b = src[(j + 1).min(src.len() - 1)];
            a + (b - a) * f
        })
        .collect()
}

/// The recognition that comes with the program. The first phrase waits for its model to be read.
fn transcribe_quick(languages: &[&str], samples: &[i16], rate: u32) -> Result<String, String> {
    use dictation::quick::Stopped;
    if samples.len() < (rate as usize) / 4 {
        return Err(tr!("The recording is too short.").into());
    }
    let limit = Duration::from_secs(20) + Duration::from_secs_f64(samples.len() as f64 / rate.max(1) as f64);
    dictation::quick::transcribe(languages, &[], &resample_16k(samples, rate), &std::sync::atomic::AtomicBool::new(false), limit).map_err(|e| match e {
        Stopped::Failed(why) => why,
        Stopped::Late | Stopped::Cancelled => tr!("Recognition took too long").into(),
    })
}

/// Why speech cannot become text, in words for the person; None: something recognizes it.
pub fn recognizer_problem(s: &crate::settings::Settings) -> Option<String> {
    if recognizer(s).is_some() {
        return None;
    }
    if let Some(why) = no_whisper() {
        return Some(why.into());
    }
    if cfg!(target_os = "macos") {
        return Some(trf!("Dictation has neither a local Whisper model nor an OpenAI key. Put a ggml-*.bin model in {}.", "~/Library/Application Support/figaro/models"));
    }
    Some(tr!("Speech cannot become text yet: download a speech model on the page “Dictation”, no key is needed").into())
}

/// Dictation for the composer: the program's own recognition, the local Whisper model or the service, as [`recognizer`] says.
pub fn dictate(s: &crate::settings::Settings, samples: &[i16], rate: u32) -> Result<String, String> {
    let text = match recognizer(s) {
        Some(Recognizer::Quick(languages)) => transcribe_quick(&languages, samples, rate),
        Some(Recognizer::Model(model)) => transcribe_local(&model, &s.stt_language, samples, rate),
        Some(Recognizer::Service) => transcribe(&s.stt_url, &s.openai_key(), &s.stt_model, &s.stt_language, samples, rate),
        None => Err(recognizer_problem(s).unwrap_or_default()),
    }?;
    Ok(words_said(&text))
}

/// What a person said of a recognized text: in a quiet room Whisper writes sounds (`*birds*`) or
/// captions of films, and neither is a command.
fn words_said(text: &str) -> String {
    let said = dictation::text::speech_only(text);
    if dictation::text::is_whisper_invention(&said) { String::new() } else { said }
}

/// Windows: what the window shows and changes of all this. The ear reads the settings again for
/// every phrase, so a choice counts from the next one, without a restart.
#[cfg(target_os = "windows")]
pub mod choice {
    use super::*;
    use crate::settings::Settings;
    use dictation::models::{Model, MODELS};

    /// Everything that could recognize speech here, and what does.
    #[derive(Default)]
    pub struct Choices {
        pub used: Option<Recognizer>,
        /// Models put into the folder by hand, or named in the settings.
        pub others: Vec<PathBuf>,
        /// Where the sound goes with the service; None: no service is set.
        pub service: Option<String>,
        /// Whisper does not run here, and why.
        pub no_whisper: Option<&'static str>,
    }

    pub fn now() -> Choices {
        let s = Settings::load();
        let ours: Vec<PathBuf> = MODELS.iter().filter_map(Model::installed).collect();
        let named = Some(PathBuf::from(s.stt_local_model.trim())).filter(|p| p.is_file());
        let mut others = if no_whisper().is_some() { Vec::new() } else { own_models() };
        others.extend(named.filter(|p| !others.contains(p)));
        others.retain(|p| !ours.contains(p));
        others.sort();
        Choices { used: recognizer(&s), others, service: service_set(&s).then(|| host(&s.stt_url).to_string()), no_whisper: no_whisper() }
    }

    /// `api.example.com` of an address.
    pub(super) fn host(url: &str) -> &str {
        let rest = url.split_once("://").map_or(url, |(_, r)| r);
        rest.split('/').next().unwrap_or(rest)
    }

    pub fn use_model(file: &std::path::Path) -> Result<(), String> {
        let file = file.to_string_lossy().into_owned();
        Settings::change(|s| (s.stt_local_model, s.stt_service, s.stt_quick) = (file, false, false))
    }

    pub fn use_service() -> Result<(), String> {
        Settings::change(|s| (s.stt_service, s.stt_quick) = (true, false))
    }

    pub fn use_quick() -> Result<(), String> {
        Settings::change(|s| (s.stt_quick, s.stt_service) = (true, false))
    }

    /// The language that decides which model the program's own recognition needs.
    pub fn first_language() -> String {
        homes(&Settings::load()).swap_remove(0)
    }

    /// Before a download: a service at work stays at work when the model's file appears.
    pub fn keep_service() -> Result<(), String> {
        let s = Settings::load();
        if !s.stt_service && recognizer(&s) == Some(Recognizer::Service) { use_service() } else { Ok(()) }
    }

    /// A model has come: it is used at once, unless a service does the work; then the person chooses.
    pub fn downloaded(model: &Model) -> Result<(), String> {
        if recognizer(&Settings::load()) == Some(Recognizer::Service) {
            return Ok(());
        }
        match model.installed() {
            _ if dictation::quick::is_ours(model) => use_quick(),
            Some(file) => use_model(&file),
            None => Ok(()),
        }
    }

    /// Deletes a model's file. If it was the one chosen, another one here takes its place.
    pub fn delete(model: &Model) -> Result<(), String> {
        let Some(file) = model.installed() else { return Ok(()) };
        std::fs::remove_file(&file).map_err(|e| e.to_string())?;
        if std::path::Path::new(Settings::load().stt_local_model.trim()) == file {
            Settings::change(|s| s.stt_local_model.clear())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_wav_sent_as_it_was_made_gets_its_length() {
        let mut w = b"RIFF\xff\xff\xff\xffWAVEfmt \x02\0\0\0\x01\0data\xff\xff\xff\xff".to_vec();
        w.extend([1, 2, 3, 4]);
        let w = super::whole_wav(w).unwrap();
        assert_eq!((&w[4..8], &w[26..30], w.len()), (&[26u8, 0, 0, 0][..], &[4u8, 0, 0, 0][..], 34));
        assert_eq!(super::whole_wav(w.clone()).unwrap(), w);
        assert!(super::whole_wav(b"{\"error\":\"no\"}".to_vec()).is_err());
    }
    #[test]
    fn replies_are_cut_into_sentences_and_their_language_known() {
        let s = super::sentences("Готово: калькулятор показал тысячу. Открыл Блокнот и написал список. Да.");
        assert_eq!(s, vec!["Готово: калькулятор показал тысячу.", "Открыл Блокнот и написал список. Да."]);
        assert_eq!(super::sentences("Ок. Done."), vec!["Ок. Done."]);
        assert_eq!(super::reply_language("Готово."), "ru");
        assert_eq!(super::reply_language("Gata, am deschis calculatorul și totul merge."), "ro");
        assert_eq!(super::reply_language("Done."), "en");
        assert_eq!(super::reply_language("Открой список и найди в нём «Recepție»."), "ru");
    }

    #[test]
    fn speech_needs_a_model_or_a_service() {
        let mut s = crate::settings::Settings { stt_local_model: "/no/such/model.bin".into(), ..Default::default() };
        if std::env::var_os("OPENAI_API_KEY").is_none() {
            assert_eq!(super::recognizer(&s), None);
            assert!(super::recognizer_problem(&s).is_some());
        }
        s.stt_url = "http://localhost:9000/v1".into();
        assert_eq!(super::recognizer(&s), Some(super::Recognizer::Service));
        assert_eq!(super::recognizer_problem(&s), None);
        s = crate::settings::Settings { api_key: "a key".into(), ..Default::default() };
        assert_eq!(super::recognizer_problem(&s), None);
    }

    #[test]
    fn a_quiet_room_is_not_a_command() {
        for noise in ["*birds singing*", "[BLANK_AUDIO]", "(music) ♪", "Thanks for watching!"] {
            assert_eq!(super::words_said(noise), "", "{noise}");
        }
        assert_eq!(super::words_said("*click* Open the notes"), "Open the notes");
    }

    #[cfg(any(target_os = "macos", feature = "local-whisper"))]
    #[test]
    fn only_a_short_phrase_gets_the_small_window() {
        let short = if cfg!(target_os = "macos") { 0 } else { 768 };
        assert_eq!(super::audio_window(3 * 16_000), short);
        assert_eq!(super::audio_window(20 * 16_000), 0);
    }

    #[test]
    fn the_language_set_goes_before_the_programs_and_the_systems() {
        let system = |all: &[&str]| all.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let english = lang::Lang::English;
        assert_eq!(super::in_order("ru", Some("fr-FR"), system(&["en-US"]), english), ["ru", "fr", "en"]);
        assert_eq!(super::in_order("", None, system(&["de-DE", "en-US"]), english), ["de", "en"]);
        assert_eq!(super::in_order(" ", None, system(&[]), english), ["en"]);
    }

    #[test]
    fn a_service_set_by_the_person_is_not_left_unasked() {
        use super::{pick, Recognizer::*};
        let file = |n: &str| Some(std::path::PathBuf::from(n));
        assert_eq!(pick(true, true, file("own"), file("shared")), Some(Service));
        // chosen, but its key is gone
        assert_eq!(pick(true, false, file("own"), None), file("own").map(Model));
        assert_eq!(pick(false, true, file("own"), None), file("own").map(Model));
        let other = if cfg!(target_os = "windows") { Some(Service) } else { file("shared").map(Model) };
        assert_eq!(pick(false, true, None, file("shared")), other);
        assert_eq!(pick(false, false, None, file("shared")), file("shared").map(Model));
        assert_eq!(pick(false, true, None, None), Some(Service));
        assert_eq!(pick(true, false, None, None), None);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn the_service_is_named_by_its_host() {
        assert_eq!(super::choice::host("https://api.openai.com/v1"), "api.openai.com");
        assert_eq!(super::choice::host("localhost:9000/v1"), "localhost:9000");
    }

    #[test]
    fn signs_a_voice_cannot_say_become_words() {
        assert_eq!(super::spoken("Выручка, млн ₽ → готово"), "Выручка, млн рублей готово");
        assert_eq!(super::spoken("Нажал ⌘S 🎉"), "Нажал Command S");
        assert_eq!(super::spoken("«Продажи» — 1 из 1."), "«Продажи» — 1 из 1.");
        assert_eq!(super::refused("HTTP 400: {\"error\": \"Found 2 unsupported character(s): ['₽', '⌘']\"}"), vec!['₽', '⌘']);
        assert!(super::refused("HTTP 500").is_empty());
    }

    #[test]
    fn a_written_wav_reads_back() {
        let samples: Vec<i16> = (0..1600).map(|i| ((i % 64) * 100 - 3200) as i16).collect();
        let (back, rate) = super::read_wav(&super::wav(&samples, 16000)).unwrap();
        assert_eq!(rate, 16000);
        assert_eq!(back, samples);
        assert!(super::read_wav(b"not a wav").is_err());
    }
}

#[cfg(all(test, target_os = "macos"))]
mod longest_tests {
    #[test]
    fn a_recording_is_as_long_at_most_as_dictation_allows() {
        assert_eq!(super::LONGEST.as_secs() as usize, dictation::audio::LONGEST_S);
    }
}
