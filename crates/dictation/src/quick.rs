//! The recognition that comes with the program: `figaro-hear` (the folder `hearing/`), a separate
//! program under a licence of its own, started here and spoken to over its input and output. It
//! needs no download for English and Russian and answers in a tenth of a second; the models of
//! the other languages are downloaded when the person chooses one of them.
//!
//! Without the program beside us (a build from crates.io) everything here answers "not here".
use crate::models::{own_folder, Model, Title};
use lang::{tr, Lang};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Another folder with the program and its models, for checks and for a build that is no bundle.
const FOLDER_OVERRIDE: &str = "FIGARO_HEARING";
const PROGRAM: &str = if cfg!(windows) { "figaro-hear.exe" } else { "figaro-hear" };
const VAD: &str = "silero-vad.onnx";
/// How often a wait for the answer looks whether it is still wanted.
const LOOK: Duration = Duration::from_millis(20);

/// A model and the languages it knows that Figaro speaks too.
pub struct Pack {
    pub langs: &'static [&'static str],
    pub model: Model,
}

/// Tells languages by the sound. Russian and English are told apart without it, so it comes
/// with the packs that are downloaded.
static BY_SOUND: Model = Model {
    id: "tinyasr-languages",
    file: "tinyasr-languages.dat",
    url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models/tinylid.bin.gz",
    bytes: 3_877_996,
    sha256: "40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876",
    title: Title { en: "TinyASR" },
    unpacked: Some(4_443_098),
    with: None,
};

/// The first one is in the package.
pub static PACKS: [Pack; 4] = [
    Pack {
        langs: &["en", "ru"],
        model: Model {
            id: "tinyasr-en-ru",
            file: "tinyasr-en-ru-uk.tzf",
            url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models/en-ru-uk.tzf.gz",
            bytes: 33_400_935,
            sha256: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
            title: Title { en: "TinyASR" },
            unpacked: Some(38_257_705),
            with: None,
        },
    },
    Pack {
        langs: &["es", "en"],
        model: Model {
            id: "tinyasr-es",
            file: "tinyasr-en-es-it-pt.tzf",
            url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models/en-es-it-pt.tzf.gz",
            bytes: 32_201_841,
            sha256: "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
            title: Title { en: "TinyASR" },
            unpacked: Some(36_923_569),
            with: Some(&BY_SOUND),
        },
    },
    Pack {
        langs: &["fr"],
        model: Model {
            id: "tinyasr-fr",
            file: "tinyasr-fr-de.tzf",
            url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models/fr-de.tzf.gz",
            bytes: 32_274_593,
            sha256: "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226",
            title: Title { en: "TinyASR" },
            unpacked: Some(37_013_290),
            with: Some(&BY_SOUND),
        },
    },
    Pack {
        langs: &["ro"],
        model: Model {
            id: "tinyasr-ro",
            file: "tinyasr-ro-sq.tzf",
            url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models/ro-sq.tzf.gz",
            bytes: 36_809_390,
            sha256: "3ded1e7a2330cf38ebabbf1521d90f91ab6f3c32fbf01be009910fc190546d91",
            title: Title { en: "TinyASR" },
            unpacked: Some(41_175_750),
            with: Some(&BY_SOUND),
        },
    },
];

/// The program and the folder with the models that came with it.
fn came() -> Option<&'static (PathBuf, PathBuf)> {
    static CAME: OnceLock<Option<(PathBuf, PathBuf)>> = OnceLock::new();
    CAME.get_or_init(|| {
        let places = match std::env::var_os(FOLDER_OVERRIDE) {
            Some(folder) => vec![(PathBuf::from(&folder).join(PROGRAM), PathBuf::from(folder))],
            None => {
                // on the PATH there is a link to the program: its own folder is where the link leads
                let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
                let beside = exe.parent()?;
                let mut all = vec![(beside.join(PROGRAM), beside.join("hearing"))];
                if cfg!(target_os = "macos") {
                    all.insert(0, (beside.join(PROGRAM), beside.parent()?.join("Resources").join("hearing")));
                }
                all
            }
        };
        places.into_iter().find(|(program, models)| program.is_file() && models.join(VAD).is_file())
    })
    .as_ref()
}

