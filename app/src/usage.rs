//! How much of the Claude or ChatGPT (Codex) plan the work takes. The planner runs on the person's
//! subscription, so dollars say nothing: what runs out is the week's limit.
//!
//! Claude Code reports how full the limit is at the start of a conversation, in whole
//! percents. One task is usually less than that, so its share is worked out from many
//! calls: how far the limit moved while they were made. Whatever else uses the same
//! account moves it too, so the stretch where our calls did the most counts, and the
//! share is still an upper estimate. Codex says the same of its own limits in `codex app-server`
//! (`account/rateLimits/…`); they are kept apart, as `codex_…`.

use crate::{tr, trf};
use serde_json::{json, Value};
use std::path::PathBuf;

/// The limit must move this much before a share is worth telling.
const ENOUGH: f64 = 0.02;
const KEEP_BYTES: u64 = 512 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    /// `seven_day`, `five_hour`…
    pub kind: String,
    /// 0..1
    pub used: f64,
    /// Unix seconds.
    pub resets_at: i64,
}

/// Codex's limits are named so; each account counts only its own calls.
const CODEX: &str = "codex_";

fn owner(kind: &str) -> &'static str {
    if kind.starts_with(CODEX) { "codex" } else { "claude" }
}

fn path() -> PathBuf {
    crate::engine::daemon::support_dir().join("usage.jsonl")
}

/// The limits in a `rate_limit_event` of Claude Code: of the week, of five hours…
pub fn limits_in(v: &Value) -> Vec<Limit> {
    let all = v["rate_limit_info"]["unifiedWindows"].as_object();
    all.into_iter().flatten().filter_map(|(k, w)| Some(Limit { kind: k.clone(), used: w["utilization"].as_f64()?, resets_at: w["resetsAt"].as_i64()? })).collect()
}

/// The limits in Codex's answer to `account/rateLimits/read`: a window of 10080 minutes is the week.
pub fn codex_limits_in(v: &Value) -> Vec<Limit> {
    let r = if v["rateLimits"].is_object() { &v["rateLimits"] } else { v };
    ["primary", "secondary"]
        .iter()
        .filter_map(|k| {
            let w = &r[*k];
            let kind = match w["windowDurationMins"].as_i64()? {
                10080 => "seven_day".to_string(),
                300 => "five_hour".to_string(),
                m => format!("{m}m"),
            };
            Some(Limit { kind: format!("{CODEX}{kind}"), used: w["usedPercent"].as_f64()? / 100.0, resets_at: w["resetsAt"].as_i64()? })
        })
        .collect()
}

/// What a Codex call would cost through the API, for its weight: Codex tells no price.
pub fn codex_weight(input: u64, cached: u64, output: u64) -> f64 {
    (input.saturating_sub(cached) as f64 * 1.25 + cached as f64 * 0.125 + output as f64 * 10.0) / 1e6
}

/// One planner call: the limits if they were reported before it, and the call's weight
/// (its API price: dear and cheap tokens in one number, never shown).
pub fn record(limits: &[Limit], weight: f64) {
    record_for("claude", limits, weight)
}

/// The same for the account of `who`: "claude" or "codex".
pub fn record_for(who: &str, limits: &[Limit], weight: f64) {
    let p = path();
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > KEEP_BYTES) {
        let _ = std::fs::write(&p, trimmed(&std::fs::read_to_string(&p).unwrap_or_default()));
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let mut row = row_of(limits, weight, Some(unix_now()));
        if who != "claude" {
            row["who"] = who.into();
        }
        let _ = f.write_all(format!("{row}\n").as_bytes());
    }
}

fn row_of(limits: &[Limit], weight: f64, at: Option<i64>) -> Value {
    let mut row = json!({"weight": weight});
    if let Some(at) = at {
        row["at"] = at.into();
    }
    if !limits.is_empty() {
        row["limits"] = limits.iter().map(|l| json!({"kind": l.kind, "used": l.used, "resets_at": l.resets_at})).collect();
    }
    row
}

/// The limits a line of the log tells; up to 0.5.0 it was one, in the line itself.
fn limits_of(row: &Value) -> Vec<Limit> {
    let one = |v: &Value| Some(Limit { kind: v["kind"].as_str()?.into(), used: v["used"].as_f64()?, resets_at: v["resets_at"].as_i64()? });
    match row["limits"].as_array() {
        Some(all) => all.iter().filter_map(one).collect(),
        None => one(row).into_iter().collect(),
    }
}

