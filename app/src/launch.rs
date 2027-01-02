//! Opening apps and web pages without the mouse: one `open` instead of
//! Spotlight, typing and clicks. The pilot uses it three ways:
//! - `quick`: a phrase that only says "open X" is done here, without a model;
//! - `direct`: a search on a named site or a page of the system settings, done here too;
//! - `open`: the planner's `{"do":"open …"}` step.
//!
//! Apps a person could be tricked into handing over (terminals, password
//! managers) are refused here as the engine refuses to type into them.
//!
//! The words people say, in every language, are in `crates/lang/words` under `launch.`.

use crate::{tr, trf};
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::sync::OnceLock;

/// An installed app and the names a person may call it by.
#[derive(Clone, Debug)]
pub struct App {
    /// What the person sees, in their language.
    pub name: String,
    pub path: PathBuf,
    pub bundle: String,
    names: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum Target {
    App(App),
    /// An address and the browser for it; none: the default one.
    Url(String, Option<App>),
}

impl Target {
    /// What it was, for the person.
    pub fn label(&self) -> String {
        match self {
            Target::App(a) => a.name.clone(),
            Target::Url(u, _) => u.trim_start_matches("https://").trim_start_matches("www.").trim_end_matches('/').to_string(),
        }
    }
}

/// Lower case, ё as е, letters and digits only, single spaces.
fn norm(s: &str) -> String {
    let s: String = s.to_lowercase().replace('ё', "е").chars().map(|c| if c.is_alphanumeric() || c == '.' { c } else { ' ' }).collect();
    // a full stop ends the sentence; a dot inside a word is a domain
    s.split_whitespace().map(|w| w.trim_matches('.')).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

const WIKIPEDIA: &str = "https://ru.wikipedia.org";

/// Sites people name by their spoken name: the names are the words under `launch.site.<name>`.
const SITES: &[(&str, &str)] = &[
    ("youtube", "https://www.youtube.com"),
    ("google", "https://www.google.com"),
    ("yandex", "https://ya.ru"),
    ("gmail", "https://mail.google.com"),
    ("github", "https://github.com"),
    ("vk", "https://vk.com"),
    ("wikipedia", WIKIPEDIA),
    ("kinopoisk", "https://www.kinopoisk.ru"),
    ("maps", "https://maps.google.com"),
];

/// Is `w` one of the words under `launch.<key>`?
fn said(key: &str, w: &str) -> bool {
    lang::words(&format!("launch.{key}")).contains(&w)
}

/// "browser", or a form of a word for it.
fn browser_word(w: &str) -> bool {
    said("browser", w) || lang::words("launch.browser_stem").iter().any(|stem| w.starts_with(stem))
}

/// The name macOS shows for an app people call `w`, if they call it otherwise.
fn app_word(w: String) -> String {
    lang::map("launch.app_words").iter().find(|(spoken, _)| *spoken == w).map(|(_, n)| n.to_string()).unwrap_or(w)
}

/// Search and other places whose addresses carry a long query as a matter of course.
const KNOWN_HOSTS: &[&str] = &["google", "youtube", "yandex", "ya", "bing", "duckduckgo", "wikipedia", "wiktionary", "github", "vk", "kinopoisk", "openstreetmap", "stackoverflow"];

/// Is it an address of a well-known site: search, maps, video?
pub fn known_host(host: &str) -> bool {
    // the name right before «.com», «.co.uk»: google.evil.com is evil
    let parts: Vec<&str> = host.trim_end_matches('.').split('.').collect();
    let tail = if parts.len() > 2 && matches!(parts[parts.len() - 2], "co" | "com") { 3 } else { 2 };
    parts.len() >= tail && KNOWN_HOSTS.contains(&parts[parts.len() - tail].to_lowercase().as_str())
}

/// A web address in what was said, if it is one: a known site or a domain.
pub fn site(what: &str) -> Option<String> {
    let w = norm(what);
    if let Some((_, url)) = SITES.iter().find(|(name, _)| said(&format!("site.{name}"), &w)) {
        return Some(if *url == WIKIPEDIA { format!("https://{}.wikipedia.org", lang::now().code()) } else { url.to_string() });
    }
    let one_word = !w.contains(' ');
    let tld = w.rsplit_once('.').map(|(head, t)| !head.is_empty() && t.len() >= 2 && t.chars().all(|c| c.is_ascii_alphabetic()));
    (one_word && tld == Some(true)).then(|| format!("https://{}", w))
}

/// "open X", "launch X", "open the browser X": the X, if that is all the phrase says.
fn what_to_open(phrase: &str) -> Option<String> {
    asked_for(phrase, "open")
}

/// The X of a phrase that says only "…X" after one of the words under `launch.<verbs>`.
fn asked_for(phrase: &str, verbs: &str) -> Option<String> {
    let w = norm(phrase);
    let mut words: Vec<&str> = w.split(' ').filter(|x| !said("polite", x)).collect();
    // "hi, say, could you open …?"
    while words.first().is_some_and(|x| said("lead_in", x)) {
        words.remove(0);
    }
    if !words.first().is_some_and(|x| said(verbs, x)) {
        return None;
    }
    words.remove(0);
    // "the app Notes", "the website youtube", "in the browser youtube"
    while let Some(first) = words.first().copied() {
        if said("before_name", first) || (words.len() > 1 && (browser_word(first) || said("place", first))) {
            words.remove(0);
        } else {
            break;
        }
    }
    // «youtube in the browser», «the notes app»: never all of it, as «app store» keeps its «app»
    while words.len() > 1 && matches!(words[words.len() - 1], "app" | "application" | "website" | "site") {
        words.pop();
    }
    if let Some(at) = words.iter().position(|w| *w == "in").filter(|at| *at > 0 && words.last() == Some(&"browser") && words.len() - at <= 3) {
        words.truncate(at);
    }
    // "youtube in browser" where the language has no "the": a preposition and the browser
    if words.len() > 2 && said("in", words[words.len() - 2]) && browser_word(words[words.len() - 1]) {
        words.truncate(words.len() - 2);
    }
    (!words.is_empty() && words.len() <= 3).then(|| words.join(" "))
}

/// A phrase that only asks to open an app or a site: what to open.
pub fn quick(phrase: &str) -> Option<Target> {
    let what = what_to_open(phrase)?;
    if let Some(url) = site(&what) {
        return Some(Target::Url(url, browser_in_front()));
    }
    find_app(&what).map(Target::App)
}

/// Where a search is one address: the site's name as under `launch.site.<name>`, what the person
/// is told it is, and the address the words go after.
const SEARCHES: &[(&str, &str, &str)] = &[
    ("youtube", "YouTube", "https://www.youtube.com/results?search_query="),
    ("google", "Google", "https://www.google.com/search?q="),
    ("yandex", "Yandex", "https://yandex.ru/search/?text="),
    ("github", "GitHub", "https://github.com/search?q="),
    ("wikipedia", "Wikipedia", ""),
    ("maps", "Google Maps", "https://www.google.com/maps/search/?api=1&query="),
];

/// Longer than this it is a task told in words, not something to search for.
const SEARCH_WORDS: usize = 10;

/// The pages of the system's settings people ask for by name: the words for each are under
/// `launch.settings.<name>`. On Windows, on macOS.
const SETTINGS: &[(&str, &str, &str)] = &[
    ("wifi", "ms-settings:network-wifi", "x-apple.systempreferences:com.apple.wifi-settings-extension"),
    ("bluetooth", "ms-settings:bluetooth", "x-apple.systempreferences:com.apple.BluetoothSettings"),
    ("display", "ms-settings:display", "x-apple.systempreferences:com.apple.Displays-Settings.extension"),
    ("sound", "ms-settings:sound", "x-apple.systempreferences:com.apple.Sound-Settings.extension"),
    ("battery", "ms-settings:powersleep", "x-apple.systempreferences:com.apple.Battery-Settings.extension"),
    ("storage", "ms-settings:storagesense", "x-apple.systempreferences:com.apple.settings.Storage"),
];

/// Is it one of the pages of `SETTINGS`? No other address of that kind is opened from here.
fn settings_page(url: &str) -> bool {
    SETTINGS.iter().any(|(_, win, mac)| url == *win || url == *mac)
}

/// A phrase that is one address in other words: a search on a site, a page of the system's
/// settings. What to open and what to tell the person once it is open. Nothing is searched for
/// from a private window of a browser: there the planner types the address into that window.
pub fn direct(phrase: &str, may_be_private: impl Fn() -> bool) -> Option<(Target, String)> {
    if let Some((name, url, what)) = search(phrase) {
        if may_be_private() {
            return None;
        }
        return Some((Target::Url(url, browser_in_front()), trf!("Searched {} for “{}”.", name, what)));
    }
    let (_, win, mac) = SETTINGS.iter().find(|(n, ..)| Some(*n) == settings_asked(phrase))?;
    let page = if cfg!(windows) { win } else { mac };
    Some((Target::Url(page.to_string(), None), tr!("Opened the settings.").into()))
}

/// Browsers that name themselves in the title of a window and say there when it is private:
/// «News - Google Chrome (Incognito)», «News - [InPrivate] - Edge». Firefox and Safari may not.
const TELL_PRIVATE: &[&str] = &["Google Chrome", "Edge", "Brave", "Chromium", "Vivaldi"];

/// Does the title of a browser's window say that it is an ordinary one?
pub fn tells_ordinary(title: &str) -> bool {
    let Some(tail) = TELL_PRIVATE.iter().filter_map(|b| title.rfind(b).map(|at| &title[at + b.len()..])).min_by_key(|t| t.len()) else { return false };
    let all = title.to_lowercase();
    !tail.contains(['(', '[']) && !lang::words("launch.private").iter().any(|w| all.contains(w))
}

/// "search YouTube for lofi", "search for lofi on YouTube": the site, the address, the words.
/// None when more is said than that: a second request, a longer name of a product ("Google
/// Drive"), where to search, what not to do, or words that need a choice ("the newest", "this").
/// There the planner has to look: a round of it costs less than a wrong search told as done.
fn search(phrase: &str) -> Option<(&'static str, String, String)> {
    let raw: Vec<&str> = phrase.split_whitespace().collect();
    // each word as it is compared, beside the word as it was said: «C++» stays «C++»
    let mut words: Vec<(String, &str)> = raw.iter().map(|w| (norm(w), *w)).collect();
    let polite = |w: &str| w.split(' ').all(|x| x.is_empty() || said("polite", x));
    // «te rog», but not the «te» of «te amo»
    let run = |it: &mut dyn Iterator<Item = &(String, &str)>| {
        let run: Vec<&str> = it.map(|(w, _)| w.as_str()).take_while(|w| polite(w)).collect();
        if run.len() == 1 && (1..=2).contains(&run[0].chars().count()) { 0 } else { run.len() }
    };
    let end = run(&mut words.iter().rev());
    words.truncate(words.len() - end);
    while words.first().is_some_and(|(w, _)| polite(w) || said("lead_in", w)) {
        words.remove(0);
    }
    if !words.first().is_some_and(|(w, _)| said("search", w)) {
        return None;
    }
    // the language it was asked in
    let spoken = lang::Lang::ALL.into_iter().find(|&l| lang::words_of(l, "launch.search").contains(&words[0].0.as_str())).unwrap_or(lang::now());
    words.remove(0);
    let start = run(&mut words.iter());
    words.drain(..start);
    // a search site named by the words from `at` on, and how many of them: the longest name wins
    let site_at = |words: &[(String, &str)], at: usize| {
        (1..=2).rev().filter(|n| at + n <= words.len()).find_map(|n| {
            let name = words[at..at + n].iter().map(|(w, _)| w.as_str()).collect::<Vec<_>>().join(" ");
            SEARCHES.iter().find(|(key, ..)| said(&format!("site.{key}"), &name) || said(&format!("on_site.{key}"), &name)).map(|s| (s, n))
        })
    };
    let on = |w: &str| said("on", w);
    let after = |w: &str| said("for", w);
    let first_on = usize::from(words.first().is_some_and(|(w, _)| on(w)));
    let ahead = site_at(&words, first_on).filter(|(_, n)| first_on == 1 || words.get(first_on + n).is_some_and(|(w, _)| after(w)));
    let (site, mut what) = if let Some((s, n)) = ahead {
        let what = words[first_on + n..].to_vec();
        // «search in google drive for the invoice»: the name goes on, the words come after «for»
        if !what.first().is_some_and(|(w, _)| after(w)) && what.iter().any(|(w, _)| after(w)) {
            return None;
        }
        (s, what)
    } else {
        let at = (1..words.len()).rev().find(|&i| on(&words[i].0) && site_at(&words, i + 1).is_some_and(|(_, n)| i + 1 + n == words.len()))?;
        (site_at(&words, at + 1)?.0, words[..at].to_vec())
    };
    if what.first().is_some_and(|(w, _)| after(w)) {
        what.remove(0);
    }
    if what.is_empty() || what.len() > SEARCH_WORDS || site_at(&what, 0).is_some_and(|(_, n)| n == what.len()) {
        return None;
    }
    // «google docs», but not «a book on docs»: a longer name of a product, right after the site
    if ahead.is_some() && what.first().is_some_and(|(w, _)| said("product", w)) {
        return None;
    }
    // another sentence, anything after "and" or "then", "not", "my", "in Safari", "the newest", "this"
    let more = what.iter().enumerate().any(|(i, (w, raw))| {
        let last = i + 1 == what.len();
        lang::words("pilot.and").contains(&w.as_str())
            || lang::words("pilot.not").contains(&w.as_str())
            || said("not", w)
            || said("mine", w)
            || said("then", w)
            || said("choose", w)
            || said("needs_screen", w)
            || (!last && raw.ends_with(['.', ',', ';', ':', '!', '?']))
            // a second request without an «and»: «lofi play the first»
            || (i > 0 && *raw == raw.to_lowercase() && said("act", w) && lang::words_of(spoken, "launch.act").contains(&w.as_str()))
            || (on(w) && (site_at(&what, i + 1).is_some() || what[i + 1..].iter().any(|(x, _)| said("where", x) || browser_word(x))))
    });
    if more {
        return None;
    }
    let text = what.iter().map(|(_, raw)| *raw).collect::<Vec<_>>().join(" ");
    // quotes ask for the exact words, and the sites know only the straight ones
    let text = text.replace(['“', '”', '„', '«', '»'], "\"");
    let text = text.trim_matches(|c: char| c.is_whitespace() || ",.;:!?".contains(c)).to_string();
    let base = if site.0 == "wikipedia" { format!("https://{}.wikipedia.org/w/index.php?search=", spoken.code()) } else { site.2.to_string() };
    let told = text.trim_matches('"').to_string();
    (told.chars().any(char::is_alphanumeric)).then(|| (site.1, base + &in_address(&text), told))
}

/// The words as an address takes them: everything but letters, digits and `-._~` as `%XX`, so
/// that nothing said can end the address or add to it.
fn in_address(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{:02X}", b) }).collect()
}

/// "open the Wi-Fi settings": which page of `SETTINGS`, if the phrase says only that.
fn settings_asked(phrase: &str) -> Option<&'static str> {
    let w = norm(phrase);
    let mut words: Vec<&str> = w.split(' ').filter(|x| !said("polite", x)).collect();
    while words.first().is_some_and(|x| said("lead_in", x)) {
        words.remove(0);
    }
    if !words.first().is_some_and(|x| said("open", x)) {
        return None;
    }
    let named = words[1..].iter().filter(|x| said("settings", x)).count();
    let rest: Vec<&str> = words[1..].iter().copied().filter(|x| !said("settings", x) && !said("settings_filler", x)).collect();
    let rest = rest.join(" ");
    SETTINGS.iter().map(|(n, ..)| *n).find(|n| named == 1 && said(&format!("settings.{n}"), &rest))
}

/// The app of "open Notes and write …": it is opened before the planner looks, which saves a
/// whole round. Only an app by its exact name. Not a browser: the planner opens the page
/// itself in one step. Not when the rest is about what is on the screen now ("… and write
/// down what this page says"): the planner has to see that first.
pub fn first(phrase: &str) -> Option<App> {
    let words: Vec<&str> = phrase.split_whitespace().collect();
    let joins = |w: &str| ["pilot.and", "launch.then"].iter().any(|k| lang::words(k).contains(&norm(w).as_str()));
    let (what, rest) = (1..words.len()).filter(|&i| words[i - 1].ends_with(['.', ',', ';', ':', '!', '?']) || joins(words[i])).find_map(|i| Some((what_to_open(&words[..i].join(" "))?, &words[i..])))?;
    if site(&what).is_some() || rest.iter().all(|w| joins(w) || said("polite", &norm(w))) || rest.iter().any(|w| said("needs_screen", &norm(w))) {
        return None;
    }
    exact_app(&what).filter(|a| site(&a.name).is_none() && crate::forbidden::name(&a.bundle).is_none() && !is_browser(&a.bundle))
}

/// A phrase that only asks to close an app: which one.
pub fn quick_quit(phrase: &str) -> Option<App> {
    let what = asked_for(phrase, "quit")?;
    // only the app's own name: "close the note" means one note, and a guess would quit all of Notes
    exact_app(&what)
}

/// The app with exactly this name, or one of the words people say for it.
fn exact_app(what: &str) -> Option<App> {
    let w = norm(what.trim_end_matches(".app"));
    let w = app_word(w);
    apps().iter().find(|a| !w.is_empty() && a.names.contains(&w)).cloned()
}

/// How a name sounds: its consonants in Latin letters, doubled ones once. Speech comes in other
/// letters than the name is written in: SlideBox said in Cyrillic letters sounds the same.
fn sound(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().replace("ph", "f").replace("ck", "k").chars() {
        let l = match c {
            'б' => "b", 'в' | 'w' => "v", 'г' => "g", 'д' => "d", 'ж' => "j", 'з' => "z", 'к' | 'c' | 'q' => "k", 'л' => "l", 'м' => "m", 'н' => "n", 'п' => "p", 'р' => "r", 'с' => "s",
            'т' => "t", 'ф' => "f", 'х' => "h", 'ц' => "ts", 'ч' => "ch", 'ш' | 'щ' => "sh", 'x' => "ks",
            'a' | 'e' | 'i' | 'o' | 'u' | 'y' => "",
            c if c.is_ascii_alphanumeric() => {
                if !out.ends_with(c) {
                    out.push(c);
                }
                continue;
            }
            _ => "",
        };
        if !out.ends_with(l) || l.is_empty() {
            out.push_str(l);
        }
    }
    out
}

/// The app called `what`, among the installed ones.
pub fn find_app(what: &str) -> Option<App> {
    let w = norm(what.trim_end_matches(".app"));
    if w.is_empty() {
        return None;
    }
    if browser_word(&w) {
        return default_browser();
    }
    let w = app_word(w);
    let all = apps();
    all.iter()
        .find(|a| a.names.contains(&w))
        // "calculat" for "calculator", a word without its ending: the stem, at least 5 letters
        .or_else(|| {
            let stem: String = w.chars().take(w.chars().count().saturating_sub(1).max(5)).collect();
            (stem.chars().count() >= 5).then(|| all.iter().find(|a| a.names.iter().any(|n| n.starts_with(&stem)))).flatten()
        })
        // the only one that sounds so
        .or_else(|| {
            let said = sound(&w);
            let mut same = all.iter().filter(|a| a.names.iter().any(|n| sound(n) == said));
            same.next().filter(|_| said.len() >= 5 && same.next().is_none())
        })
        .cloned()
}

/// Opens it. What to tell the person, or why not.
pub fn open(t: &Target) -> Result<String, String> {
    match t {
        Target::Url(u, browser) => {
            if !(u.starts_with("https://") || u.starts_with("http://") || settings_page(u)) {
                return Err(format!("only web addresses are opened, not «{}»", u));
            }
            match browser {
                Some(b) => run_open(&["-a", &b.path.to_string_lossy(), u.as_str()])?,
                None => run_open(&[u.as_str()])?,
            }
            Ok(trf!("Opened {}.", t.label()))
        }
        Target::App(a) => {
            if let Some(kind) = crate::forbidden::name(&a.bundle) {
                return Err(trf!("I do not open “{}” ({}): it is off limits ({})", a.name, a.bundle, kind));
            }
            run_open(&["-a", &a.path.to_string_lossy()])?;
            Ok(trf!("Opened {}.", a.name))
        }
    }
}

/// The browsers' own pages: the scheme, and the browser it names (`about:` names none).
const OWN_PAGES: &[(&str, &str)] = &[("chrome://", "Google Chrome"), ("edge://", "Microsoft Edge"), ("brave://", "Brave Browser"), ("vivaldi://", "Vivaldi"), ("opera://", "Opera"), ("about:", "")];

/// Is it a page of the browser itself, such as `chrome://settings`? Not one that closes or
/// breaks the browser.
pub fn own_page(url: &str) -> bool {
    let Some(rest) = OWN_PAGES.iter().find_map(|(scheme, _)| url.strip_prefix(scheme)) else { return false };
    let page = rest.split(['/', '?', '#']).next().unwrap_or("").to_lowercase();
    !page.is_empty() && !url.contains(char::is_whitespace) && !["quit", "restart", "kill", "hang", "crash"].iter().any(|w| page.contains(w))
}

/// Does the browser with this bundle id open the page of its own at `url`?
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn has_page(bundle: &str, url: &str) -> bool {
    let b = bundle.to_lowercase();
    match url.split(':').next().unwrap_or("") {
        "about" => true,
        // every browser built on Chromium takes it for its own
        "chrome" => !["safari", "firefox", "mozilla", "webkit"].iter().any(|w| b.contains(w)),
        name => b.contains(name),
    }
}

/// The browser for a page of its own: the one in front, else the one the address names.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn browser_with(url: &str) -> Option<App> {
    let named = OWN_PAGES.iter().find(|(scheme, _)| url.starts_with(scheme)).map_or("", |(_, name)| name);
    browser_in_front().filter(|b| has_page(&b.bundle, url)).or_else(|| exact_app(named)).or_else(|| default_browser().filter(|b| has_page(&b.bundle, url)))
}

