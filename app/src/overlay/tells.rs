//! What the person is told now, and in which words. One order for both ways to talk to Figaro:
//! the line on the screen says it itself; with the key and the cursor it is said at the pointer.
//! Never in both places at once.

use super::draw::Look;
use super::hand::{self, Work};
use super::Note;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What the ear knows of the phrase that is said, or was a moment ago.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ear {
    pub listens: bool,
    pub recognizes: bool,
    /// The phrase as it was understood, or (true) why there is none; and since when.
    pub told: Option<(bool, String, Instant)>,
}

static EAR: Mutex<Ear> = Mutex::new(Ear { listens: false, recognizes: false, told: None });

pub fn set_ear(e: Ear) {
    *EAR.lock().unwrap() = e;
}

pub fn ear() -> Ear {
    EAR.lock().unwrap().clone()
}

/// A bubble with words for the person is open: the short ones give way to it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub static BUBBLE: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Listens,
    Recognizes,
    /// The person's own words: while they are said and for a moment after.
    Phrase(String),
    /// Nothing was understood, or nobody is there to carry it out.
    Missed(String),
    Asks,
    /// The task that goes on.
    Works(String),
    /// How it has ended: trouble (true) or not.
    Ended(bool, String),
}

/// The voice comes first, then the question, then the work; of what is over the latest is told.
/// `words`: what is recognized so far.
pub fn says(work: &Work, ear: &Ear, words: Option<&str>, task: &str) -> Option<Said> {
    if ear.listens || ear.recognizes {
        return Some(match words.map(str::trim).filter(|w| !w.is_empty()) {
            Some(w) => Said::Phrase(w.into()),
            None if ear.listens => Said::Listens,
            None => Said::Recognizes,
        });
    }
    // the end of the work is news after the phrase that began it, and old before the next one
    let told = ear.told.as_ref().filter(|(_, _, at)| work.end.is_none() || work.since.is_none_or(|s| *at > s));
    match (told, &work.end) {
        (Some((true, why, _)), _) => Some(Said::Missed(why.clone())),
        _ if work.asks => Some(Said::Asks),
        _ if work.busy => Some(Said::Works(task.into())),
        (Some((_, text, _)), _) => Some(Said::Phrase(text.trim().into())),
        (None, Some((bad, text))) => Some(Said::Ended(*bad, text.clone())),
        (None, None) => None,
    }
}

/// So many characters fit beside the pointer.
const SHORT: usize = 34;

/// The same at the pointer: the look there and the words. A question comes in its bubble, and
/// what the agent's own cursor shows (a deed, "Done") is not said twice.
pub fn at_pointer(said: Option<&Said>, ear: &Ear, work: &Work, bubble: bool) -> Option<(Look, Option<String>)> {
    Some(match said? {
        Said::Listens => (Look::Listening, None),
        Said::Recognizes => (Look::Thinking, None),
        Said::Phrase(t) => (if ear.listens { Look::Listening } else if ear.recognizes { Look::Thinking } else { Look::Done }, Some(tail(t, SHORT))),
        Said::Missed(t) => (Look::Error, Some(t.clone())),
        Said::Works(t) if !work.out => (Look::Thinking, Some(head(t, SHORT))),
        Said::Ended(bad, t) if !work.done && !bubble => (if *bad { Look::Error } else { Look::Paused }, Some(t.clone())),
        Said::Asks | Said::Works(_) | Said::Ended(..) => return None,
    })
}

/// The last words: those that are being said.
fn tail(t: &str, most: usize) -> String {
    let n = t.chars().count();
    if n <= most {
        return t.into();
    }
    let end: String = t.chars().skip(n + 1 - most).collect();
    // from a whole word on
    let from = end.find(' ').map_or(0, |i| i + 1);
    format!("…{}", &end[from..])
}

fn head(t: &str, most: usize) -> String {
    if t.chars().count() <= most { t.into() } else { t.chars().take(most - 1).chain(['…']).collect() }
}