/// The newer half of the log, with the older half in one line for each limit still
/// counted, so that a busy week does not lose its beginning.
fn trimmed(log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let (old, new) = lines.split_at(lines.len() / 2);
    let mut seen: Vec<Count> = Vec::new();
    for v in old.iter().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        count(&mut seen, &v);
    }
    // the shortest first: each line adds to the limits told before it
    seen.sort_by(|a, b| b.sum.total_cmp(&a.sum));
    let mut out: Vec<String> = Vec::new();
    for (n, c) in seen.iter().enumerate() {
        let rest = seen.get(n + 1).map_or(0.0, |x| x.sum);
        out.push(row_of(std::slice::from_ref(&c.first), c.sum - rest, c.from).to_string());
    }
    out.extend(new.iter().map(|l| l.to_string()));
    out.join("\n") + "\n"
}

/// What is known of one limit since it was first reported.
struct Count {
    first: Limit,
    last: Limit,
    /// Our calls are counted from this moment; older logs do not tell it.
    from: Option<i64>,
    /// The weight of our calls since then, and since the limit last moved.
    sum: f64,
    since: f64,
    /// The least of the limit that a unit of weight took between two moves.
    per_weight: Option<f64>,
}

fn count(seen: &mut Vec<Count>, row: &Value) {
    let at = row["at"].as_i64();
    for l in limits_of(row) {
        let Some(c) = seen.iter_mut().find(|c| c.last.kind == l.kind) else {
            seen.push(Count { first: l.clone(), last: l, from: at, sum: 0.0, since: 0.0, per_weight: None });
            continue;
        };
        // another week or another account: start over
        if c.last.resets_at != l.resets_at || l.used < c.last.used {
            // the former one ran out: nothing of ours was missed in between
            let from = at.map(|at| if c.last.resets_at <= at { c.last.resets_at } else { at });
            *c = Count { first: l.clone(), last: l, from, sum: 0.0, since: 0.0, per_weight: None };
            continue;
        }
        if l.used > c.last.used {
            if c.since > 0.0 {
                let one = (l.used - c.last.used) / c.since;
                c.per_weight = Some(c.per_weight.map_or(one, |p| p.min(one)));
            }
            c.since = 0.0;
        }
        c.last = l;
    }
    let w = row["weight"].as_f64().unwrap_or(0.0);
    let who = row["who"].as_str().unwrap_or("claude");
    for c in seen.iter_mut().filter(|c| owner(&c.last.kind) == who) {
        c.sum += w;
        c.since += w;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Usage {
    pub limit: Limit,
    /// The part of the limit that a unit of weight takes, once it can be told.
    pub per_weight: Option<f64>,
    /// The part of the limit that this program took, 0..1; `at_most` while only a
    /// bound is known.
    pub ours: f64,
    pub at_most: bool,
    /// Counted from this moment, unix seconds.
    pub from: Option<i64>,
}

/// The fullest limit of "claude" or "codex".
pub fn now_of(who: &str) -> Option<Usage> {
    fullest(&of(who))
}

/// The limits of one account.
pub fn of(who: &str) -> Vec<Usage> {
    all().into_iter().filter(|u| owner(&u.limit.kind) == who).collect()
}

/// The limits of the account that thinks now; none for a model that uses no plan.
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub fn current() -> Vec<Usage> {
    match crate::brain::Brain::load().planner {
        crate::brain::Thinker::Claude => of("claude"),
        crate::brain::Thinker::Codex => of("codex"),
        _ => Vec::new(),
    }
}

pub fn fullest(all: &[Usage]) -> Option<Usage> {
    all.iter().max_by(|a, b| a.limit.used.total_cmp(&b.limit.used)).cloned()
}

/// Every limit that has not been reset since it was reported.
pub fn all() -> Vec<Usage> {
    let mut all = usage_of(&std::fs::read_to_string(path()).unwrap_or_default());
    all.retain(|u| u.limit.resets_at > unix_now());
    // lines without a time: not earlier than the log itself
    let begun = std::fs::metadata(path()).and_then(|m| m.created()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
    for u in &mut all {
        u.from = u.from.or(begun);
    }
    all
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// The moment that many days from now, for pictures with made-up numbers.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn in_days(n: f64) -> i64 {
    unix_now() + (n * 86400.0) as i64
}

fn usage_of(log: &str) -> Vec<Usage> {
    let mut seen = Vec::new();
    for v in log.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        count(&mut seen, &v);
    }
    seen.into_iter()
        .map(|c| {
            let moved = c.last.used - c.first.used;
            let per_weight = c.per_weight.filter(|_| moved > ENOUGH - 1e-9);
            // whole percents are reported, so it may have moved by one more
            let most = (moved + 0.01).min(c.last.used);
            Usage { per_weight, ours: per_weight.map_or(most, |p| (p * c.sum).min(most)), at_most: per_weight.is_none(), from: c.from, limit: c.last }
        })
        .collect()
}

impl Limit {
    fn period(&self) -> &'static str {
        if self.kind.ends_with("seven_day") { tr!("of the week") } else { tr!("of 5 hours") }
    }

    /// "75% of the week used, resets Mon 01:00"
    pub fn words(&self) -> String {
        trf!("{:.0}% {} used, resets {}", self.used * 100.0, self.period(), when(self.resets_at))
    }
}

/// "2.1", "2,1", "less than 0.1".
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn percent(part: f64) -> String {
    if part < 0.001 {
        return tr!("less than 0.1").into();
    }
    let s = format!("{:.1}", part * 100.0);
    lang::decimal(s)
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl Usage {
    pub fn is_week(&self) -> bool {
        self.limit.kind.ends_with("seven_day")
    }

    /// Whose limit it is, above its bar.
    pub fn title(&self) -> &'static str {
        match (owner(&self.limit.kind), self.is_week()) {
            ("codex", true) => tr!("Codex this week"),
            ("codex", false) => tr!("Codex in 5 hours"),
            (_, true) => tr!("Claude this week"),
            _ => tr!("Claude in 5 hours"),
        }
    }

    /// What everything else on the account took: "75%".
    pub fn others_words(&self) -> String {
        trf!("{:.0}%", (self.limit.used - self.ours).max(0.0) * 100.0)
    }

    /// This program's part of the limit: "about 2.1%".
    pub fn ours_words(&self) -> String {
        if self.at_most {
            trf!("up to {:.0}%", self.ours * 100.0)
        } else if self.ours < 0.001 {
            trf!("{}%", percent(self.ours))
        } else {
            trf!("≈ {}%", percent(self.ours))
        }
    }

    /// What our part covers: the whole period of the limit, or since the counting began.
    pub fn counted(&self) -> String {
        let week = self.is_week();
        let begins = self.limit.resets_at - if week { 7 * 86400 } else { 5 * 3600 };
        match self.from {
            // a minute or so apart is the same moment
            Some(from) if from > begins + 600 => trf!("Figaro counted since {}", moment(from, week)),
            _ if week => tr!("Figaro: for this week").into(),
            _ => tr!("Figaro: for these 5 hours").into(),
        }
    }

    /// What a task of this weight took: "about 0.3% of the week".
    pub fn share(&self, weight: f64) -> String {
        match self.per_weight.map(|p| p * weight) {
            Some(s) if s < 0.001 => trf!("{}% {}", percent(s), self.limit.period()),
            Some(s) => trf!("about {}% {}", percent(s), self.limit.period()),
            None => trf!("less than 1% {}", self.limit.period()),
        }
    }
}

#[cfg(unix)]
fn local(at: i64) -> libc::tm {
    let t = at as libc::time_t;
    // SAFETY: plain conversion into a struct we own.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    }
}

#[cfg(unix)]
fn when(at: i64) -> String {
    let tm = local(at);
    let day = tr!(["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"])[tm.tm_wday.clamp(0, 6) as usize];
    format!("{} {:02}:{:02}", day, tm.tm_hour, tm.tm_min)
}

pub fn today() -> (i32, usize) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
    let (day, month, ..) = calendar(now);
    (day, month)
}