/// `https://… in Firefox`: the address and the browser's name, if one is given.
pub fn address(arg: &str) -> (&str, Option<&str>) {
    let a = arg.trim();
    match a.split_once(char::is_whitespace) {
        Some((url, rest)) if url.starts_with("http") || own_page(url) => match rest.trim().strip_prefix("in ") {
            Some(b) if !b.trim().is_empty() => (url, Some(b.trim())),
            _ => (a, None),
        },
        _ => (a, None),
    }
}

/// The planner's `open …`: a web address or an app's name. An address goes to the browser
/// named with it, else to the one in front: the person is looking at it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn target(arg: &str) -> Result<Target, String> {
    let (a, named) = address(arg);
    if own_page(a) {
        let browser = match named {
            Some(n) => find_app(n).filter(|b| is_browser(&b.bundle)),
            None => browser_with(a),
        };
        return browser.map(|b| Target::Url(a.to_string(), Some(b))).ok_or_else(|| format!("no browser for «{}» is installed", a));
    }
    if a.starts_with("http://") || a.starts_with("https://") {
        let browser = match named {
            Some(n) => Some(find_app(n).filter(|b| is_browser(&b.bundle)).ok_or_else(|| format!("no browser called «{}» is installed", n))?),
            None => browser_in_front(),
        };
        return Ok(Target::Url(a.to_string(), browser));
    }
    if let Some(u) = site(a) {
        return Ok(Target::Url(u, browser_in_front()));
    }
    find_app(a).map(Target::App).ok_or_else(|| format!("no app called «{}» is installed", a))
}