/// Whether this copy of the program has it at all.
pub fn here() -> bool {
    came().is_some()
}

fn place(model: &Model) -> Option<PathBuf> {
    let (_, folder) = came()?;
    let whole = |p: &PathBuf| std::fs::metadata(p).is_ok_and(|m| m.is_file() && Some(m.len()) == model.unpacked);
    [folder.join(model.file), own_folder().join(model.file)].into_iter().find(whole)
}

/// The model of a language, already here.
fn pack_here(code: &str) -> Option<(&'static Pack, PathBuf)> {
    PACKS.iter().filter(|p| p.langs.contains(&code)).find_map(|p| Some((p, place(&p.model)?)))
}

/// Whether there is a model of this language at all, here or to download.
pub fn speaks(code: &str) -> bool {
    PACKS.iter().any(|p| p.langs.contains(&code))
}

/// Is it one of the models listed here?
pub fn is_ours(model: &Model) -> bool {
    PACKS.iter().any(|p| p.model.id == model.id)
}

/// The model to download for a language: none when it is here already, is not among them or
/// there is nothing to run it.
pub fn to_download(code: &str) -> Option<&'static Model> {
    let wanted = PACKS.iter().find(|p| p.langs.contains(&code)).filter(|_| here())?;
    pack_here(code).is_none().then_some(&wanted.model)
}

/// The languages a phrase is looked for in, the likelier one first. `chosen` is the one the person
/// picked for dictation, `homes` the program's and the system's in order. None: the language that
/// comes first has no model here, so another engine should hear it.
pub fn languages(chosen: Option<&str>, homes: &[String]) -> Option<Vec<&'static str>> {
    settle(chosen, homes, |code| pack_here(code).is_some())
}

fn settle(chosen: Option<&str>, homes: &[String], has: impl Fn(&str) -> bool) -> Option<Vec<&'static str>> {
    let known = |code: &str| Lang::ALL.into_iter().map(Lang::code).find(|c| *c == code).filter(|c| has(c));
    if let Some(code) = chosen {
        return known(code).map(|c| vec![c]);
    }
    let mut all = vec![known(homes.first()?)?];
    // names of programs and commands are often said in English
    for code in homes[1..].iter().map(String::as_str).chain(["en"]) {
        if let Some(c) = known(code).filter(|c| !all.contains(c)) {
            all.push(c);
        }
    }
    Some(all)
}

/// The short commands of a language, which a recognizer mishears first.
fn commands(code: &str) -> Vec<&'static str> {
    let Some(lang) = Lang::ALL.into_iter().find(|l| l.code() == code) else { return Vec::new() };
    let not_alone = lang::words_of(lang, "pilot.calls_off_not_alone");
    ["pilot.yes", "dictation.answers", "pilot.go_on", "pilot.calls_off"].into_iter().flat_map(|key| lang::words_of(lang, key)).copied().filter(|w| !not_alone.contains(w)).collect()
}

fn question(langs: &[&str], names: &[String], samples: usize) -> Result<String, String> {
    use std::fmt::Write;
    let (_, folder) = came().ok_or_else(|| tr!("This copy of Figaro came without its own speech recognition").to_string())?;
    // a line is a value: a path with a line break in it would be another question
    let one_line = |s: &str| s.replace(['\n', '\r'], " ");
    let mut q = format!("vad {}\n", one_line(&folder.join(VAD).to_string_lossy()));
    if let Some(p) = place(&BY_SOUND) {
        let _ = writeln!(q, "lid {}", one_line(&p.to_string_lossy()));
    }
    for code in langs {
        let (_, path) = pack_here(code).ok_or_else(missing)?;
        let _ = writeln!(q, "lang {code} {}", one_line(&path.to_string_lossy()));
        for w in commands(code) {
            let _ = writeln!(q, "word {code} {w}");
        }
    }
    for name in names {
        let _ = writeln!(q, "name {}", one_line(name));
    }
    let _ = write!(q, "samples {samples}\n\n");
    Ok(q)
}

