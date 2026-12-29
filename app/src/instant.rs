//! Short commands the person says often, done at once without asking the planner: scrolling,
//! tabs, back and forward, zoom, copy and paste, a key. The whole phrase has to be one of them;
//! anything more ("scroll down and open the first link") goes to the planner as before. The
//! step still goes through the engine, so forbidden apps and password fields are refused there.
//! The words of every language are in `crates/lang/words`, under `instant.`.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// "Again": repeats the last such command this long after it.
const AGAIN_FOR: Duration = Duration::from_secs(15);
const SCROLL_PX: i32 = 600;
const SCROLL_LITTLE_PX: i32 = 200;

/// One command: the engine step and how it is reported.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub step: String,
    pub en: &'static str,
    /// "again" repeats it: scrolling, switching tabs, zooming
    pub again: bool,
}

static LAST: Mutex<Option<(Instant, Command)>> = Mutex::new(None);

/// The command for this phrase, if it is one. `browser`: a browser is in front, so "back" means
/// the previous page and not, say, an outdent.
pub fn command(phrase: &str, browser: bool) -> Option<Command> {
    let last = LAST.lock().unwrap().clone().filter(|(at, _)| at.elapsed() < AGAIN_FOR).map(|(_, c)| c);
    let c = parse(phrase, browser, last.as_ref())?;
    *LAST.lock().unwrap() = c.again.then(|| (Instant::now(), c.clone()));
    Some(c)
}

/// Is `w` one of the words under `instant.<key>`?
fn said(key: &str, w: &str) -> bool {
    lang::words(&format!("instant.{key}")).contains(&w)
}

fn words(phrase: &str) -> Vec<String> {
    phrase
        .to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !(c.is_alphanumeric() || c == '+' || c == '-'))
        .filter(|w| !w.is_empty() && *w != "-" && !said("filler", w))
        .map(String::from)
        .collect()
}

fn cmd(step: impl Into<String>, en: &'static str, again: bool) -> Command {
    Command { step: step.into(), en, again }
}

fn key(keys: &str, en: &'static str, again: bool) -> Command {
    cmd(format!("key {}", keys), en, again)
}