/// A program already running under this name, installed or not (one started from a
/// developer's folder reads as «Electron»), is shown and brought to the front, also when it
/// was hidden (Cmd+H) or all its windows were minimized. What to tell the person, if found.
#[cfg(target_os = "macos")]
pub fn show_running(name: &str) -> Option<Result<String, String>> {
    use objc2_app_kit::{NSApplicationActivationOptions, NSApplicationActivationPolicy, NSWorkspace};
    let want = norm(name);
    if want.chars().count() < 3 {
        return None;
    }
    let apps = NSWorkspace::sharedWorkspace().runningApplications();
    let apps: Vec<_> = apps.iter().filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular).collect();
    let file = |u: Option<objc2::rc::Retained<objc2_foundation::NSURL>>| u.and_then(|u| u.path()).map(|p| p.to_string()).unwrap_or_default();
    let stem = |p: &str| norm(std::path::Path::new(p).file_stem().and_then(|s| s.to_str()).unwrap_or(""));
    let named = |a: &objc2_app_kit::NSRunningApplication| {
        a.localizedName().is_some_and(|n| norm(&n.to_string()) == want) || stem(&file(a.executableURL())) == want || stem(&file(a.bundleURL())) == want
    };
    // else the only one whose folder carries the name: …/my-slides/node_modules/electron/…
    let in_folder: Vec<_> = apps.iter().filter(|a| norm(&file(a.bundleURL()).replace('/', " ")).split(' ').any(|w| w == want)).collect();
    let app = apps.iter().find(|a| named(a)).or_else(|| (in_folder.len() == 1).then(|| in_folder[0]))?;
    let bundle = app.bundleIdentifier().map(|b| b.to_string()).unwrap_or_default();
    let shown = app.localizedName().map(|n| n.to_string()).unwrap_or_else(|| name.to_string());
    if let Some(kind) = crate::forbidden::name(&bundle) {
        return Some(Err(trf!("I do not open “{}” ({}): it is off limits ({})", shown, bundle, kind)));
    }
    app.unhide();
    #[allow(deprecated)]
    let front = app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
    Some(if front { Ok(trf!("Opened {}.", shown)) } else { Err(format!("«{}» is running but did not come to the front", shown)) })
}