/// What Figaro found out or did, without the marks of a text format. Nothing of it is lost: the
/// person may have asked for that very path, address or list.
pub fn tidy(text: &str) -> String {
    let lines = text.lines().map(str::trim).filter(|l| !l.starts_with("```"));
    let lines = lines.map(|l| {
        let l = l.trim_start_matches('#').trim_start().replace("**", "").replace('`', "");
        ["- ", "* "].iter().find_map(|m| l.strip_prefix(m)).map(|rest| format!("• {rest}")).unwrap_or(l)
    });
    lines.filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Trouble in plain words on one row: besides, a file or a folder by its name alone and a page by
/// its site. The whole of it stands in the list of tasks.
pub fn plain(text: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    // a path with a space in it goes on in the next word
    let mut goes_on = false;
    for w in tidy(text).split_whitespace() {
        match named(w, goes_on) {
            Some((name, more)) => {
                // of the word before only its quote is left
                let old = if goes_on && w.contains(['/', '\\']) && !starts_path(open(w).1) { words.pop() } else { None };
                words.push(format!("{}{}", old.as_deref().map_or("", |o| open(o).0), name));
                goes_on = more;
            }
            None => {
                words.push(w.into());
                goes_on = false;
            }
        }
    }
    words.join(" ")
}

/// The quotes and brackets before a word, and the word.
fn open(w: &str) -> (&str, &str) {
    w.split_at(w.len() - w.trim_start_matches(['«', '“', '"', '(', '[', '\'']).len())
}

fn starts_path(w: &str) -> bool {
    let b = w.as_bytes();
    let drive = b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    drive || w.starts_with("~/") || w.starts_with("\\\\") || w.starts_with("file://") || w.starts_with('/') && w[1..].contains(|c: char| c.is_alphabetic())
}

/// The name a path or an address ends with, and whether the path may go on in the next word;
/// None: the word is neither. `goes_on`: the word before it was a path.
fn named(w: &str, goes_on: bool) -> Option<(String, bool)> {
    let (before, rest) = open(w);
    let core = rest.trim_end_matches(['»', '”', '"', ')', ']', '\'', '.', ',', ';', ':', '!', '?']);
    let after = &rest[core.len()..];
    if let Some(site) = core.strip_prefix("https://").or_else(|| core.strip_prefix("http://")) {
        let site = site.split(['/', '?', '#']).next().unwrap_or(site);
        return Some((format!("{}{}{}", before, site.trim_start_matches("www."), after), false));
    }
    if !(starts_path(core) || goes_on && core.contains(['/', '\\'])) {
        return None;
    }
    let name = core.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next()?;
    let whole = name.rsplit_once('.').is_some_and(|(a, b)| !a.is_empty() && (1..=5).contains(&b.len()));
    Some((format!("{}{}{}", before, name, after), after.is_empty() && !whole))
}

/// The note as the person reads it. What is to be confirmed stays word for word: the person has
/// to know exactly which files or letter it is about.
pub fn clear(mut n: Note) -> Note {
    if !n.confirm {
        n.text = if n.trouble { plain(&n.text) } else { tidy(&n.text) };
    }
    n
}

/// So long it takes to read it.
pub fn reading_time(n: &Note) -> Duration {
    Duration::from_millis((3000 + 70 * n.text.chars().count() as u64).min(20_000)) + Duration::from_secs(if n.go_on || n.put_back { 5 } else { 0 })
}

/// What the line on the screen tells where there are no bubbles: an answer, a stopped task, a
/// change that can be undone. The first one seen is old news.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Default)]
struct Board {
    begun: bool,
    note: Option<(Note, Instant)>,
    closed: bool,
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
static BOARD: Mutex<Board> = Mutex::new(Board { begun: false, note: None, closed: false });

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
impl Board {
    fn set(&mut self, n: Option<Note>) {
        if self.note.as_ref().map(|(x, _)| x) != n.as_ref() {
            self.closed = !self.begun;
            self.note = n.map(|n| (n, Instant::now()));
        }
        self.begun = true;
    }

    fn now(&self) -> Option<&Note> {
        self.note.as_ref().filter(|(n, at)| !self.closed && !n.question && at.elapsed() < reading_time(n)).map(|(n, _)| n)
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn set_note(n: Option<Note>) {
    BOARD.lock().unwrap().set(n);
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn note() -> Option<Note> {
    BOARD.lock().unwrap().now().cloned()
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn close_note() {
    BOARD.lock().unwrap().closed = true;
}

/// The person is reading it or answers: its time begins anew.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn hold_note() {
    let mut b = BOARD.lock().unwrap();
    if b.now().is_some() {
        if let Some((_, at)) = &mut b.note {
            *at = Instant::now();
        }
    }
}

/// What there is to say now; `draft` stands in the line already.
pub fn now(work: &Work, draft: &str) -> Option<Said> {
    says(work, &ear(), hand::heard(draft).as_deref(), &hand::doing())
}

/// What the ear shows at the pointer, when the line is not on the screen.
pub fn pointer_now() -> Option<(Look, Option<String>)> {
    let (work, ear) = (hand::work(), ear());
    at_pointer(says(&work, &ear, hand::heard("").as_deref(), &hand::doing()).as_ref(), &ear, &work, BUBBLE.load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ago(ms: u64) -> Instant {
        Instant::now().checked_sub(Duration::from_millis(ms)).unwrap()
    }

    /// What the line says and what is said at the pointer, for the same moment.
    fn both(work: &Work, ear: &Ear, words: Option<&str>) -> (Option<Said>, Option<(Look, Option<String>)>) {
        let said = says(work, ear, words, "Open Notes");
        let there = at_pointer(said.as_ref(), ear, work, false);
        (said, there)
    }

    #[test]
    fn a_command_from_the_key_to_its_end() {
        let (free, busy) = (Work::default(), Work { busy: true, ..Work::default() });
        let listens = Ear { listens: true, ..Ear::default() };
        let words = |t: &str| Some(t.to_string());
        assert_eq!(both(&free, &listens, None), (Some(Said::Listens), Some((Look::Listening, None))));
        assert_eq!(both(&free, &listens, Some("open")), (Some(Said::Phrase("open".into())), Some((Look::Listening, words("open")))));
        let recognizes = Ear { recognizes: true, ..Ear::default() };
        assert_eq!(both(&free, &recognizes, None), (Some(Said::Recognizes), Some((Look::Thinking, None))));
        let heard = Ear { told: Some((false, "Open Notes".into(), ago(10))), ..Ear::default() };
        assert_eq!(both(&free, &heard, None), (Some(Said::Phrase("Open Notes".into())), Some((Look::Done, words("Open Notes")))));
        // it thinks: the same words stay
        assert_eq!(both(&busy, &heard, None), (Some(Said::Works("Open Notes".into())), Some((Look::Thinking, words("Open Notes")))));
        // its cursor is out and shows the deed; the task is told by the line alone
        assert_eq!(both(&Work { out: true, ..busy.clone() }, &heard, None), (Some(Said::Works("Open Notes".into())), None));
        let done = Work { end: Some((false, "Done".into())), since: Some(ago(5)), done: true, ..free.clone() };
        assert_eq!(both(&done, &heard, None), (Some(Said::Ended(false, "Done".into())), None));
        assert_eq!(both(&free, &Ear::default(), None), (None, None));
    }

    #[test]
    fn the_latest_news_is_told() {
        let stopped = Work { end: Some((false, "Stopped".into())), since: Some(ago(100)), ..Work::default() };
        let heard = |ms| Ear { told: Some((false, "Open Notes".into(), ago(ms))), ..Ear::default() };
        assert_eq!(both(&stopped, &heard(1900), None), (Some(Said::Ended(false, "Stopped".into())), Some((Look::Paused, Some("Stopped".into())))), "stopped right after the phrase");
        assert_eq!(both(&stopped, &heard(10), None).0, Some(Said::Phrase("Open Notes".into())), "the next command");
        let failed = Work { end: Some((true, "No connection".into())), ..stopped.clone() };
        assert_eq!(both(&failed, &heard(1900), None).1, Some((Look::Error, Some("No connection".into()))));
        assert_eq!(at_pointer(Some(&Said::Ended(false, "Stopped".into())), &Ear::default(), &stopped, true), None, "the bubble says it with a button");
    }

    #[test]
    fn it_hears_at_work_and_at_a_question() {
        let busy = Work { busy: true, out: true, ..Work::default() };
        let asks = Work { asks: true, out: false, ..busy.clone() };
        let listens = Ear { listens: true, ..Ear::default() };
        for w in [&busy, &asks] {
            assert_eq!(both(w, &listens, Some("the first one")), (Some(Said::Phrase("the first one".into())), Some((Look::Listening, Some("the first one".into())))));
            let missed = Ear { told: Some((true, "Did not catch that".into(), ago(10))), ..Ear::default() };
            assert_eq!(both(w, &missed, None).1, Some((Look::Error, Some("Did not catch that".into()))));
        }
        assert_eq!(both(&asks, &Ear::default(), None), (Some(Said::Asks), None));
    }

    #[test]
    fn the_last_words_stay_in_sight() {
        assert_eq!(tail("open Notes", 34), "open Notes");
        let t = tail("Open the presentation in Downloads and add a slide with questions", 34);
        assert!(t.starts_with('…') && t.ends_with("a slide with questions") && t.chars().count() <= 34, "{t}");
    }

    #[test]
    fn trouble_is_told_in_plain_words() {
        for (from, to) in [
            ("Saved to ~/Documents/Reports/May.pdf.", "Saved to May.pdf."),
            ("The file “/Users/me/My Reports/May 2026.pdf” is ready", "The file “May 2026.pdf” is ready"),
            (r"It is in C:\Users\me\Downloads\bill.docx, open it", "It is in bill.docx, open it"),
            ("Moved to ~/Downloads and sorted", "Moved to Downloads and sorted"),
            ("See https://www.example.com/a/b?c=1 for more", "See example.com for more"),
            ("**Did not work:** `two` files", "Did not work: two files"),
            ("Open 24/7, tea and/or milk, 3 / 4", "Open 24/7, tea and/or milk, 3 / 4"),
        ] {
            assert_eq!(plain(from), to);
        }
    }

    #[test]
    fn nothing_the_person_asked_for_is_lost() {
        let n = |text: &str, confirm, trouble| clear(Note { n: 1, text: text.into(), question: confirm, confirm, go_on: false, put_back: false, trouble, about: None }).text;
        assert_eq!(n("Move ~/Downloads/a.pdf?\nYes or no", true, false), "Move ~/Downloads/a.pdf?\nYes or no", "word for word");
        assert_eq!(n("It is at `~/Documents/Reports/May.pdf`", false, false), "It is at ~/Documents/Reports/May.pdf");
        assert_eq!(n("**Open pages:**\n\n- https://www.example.com/a?b=1\n- Mail", false, false), "Open pages:\n• https://www.example.com/a?b=1\n• Mail");
        let long = "A sentence of the letter that was asked for. ".repeat(30);
        assert_eq!(n(&long, false, false), long.trim());
        assert_eq!(n("Did not work: ~/Downloads/a.pdf is not there", false, true), "Did not work: a.pdf is not there");
    }

    #[test]
    fn a_note_is_told_once_and_old_news_never() {
        let n = |k| Some(Note { n: k, text: "Yes".into(), question: false, confirm: false, go_on: false, put_back: false, trouble: false, about: None });
        let mut b = Board::default();
        b.set(n(1));
        assert!(b.now().is_none(), "from before the start");
        b.set(n(2));
        assert_eq!(b.now().map(|n| n.n), Some(2));
        b.closed = true;
        b.set(n(2));
        assert!(b.now().is_none(), "sent away");
        b.set(n(3));
        assert!(b.now().is_some());
    }
}
