//! Runs parsed commands on the desktop and keeps its timing rules.

use crate::desktop;
use crate::dsl::{Button, Command, Coord};
use crate::keys;
use crate::motion::{self, SpeedPreset};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Maps picture pixels (what the model sees) to global desktop points.
#[derive(Clone, Copy, Debug)]
pub struct PictureMap {
    pub pic_w: f64,
    pub pic_h: f64,
    pub origin: (f64, f64),
    pub size_pts: (f64, f64),
}

impl PictureMap {
    pub fn to_points(&self, x: f64, y: f64) -> (f64, f64) {
        (self.origin.0 + x * self.size_pts.0 / self.pic_w, self.origin.1 + y * self.size_pts.1 / self.pic_h)
    }
    pub fn to_picture(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.origin.0) * self.pic_w / self.size_pts.0, (y - self.origin.1) * self.pic_h / self.size_pts.1)
    }
}

#[derive(Debug)]
pub enum ExecError {
    /// The person pressed Escape, ⌘⇧. or the Stop button.
    Stopped,
    /// The person used the mouse or keyboard while the agent worked.
    Interrupted,
    /// The person is in the very program whose window is worked in from the background.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    InFront,
    /// The person has said something new to the task.
    Spoke,
    Failed(String),
}

/// Visible typing: the time a letter takes, and the most the pauses of a whole text add up to.
const VISIBLE_CHAR_MS: f64 = 16.0;
const VISIBLE_TEXT_MS: f64 = 500.0;

/// The pause after a key goes down and again after it goes up, so half of a letter's time.
fn visible_pause_ms(letters: usize) -> f64 {
    (VISIBLE_TEXT_MS / letters.max(1) as f64).min(VISIBLE_CHAR_MS) / 2.0
}

#[derive(Clone, Debug)]
pub struct ExecSettings {
    pub preset: SpeedPreset,
    pub text_event_ms: f64,
    pub pause_on_user_input: bool,
    pub dry_run: bool,
}

pub struct Executor {
    pub map: PictureMap,
    pub settings: ExecSettings,
    pub stop: Arc<AtomicBool>,
    held_keys: Vec<u16>,
    held_button: Option<Button>,
    /// `release_all` let go of a held button that no step has pressed again since: the
    /// model, told of it or not, may still send the `up` it planned.
    let_go: bool,
    last_set: Option<(f64, f64)>,
    /// Where we recently put the pointer (fallback detector, no event tap).
    trail: VecDeque<(Instant, (f64, f64))>,
    /// Since when the person's input counts as an interruption.
    since: Instant,
    /// Fallback detector: the pointer has been off our path since this moment.
    suspect: Option<Instant>,
    pub angle: f64,
    epoch: Instant,
    esc_was_down: bool,
    virtual_cursor: (f64, f64),
    /// Moves and typing slow enough to follow by eye.
    pub visible: bool,
    /// `slide` has just brought the pointer to its place; no program knows of it yet.
    slid: bool,
    /// See `Actuator::flown`.
    pub flown: bool,
}

impl Executor {
    pub fn new(map: PictureMap, settings: ExecSettings, stop: Arc<AtomicBool>, epoch: Instant) -> Self {
        let c = desktop::cursor();
        Executor {
            map,
            settings,
            stop,
            held_keys: Vec::new(),
            held_button: None,
            let_go: false,
            last_set: None,
            trail: VecDeque::new(),
            since: Instant::now(),
            suspect: None,
            angle: 0.0,
            epoch,
            esc_was_down: false,
            virtual_cursor: c,
            visible: false,
            slid: false,
            flown: false,
        }
    }

    /// The person's input after `at` interrupts our commands. Call it with the
    /// moment the picture the commands were decided on was taken.
    pub fn arm(&mut self, at: Instant) {
        self.since = at;
        self.suspect = None;
    }