fn run_open(args: &[&str]) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("/usr/bin/open").args(args).output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        // only addresses get here on Windows: no apps are listed. Not through `cmd`, which takes
        // the `&` and `%` of an address for its own
        let [address] = args else { return Err("only an address is opened here".into()) };
        crate::desktop::launch(address).map(|_| ())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = args;
        Err("opening directly is not supported here".into())
    }
}

/// Waits until `t` is in front, at most `limit`. A page counts once its browser is.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn wait_front(t: &Target, limit: std::time::Duration, stopped: impl Fn() -> bool) -> bool {
    #[cfg(target_os = "macos")]
    {
        let want = match t {
            Target::App(a) => Some(a.bundle.clone()),
            Target::Url(_, Some(b)) => Some(b.bundle.clone()),
            Target::Url(_, None) => default_browser().map(|b| b.bundle),
        };
        let start = std::time::Instant::now();
        while start.elapsed() < limit && !stopped() {
            if want.is_some() && front_bundle() == want {
                // the window needs a moment after its app comes forward; a page, to load
                let settle = if matches!(t, Target::Url(..)) { 1500 } else { 300 };
                let there = std::time::Instant::now();
                while there.elapsed().as_millis() < settle && !stopped() {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (t, limit, stopped);
    false
}

/// Asks the app to quit, as its own menu does. What to tell the person.
#[cfg(target_os = "macos")]
pub fn quit(a: &App) -> String {
    use objc2_app_kit::NSRunningApplication;
    use objc2_foundation::NSString;
    let id = NSString::from_str(&a.bundle);
    let running = || NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
    if running().is_empty() {
        return trf!("{} is not open.", a.name);
    }
    for r in running().iter() {
        r.terminate();
    }
    let t0 = std::time::Instant::now();
    while t0.elapsed() < std::time::Duration::from_secs(2) {
        if running().iter().all(|r| r.isTerminated()) {
            return trf!("Closed {}.", a.name);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // its question is for the person to see
    let _ = run_open(&["-a", &a.path.to_string_lossy()]);
    trf!("{} is still open: it may be asking about unsaved work.", a.name)
}

/// No apps are listed here, so there is nothing to close by name.
#[cfg(not(target_os = "macos"))]
pub fn quit(_: &App) -> String {
    String::new()
}

// ---------------------------------------------------------------- macOS

#[cfg(target_os = "macos")]
fn apps() -> &'static [App] {
    static APPS: OnceLock<Vec<App>> = OnceLock::new();
    APPS.get_or_init(|| {
        let mut dirs = vec![
            PathBuf::from("/Applications"),
            PathBuf::from("/Applications/Utilities"),
            PathBuf::from("/System/Applications"),
            PathBuf::from("/System/Applications/Utilities"),
            PathBuf::from("/System/Library/CoreServices"),
        ];
        if let Some(h) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(h).join("Applications"));
        }
        let mut out = Vec::new();
        for d in dirs {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "app") {
                    if let Some(a) = app_at(&p) {
                        out.push(a);
                    }
                }
            }
        }
        out
    })
}