/// What to say when the language spoken has no model here.
pub fn missing() -> String {
    tr!("The speech model of this language is not downloaded yet: the page “Dictation” has it").into()
}

type Answer = Result<String, String>;

struct Running {
    child: Child,
    input: ChildStdin,
    answers: Receiver<Answer>,
    /// Answers still to come to questions nobody waits for any more.
    unwanted: usize,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn answer(output: &mut impl BufRead) -> Option<Answer> {
    let mut line = String::new();
    if output.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let (what, _, bytes) = (parts.next()?, parts.next()?, parts.next()?.parse::<usize>().ok()?);
    let mut text = vec![0; bytes.min(1 << 20)];
    output.read_exact(&mut text).ok()?;
    let text = String::from_utf8_lossy(&text).into_owned();
    Some(if what == "heard" { Ok(text) } else { Err(text) })
}

fn start() -> Result<Running, String> {
    let (program, _) = came().ok_or_else(|| tr!("This copy of Figaro came without its own speech recognition").to_string())?;
    let mut c = Command::new(program);
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = c.spawn().map_err(|e| format!("{PROGRAM}: {e}"))?;
    let (input, output) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
    let (tell, answers) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut output = BufReader::new(output);
        while let Some(a) = answer(&mut output) {
            if tell.send(a).is_err() {
                return;
            }
        }
    });
    Ok(Running { child, input, answers, unwanted: 0 })
}

/// Words are shown while the person speaks in recordings of these lengths, in seconds: a longer one is not recognized
/// over and over again.
pub const SHOWN_S: std::ops::RangeInclusive<f32> = 0.7..=30.0;

/// How often the shown words are renewed, in milliseconds, or as much more seldom as the engine is slower: it is busy
/// with them for a fifth of the time at most.
pub fn shown_interval_ms(last_took: u64) -> u64 {
    (last_took * 5).clamp(300, 5_000)
}

/// Why there is no text.
#[derive(Debug, PartialEq)]
pub enum Stopped {
    Cancelled,
    Late,
    Failed(String),
}

/// Turns 16,000 samples a second, one channel, into text. The program behind it stays for the
/// next phrase, with its models in memory, and ends with this one.
pub fn transcribe(langs: &[&str], names: &[String], pcm: &[f32], cancel: &AtomicBool, limit: Duration) -> Result<String, Stopped> {
    static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
    let until = Instant::now() + limit;
    let mut raw = question(langs, names, pcm.len()).map_err(Stopped::Failed)?.into_bytes();
    raw.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
    let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    // one that ended meanwhile is started again, once
    for fresh in [false, true] {
        if running.is_none() {
            *running = Some(start().map_err(Stopped::Failed)?);
        }
        let r = running.as_mut().expect("started");
        let asked = r.input.write_all(&raw).and_then(|_| r.input.flush());
        let got = match asked {
            Ok(()) => wait(r, cancel, until),
            Err(_) => None,
        };
        match got {
            Some(Err(Stopped::Late)) => {
                *running = None;
                return Err(Stopped::Late);
            }
            Some(answer) => return answer,
            None => *running = None,
        }
        if fresh {
            break;
        }
    }
    Err(Stopped::Failed(tr!("Speech recognition ended by itself").into()))
}