    /// Did the person click, scroll or press a key? Moving the mouse alone is not
    /// an interruption, unless we are dragging something with it. With the event tap
    /// we only count events without our marker. Without it we compare the pointer with
    /// the path we drew in the last moments (posted events land with a delay)
    /// and require the difference to last, so a lagging cursor is not a person.
    fn user_interfered(&mut self) -> bool {
        if desktop::watch::active() {
            let kind = desktop::watch::foreign_since(self.since);
            return kind.is_some_and(|k| k != desktop::watch::Kind::Pointer || self.held_button.is_some());
        }
        if self.last_set.is_none() || self.held_button.is_none() {
            return false;
        }
        let now = Instant::now();
        while self.trail.len() > 2 && self.trail.front().is_some_and(|(t, _)| now.duration_since(*t) > TRAIL_KEEP) {
            self.trail.pop_front();
        }
        let pts: Vec<(f64, f64)> = self.trail.iter().map(|(_, p)| *p).collect();
        let off = distance_to_path(desktop::cursor(), &pts) > USER_MOVE_PT;
        if !off {
            self.suspect = None;
            return false;
        }
        let first = *self.suspect.get_or_insert(now);
        now.duration_since(first) >= SUSPECT_HOLD
    }

    fn remember_pointer(&mut self, x: f64, y: f64) {
        self.last_set = Some((x, y));
        self.trail.push_back((Instant::now(), (x, y)));
        if self.trail.len() > 256 {
            self.trail.pop_front();
        }
    }

    pub fn held_modifiers(&self) -> Vec<String> {
        let mut v: Vec<String> = self.held_keys.iter().map(|k| key_name(*k)).collect();
        if let Some(b) = self.held_button {
            v.push(format!("mouse {}", b.name()));
        }
        v
    }

    /// Where the pointer is for our next press, release or move: where we have just
    /// put it, since the system shows a posted move a little later.
    fn cursor(&self) -> (f64, f64) {
        if self.settings.dry_run {
            return self.virtual_cursor;
        }
        just_set(self.trail.back(), Instant::now()).unwrap_or_else(desktop::cursor)
    }

    fn flags(&self) -> u64 {
        self.held_keys.iter().map(|k| desktop::flag_bits(*k)).fold(0, |a, b| a | b)
    }