/// The day, the month from 0, the hour and the minute by the clock of this computer.
#[cfg(unix)]
fn calendar(at: i64) -> (i32, usize, i32, i32) {
    let tm = local(at);
    (tm.tm_mday, tm.tm_mon.clamp(0, 11) as usize, tm.tm_hour, tm.tm_min)
}

#[cfg(windows)]
fn calendar(at: i64) -> (i32, usize, i32, i32) {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // Windows counts tenths of a microsecond from the year 1601
    let ticks = (at + 11_644_473_600).max(0) as u64 * 10_000_000;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    // SAFETY: all three structs live on the stack, and a null time zone means the current one.
    let t = unsafe {
        let (mut utc, mut here): (SYSTEMTIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
        FileTimeToSystemTime(&file, &mut utc);
        SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut here);
        here
    };
    (t.wDay as i32, (t.wMonth as usize).clamp(1, 12) - 1, t.wHour as i32, t.wMinute as i32)
}

/// "19 December", or "14:05" when the day is clear.
fn moment(at: i64, date: bool) -> String {
    let (day, month, hour, minute) = calendar(at);
    if !date {
        return format!("{hour:02}:{minute:02}");
    }
    let month = tr!(
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]
    )[month];
    format!("{day} {month}")
}

#[cfg(not(unix))]
fn when(at: i64) -> String {
    let h = (at - unix_now()).max(0) / 3600;
    if h >= 48 { trf!("in {} days", h / 24) } else { trf!("in {} h", h) }
}