/// None: the program ended.
fn wait(r: &mut Running, cancel: &AtomicBool, until: Instant) -> Option<Result<String, Stopped>> {
    loop {
        match r.answers.recv_timeout(LOOK) {
            Ok(_) if r.unwanted > 0 => r.unwanted -= 1,
            Ok(a) => return Some(a.map_err(Stopped::Failed)),
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if cancel.load(Ordering::Relaxed) {
            r.unwanted += 1;
            return Some(Err(Stopped::Cancelled));
        }
        if Instant::now() > until {
            return Some(Err(Stopped::Late));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn homes(all: &[&str]) -> Vec<String> {
        all.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_first_language_decides_whether_it_hears_at_all() {
        let package = |c: &str| ["en", "ru"].contains(&c);
        assert_eq!(settle(None, &homes(&["ru", "en"]), package), Some(vec!["ru", "en"]));
        assert_eq!(settle(None, &homes(&["ru", "ro", "ru"]), package), Some(vec!["ru", "en"]));
        assert_eq!(settle(None, &homes(&["en"]), package), Some(vec!["en"]));
        // Spanish or German speech is for another engine
        assert_eq!(settle(None, &homes(&["es", "en"]), package), None);
        assert_eq!(settle(None, &homes(&["de", "en"]), package), None);
        assert_eq!(settle(None, &[], package), None);
        let all = |_: &str| true;
        assert_eq!(settle(None, &homes(&["es", "ru"]), all), Some(vec!["es", "ru", "en"]));
    }

    #[test]
    fn a_chosen_language_is_the_only_one() {
        let package = |c: &str| ["en", "ru"].contains(&c);
        assert_eq!(settle(Some("ru"), &homes(&["en"]), package), Some(vec!["ru"]));
        assert_eq!(settle(Some("fr"), &homes(&["en"]), package), None);
    }

    #[test]
    fn every_language_of_the_program_has_a_model_and_commands() {
        for l in Lang::ALL {
            assert!(PACKS.iter().any(|p| p.langs.contains(&l.code())), "{}", l.code());
            assert!(commands(l.code()).len() > 5, "{}", l.code());
        }
        assert!(!commands("en").contains(&"it"));
        // a lone "no" is lost without its hint
        assert!(commands("en").contains(&"no") && commands("ru").contains(&"нет"));
        // the Whisper models of the person's own are looked for as *.bin in the same folder
        assert!(PACKS.iter().map(|p| &p.model).chain([&BY_SOUND]).all(|m| m.unpacked.is_some() && !m.file.ends_with(".bin")));
    }

    #[test]
    fn answers_are_read_as_they_were_written() {
        let mut out = "heard ru 5\nДа.heard - 0\nfailed - 3\nbad".as_bytes();
        assert_eq!(answer(&mut out), Some(Ok("Да.".into())));
        assert_eq!(answer(&mut out), Some(Ok(String::new())));
        assert_eq!(answer(&mut out), Some(Err("bad".into())));
        assert_eq!(answer(&mut out), None);
    }

    /// With the real program: `FIGARO_HEARING=folder cargo test --release -- --ignored real_program`.
    #[test]
    #[ignore = "needs figaro-hear and its models"]
    fn the_real_program_is_started_again_and_a_cancelled_phrase_answers_nobody() {
        let go = AtomicBool::new(false);
        let long = Duration::from_secs(20);
        let silence = vec![0.0; 16_000];
        assert_eq!(transcribe(&["ru", "en"], &[], &silence, &go, long), Ok(String::new()));
        // cancelled: the next question does not get its answer
        assert_eq!(transcribe(&["ru", "en"], &[], &vec![0.0; 16_000 * 60], &AtomicBool::new(true), long), Err(Stopped::Cancelled));
        assert_eq!(transcribe(&["ru", "en"], &[], &silence, &go, long), Ok(String::new()));
        // killed from outside: started again
        let kill = if cfg!(windows) { ("taskkill", vec!["/f", "/im", PROGRAM]) } else { ("pkill", vec!["-P", Box::leak(std::process::id().to_string().into_boxed_str()) as &str, "-x", PROGRAM]) };
        assert!(Command::new(kill.0).args(kill.1).status().unwrap().success());
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(transcribe(&["ru", "en"], &[], &silence, &go, long), Ok(String::new()));
        assert_eq!(transcribe(&["ru", "en"], &[], &silence, &go, Duration::ZERO), Err(Stopped::Late));
        assert_eq!(transcribe(&["ru", "en"], &[], &silence, &go, long), Ok(String::new()));
    }
}