    /// One Escape of the person, or ⌘⇧. Our own Escape does not count.
    pub fn poll_stop(&mut self) -> Result<(), ExecError> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(ExecError::Stopped);
        }
        let esc = if desktop::watch::active() {
            desktop::watch::escape_since(self.since)
        } else {
            let down = desktop::key_down_now(keys::ESCAPE);
            let pressed = down && !self.esc_was_down && !desktop::watch::own_escape_recent();
            self.esc_was_down = down;
            pressed
        };
        if esc {
            self.stop.store(true, Ordering::Relaxed);
            return Err(ExecError::Stopped);
        }
        let cmd = desktop::key_down_now(keys::CMD) || desktop::key_down_now(54);
        let shift = desktop::key_down_now(keys::SHIFT) || desktop::key_down_now(60);
        if cmd && shift && desktop::key_down_now(keys::PERIOD) {
            self.stop.store(true, Ordering::Relaxed);
            return Err(ExecError::Stopped);
        }
        if self.settings.pause_on_user_input && !self.settings.dry_run && self.user_interfered() {
            return Err(ExecError::Interrupted);
        }
        Ok(())
    }

    /// Windows adds the Ctrl the person holds to our click. Held for long it is their turn.
    #[cfg(target_os = "windows")]
    fn modifiers_let_go(&mut self) -> Result<(), ExecError> {
        const HELD_MOST: Duration = Duration::from_secs(5);
        let began = Instant::now();
        while !self.settings.dry_run && desktop::holds_modifier() {
            self.poll_stop()?;
            if began.elapsed() > HELD_MOST {
                return if self.settings.pause_on_user_input { Err(ExecError::Interrupted) } else { Ok(()) };
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        Ok(())
    }

    fn pause(&mut self, d: Duration) -> Result<(), ExecError> {
        let end = Instant::now() + d;
        while Instant::now() < end {
            self.poll_stop()?;
            let left = end.saturating_duration_since(Instant::now());
            std::thread::sleep(left.min(Duration::from_millis(8)));
        }
        self.poll_stop()
    }

    fn post_move(&mut self, x: f64, y: f64) -> Result<(), ExecError> {
        if self.settings.dry_run {
            self.virtual_cursor = (x, y);
            return Ok(());
        }
        desktop::move_to(x, y, self.held_button, self.flags()).map_err(ExecError::Failed)?;
        self.remember_pointer(x, y);
        Ok(())
    }

    fn animate_to(&mut self, tx: f64, ty: f64, explicit: Option<f64>) -> Result<(), ExecError> {
        let (sx, sy) = self.cursor();
        let dist = ((tx - sx).powi(2) + (ty - sy).powi(2)).sqrt();
        let secs = motion::move_duration(dist, if self.visible { SpeedPreset::Deliberate } else { self.settings.preset }, explicit);
        if std::mem::take(&mut self.slid) && dist < 0.5 {
            return self.arrive(tx, ty);
        }
        if std::mem::take(&mut self.flown) && self.held_button.is_none() {
            return self.arrive(tx, ty);
        }
        if secs <= 0.0 || dist < 0.5 {
            return self.post_move(tx, ty);
        }
        if explicit.is_none() && self.held_button.is_none() {
            // a little longer than the straight run: it starts and ends at rest
            self.slide((tx, ty), secs * 1.3)?;
            self.slid = false;
            return self.arrive(tx, ty);
        }
        let start = Instant::now();
        let step = Duration::from_secs_f64(1.0 / motion::FRAME_HZ);
        loop {
            let t = start.elapsed().as_secs_f64() / secs;
            if t >= 1.0 {
                break;
            }
            let e = motion::ease(t);
            self.post_move(sx + (tx - sx) * e, sy + (ty - sy) * e)?;
            self.pause(step)?;
        }
        self.post_move(tx, ty)
    }

    /// The program under the pointer learns that it has come, a moment before the press.
    fn arrive(&mut self, x: f64, y: f64) -> Result<(), ExecError> {
        self.post_move(x, y)?;
        self.pause(Duration::from_millis(15))
    }

    /// Takes the pointer to `to` in `secs`, by the clock, along the way a hand goes.
    pub fn slide(&mut self, to: (f64, f64), secs: f64) -> Result<(), ExecError> {
        if self.settings.dry_run || self.held_button.is_some() {
            return Ok(());
        }
        let from = self.cursor();
        let start = Instant::now();
        let step = Duration::from_secs_f64(1.0 / motion::FRAME_HZ);
        loop {
            let t = if secs > 0.0 { start.elapsed().as_secs_f64() / secs } else { 1.0 };
            let (x, y) = crate::overlay::flight::place(from, to, t);
            desktop::put_pointer(x, y).map_err(ExecError::Failed)?;
            self.remember_pointer(x, y);
            if t >= 1.0 {
                self.slid = true;
                return Ok(());
            }
            self.pause(step)?;
        }
    }

    pub fn cursor_now(&self) -> (f64, f64) {
        self.cursor()
    }

    fn check_inside(&self, x: f64, y: f64) -> Result<(), ExecError> {
        if x < 0.0 || y < 0.0 || x > self.map.pic_w || y > self.map.pic_h {
            return Err(ExecError::Failed(
                "Absolute mouse coordinates must be within the picture. Use + or - in move for relative offsets.".into(),
            ));
        }
        Ok(())
    }

    fn tap_combo(&mut self, names: &[String]) -> Result<(), ExecError> {
        let codes: Vec<u16> = names.iter().filter_map(|n| keys::keycode(n)).collect();
        for c in &codes {
            if self.held_keys.contains(c) && !keys::is_modifier(*c) {
                return Err(ExecError::Failed(format!("{} is already held. Use release before tapping it.", key_name(*c))));
            }
        }
        if self.settings.dry_run {
            return Ok(());
        }
        let (mods, main): (Vec<u16>, Vec<u16>) = codes.iter().partition(|c| keys::is_modifier(**c));
        // it may be a copy or a paste
        #[cfg(target_os = "windows")]
        if !mods.is_empty() {
            desktop::clipboard_back();
        }
        send_combo(&mods, &main, self.flags(), &mut desktop::key).map_err(ExecError::Failed)
    }

    /// A press while the button is still down from an unfinished drag: the drag ends where
    /// the pointer is, then the new press goes as asked, instead of failing the step.
    fn lift_held(&mut self) -> Result<(), ExecError> {
        let Some(b) = self.held_button.take() else { return Ok(()) };
        if !self.settings.dry_run {
            let (x, y) = self.cursor();
            desktop::button(b, false, x, y, 1, self.flags()).map_err(ExecError::Failed)?;
        }
        Ok(())
    }

    /// Lift every held key and mouse button ("release takes no arguments and clears all holds").
    pub fn release_all(&mut self) -> Result<(), ExecError> {
        if !self.settings.dry_run {
            // one that fails does not leave the others down
            let mut res = Ok(());
            self.let_go |= self.held_button.is_some();
            if let Some(b) = self.held_button.take() {
                let (x, y) = self.cursor();
                res = res.and(desktop::button(b, false, x, y, 1, 0));
            }
            while let Some(k) = self.held_keys.pop() {
                res = res.and(desktop::key(k, false, self.flags()));
            }
            return res.map_err(ExecError::Failed);
        } else {
            self.let_go |= self.held_button.is_some();
            self.held_button = None;
            self.held_keys.clear();
        }
        Ok(())
    }

    pub fn run(&mut self, cmd: &Command) -> Result<(), ExecError> {
        self.poll_stop()?;
        #[cfg(target_os = "windows")]
        if !matches!(cmd, Command::Move { .. } | Command::Sleep(_) | Command::Release) {
            self.modifiers_let_go()?;
        }
        match cmd {
            Command::Move { x, y, speed } => {
                let (cx, cy) = self.map.to_picture(self.cursor().0, self.cursor().1);
                let px = match x {
                    Coord::Abs(v) => *v,
                    Coord::Rel(d) => cx + d,
                };
                let py = match y {
                    Coord::Abs(v) => *v,
                    Coord::Rel(d) => cy + d,
                };
                if matches!(x, Coord::Abs(_)) || matches!(y, Coord::Abs(_)) {
                    self.check_inside(px, py)?;
                }
                let (tx, ty) = self.map.to_points(px, py);
                self.animate_to(tx, ty, *speed)?;
            }
            Command::Set { .. } => return Err(ExecError::Failed("set works through the engine only.".into())),
            Command::Menu(_) => return Err(ExecError::Failed("menu works through the engine only.".into())),
            Command::Click { button, count, at } => {
                self.let_go = false;
                self.lift_held()?;
                // a click at a point flies there first, as `move` would
                let mut goal = None;
                if let Some((px, py)) = at {
                    self.check_inside(*px, *py)?;
                    let (tx, ty) = self.map.to_points(*px, *py);
                    self.animate_to(tx, ty, None)?;
                    goal = Some((tx, ty));
                }
                #[cfg(target_os = "windows")]
                desktop::clipboard_back();
                if !self.settings.dry_run {
                    // at the point itself: the person may be nudging the mouse meanwhile
                    let (x, y) = goal.unwrap_or_else(|| self.cursor());
                    #[cfg(target_os = "windows")]
                    self.modifiers_let_go()?;
                    for n in 1..=*count {
                        desktop::button(*button, true, x, y, n as i64, self.flags()).map_err(ExecError::Failed)?;
                        std::thread::sleep(Duration::from_millis(12));
                        desktop::button(*button, false, x, y, n as i64, self.flags()).map_err(ExecError::Failed)?;
                        if n < *count {
                            std::thread::sleep(Duration::from_millis(40));
                        }
                    }
                    self.remember_pointer(x, y);
                }
            }
            Command::Down(b) => {
                self.let_go = false;
                self.lift_held()?;
                if !self.settings.dry_run {
                    let (x, y) = self.cursor();
                    desktop::button(*b, true, x, y, 1, self.flags()).map_err(ExecError::Failed)?;
                    self.remember_pointer(x, y);
                }
                self.held_button = Some(*b);
            }
            Command::Up { button, at } => {
                let b = self.held_button.unwrap_or(*button);
                if self.held_button.is_none() {
                    return up_with_nothing_held(std::mem::take(&mut self.let_go));
                }
                if let Some((x, y)) = at {
                    self.check_inside(*x, *y)?;
                    let (tx, ty) = self.map.to_points(*x, *y);
                    self.animate_to(tx, ty, None)?;
                }
                if !self.settings.dry_run {
                    // what is dragged lands at the point named, not where a late move has got to
                    let (x, y) = self.cursor();
                    desktop::button(b, false, x, y, 1, self.flags()).map_err(ExecError::Failed)?;
                }
                self.held_button = None;
            }
            Command::Text(t) => {
                if !self.held_keys.is_empty() || self.held_button.is_some() {
                    return Err(ExecError::Failed("Use release before text when any keys or modifiers are held.".into()));
                }
                #[cfg(target_os = "windows")]
                if !self.settings.dry_run {
                    // paste each line, Return between lines; type only when the
                    // clipboard holds something that must not be replaced
                    let mut pasted = true;
                    for (i, line) in t.split('\n').enumerate() {
                        self.poll_stop()?;
                        if i > 0 {
                            desktop::key(keys::RETURN, true, 0).map_err(ExecError::Failed)?;
                            desktop::key(keys::RETURN, false, 0).map_err(ExecError::Failed)?;
                        }
                        if !line.is_empty() && !desktop::paste_text(line).map_err(ExecError::Failed)? {
                            if i > 0 {
                                // earlier lines are in already: typing all of it again would repeat them
                                return Err(ExecError::Failed("The clipboard changed while pasting the text.".into()));
                            }
                            pasted = false;
                            break;
                        }
                    }
                    if pasted {
                        return Ok(());
                    }
                }
                if !self.settings.dry_run {
                    // Windows apps (the new Notepad among them) drop or garble Unicode key
                    // events that come faster than about 10 ms apart
                    let floor = if cfg!(target_os = "windows") { 20.0 } else { 0.0 };
                    let mut ms = self.settings.text_event_ms.max(floor);
                    if self.visible {
                        // letter by letter, but a long text does not keep the person waiting
                        ms = ms.max(visible_pause_ms(t.chars().count()));
                    }
                    let delay = Duration::from_secs_f64(ms / 1000.0);
                    let mut buf = [0u8; 4];
                    for ch in t.chars() {
                        self.poll_stop()?;
                        if ch == '\n' {
                            desktop::key(keys::RETURN, true, 0).map_err(ExecError::Failed)?;
                            desktop::key(keys::RETURN, false, 0).map_err(ExecError::Failed)?;
                            continue;
                        }
                        let s = ch.encode_utf8(&mut buf);
                        desktop::type_char(s, true).map_err(ExecError::Failed)?;
                        if !delay.is_zero() {
                            std::thread::sleep(delay);
                        }
                        desktop::type_char(s, false).map_err(ExecError::Failed)?;
                        if !delay.is_zero() {
                            std::thread::sleep(delay);
                        }
                    }
                }
            }
            Command::Key(names) => self.tap_combo(names)?,
            Command::Hold(names) => {
                for n in names {
                    let code = keys::keycode(n).ok_or_else(|| ExecError::Failed(format!("Unknown key {}", n)))?;
                    if self.held_keys.contains(&code) {
                        continue;
                    }
                    self.held_keys.push(code);
                    if !self.settings.dry_run {
                        desktop::key(code, true, self.flags()).map_err(ExecError::Failed)?;
                    }
                }
            }
            Command::Release => self.release_all()?,
            Command::Scroll { dy, dx } => {
                if !self.settings.dry_run {
                    // Deliver in slices so long scrolls look natural and stay interruptible.
                    let steps = ((dy.abs().max(dx.abs()) as f64) / 60.0).ceil().max(1.0) as i32;
                    for i in 0..steps {
                        let sy = dy / steps + if i == steps - 1 { dy % steps } else { 0 };
                        let sx = dx / steps + if i == steps - 1 { dx % steps } else { 0 };
                        desktop::scroll(sy, sx, self.flags()).map_err(ExecError::Failed)?;
                        self.pause(Duration::from_millis(8))?;
                    }
                }
            }
            Command::Sleep(ms) => self.pause(Duration::from_millis(*ms))?,
            Command::Wait(t) => {
                let now = self.epoch.elapsed().as_secs_f64();
                if *t > now {
                    self.pause(Duration::from_secs_f64((*t - now).min(120.0)))?;
                }
            }
            Command::Angle(a) => {
                self.angle = *a;
            }
            Command::Confirm { ms, x, y } => {
                if !self.held_keys.is_empty() || self.held_button.is_some() {
                    return Err(ExecError::Failed("Use release before confirm.".into()));
                }
                self.check_inside(*x, *y)?;
                let (tx, ty) = self.map.to_points(*x, *y);
                self.animate_to(tx, ty, None)?;
                self.pause(Duration::from_millis(*ms))?;
            }
            Command::ConfirmCancel | Command::Inspect => {}
            Command::Hotkey(name) => {
                if !self.held_keys.is_empty() || self.held_button.is_some() {
                    return Err(ExecError::Failed("Use release before a symbolic hotkey when keys or mouse buttons are held.".into()));
                }
                let combo = keys::symbolic_hotkey(name).ok_or_else(|| ExecError::Failed("Unsupported hotkey.".into()))?;
                let names: Vec<String> = combo.iter().map(|s| s.to_string()).collect();
                self.tap_combo(&names)?;
            }
            Command::Say(_) | Command::Done(_) | Command::Hangup => {}
        }
        Ok(())
    }

    /// Current cursor in picture pixels, for the observation text.
    pub fn cursor_in_picture(&self) -> (f64, f64) {
        let (x, y) = self.cursor();
        self.map.to_picture(x, y)
    }
}

/// Our last pointer position while the system may not show it yet.
fn just_set(last: Option<&(Instant, (f64, f64))>, now: Instant) -> Option<(f64, f64)> {
    last.filter(|(t, _)| now.duration_since(*t) < POSTED_LAG).map(|(_, p)| *p)
}

/// A key combination. Whatever went down comes up again, also when a key fails
/// midway: a modifier left down would change everything the person types next.
fn send_combo(mods: &[u16], main: &[u16], held: u64, key: &mut dyn FnMut(u16, bool, u64) -> Result<(), String>) -> Result<(), String> {
    let mut flags = held;
    let mut res = Ok(());
    let mut down = Vec::new();
    for m in mods {
        flags |= desktop::flag_bits(*m);
        // noted before it is sent: a failed press may have gone through
        down.push(*m);
        res = key(*m, true, flags);
        if res.is_err() {
            break;
        }
    }
    if res.is_ok() {
        for k in main {
            res = key(*k, true, flags);
            std::thread::sleep(Duration::from_millis(8));
            res = res.and(key(*k, false, flags));
            if res.is_err() {
                break;
            }
        }
        if main.is_empty() {
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    // on macOS the key carries its modifiers; a Windows app that is busy looks at them only
    // when it gets to the key, and Ctrl+S let go by then is an «s» in the document
    if cfg!(target_os = "windows") && !down.is_empty() && !main.is_empty() {
        std::thread::sleep(Duration::from_millis(25));
    }
    for m in down.iter().rev() {
        flags &= !desktop::flag_bits(*m);
        res = res.and(key(*m, false, flags | held));
    }
    res
}

pub fn key_name(code: u16) -> String {
    match code {
        55 => "command", 54 => "right_command", 56 => "shift", 60 => "right_shift", 58 => "option",
        61 => "right_option", 59 => "control", 62 => "right_control", 63 => "fn", 57 => "capslock",
        _ => "key",
    }
    .to_string()
}

/// Pointer movement off our path that counts as the person's (fallback detector).
const USER_MOVE_PT: f64 = 3.0;
/// How long a posted move may take to show in the system's pointer position.
const POSTED_LAG: Duration = Duration::from_millis(150);
/// How far back our own pointer path is remembered: posted events land late.
const TRAIL_KEEP: Duration = Duration::from_millis(300);
/// The pointer must stay off our path this long before it counts as the person's.
const SUSPECT_HOLD: Duration = Duration::from_millis(60);

/// Shortest distance from `p` to the polyline through `pts` (a single point is a
/// zero-length segment). Infinite when there is no path.
pub fn distance_to_path(p: (f64, f64), pts: &[(f64, f64)]) -> f64 {
    fn seg(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let (qx, qy) = (a.0 + t * dx, a.1 + t * dy);
        ((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt()
    }
    match pts.len() {
        0 => f64::INFINITY,
        1 => seg(p, pts[0], pts[0]),
        _ => pts.windows(2).map(|w| seg(p, w[0], w[1])).fold(f64::INFINITY, f64::min),
    }
}

/// An `up` with no button down: after a failed step the engine has let the button go
/// itself, and the `up` the model planned only says the same, so it is no failure.
fn up_with_nothing_held(let_go: bool) -> Result<(), ExecError> {
    if let_go {
        Ok(())
    } else {
        Err(ExecError::Failed("Mouse button is not held.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::{distance_to_path, up_with_nothing_held, just_set, send_combo, POSTED_LAG};
    use std::time::Instant;

    #[test]
    fn an_esc_before_the_pointer_glides_is_an_old_one() {
        use crate::engine::probes::Actuator;
        let map = super::PictureMap { pic_w: 100.0, pic_h: 100.0, origin: (0.0, 0.0), size_pts: (100.0, 100.0) };
        let settings = super::ExecSettings { preset: crate::motion::SpeedPreset::Balanced, text_event_ms: 0.0, pause_on_user_input: true, dry_run: true };
        // the clock of the watch starts with the first look at it
        crate::desktop::watch::escape_since(Instant::now());
        let mut hands = super::Executor::new(map, settings, std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)), Instant::now());
        let tick = || std::thread::sleep(std::time::Duration::from_millis(3));
        tick();
        crate::desktop::watch::record_escape(false);
        assert!(crate::desktop::watch::escape_since(hands.since), "pressed between two tasks");
        tick();
        hands.glide((50.0, 50.0)).unwrap();
        assert!(!crate::desktop::watch::escape_since(hands.since), "it does not stop the next one");
        tick();
        crate::desktop::watch::record_escape(false);
        assert!(crate::desktop::watch::escape_since(hands.since), "pressed on the way it does");
    }

    #[test]
    fn visible_typing_takes_half_a_second_at_most() {
        // two pauses a letter: counted once, a long text took two seconds instead of one
        let whole = |n: usize| super::visible_pause_ms(n) * 2.0 * n as f64;
        assert_eq!(whole(5), 80.0);
        assert!((whole(400) - 500.0).abs() < 1e-6 && whole(30) <= 500.0);
    }

    #[test]
    fn a_drag_ends_where_we_have_just_put_the_pointer() {
        let t = Instant::now();
        let last = (t, (300.0, 200.0));
        assert_eq!(just_set(Some(&last), t + POSTED_LAG / 2), Some((300.0, 200.0)));
        // later the system's own position is right, and the person may have moved it
        assert_eq!(just_set(Some(&last), t + POSTED_LAG * 2), None);
        assert_eq!(just_set(None, t), None);
    }

    #[test]
    fn no_key_stays_down_when_one_fails() {
        // every event in turn fails: ⌘ down, ⇧ down, S down, S up, ⇧ up, ⌘ up
        let (cmd, shift, s) = (crate::keys::CMD, crate::keys::SHIFT, 1u16);
        for fail_at in 0..=6 {
            let mut log = Vec::new();
            let r = send_combo(&[cmd, shift], &[s], 0, &mut |k, d, _| {
                log.push((k, d));
                if log.len() == fail_at + 1 { Err("no".into()) } else { Ok(()) }
            });
            assert_eq!(r.is_err(), fail_at < 6, "{}", fail_at);
            for k in [cmd, shift, s] {
                let n = |d: bool| log.iter().filter(|e| **e == (k, d)).count();
                assert_eq!(n(true), n(false), "key {} when event {} fails: {:?}", k, fail_at, log);
            }
        }
    }

    #[test]
    fn an_up_after_the_engine_let_go_is_no_failure() {
        assert!(up_with_nothing_held(true).is_ok());
        assert!(up_with_nothing_held(false).is_err());
    }

    #[test]
    fn lagging_cursor_is_on_our_path() {
        // we drew 100,100 → 180,100 → 260,100; the cursor still shows 150,100
        let path = [(100.0, 100.0), (180.0, 100.0), (260.0, 100.0)];
        assert!(distance_to_path((150.0, 100.0), &path) < 0.001);
        assert!(distance_to_path((150.0, 101.5), &path) < 3.0);
    }

    #[test]
    fn person_moves_off_the_path() {
        let path = [(100.0, 100.0), (260.0, 100.0)];
        assert!(distance_to_path((150.0, 140.0), &path) > 3.0);
        assert!(distance_to_path((300.0, 100.0), &path) > 3.0);
        assert_eq!(distance_to_path((1.0, 1.0), &[]), f64::INFINITY);
    }
}