fn parse(phrase: &str, browser: bool, last: Option<&Command>) -> Option<Command> {
    let w = words(phrase);
    if w.is_empty() || w.len() > 6 {
        return None;
    }
    let little = w.iter().any(|x| said("little", x));
    let w: Vec<&str> = w.iter().map(String::as_str).filter(|x| !said("little", x)).collect();
    let s = w.join(" ");

    if said("again", &s) {
        let mut c = last?.clone();
        if let Some(px) = c.step.strip_prefix("scroll ").and_then(|n| n.parse::<i32>().ok()) {
            let size = if little { SCROLL_LITTLE_PX } else { px.abs() };
            c.step = format!("scroll {}", size * px.signum());
        }
        return Some(c);
    }

    // scrolling: a verb and a direction, "page" or not
    if w.len() >= 2 && said("scroll", w[0]) {
        let rest: Vec<&str> = w[1..].iter().copied().filter(|x| !said("scroll_filler", x)).collect();
        let down = match rest.as_slice() {
            [d] if said("down", d) => true,
            [u] if said("up", u) => false,
            _ => return None,
        };
        let px = if little { SCROLL_LITTLE_PX } else { SCROLL_PX };
        return Some(if down { cmd(format!("scroll {}", px), "Scrolled down.", true) } else { cmd(format!("scroll -{}", px), "Scrolled up.", true) });
    }

    let back = if cfg!(target_os = "windows") { "alt+left" } else { "cmd+left_bracket" };
    let forward = if cfg!(target_os = "windows") { "alt+right" } else { "cmd+right_bracket" };
    // the words under `instant.<name>`, the keys, the report, whether "again" repeats it, and
    // whether it needs a browser in front
    let commands: [(&str, &str, &'static str, bool, bool); 16] = [
        ("new_tab", "cmd+t", "Opened a new tab.", false, false),
        ("next_tab", "ctrl+tab", "Next tab.", true, false),
        ("previous_tab", "ctrl+shift+tab", "Previous tab.", true, false),
        ("close_tab", "cmd+w", "Closed the tab.", false, false),
        ("reopen_tab", "cmd+shift+t", "Reopened the tab.", false, false),
        ("back", back, "Went back.", false, true),
        ("forward", forward, "Went forward.", false, true),
        ("reload", "cmd+r", "Reloaded the page.", false, true),
        ("zoom_in", "cmd+equal", "Zoomed in.", true, false),
        ("zoom_out", "cmd+minus", "Zoomed out.", true, false),
        ("actual_size", "cmd+0", "Back to actual size.", false, false),
        ("select_all", "cmd+a", "Selected all.", false, false),
        ("copy", "cmd+c", "Copied.", false, false),
        ("paste", "cmd+v", "Pasted.", false, false),
        ("undo", "cmd+z", "Undone.", false, false),
        ("save", "cmd+s", "Saved.", false, false),
    ];
    match commands.iter().find(|(name, _, _, _, in_browser)| (browser || !in_browser) && said(name, &s)) {
        Some((_, keys, en, again, _)) => Some(key(keys, en, *again)),
        None => press(&w),
    }
}

/// "Press command shift t", "press escape": a key the person names, nothing else.
fn press(w: &[&str]) -> Option<Command> {
    if w.len() < 2 || !said("press", w[0]) {
        return None;
    }
    let mut keys = Vec::new();
    for part in w[1..].iter().flat_map(|x| x.split('+')).filter(|x| !x.is_empty() && !said("press_filler", x)) {
        keys.push(key_name(part)?);
    }
    if keys.is_empty() || keys.len() > 4 {
        return None;
    }
    Some(Command { step: format!("key {}", keys.join("+")), en: "Pressed.", again: false })
}

/// "Press Save", "click on the Save button": the name of the control, when the whole phrase says
/// nothing else. Whether there is such a control is for `ground::pressable` to see.
pub fn press_named(phrase: &str) -> Option<String> {
    let ends = |c: char| c.is_whitespace() || matches!(c, '.' | ',' | '!' | '?' | ':' | ';' | '«' | '»' | '"' | '“' | '”');
    let folded = phrase.to_lowercase().replace('ё', "е").replace('’', "'");
    let mut s = folded.trim_matches(ends);
    // a whole word or words at one end of the phrase, never a part of a word
    let first = |s: &str, w: &str| s.strip_prefix(w).filter(|r| r.starts_with(ends)).map(|r| s.len() - r.len());
    let last = |s: &str, w: &str| s.strip_suffix(w).filter(|r| r.ends_with(ends)).map(str::len);
    for w in lang::words("instant.polite_ends") {
        s = first(s, w).map_or(s, |n| &s[n..]).trim_matches(ends);
        s = last(s, w).map_or(s, |n| &s[..n]).trim_matches(ends);
    }
    let verb = lang::words("instant.press_name").iter().filter_map(|w| first(s, w)).max()?;
    s = s[verb..].trim_matches(ends);
    while let Some(n) = lang::words("instant.before_name").iter().find_map(|w| first(s, w)) {
        s = s[n..].trim_matches(ends);
    }
    if let Some(n) = lang::words("instant.after_name").iter().find_map(|w| last(s, w)) {
        s = s[..n].trim_matches(ends);
    }
    (!s.is_empty() && s.split_whitespace().count() <= 6).then(|| s.to_string())
}

/// The engine's name of a key the person says, in any language.
fn key_name(w: &str) -> Option<&'static str> {
    if let Some((_, k)) = lang::map("instant.keys").iter().find(|(spoken, _)| *spoken == w) {
        return Some(*k);
    }
    const ONE: &[&str] = &["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    const F: &[&str] = &["f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12"];
    ONE.iter().chain(F).find(|k| **k == w).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(p: &str) -> Option<String> {
        parse(p, true, None).map(|c| c.step)
    }

    #[test]
    fn whole_phrases_only() {
        assert_eq!(step("Прокрути вниз").as_deref(), Some("scroll 600"));
        assert_eq!(step("прокрути страницу немного вверх").as_deref(), Some("scroll -200"));
        assert_eq!(step("Scroll down a little, please.").as_deref(), Some("scroll 200"));
        assert_eq!(step("следующая вкладка").as_deref(), Some("key ctrl+tab"));
        assert_eq!(step("Нажми command shift T").as_deref(), Some("key cmd+shift+t"));
        assert_eq!(step("press escape").as_deref(), Some("key escape"));
        // not "delete", which on Windows deletes the selected files
        assert_eq!(step("press backspace").as_deref(), Some("key backspace"));
        // more than a command: the planner's
        assert_eq!(step("прокрути вниз и открой первую ссылку"), None);
        assert_eq!(step("нажми сохранить"), None);
        assert_eq!(step("скопируй текст письма"), None);
        assert_eq!(step("увеличь громкость"), None);
        assert_eq!(step("напечатай документ"), None);
    }

    #[test]
    fn a_control_is_named_in_every_language() {
        let named = |p: &str| press_named(p);
        for (said, name) in [
            ("Press Save", "save"),
            ("Click on the “Save” button, please.", "save"),
            ("please tap Next", "next"),
            ("click Save As", "save as"),
            ("Нажми «Сохранить»", "сохранить"),
            ("Нажми на кнопку Сохранить как, пожалуйста.", "сохранить как"),
            ("щёлкни по ссылке Подробнее", "подробнее"),
            ("Pulsa el botón Guardar", "guardar"),
            ("Haz clic en Siguiente, por favor", "siguiente"),
            ("Clique sur Enregistrer", "enregistrer"),
            ("Appuyez sur le bouton Suivant, s’il vous plaît", "suivant"),
            ("Apasă pe Salvează", "salvează"),
            ("Dă clic pe butonul Înainte", "înainte"),
        ] {
            assert_eq!(named(said).as_deref(), Some(name), "{said}");
        }
        for said in ["", "press", "нажми", "save the file", "how do I press Save", "pressure Save", "click the button in the top left corner of the second window", "open Notes"] {
            assert_eq!(named(said), None, "{said}");
        }
        // more than a name stays whole, and no control is called that
        assert_eq!(named("press Save and close the window").as_deref(), Some("save and close the window"));
    }

    #[test]
    fn back_is_a_page_only_in_a_browser() {
        assert!(parse("назад", true, None).is_some());
        assert_eq!(parse("назад", false, None), None);
        // zoom and copy work anywhere
        assert!(parse("скопируй", false, None).is_some());
    }

    #[test]
    fn again_repeats_what_can_be_repeated() {
        let down = parse("прокрути вниз", true, None).unwrap();
        assert_eq!(parse("ещё", true, Some(&down)).unwrap().step, "scroll 600");
        assert_eq!(parse("ещё немного", true, Some(&down)).unwrap().step, "scroll 200");
        let up = parse("прокрути вверх", true, None).unwrap();
        assert_eq!(parse("again", true, Some(&up)).unwrap().step, "scroll -600");
        // nothing to repeat: the planner hears it
        assert_eq!(parse("ещё", true, None), None);
        assert!(!parse("скопируй", true, None).unwrap().again);
    }
}
