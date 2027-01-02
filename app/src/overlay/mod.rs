//! The agent's cursor: a drop next to the pointer that shows what the engine is
//! doing (idle, thinking, working, paused, error, done). It lives in the engine
//! process (`engine serve`), so it is there however the engine was started.
//!
//! `draw` paints it; `mac` and `win` put it in a click-through window above
//! everything that screen capture skips; this module decides what to show.
//!
//! The folder also holds what the ear's process shows: the menu bar icon and the
//! panel that drops from it on macOS (`menubar`, `panel`, `dots`, `face`), the icon
//! by the clock on Windows (`tray`), and the line at hand on both (`hand`, `tells`,
//! `pet` on macOS, `pet_win` and `pet_view` on Windows).

pub mod draw;
pub mod follow;
pub mod ink;
#[cfg(target_os = "macos")]
mod ink_mac;
#[cfg(target_os = "windows")]
mod ink_win;
pub mod letters;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub mod flight;
#[cfg(target_os = "macos")]
pub mod mac;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub mod octo;
#[cfg(target_os = "macos")]
pub mod menubar;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub mod face;
#[cfg(target_os = "macos")]
mod panel;
pub mod hand;
pub mod tells;
#[cfg(target_os = "macos")]
pub mod pet;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub mod dots;
#[cfg(target_os = "macos")]
mod keys;
#[cfg(target_os = "windows")]
pub mod win;
#[cfg(target_os = "windows")]
pub mod tray;
#[cfg(target_os = "windows")]
mod pet_win;
#[cfg(target_os = "windows")]
mod pet_view;
#[cfg(target_os = "windows")]
mod words;

use crate::{tr, trf};
use crate::activity::{Activity, Phase};
use draw::Look;
use std::time::Duration;

/// How long the drop shows "done" before it goes back to idle.
pub const DONE_HOLD: Duration = Duration::from_millis(1500);
/// How long an error stays with its message.
pub const ERROR_HOLD: Duration = Duration::from_secs(3);
/// With nothing going on for this long the drop fades away.
pub const IDLE_HIDE: Duration = Duration::from_secs(30);
const FADE_S: f32 = 0.4;
/// How long the engine waits for the cursor to land when it cannot tell where the
/// cursor is; otherwise `flight::time_to` says.
pub const GLIDE: Duration = Duration::from_millis(200);
/// "Stopped" stays this long.
const STOPPED_HOLD: Duration = Duration::from_millis(2500);
/// A shown step's words stay at least this long, so they can be read.
const WORDS_HOLD: Duration = Duration::from_millis(1100);
/// The frame around the target stays this long after the act.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const FRAME_HOLD: Duration = Duration::from_millis(500);

/// What the overlay shows at a moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Visual {
    pub look: Look,
    /// Seconds since this look began (drives the animations).
    pub phase_t: f32,
    /// Text in the pill under the drop.
    pub label: Option<String>,
    /// The words are of a step it takes, not of its state.
    pub doing: bool,
    pub opacity: f32,
}