#[cfg(not(target_os = "macos"))]
fn apps() -> &'static [App] {
    &[]
}

#[cfg(target_os = "macos")]
fn app_at(p: &std::path::Path) -> Option<App> {
    use objc2_foundation::{NSBundle, NSFileManager, NSString};
    let path = NSString::from_str(&p.to_string_lossy());
    let bundle = NSBundle::bundleWithPath(&path)?.bundleIdentifier()?.to_string();
    let file = p.file_stem()?.to_string_lossy().to_string();
    // the name in the person's language, as Finder shows it: "Notizen" for Notes.app in German
    let shown = NSFileManager::defaultManager().displayNameAtPath(&path).to_string();
    let shown = shown.trim_end_matches(".app").to_string();
    let mut names = vec![norm(&file), norm(&shown)];
    names.dedup();
    Some(App { name: shown, path: p.to_path_buf(), bundle, names })
}

#[cfg(target_os = "macos")]
fn default_browser() -> Option<App> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSString, NSURL};
    let url = NSURL::URLWithString(&NSString::from_str("https://example.com"))?;
    let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&url)?;
    let path = app.path()?.to_string();
    app_at(std::path::Path::new(&path))
}

#[cfg(not(target_os = "macos"))]
fn default_browser() -> Option<App> {
    None
}