/// The account Claude Code is signed in to: it may differ from the one in the Claude app.
/// Asked often by the menu, read once a minute.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn account() -> Option<String> {
    static SEEN: std::sync::Mutex<Option<(std::time::Instant, Option<String>)>> = std::sync::Mutex::new(None);
    let mut seen = SEEN.lock().unwrap();
    if let Some((_, a)) = seen.as_ref().filter(|(t, _)| t.elapsed().as_secs() < 60) {
        return a.clone();
    }
    let a = read_account();
    *seen = Some((std::time::Instant::now(), a.clone()));
    a
}

fn read_account() -> Option<String> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(dirs::home_dir()?.join(".claude.json")).ok()?).ok()?;
    v["oauthAccount"]["emailAddress"].as_str().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_past_moment_is_a_date_or_an_hour() {
        // 15 July 2026, noon UTC: the same day in nearly every time zone
        let (day, month, _, minute) = calendar(1_784_116_800);
        assert!((14..=16).contains(&day) && month == 6 && minute % 15 == 0, "{day} {month} {minute}");
        assert!(moment(1_784_116_800, true).starts_with(&day.to_string()));
        assert_eq!(moment(1_784_116_800, false).len(), 5);
    }

    fn row(used: Option<f64>, weight: f64) -> String {
        match used {
            Some(u) => json!({"kind": "seven_day", "used": u, "resets_at": 100, "weight": weight}).to_string(),
            None => json!({"weight": weight}).to_string(),
        }
    }

    fn one(log: &str) -> Usage {
        usage_of(log).remove(0)
    }

    #[test]
    fn every_limit_is_read_and_the_fullest_runs_out_first() {
        let v = json!({"rate_limit_info": {"unifiedWindows": {"seven_day": {"utilization": 0.75, "resetsAt": 5}, "five_hour": {"utilization": 0.1, "resetsAt": 1}}}});
        let limits = limits_in(&v);
        assert_eq!(limits.len(), 2);
        assert_eq!(limits_in(&json!({})), []);
        let all = usage_of(&row_of(&limits, 1.0, None).to_string());
        assert_eq!(fullest(&all).unwrap().limit, Limit { kind: "seven_day".into(), used: 0.75, resets_at: 5 });
    }

    #[test]
    fn what_others_took_is_not_ours() {
        // ours moved it from 10 to 12 %, 10 units a percent; then others took 30 %
        let log = [row(Some(0.10), 10.0), row(Some(0.11), 10.0), row(Some(0.12), 1.0), row(Some(0.42), 1.0)].join("\n");
        let u = one(&log);
        assert!((u.ours - 0.022).abs() < 1e-9 && !u.at_most, "{u:?}");
        assert_eq!((u.ours_words(), u.others_words()), ("≈ 2.2%".into(), "40%".into()));
        // before it has moved only a bound is known
        let u = one(&row(Some(0.75), 1.0));
        assert_eq!(u.ours_words(), "up to 1%");
        assert_eq!(lang::with(true, || u.ours_words()), "до 1 %");
    }

    #[test]
    fn a_shorter_log_still_knows_what_was_spent() {
        let both = |week: f64, hours: f64, reset: i64| {
            let l = |kind: &str, used, resets_at| Limit { kind: kind.into(), used, resets_at };
            row_of(&[l("seven_day", week, 100), l("five_hour", hours, reset)], 1.0, None).to_string()
        };
        let log = [both(0.1, 0.5, 1), both(0.1, 0.6, 1), both(0.1, 0.1, 2), both(0.1, 0.2, 2), both(0.1, 0.2, 2), both(0.1, 0.2, 2)].join("\n");
        let sums = |log: &str| {
            let mut seen = Vec::new();
            log.lines().for_each(|l| count(&mut seen, &serde_json::from_str(l).unwrap()));
            seen.sort_by(|a, b| a.last.kind.cmp(&b.last.kind));
            seen.iter().map(|c| (c.last.kind.clone(), c.sum)).collect::<Vec<_>>()
        };
        assert_eq!(sums(&log), [("five_hour".into(), 4.0), ("seven_day".into(), 6.0)]);
        assert_eq!(sums(&trimmed(&log)), sums(&log));
    }

    #[test]
    fn a_share_is_told_only_after_the_limit_moved() {
        let still = [row(Some(0.75), 1.0), row(None, 1.0), row(Some(0.75), 1.0)].join("\n");
        let u = one(&still);
        assert_eq!(u.share(1.0), "less than 1% of the week");
        // 4 units took 2 %, what came after the last move is not counted
        let moved = [row(Some(0.75), 1.0), row(None, 1.0), row(Some(0.76), 2.0), row(Some(0.77), 5.0)].join("\n");
        let u = one(&moved);
        assert_eq!(u.share(1.0), "about 0.5% of the week");
        assert_eq!(lang::with(true, || u.share(1.0)), "≈ 0,5 % недели");
        // the day and the hour depend on the time zone
        assert!(u.limit.words().starts_with("77% of the week used, resets "));
        assert!(lang::with(true, || u.limit.words()).starts_with("занято 77 % недели, сброс "));
    }

    #[test]
    fn it_is_told_since_when_our_part_is_counted() {
        const WEEK: i64 = 7 * 86400;
        let (a, b) = (10 * WEEK, 11 * WEEK);
        let at = |used, resets_at, at| row_of(&[Limit { kind: "seven_day".into(), used, resets_at }], 1.0, Some(at)).to_string();
        // begun in the middle of a week
        let u = one(&at(0.5, a, a - 2 * 86400));
        assert_eq!(u.from, Some(a - 2 * 86400));
        assert!(u.counted().starts_with("Figaro counted since "));
        // the next week is counted from its first minute, though the first task came later
        let log = [at(0.5, a, a - 2 * 86400), at(0.01, b, a + 86400)].join("\n");
        assert_eq!((one(&log).from, one(&log).counted()), (Some(a), "Figaro: for this week".into()));
        assert_eq!(one(&trimmed(&[log.as_str(), log.lines().last().unwrap()].join("\n"))).from, Some(a));
        // another account in the middle of the week: only since then
        let log = [at(0.5, a, a - 2 * 86400), at(0.2, a + 5000, a - 86400)].join("\n");
        assert_eq!(one(&log).from, Some(a - 86400));
    }

    #[test]
    fn a_new_week_starts_over() {
        let log = [row(Some(0.75), 1.0), row(Some(0.80), 1.0), row(Some(0.01), 1.0)].join("\n");
        let u = one(&log);
        assert_eq!((u.limit.used, u.per_weight), (0.01, None));
        assert!(usage_of("").is_empty());
    }

    #[test]
    fn codex_counts_only_its_own_calls() {
        let answer = json!({"rateLimits": {"primary": {"usedPercent": 1, "windowDurationMins": 10080, "resetsAt": 100}, "secondary": null}});
        let codex = codex_limits_in(&answer);
        assert_eq!(codex, [Limit { kind: "codex_seven_day".into(), used: 0.01, resets_at: 100 }]);
        let at = |used: f64| Limit { kind: "codex_seven_day".into(), used, resets_at: 100 };
        let mut log = Vec::new();
        for (who, used, w) in [("codex", 0.01, 2.0), ("claude", 0.10, 50.0), ("codex", 0.02, 2.0), ("codex", 0.03, 1.0)] {
            let mut row = if who == "codex" { row_of(&[at(used)], w, None) } else { json!({"kind": "seven_day", "used": used, "resets_at": 100, "weight": w}) };
            if who == "codex" {
                row["who"] = who.into();
            }
            log.push(row.to_string());
        }
        let all = usage_of(&log.join("\n"));
        let c = all.iter().find(|u| u.limit.kind == "codex_seven_day").unwrap();
        // Claude's 50 units are not Codex's: 2 units moved it by 1 %
        assert!((c.per_weight.unwrap() - 0.005).abs() < 1e-9, "{c:?}");
        assert_eq!(c.title(), "Codex this week");
        assert!(codex_weight(1000, 900, 10) > 0.0);
    }
}