/// The overlay's view of the engine's activity.
pub fn visual(act: &Activity) -> Option<Visual> {
    let since = act.phase_since.elapsed();
    let t = since.as_secs_f32();
    let fade_after = |hold: Duration| {
        let over = since.saturating_sub(hold).as_secs_f32();
        (1.0 - over / FADE_S).clamp(0.0, 1.0)
    };
    let v = |look, phase_t, label: Option<&str>, opacity| Visual { look, phase_t, label: label.map(String::from), doing: false, opacity };
    let idle = |after: Duration| {
        // back to idle after a result: the hide time counts from there
        let idle_for = since.saturating_sub(after);
        let over = idle_for.saturating_sub(IDLE_HIDE).as_secs_f32();
        v(Look::Idle, idle_for.as_secs_f32(), None, (1.0 - over / FADE_S).clamp(0.0, 1.0))
    };
    let shown = match act.phase {
        Phase::Offline => return None,
        // said for as long as it lasts: silence here looks like a hang
        _ if act.leaves.is_some() => return Some(v(Look::Paused, t, Some(&trf!("Waiting until you leave {}…", act.leaves.as_deref().unwrap_or_default())), 1.0)),
        Phase::Idle => idle(Duration::ZERO),
        Phase::Looking | Phase::Thinking if act.waits => v(Look::Paused, t, Some(tr!("Waiting for your answer")), 1.0),
        Phase::Looking => v(Look::Thinking, t, Some(tr!("Looking")), 1.0),
        Phase::Thinking => v(Look::Thinking, t, Some(tr!("Thinking")), 1.0),
        Phase::Working => v(Look::Working, t, Some(tr!("Working")), 1.0),
        Phase::Paused => v(Look::Paused, t, Some(tr!("Paused")), fade_after(IDLE_HIDE)),
        Phase::Error if since < ERROR_HOLD => Visual { look: Look::Error, phase_t: t, label: Some(act.problem().unwrap_or_else(|| tr!("Error").into())), doing: false, opacity: 1.0 },
        Phase::Error => idle(ERROR_HOLD),
        Phase::Done if since < DONE_HOLD => v(Look::Done, t, Some(tr!("Done")), 1.0),
        Phase::Done => idle(DONE_HOLD),
    };
    let mut shown = shown;
    // what it does right now, instead of the bare "Working"
    if let Some(sh) = &act.shown {
        let current = act.phase == Phase::Working || (matches!(act.phase, Phase::Done | Phase::Looking | Phase::Thinking) && sh.since.elapsed() < WORDS_HOLD);
        if act.drags() || current && sh.since + Duration::from_secs(5) > act.phase_since {
            shown.label = Some(sh.words.clone());
            shown.doing = true;
        }
    }
    if let Some(d) = act.doing().filter(|_| act.in_control() && !act.waits) {
        shown.label = Some(d.words.clone());
        shown.doing = true;
    }
    (shown.opacity > 0.0).then_some(shown)
}

/// Words for the person under the menu bar icon.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// Tells it from an earlier one with the same words.
    pub n: usize,
    pub text: String,
    /// It waits for an answer, so it stays until there is one.
    pub question: bool,
    /// "Confirm" and "Decline" answer it.
    pub confirm: bool,
    /// "Go on" takes up the task that was cut short.
    pub go_on: bool,
    /// "Put back as it was" puts the changed files back.
    pub put_back: bool,
    /// Something did not work.
    pub trouble: bool,
    /// What it is about, desktop points: the note points there, not at the menu bar.
    pub about: Option<crate::engine::Rect>,
}

/// A button of a note.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    GoOn,
    PutBack,
}

/// What the menu bar says about who is in control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Banner {
    /// The agent is in control, whoever started it.
    Active,
    /// The person has just stopped it.
    Stopped,
}