/// Does it open web addresses, by its own word to macOS? Other programs say so too (chats,
/// editors), so its name has to be a browser's as well.
#[cfg(target_os = "macos")]
fn is_browser(bundle: &str) -> bool {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSBundle, NSString, NSURL};
    if !crate::pilot::in_browser(&serde_json::json!({"bundle": bundle})) {
        return false;
    }
    let Some(url) = NSURL::URLWithString(&NSString::from_str("https://example.com")) else { return false };
    NSWorkspace::sharedWorkspace().URLsForApplicationsToOpenURL(&url).iter().any(|a| NSBundle::bundleWithURL(&a).and_then(|b| b.bundleIdentifier()).is_some_and(|b| b.to_string() == bundle))
}

#[cfg(not(target_os = "macos"))]
fn is_browser(_: &str) -> bool {
    false
}

/// The browser the person is looking at, if one is in front.
#[cfg(target_os = "macos")]
fn browser_in_front() -> Option<App> {
    let app = front_app()?;
    let path = app.bundleURL()?.path()?.to_string();
    app_at(std::path::Path::new(&path)).filter(|a| is_browser(&a.bundle))
}

#[cfg(not(target_os = "macos"))]
fn browser_in_front() -> Option<App> {
    None
}

/// "Back" is the previous page here. On Windows Alt+← means back in every app that has a back,
/// so it is taken as one.
pub fn browser_front() -> bool {
    cfg!(target_os = "windows") || browser_in_front().is_some()
}

#[cfg(target_os = "macos")]
pub fn page_in(t: &Target) -> Option<crate::engine::macos::Front> {
    crate::engine::macos::browser_page(browser_pid(t)?)
}

#[cfg(target_os = "macos")]
pub fn browser_pid(t: &Target) -> Option<i32> {
    use objc2_app_kit::NSRunningApplication;
    use objc2_foundation::NSString;
    let Target::Url(_, browser) = t else { return None };
    let bundle = browser.clone().or_else(default_browser)?.bundle;
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(&bundle)).iter().next().map(|a| a.processIdentifier())
}

#[cfg(target_os = "macos")]
pub fn bring_browser(t: &Target, stopped: impl Fn() -> bool) -> bool {
    let Target::Url(_, browser) = t else { return false };
    let Some(app) = browser.clone().or_else(default_browser) else { return false };
    if front_bundle().as_deref() == Some(app.bundle.as_str()) {
        return true;
    }
    if run_open(&["-a", &app.path.to_string_lossy()]).is_err() {
        return false;
    }
    let bundle = app.bundle.clone();
    wait_front(&Target::App(app), std::time::Duration::from_secs(3), stopped);
    front_bundle() == Some(bundle)
}

#[cfg(target_os = "macos")]
fn front_app() -> Option<objc2::rc::Retained<objc2_app_kit::NSRunningApplication>> {
    objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(crate::engine::macos::front_pid()?)
}