impl Banner {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn text(self) -> &'static str {
        match self {
            Banner::Active if crate::engine::daemon::window().is_some() => tr!("Ctrl+Esc to stop"),
            Banner::Active => tr!("Esc to stop"),
            Banner::Stopped => tr!("Stopped"),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn hint(self) -> &'static str {
        match self {
            Banner::Active if crate::engine::daemon::window().is_some() => tr!("The agent works in one window. To stop it, press Ctrl+Esc or click here"),
            Banner::Active => tr!("The agent is in control. To stop it, press Esc or click here"),
            Banner::Stopped => tr!("Stopped, you are in control"),
        }
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn banner(act: &Activity) -> Option<Banner> {
    match &act.stopped {
        Some((_, at)) => (at.elapsed() < STOPPED_HOLD).then_some(Banner::Stopped),
        None => act.in_control().then_some(Banner::Active),
    }
}

/// The agent's cursor is on the screen: from its first deed until control is back with the
/// person. A question is asked in a bubble: there is no cursor then.
pub fn cursor_out(act: &Activity) -> bool {
    act.in_control() && (act.acted || act.leaves.is_some()) && !act.waits
}

/// What the face at hand has to know of the agent's work.
pub fn work(act: &Activity) -> hand::Work {
    let just = |hold| act.phase_since.elapsed() < hold;
    let busy = act.in_control();
    let since = act.stopped.as_ref().map_or(act.phase_since, |(_, at)| *at);
    let end = match act.phase {
        _ if busy => None,
        _ if act.stopped.as_ref().is_some_and(|(_, at)| at.elapsed() < STOPPED_HOLD) => Some((false, tr!("Stopped").to_string())),
        Phase::Error if just(ERROR_HOLD) => Some((true, act.problem().unwrap_or_else(|| tr!("Error").into()))),
        Phase::Done if just(DONE_HOLD) => Some((false, tr!("Done").to_string())),
        _ => None,
    };
    let done = act.phase == Phase::Done && end.is_some();
    hand::Work { busy, out: cursor_out(act), asks: busy && act.waits, at: act.shown.as_ref().and_then(|s| s.place()), since: end.is_some().then_some(since), end, done, does: act.doing().map(|d| d.files), fulfilled: act.fulfilled() }
}

/// One figure at a time. The agent's cursor shows only the work itself and its short “Done”;
/// before the first deed and after the last the ear speaks, in the line on the screen or at the
/// pointer (`tells`). So the ear is asked now and then whether it is there, and the settings
/// where it speaks.
#[derive(Default)]
pub struct Yields(Option<(bool, std::time::Instant)>, Option<(bool, std::time::Instant)>);

impl Yields {
    pub fn now(&mut self, act: &Activity) -> bool {
        if cursor_out(act) {
            return false;
        }
        let fresh = |was: &mut Option<(bool, std::time::Instant)>, secs, look: fn() -> bool| match *was {
            Some((is, at)) if at.elapsed() < Duration::from_secs(secs) => is,
            _ => was.insert((look(), std::time::Instant::now())).0,
        };
        // the setting may be changed in the middle of a task
        fresh(&mut self.0, 5, crate::ear::is_running) && (!says_done(act) || fresh(&mut self.1, 1, || crate::engine::prefs::EnginePrefs::load().face_stays()))
    }
}

pub fn done_hold(act: &Activity) -> Duration {
    if octo::snows() && act.fulfilled().is_some() { octo::SNOW } else { DONE_HOLD }
}

/// The short “Done” after the work.
fn says_done(act: &Activity) -> bool {
    !act.in_control() && act.phase == Phase::Done && act.phase_since.elapsed() < done_hold(act)
}

/// Where the agent's cursor is while a task goes on; None: with the system pointer.
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub fn away(act: &Activity) -> Option<(f64, f64)> {
    let going = match act.phase {
        // next to the pointer, where the person looks
        _ if act.leaves.is_some() => false,
        Phase::Working | Phase::Looking | Phase::Thinking => true,
        Phase::Done => act.phase_since.elapsed() < done_hold(act),
        Phase::Error => act.phase_since.elapsed() < ERROR_HOLD,
        Phase::Idle | Phase::Paused | Phase::Offline => false,
    };
    act.shown.as_ref().filter(|_| going).and_then(|s| s.place())
}

/// The frame around what the step acts on, with its opacity.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn frame(act: &Activity) -> Option<(crate::engine::Rect, f32)> {
    let s = act.shown.as_ref().filter(|_| act.leaves.is_none())?;
    let r = s.frame.filter(|r| r.width() > 2.0 && r.height() > 2.0)?;
    if matches!(act.phase, Phase::Paused | Phase::Offline | Phase::Error) {
        return None;
    }
    let out = match s.acted {
        Some(t) => 1.0 - t.elapsed().saturating_sub(FRAME_HOLD).as_secs_f32() / FADE_S,
        None if act.phase == Phase::Working || s.asking => 1.0,
        None => 0.0,
    };
    let a = out.clamp(0.0, 1.0) * (s.since.elapsed().as_secs_f32() / 0.12).min(1.0);
    (a > 0.0).then_some((r, a))
}

/// Colour of the dot in the pill, by look.
pub fn dot_color(look: Look) -> u32 {
    match look {
        Look::Paused => 0xF5B430,
        Look::Error => 0xE8466A,
        Look::Done => 0x34C27A,
        _ => 0xF4F4F6,
    }
}

/// The seven looks side by side, drawn without a window, like a design sheet:
/// `--overlay-snapshot OUT.png [light]`.
pub fn snapshot(args: &[String]) -> i32 {
    use crate::win::{art, look as colours, shot};
    use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Stroke, StrokeKind};
    let Some(out) = args.first().cloned() else {
        eprintln!("--overlay-snapshot OUT.png [light|octopus]");
        return 2;
    };
    let light = args.iter().any(|a| a == "light");
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    if args.iter().any(|a| a == "octopus") {
        return octo::sheet(&out);
    }
    if args.get(1).is_some_and(|a| a == "ink") {
        return match ink::snapshot(&out, &args[2..]) {
            Ok(()) => {
                println!("{}", out);
                0
            }
            Err(e) => {
                eprintln!("{}", e);
                1
            }
        };
    }
    #[cfg(target_os = "macos")]
    if args.iter().any(|a| a == "ear") {
        return ear_sheet(&out);
    }
    let meta: [(Look, f32, Option<f32>, &str, &str, Option<&str>); 7] = [
        (Look::Idle, 1.0, None, tr!("Waiting"), tr!("Follows the pointer"), None),
        (Look::Listening, 0.5, None, tr!("Listening"), tr!("Waves of dots and rings follow the voice"), Some(tr!("Listening"))),
        (Look::Thinking, 0.55, None, tr!("Thinking"), tr!("Dots run in a circle while it plans"), Some(tr!("Thinking"))),
        (Look::Working, 1.0, Some(0.18), tr!("Working"), tr!("Flies to the place and acts"), Some(tr!("Working"))),
        (Look::Paused, 1.0, None, tr!("Paused"), tr!("An amber sign, everything stands still"), Some(tr!("Paused"))),
        (Look::Error, 0.06, None, tr!("Error"), tr!("One shake and a plain caption"), Some(tr!("Nothing changed"))),
        (Look::Done, 1.0, None, tr!("Done"), tr!("Landed and checked"), Some(tr!("Done"))),
    ];
    let (card, gap, edge) = (vec2(176.0, 256.0), 14.0, 20.0);
    let size = vec2(edge * 2.0 + card.x * 7.0 + gap * 6.0, edge * 2.0 + card.y);
    let look = colours::Look::new(!light);
    let pic = shot::draw(size, 2.0, art::fonts, |ui| {
        let p = ui.painter();
        p.rect_filled(ui.max_rect(), 0.0, look.page);
        for (k, (state, t, click, title, sub, pill)) in meta.iter().enumerate() {
            let r = Rect::from_min_size(pos2(edge + (card.x + gap) * k as f32, edge), card);
            p.rect(r, 14.0, look.card, Stroke::new(1.0, look.border), StrokeKind::Inside);
            let scene = draw::Scene { look: *state, phase_t: *t, click_age: *click, opacity: 1.0, arrow: *state == Look::Working };
            let (w, h, mut px) = draw::render(scene, 2.0);
            draw::unpremultiply(&mut px);
            let t = ui.ctx().load_texture(*title, egui::ColorImage::from_rgba_unmultiplied([w, h], &px), Default::default());
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            p.image(t.id(), Rect::from_center_size(pos2(r.center().x, r.top() + 72.0), vec2(108.0, 108.0)), whole, Color32::WHITE);
            if let Some(words) = pill {
                let g = p.layout_no_wrap(words.to_string(), colours::med(11.0), look.text);
                let plate = Rect::from_center_size(pos2(r.center().x, r.top() + 144.0), vec2(g.size().x + 34.0, 24.0));
                p.rect_filled(plate, 13.0, look.pill);
                let [_, red, green, blue] = dot_color(*state).to_be_bytes();
                p.circle_filled(pos2(plate.left() + 13.0, plate.center().y), 3.5, Color32::from_rgb(red, green, blue));
                p.galley(pos2(plate.left() + 22.0, plate.center().y - g.size().y / 2.0), g, look.text);
            }
            p.hline(r.x_range(), r.top() + 168.0, Stroke::new(1.0, look.border));
            p.text(pos2(r.left() + 14.0, r.top() + 182.0), Align2::LEFT_TOP, *title, colours::med(14.0), look.text);
            let g = p.layout(sub.to_string(), colours::reg(12.0), look.gray, card.x - 28.0);
            p.galley(pos2(r.left() + 14.0, r.top() + 204.0), g, look.gray);
        }
    });
    match pic.image().save(&out) {
        Ok(()) => {
            println!("{}", out);
            0
        }
        Err(e) => {
            eprintln!("Cannot write {}: {}", out, e);
            1
        }
    }
}

/// The ear's overlay as its window draws it, one state per panel: hearing,
/// recognizing, heard. `--overlay-snapshot OUT.png ear`.
#[cfg(target_os = "macos")]
fn ear_sheet(out: &str) -> i32 {
    use dictation::indicator::{DotScope, Stage};
    use image::{imageops, Rgba, RgbaImage};
    let s = 2.0f32;
    let (ww, wh) = ((mac::WIN_W as f32 * s) as u32, (mac::WIN_H as f32 * s) as u32);
    let to_image = |(w, h, mut px): (usize, usize, Vec<u8>)| {
        draw::unpremultiply(&mut px);
        RgbaImage::from_raw(w as u32, h as u32, px).expect("size")
    };
    let mut sheet = RgbaImage::from_pixel(ww * 3, wh, Rgba([236, 236, 238, 255]));
    let stages = [(Look::Listening, Stage::Listening, -18.0), (Look::Thinking, Stage::Processing(Default::default()), -60.0), (Look::Done, Stage::Done, -60.0)];
    for (i, (look, stage, db)) in stages.into_iter().enumerate() {
        let mut dots = DotScope::default();
        // a voice that rises and falls, so the dots have something to show
        for k in 0..120 {
            let wave = if stage == Stage::Listening { db + 14.0 * ((k as f32) * 0.21).sin().abs() } else { db };
            dots.advance(1.0 / 60.0, wave, stage);
        }
        let mut panel = RgbaImage::from_pixel(ww, wh, Rgba([236, 236, 238, 255]));
        let drop = to_image(draw::render(draw::Scene { look, phase_t: 0.5, click_age: None, opacity: 1.0, arrow: false }, s));
        imageops::overlay(&mut panel, &drop, 0, 0);
        if look != Look::Done {
            let pill = to_image(dots.render(s, true));
            imageops::overlay(&mut panel, &pill, (mac::DOTS_X as f32 * s) as i64, (mac::DOTS_Y as f32 * s) as i64);
        }
        imageops::overlay(&mut sheet, &panel, (i as u32 * ww) as i64, 0);
    }
    match sheet.save(out) {
        Ok(()) => {
            println!("{}", out);
            0
        }
        Err(e) => {
            eprintln!("Cannot write {}: {}", out, e);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn act(phase: Phase, ago: Duration) -> Activity {
        Activity { phase, phase_since: Instant::now() - ago, ..Default::default() }
    }

    #[test]
    fn offline_shows_nothing() {
        assert!(visual(&act(Phase::Offline, Duration::ZERO)).is_none());
    }

    #[test]
    fn results_hold_then_return_to_idle() {
        assert_eq!(visual(&act(Phase::Done, Duration::from_millis(200))).unwrap().look, Look::Done);
        assert_eq!(visual(&act(Phase::Done, Duration::from_secs(2))).unwrap().look, Look::Idle);
        let e = visual(&act(Phase::Error, Duration::from_millis(100))).unwrap();
        assert_eq!((e.look, e.label.as_deref()), (Look::Error, Some("Error")));
        assert_eq!(visual(&act(Phase::Error, Duration::from_secs(4))).unwrap().look, Look::Idle);
    }

    #[test]
    fn the_face_is_the_cursor_only_while_something_is_done() {
        let mut a = act(Phase::Thinking, Duration::ZERO);
        a.tasks = 1;
        assert!(work(&a).busy && !cursor_out(&a), "it thinks in its own place");
        a.acted = true;
        assert!(cursor_out(&a), "also while it thinks between the steps");
        a.waits = true;
        assert!(!says_done(&a) && !cursor_out(&a) && !work(&a).out && work(&a).asks, "the face asks");
        a.waits = false;
        a.tasks = 0;
        a.set_phase(Phase::Done);
        let w = work(&a);
        assert!(!w.out && w.done && w.end.is_some() && w.since.is_some(), "the face tells the end");
        assert!(says_done(&a), "and so does the cursor, where the face is not");
        a.phase_since = Instant::now() - Duration::from_secs(2);
        assert_eq!(work(&a).end, None);
    }

    #[test]
    fn waiting_for_the_person_to_leave_is_said_at_the_pointer() {
        let mut a = act(Phase::Idle, Duration::from_secs(90));
        let mut go = |l: &str| {
            a.apply(&serde_json::from_str(l).unwrap());
            a.phase_since = Instant::now() - Duration::from_secs(90);
            (visual(&a).and_then(|v| v.label), cursor_out(&a), away(&a))
        };
        go(r#"{"type":"task","on":true}"#);
        assert_eq!(go(r#"{"type":"leaving","app":"Notes"}"#), (Some("Waiting until you leave Notes…".into()), true, None));
        assert!(!go(r#"{"type":"leaving","app":null}"#).0.is_some_and(|l| l.contains("Notes")));
        go(r#"{"type":"leaving","app":"Notes"}"#);
        assert!(!go(r#"{"type":"task","on":false}"#).0.is_some_and(|l| l.contains("Notes")));
    }

    #[test]
    fn idle_fades_away() {
        assert_eq!(visual(&act(Phase::Idle, Duration::from_secs(5))).unwrap().opacity, 1.0);
        assert!(visual(&act(Phase::Idle, Duration::from_secs(31))).is_none());
        // done 1.5 s, then idle: hidden 30 s after that, not after the run
        assert!(visual(&act(Phase::Done, Duration::from_secs(30))).is_some());
        assert!(visual(&act(Phase::Paused, Duration::from_secs(40))).is_none());
    }

    #[test]
    fn working_and_thinking_have_labels() {
        assert_eq!(visual(&act(Phase::Working, Duration::from_secs(50))).unwrap().label.as_deref(), Some("Working"));
        assert_eq!(visual(&act(Phase::Thinking, Duration::ZERO)).unwrap().look, Look::Thinking);
    }

    #[test]
    fn a_shown_step_moves_the_cursor_and_frames_the_target() {
        let mut a = act(Phase::Working, Duration::ZERO);
        assert_eq!((away(&a), frame(&a)), (None, None));
        a.apply(&serde_json::from_str(r#"{"type":"show","step":1,"act":"aim","at":[10.0,20.0],"frame":{"x0":0.0,"y0":0.0,"x1":30.0,"y1":30.0},"text":"Open"}"#).unwrap());
        a.shown.as_mut().unwrap().since -= Duration::from_millis(200);
        assert_eq!(away(&a), Some((10.0, 20.0)));
        assert_eq!(frame(&a).unwrap().1, 1.0);
        assert_eq!(visual(&a).unwrap().label.as_deref(), Some("Pressing “Open”"));
        // the person takes over: the cursor goes back, the frame is gone
        a.set_phase(Phase::Paused);
        assert_eq!((away(&a), frame(&a)), (None, None));
        assert_eq!(visual(&a).unwrap().label.as_deref(), Some("Paused"));
    }

    #[test]
    fn stale_because_of_the_person_is_a_pause() {
        let mut a = Activity::default();
        a.connected(true);
        for l in [
            r#"{"type":"request","cmd":"run","token":1}"#,
            r#"{"type":"escalate","step":1,"code":"stale_context","reason":"user_input","note":""}"#,
            r#"{"type":"request_done","cmd":"run","token":1}"#,
        ] {
            a.apply(&serde_json::from_str(l).unwrap());
        }
        assert_eq!(visual(&a).unwrap().look, Look::Paused);
    }

    #[test]
    fn error_label_is_plain_words() {
        let mut a = Activity::default();
        a.connected(true);
        for l in [
            r#"{"type":"request","cmd":"run","token":1}"#,
            r#"{"type":"queued","step":1,"cmd":"click left"}"#,
            r#"{"type":"result","step":1,"command":"click left","status":"failed","code":"no_effect","metrics":{}}"#,
            r#"{"type":"escalate","step":1,"code":"no_effect","reason":"screen_change","note":""}"#,
            r#"{"type":"request_done","cmd":"run","token":1}"#,
        ] {
            a.apply(&serde_json::from_str(l).unwrap());
        }
        let v = visual(&a).unwrap();
        assert_eq!(v.look, Look::Error);
        assert_eq!(v.label.as_deref(), Some("Nothing changed on the screen"));
    }
}