#[cfg(target_os = "macos")]
fn front_bundle() -> Option<String> {
    front_app()?.bundleIdentifier().map(|b| b.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_open_request_is_quick() {
        assert_eq!(what_to_open("Открой, пожалуйста, Калькулятор.").as_deref(), Some("калькулятор"));
        assert_eq!(what_to_open("открой браузер YouTube").as_deref(), Some("youtube"));
        assert_eq!(what_to_open("открой ютуб в браузере").as_deref(), Some("ютуб"));
        assert_eq!(what_to_open("Открой пожалуйста браузер YouTube и поставь музыку"), None);
        assert_eq!(what_to_open("напиши привет"), None);
        for (said, what) in [
            ("Open Calculator, please.", "calculator"),
            ("open the notes app", "notes"),
            ("Open App Store", "app store"),
            ("launch my calendar", "calendar"),
            ("open YouTube in the browser", "youtube"),
            ("open the browser", "browser"),
            ("open the website github.com", "github.com"),
        ] {
            assert_eq!(what_to_open(said).as_deref(), Some(what), "{said}");
        }
        assert_eq!(what_to_open("open Notes and write hello"), None);
        assert_eq!(what_to_open("start the music"), None);
        assert_eq!(what_to_open("Привет, скажи, пожалуйста, можешь открыть слайдбокс?").as_deref(), Some("слайдбокс"));
        assert_eq!(what_to_open("deschide slidebox").as_deref(), Some("slidebox"));
    }

    #[test]
    fn a_search_on_a_named_site_is_one_address() {
        let url = |said: &str| search(said).map(|(_, url, _)| url);
        for said in [
            "search YouTube for lofi beats",
            "Search for lofi beats on YouTube, please.",
            "could you search on youtube for lofi beats",
            "caută pe YouTube lofi beats",
            "Caută, te rog, lofi beats pe youtube",
            "поищи на ютубе lofi beats",
            "Найди lofi beats на YouTube",
            "busca lofi beats en YouTube",
            "busca en youtube lofi beats",
            "cherche lofi beats sur YouTube",
            "cherche sur YouTube lofi beats, s'il te plaît",
        ] {
            assert_eq!(url(said).as_deref(), Some("https://www.youtube.com/results?search_query=lofi%20beats"), "{said}");
        }
        for (said, want) in [
            ("search Google Maps for pizza", "https://www.google.com/maps/search/?api=1&query=pizza"),
            ("поищи в гугле погоду", "https://www.google.com/search?q=%D0%BF%D0%BE%D0%B3%D0%BE%D0%B4%D1%83"),
            // nothing said adds to the address or ends it
            ("search google for C++ R&D#1 100%", "https://www.google.com/search?q=C%2B%2B%20R%26D%231%20100%25"),
            ("search github for rust \"ui\"|calc", "https://github.com/search?q=rust%20%22ui%22%7Ccalc"),
            ("busca te amo en YouTube", "https://www.youtube.com/results?search_query=te%20amo"),
            // the exact words, in the quotes the sites know
            ("search google for “tom yum soup”.", "https://www.google.com/search?q=%22tom%20yum%20soup%22"),
            ("search google for hotels in Paris", "https://www.google.com/search?q=hotels%20in%20Paris"),
            // in the language it was asked in, whatever the language of the windows
            ("search wikipedia for octopus", "https://en.wikipedia.org/w/index.php?search=octopus"),
            ("busca en wikipedia pulpo", "https://es.wikipedia.org/w/index.php?search=pulpo"),
        ] {
            assert_eq!(url(said).as_deref(), Some(want), "{said}");
        }
        for said in [
            // an «and» may begin a second request: the planner tells them apart
            "search youtube for tom and jerry",
            "search google for pizza near me and email it to Anna",
            "найди на ютубе лофи и перешли Анне",
            // a longer name: another product, where the words may be private
            "search in google drive for the invoice",
            "search on google docs contract",
            "search in google workspace admin for the invoice",
            "найди в гугл документах договор",
            "найди в гугл диске договор",
            "search on github issues crash",
            "busca en google fotos playa",
            // where to search, whose, and what not to do
            "search on YouTube for lofi in Safari",
            "search google for lofi in a new tab",
            "найди на ютубе лофи в новой вкладке",
            "search google for my invoices",
            "найди рецепт борща не в гугле",
            "busca lofi no en YouTube",
            "cherche lofi pas sur YouTube",
            "caută lofi nu pe YouTube",
            // more is asked than a search
            "search YouTube for lofi and play the first one",
            "search youtube for lofi, open the second video",
            "search youtube for lofi then like it",
            "search youtube for lofi; close the tab",
            "caută pe YouTube lofi și pornește primul",
            "caută pe youtube lofi apoi dă play",
            "найди на ютубе лофи и включи",
            "busca lofi en YouTube y abre el primero",
            "cherche lofi sur YouTube et lance la première",
            // a choice, or what is on the screen
            "search YouTube for the newest video of NASA",
            "найди на ютубе последнее видео NASA",
            "caută pe Google acest produs",
            "search google for the selected text",
            // no site, two sites, nothing to search for
            "search for lofi beats",
            "caută contractul",
            "search youtube",
            "search on youtube",
            "search for google on youtube and on github",
            "search my mail for the invoice",
        ] {
            assert_eq!(url(said), None, "{said}");
        }
    }

    #[test]
    fn a_search_leaves_a_private_window_to_the_planner() {
        for yes in ["News - Google Chrome", "News - Google Chrome - Anna", "News - Brave", "News - Microsoft\u{200B} Edge"] {
            assert!(tells_ordinary(yes), "{yes}");
        }
        for no in ["News - Google Chrome (Incognito)", "News - Google Chrome (Инкогнито)", "News - [InPrivate] - Microsoft Edge", "News — Private Browsing", "News", ""] {
            assert!(!tells_ordinary(no), "{no}");
        }
        assert!(direct("search youtube for lofi", || true).is_none() && direct("search youtube for lofi", || false).is_some());
        // a page of the settings is no address in a browser
        assert!(direct("open Wi-Fi settings", || true).is_some());
    }

    #[test]
    fn a_page_of_the_settings_is_opened_by_its_name() {
        for (said, page) in [
            ("open Wi-Fi settings", "wifi"),
            ("Open the settings for Bluetooth, please", "bluetooth"),
            ("deschide setările Wi-Fi", "wifi"),
            ("deschide setările de sunet", "sound"),
            ("открой настройки блютуса", "bluetooth"),
            ("Открой, пожалуйста, настройки экрана", "display"),
            ("abre los ajustes de pantalla", "display"),
            ("abre la configuración de la batería", "battery"),
            ("ouvre les paramètres de stockage", "storage"),
            ("ouvre les réglages du Wi-Fi", "wifi"),
        ] {
            assert_eq!(settings_asked(said), Some(page), "{said}");
        }
        // the settings of what is on the screen, something to do there, not the settings at all
        for said in ["open settings", "open the settings of this page", "open Wi-Fi settings and turn it off", "turn off Wi-Fi", "open the sound file", "open YouTube settings", "deschide setările contului"] {
            assert_eq!(settings_asked(said), None, "{said}");
        }
        assert!(SETTINGS.iter().all(|(n, win, mac)| settings_page(win) && settings_page(mac) && !lang::words(&format!("launch.settings.{n}")).is_empty()));
        for no in ["ms-settings:", "ms-settings:workplace", "file:///c:/x", "x-apple.systempreferences:"] {
            assert!(!settings_page(no), "{no}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_app_named_first_is_opened_ahead() {
        let app = |said: &str| first(said).map(|a| a.bundle);
        for said in [
            "open Calculator and type 2 plus 2",
            "Open Calculator, type 2 plus 2",
            "Could you open the calculator app, please, and then type 2",
            "launch Calculator then type 2",
            "Open Calculator. Type 2 plus 2.",
            "deschide Calculator și scrie 2",
            "Открой, пожалуйста, Calculator и набери 2",
            "Привет, открой Calculator, потом набери 2",
        ] {
            assert_eq!(app(said).as_deref(), Some("com.apple.calculator"), "{said}");
        }
        for said in [
            // all of it is "open": `quick` does it
            "open Calculator",
            "Open Calculator, please.",
            "open Calculator and",
            // a guess is not enough
            "open Calculat and type 2",
            "open nosuchprogram and type 2",
            "open the file in Calculator and type 2",
            // the planner opens a page in one step
            "open Safari and go to example.com",
            "open the browser and find a recipe",
            "open YouTube and play music",
            "open example.com and sign in",
            // what is on the screen now has to be seen first
            "open Calculator and add up the numbers on this page",
            "open Calculator and add up the selected numbers",
            "открой Calculator и сложи эти числа",
            // off limits, or not a request to open
            "open Terminal and type ls",
            "write hello and open Calculator",
            "do not open Calculator and wait",
        ] {
            assert_eq!(app(said), None, "{said}");
        }
    }

    #[test]
    fn a_name_is_known_by_its_sound() {
        for said in ["slide box", "слайд бокс", "слайдбокс", "slidebox"] {
            assert_eq!(sound(said), sound("SlideBox"), "{said}");
        }
        assert_eq!(sound("фотошоп"), sound("Photoshop"));
        assert_ne!(sound("заметки"), sound("Finder"));
    }

    #[test]
    fn closing_is_quick_only_for_an_app_alone() {
        assert!(quick_quit("закрой окно и сохрани файл").is_none());
        assert!(quick_quit("закрой вкладку").is_none());
    }

    #[test]
    fn sites_by_name_or_domain() {
        assert_eq!(site("Ютуб").as_deref(), Some("https://www.youtube.com"));
        assert_eq!(site("habr.com").as_deref(), Some("https://habr.com"));
        assert_eq!(site("калькулятор"), None);
        assert_eq!(site("v1.2"), None);
        assert_eq!(site("Wikipedia").as_deref(), Some("https://en.wikipedia.org"));
        assert_eq!(lang::with(true, || site("википедия")).as_deref(), Some("https://ru.wikipedia.org"));
    }

    #[test]
    fn an_address_may_name_its_browser() {
        assert_eq!(address("https://a.com/x?q=1 in Firefox"), ("https://a.com/x?q=1", Some("Firefox")));
        assert_eq!(address(" https://a.com in Google Chrome "), ("https://a.com", Some("Google Chrome")));
        assert_eq!(address("https://a.com"), ("https://a.com", None));
        // not a browser's name: left whole, as it came
        assert_eq!(address("https://a.com/a b"), ("https://a.com/a b", None));
        assert_eq!(address("Safari in Dock"), ("Safari in Dock", None));
    }

    #[test]
    fn a_page_of_the_browser_itself_is_an_address() {
        for url in ["chrome://settings/downloads", "edge://settings", "about:blank", "chrome://version"] {
            assert!(own_page(url), "{url}");
        }
        for not in ["https://example.com", "chrome://", "chrome://quit", "chrome://restart/", "chrome://inducebrowsercrashforrealz", "javascript:alert(1)", "file:///etc/hosts", "Notes", "about: us"] {
            assert!(!own_page(not), "{not}");
        }
        assert_eq!(address("chrome://settings in Google Chrome"), ("chrome://settings", Some("Google Chrome")));
        assert!(has_page("com.google.Chrome", "chrome://settings") && has_page("com.microsoft.edgemac", "chrome://settings"));
        assert!(!has_page("com.apple.Safari", "chrome://settings") && !has_page("com.google.Chrome", "edge://settings"));
        assert!(open(&Target::Url("chrome://settings".into(), None)).is_err(), "the system is not asked to open it");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_address_opens_only_in_a_browser() {
        assert!(matches!(target("https://example.com in Safari"), Ok(Target::Url(u, Some(b))) if u == "https://example.com" && b.bundle == "com.apple.Safari"));
        assert!(target("https://example.com in Calculator").is_err());
        assert!(target("https://example.com in Nowhere").is_err());
        assert!(!is_browser("com.apple.archiveutility"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn system_apps_by_their_names() {
        assert!(find_app("Calculator").is_some());
        assert!(find_app("Safari").is_some());
        assert!(find_app("сафари").is_some());
        assert!(find_app("no such program").is_none());
        assert!(matches!(target("Terminal").map(|t| open_allowed(&t)), Ok(false)));
    }

    #[cfg(target_os = "macos")]
    fn open_allowed(t: &Target) -> bool {
        match t {
            Target::App(a) => crate::forbidden::name(&a.bundle).is_none(),
            Target::Url(..) => true,
        }
    }
}
