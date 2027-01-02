//! “How it works”: the pace, when it stops, the language; what
//! few people need is folded. Every change is kept at once, on top of the file as it is now:
//! the menu bar panel writes there too.
use super::art::Icon;
use super::engine::Engine;
use super::kit::{choices, Lead, Row, Rows, Tail};
use crate::brain::{Access, Brain, ReplyVoice};
use crate::engine::prefs::{EnginePrefs, Mode};
use crate::motion::SpeedPreset;
use crate::overlay::hand::{Home, Spot};
use crate::{tr, trf};
use eframe::egui::Ui;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What became of a check that runs on a thread.
pub type Said = Arc<Mutex<Option<Result<String, String>>>>;

pub struct Page {
    pub prefs: EnginePrefs,
    pub brain: Brain,
    /// Where the face at hand lives.
    home: Home,
    /// Figaro listens to a key; without it the face is on the screen by itself.
    voice: bool,
    read: Instant,
    /// A field of the brain was edited and is not kept yet.
    pub edited: bool,
    pub server_open: bool,
    pub other_open: bool,
    more_open: bool,
    /// “Set it up again” was pressed: the window opens the set-up.
    pub again: bool,
    /// “Back to the defaults” waits for a second press.
    sure: bool,
    /// What the server said: Err is a problem.
    pub said: Said,
    pub said_other: Said,
    pub error: Option<String>,
    pub sample: bool,
}

/// A number chosen from a few; one set in the file by hand is shown too.
struct Amount<'a> {
    icon: Icon,
    title: &'a str,
    note: &'a str,
    all: &'a [u64],
    words: fn(u64) -> String,
}

impl Amount<'_> {
    fn row(&self, ui: &Ui, rows: &mut Rows, now: u64) -> Option<u64> {
        let pressed = rows.row(ui, Row::new(Lead::Icon(self.icon), self.title, self.note, Tail::Pick(&(self.words)(now))), (false, false));
        let names: Vec<String> = self.all.iter().map(|v| (self.words)(*v)).collect();
        choices(&pressed, &rows.look, &names, self.all.iter().position(|v| *v == now)).map(|k| self.all[k])
    }
}

fn seconds(ms: u64) -> String {
    let s = format!("{}", ms as f64 / 1000.0);
    trf!("{} s", lang::decimal(s))
}

/// An ear that is off will listen once it is turned on.
fn listens() -> bool {
    crate::ear::status().is_none_or(|s| s["voice"] != false)
}

impl Page {
    pub fn new() -> Page {
        Page { prefs: EnginePrefs::load(), brain: Brain::load(), home: Home::load(), voice: listens(), read: Instant::now(), edited: false, server_open: false, other_open: false, more_open: false, again: false, sure: false, said: Default::default(), said_other: Default::default(), error: None, sample: false }
    }

    pub fn demo(what: &str) -> Page {
        let mut prefs = EnginePrefs::default();
        if what == "work-octopus" {
            prefs.cursor = crate::engine::prefs::CursorLook::Octopus;
        }
        let mut brain = Brain::default();
        if what == "answers-other" {
            brain.voice = ReplyVoice::Other;
        }
        Page { prefs, brain, home: Home::default(), voice: true, server_open: what == "answers-server", other_open: what == "answers-other", more_open: what == "work-more", sample: true, ..Page::new() }
    }

    /// With every frame: what was typed is kept when its page is left.
    pub fn tick(&mut self, shown: bool) {
        if self.edited && !shown {
            self.keep_fields();
        }
        if !self.sample && !self.edited && self.read.elapsed() > Duration::from_secs(1) {
            (self.prefs, self.brain, self.home, self.voice, self.read) = (EnginePrefs::load(), Brain::load(), Home::load(), listens(), Instant::now());
        }
    }

    fn prefs(&mut self, change: impl FnOnce(&mut EnginePrefs)) {
        if !self.sample {
            self.prefs = EnginePrefs::load();
        }
        change(&mut self.prefs);
        if !self.sample {
            self.error = self.prefs.save().err();
        }
    }

    pub fn brain(&mut self, change: impl FnOnce(&mut Brain)) {
        if self.edited {
            self.keep_fields();
        }
        if !self.sample {
            self.brain = Brain::load();
        }
        change(&mut self.brain);
        if !self.sample {
            self.error = self.brain.save().err();
        }
    }

    pub fn keep_fields(&mut self) {
        if !std::mem::take(&mut self.edited) {
            return;
        }
        let b = self.brain.clone();
        self.brain(|now| {
            (now.gpu_url, now.gpu_token, now.ollama_url) = (b.gpu_url, b.gpu_token, b.ollama_url);
            (now.speech_url, now.speech_key, now.speech_model, now.speech_voice) = (b.speech_url, b.speech_key, b.speech_model, b.speech_voice);
        });
    }

    pub fn fast(&self) -> bool {
        self.prefs.mode == Mode::Helper
    }

    /// The engine reads the pace before every run.
    pub fn set_fast(&mut self, fast: bool) {
        self.prefs(|p| p.set_fast(fast));
    }

    pub fn set_speak(&mut self, on: bool) {
        self.brain(|b| b.speak = on);
    }

    pub fn show(&mut self, ui: &mut Ui, rows: &mut Rows, engine: &mut Engine) {
        let on_mac = cfg!(target_os = "macos");
        rows.caption(ui, tr!("How to use it"));
        let stays = self.prefs.face_stays();
        let note = if on_mac {
            tr!("Hold the key and speak. To type, press ⌥⇧Space")
        } else {
            tr!("Hold the key and speak. To type, press Ctrl+Alt+Space")
        };
        rows.row(ui, Row::new(Lead::Icon(Icon::Pencil), tr!("How to talk to Figaro"), note, Tail::None), (true, false));
        if let Some(k) = ways(ui, rows, usize::from(stays), !stays) {
            self.prefs(|p| p.face = Some(k == 1));
        }
        if stays {
            self.place(ui, rows, true);
        }

        rows.caption(ui, tr!("While it works"));
        if on_mac {
            let pace = [tr!("Calmly"), tr!("Fast")];
            let note = if self.fast() { tr!("Just gets it done, as fast as it can") } else { tr!("You see where it clicks and what it types") };
            if let Some(k) = rows.row(ui, Row::new(Lead::Icon(Icon::Speed), tr!("Pace"), note, Tail::Segments(&pace, usize::from(self.fast()))), (true, false)).segment {
                self.set_fast(k == 1);
            }
        }
        let careful = self.brain.access == Access::Careful;
        let asks = [tr!("Full access"), tr!("Careful")];
        let note = if careful { tr!("Before every risky step; no passwords or terminals") } else { tr!("No limits, asks only when in doubt") };
        if let Some(k) = rows.row(ui, Row::new(Lead::Icon(Icon::Lock), tr!("When to ask you"), note, Tail::Segments(&asks, usize::from(careful))), (!on_mac, false)).segment {
            self.brain(|b| b.access = if k == 1 { Access::Careful } else { Access::Full });
        }
        if rows.row(ui, Row::new(Lead::Icon(Icon::Stop), tr!("Stop when I click or type"), tr!("Moving the mouse does not stop it. Esc always does"), Tail::Switch(self.prefs.pause_on_user_input)), (false, false)).row {
            self.prefs(|p| p.pause_on_user_input = !p.pause_on_user_input);
            engine.renew();
        }
        if rows.row(ui, Row::new(Lead::Icon(Icon::Eye), tr!("Show what it is doing"), tr!("In words beside the pointer"), Tail::Switch(self.prefs.overlay)), (false, false)).row {
            self.prefs(|p| p.overlay = !p.overlay);
            engine.renew();
        }
        if self.prefs.overlay {
            self.looks(ui, rows);
        }
        if rows.row(ui, Row::new(Lead::Icon(Icon::Screen), tr!("Show it in screen recordings"), tr!("In a video of the screen or an area, not of one window"), Tail::Switch(self.prefs.recorded)), (false, true)).row {
            self.prefs(|p| p.recorded = !p.recorded);
        }

        self.words(ui, rows);
        self.more(ui, rows, engine);
        if engine.waits() {
            rows.note(ui, tr!("It takes effect when the task is over."));
        }
        if let Some(e) = &self.error {
            rows.note_in(ui, &trf!("It did not work: {}", e), rows.look.red);
        }
    }

    /// How its cursor looks: the usual one, or a character with a colour and sounds of its own.
    fn looks(&mut self, ui: &Ui, rows: &mut Rows) {
        use crate::engine::prefs::CursorLook;
        let octopus = self.prefs.cursor == CursorLook::Octopus;
        rows.row(ui, Row::new(Lead::Icon(Icon::Filters), tr!("Its cursor"), tr!("How it looks while it works"), Tail::None), (false, false));
        let all = [(tr!("Usual"), tr!("A small sign beside the pointer")), (tr!("Octopus"), tr!("Presses and types with its arms"))];
        let color = self.prefs.color();
        let picked = cards(ui, rows, "look", all, usize::from(octopus), false, |p, k, r| {
            if k == 0 { cursor(p, r.center() + eframe::egui::vec2(-18.0, 16.0)) } else { reaches(p, r, color) }
        });
        if let Some(k) = picked {
            self.prefs(|p| p.cursor = if k == 1 { CursorLook::Octopus } else { CursorLook::Usual });
        }
        if !octopus {
            return;
        }
        self.body(ui, rows);
        if rows.row(ui, Row::new(Lead::Icon(Icon::Chats), tr!("Says what it does"), tr!("A small bubble beside it, in a few words"), Tail::Switch(self.prefs.cursor_words)), (false, false)).row {
            self.prefs(|p| p.cursor_words = !p.cursor_words);
        }
        if rows.row(ui, Row::new(Lead::Icon(Icon::Volume), tr!("Sounds of the octopus"), tr!("A click, a tap of the keys, a bell when it is done"), Tail::Switch(self.prefs.cursor_sounds)), (false, false)).row {
            self.prefs(|p| p.cursor_sounds = !p.cursor_sounds);
        }
        if rows.row(ui, Row::new(Lead::Icon(Icon::Clock), tr!("Winter look"), tr!("A hat, an orange and snow, from 15 December to 14 January"), Tail::Switch(self.prefs.cursor_winter)), (false, false)).row {
            self.prefs(|p| p.cursor_winter = !p.cursor_winter);
        }
    }

    /// The colour and the size of the octopus.
    fn body(&mut self, ui: &Ui, rows: &mut Rows) {
        let color = self.prefs.color();
        if let Some(c) = colors(ui, rows, color) {
            self.prefs(|p| p.cursor_color = Some(format!("#{:06x}", c)));
        }
        use crate::engine::prefs::CursorSize;
        let names = [tr!("Small"), tr!("Medium"), tr!("Large")].map(String::from);
        let at = CursorSize::ALL.iter().position(|s| *s == self.prefs.cursor_size).unwrap_or(1);
        let pressed = rows.row(ui, Row::new(Lead::Icon(Icon::Screen), tr!("Size of the octopus"), tr!("How much room it takes on the screen"), Tail::Pick(&names[at])), (false, false));
        if let Some(k) = choices(&pressed, &rows.look, &names, Some(at)) {
            self.prefs(|p| p.cursor_size = CursorSize::ALL[k]);
        }
    }

    /// The plate goes there at once, so the choice is seen.
    fn place(&mut self, ui: &Ui, rows: &mut Rows, last: bool) {
        let names = Spot::ALL.map(|s| s.title().to_string());
        let at = match self.home {
            Home::Spot(s) => Spot::ALL.iter().position(|o| *o == s),
            Home::At(..) => None,
        };
        let now = at.map_or(tr!("Where you put it"), |k| &names[k]);
        let pressed = rows.row(ui, Row::new(Lead::Icon(Icon::Screen), tr!("Where the line stands"), tr!("Or drag it with the mouse"), Tail::Pick(now)), (false, last));
        if let Some(k) = choices(&pressed, &rows.look, &names, at) {
            self.home = Home::Spot(Spot::ALL[k]);
            if !self.sample {
                self.error = self.home.keep().err();
            }
        }
    }

    fn words(&mut self, ui: &Ui, rows: &mut Rows) {
        use lang::Choice;
        rows.caption(ui, tr!("Language"));
        let all: Vec<Choice> = std::iter::once(Choice::System).chain(lang::Lang::ALL.map(Choice::Picked)).collect();
        let names: Vec<String> = std::iter::once(tr!("As in the system")).chain(lang::Lang::ALL.map(lang::Lang::name)).map(String::from).collect();
        let at = all.iter().position(|c| *c == if self.sample { Choice::System } else { lang::choice() }).unwrap_or(0);
        let pressed = rows.row(ui, Row::new(Lead::Icon(Icon::Globe), tr!("Language of the program"), tr!("Of this window, the menu and the questions"), Tail::Pick(&names[at])), (true, true));
        if let Some(k) = choices(&pressed, &rows.look, &names, Some(at)).filter(|_| !self.sample) {
            self.error = lang::choose(all[k]).err().map(|e| e.to_string());
            // what was drawn above this row in this frame is still in the old language
            ui.ctx().request_repaint();
        }
    }

    fn more(&mut self, ui: &mut Ui, rows: &mut Rows, engine: &mut Engine) {
        rows.caption(ui, tr!("Few people need this"));
        if rows.row(ui, Row::new(Lead::Icon(Icon::Filters), tr!("Set it up again"), tr!("The AI, the voice and the access, step by step"), Tail::Button(tr!("Begin"))), (true, false)).row && !self.sample {
            self.again = true;
        }
        let open = self.more_open;
        if rows.row(ui, Row::new(Lead::Icon(Icon::Filters), tr!("More"), tr!("Waiting times, falling asleep, a record of every task"), Tail::Fold(open)), (false, !open)).row {
            (self.more_open, self.sure) = (!open, false);
        }
        if !open {
            return;
        }
        let minutes: fn(u64) -> String = |m| if m == 0 { tr!("Never").into() } else { trf!("{} min", m) };
        let idle = Amount { icon: Icon::Clock, title: tr!("Fall asleep when idle"), note: if cfg!(target_os = "macos") { tr!("While it is awake, macOS shows the screen recording icon") } else { tr!("It wakes by itself with the next task") }, all: &[0, 5, 10, 30, 60, 240], words: minutes };
        if let Some(v) = idle.row(ui, rows, self.prefs.idle_min) {
            self.prefs(|p| p.idle_min = v);
            engine.renew();
        }
        if let Some(t) = engine.status.as_ref().and_then(|s| s["uptime_s"].as_u64()) {
            let tail = if engine.act.in_control() || engine.pending() == Some("shutdown") { Tail::None } else { Tail::Button(tr!("Put to sleep")) };
            if rows.row(ui, Row::new(Lead::Icon(Icon::Pause), tr!("Awake now"), &trf!("For {}", awake_for(t)), tail), (false, false)).row {
                engine.send("shutdown", ui.ctx());
            }
        }
        const SPEEDS: [SpeedPreset; 3] = [SpeedPreset::Deliberate, SpeedPreset::Balanced, SpeedPreset::Fast];
        let names = [tr!("Steady"), tr!("Balanced"), tr!("Instant")].map(String::from);
        let at = SPEEDS.iter().position(|s| *s == self.prefs.speed).unwrap_or(1);
        let note = if cfg!(target_os = "macos") { tr!("Only at the fast pace. At the calm one it is always steady") } else { tr!("How the pointer goes to its target") };
        let pressed = rows.row(ui, Row::new(Lead::Icon(Icon::Speed), tr!("Mouse speed"), note, Tail::Pick(&names[at])), (false, false));
        if let Some(k) = choices(&pressed, &rows.look, &names, Some(at)) {
            self.prefs(|p| p.speed = SPEEDS[k]);
            engine.renew();
        }
        let waits: [(Amount, fn(&mut EnginePrefs) -> &mut u64); 3] = [
            (Amount { icon: Icon::Clock, title: tr!("Wait for a change on the screen"), note: tr!("After a click. If nothing changes, the step has failed"), all: &[500, 1000, 1500, 2500, 5000], words: seconds }, |p| &mut p.no_effect_grace_ms),
            (Amount { icon: Icon::Clock, title: tr!("Wait for the screen to settle"), note: tr!("Before the next step. More for a slow computer"), all: &[1000, 2000, 3000, 5000, 10000], words: seconds }, |p| &mut p.barrier_timeout_ms),
            (Amount { icon: Icon::Clock, title: tr!("Wait for the promised result"), note: tr!("For example, a window with the right title"), all: &[1000, 2000, 3000, 5000, 10000, 20000], words: seconds }, |p| &mut p.expect_timeout_ms),
        ];
        for (a, field) in waits {
            let now = *field(&mut self.prefs);
            if let Some(v) = a.row(ui, rows, now) {
                self.prefs(|p| *field(p) = v);
                engine.renew();
            }
        }
        let same = Amount { icon: Icon::Update, title: tr!("Same failures in a row"), note: tr!("After this many it no longer repeats the step"), all: &[1, 2, 3, 5], words: |n| n.to_string() };
        if let Some(v) = same.row(ui, rows, u64::from(self.prefs.no_effect_repeat_limit)) {
            self.prefs(|p| p.no_effect_repeat_limit = v as u32);
            engine.renew();
        }
        let before = self.brain.ollama_url.clone();
        let left = rows.field(ui, tr!("Address of Ollama: change it only if it is on another computer"), crate::brain::DEFAULT_OLLAMA_URL, &mut self.brain.ollama_url, false, (false, false));
        self.edited |= before != self.brain.ollama_url;
        if left {
            self.keep_fields();
        }
        let clean = Row::new(Lead::Icon(Icon::Screen), tr!("A clean machine for tests"), tr!("It asks nothing at all, not even when in doubt. Only for a computer without your data"), Tail::Switch(self.prefs.unguarded));
        if rows.row(ui, clean.ink(self.prefs.unguarded.then_some(rows.look.red)), (false, false)).row {
            self.prefs(|p| p.unguarded = !p.unguarded);
            engine.renew();
        }
        if rows.row(ui, Row::new(Lead::Icon(Icon::Eye), tr!("Only check the steps"), tr!("It thinks, but presses and types nothing"), Tail::Switch(self.prefs.dry_run)), (false, false)).row {
            self.prefs(|p| p.dry_run = !p.dry_run);
            engine.renew();
        }
        if rows.row(ui, Row::new(Lead::Icon(Icon::File), tr!("Record every task"), tr!("Everything that was on the screen and what it did. Kept only here, the last 20 tasks"), Tail::Switch(self.brain.debug)), (false, false)).row {
            self.brain(|b| b.debug = !b.debug);
        }
        if let Some(index) = crate::debug::index().filter(|_| !self.sample) {
            let pressed = rows.row(ui, Row::new(Lead::Icon(Icon::Folder), tr!("Recorded tasks"), "", Tail::Button(tr!("Open"))).extra(Some((Icon::Trash, tr!("Delete them all")))), (false, false));
            if pressed.extra {
                self.error = crate::debug::clear().err();
            } else if pressed.row {
                super::open(&index.display().to_string());
            }
        }
        if self.sample || crate::memory::kept() {
            let row = Row::new(Lead::Icon(Icon::Clock), tr!("Memory of tasks"), tr!("The last 20 tasks of a week, to go on with them and answer about them. Kept only on this computer"), Tail::Button(tr!("Forget all")));
            if rows.row(ui, row, (false, false)).row && !self.sample {
                self.error = crate::memory::forget().err();
            }
        }
        if rows.row(ui, Row::new(Lead::Icon(Icon::Settings), tr!("The settings file"), "", Tail::Button(tr!("Show"))), (false, false)).row && !self.sample {
            // there is none until something is changed
            self.prefs(|_| {});
            super::reveal(&crate::engine::prefs::path().display().to_string());
        }
        let (word, note) = if self.sure { (tr!("Reset"), tr!("The pace, the language and the voice stay as they are")) } else { (tr!("Reset…"), tr!("Waiting times, stopping, mouse speed")) };
        if rows.row(ui, Row::new(Lead::Icon(Icon::Update), tr!("Back to the usual settings"), note, Tail::Button(word)), (false, true)).row {
            self.sure = !self.sure;
            if !self.sure {
                self.prefs(|p| *p = EnginePrefs { mode: p.mode, cursor: p.cursor, cursor_color: p.cursor_color.take(), cursor_sounds: p.cursor_sounds, cursor_winter: p.cursor_winter, ..Default::default() });
                engine.renew();
            }
        }
    }
}

fn awake_for(s: u64) -> String {
    if s < 3600 { trf!("{} min", s / 60) } else { trf!("{} h {} min", s / 3600, s / 60 % 60) }
}

/// The two ways to talk to Figaro, each as it looks on the screen; a click chooses it.
fn ways(ui: &Ui, rows: &mut Rows, chosen: usize, last: bool) -> Option<usize> {
    use eframe::egui::{pos2, vec2};
    let all = [
        (tr!("Key and cursor"), tr!("Nothing extra on the screen")),
        (tr!("Line on the screen"), tr!("Always at hand, to type to")),
    ];
    cards(ui, rows, "way", all, chosen, last, |p, k, r| {
        if k == 0 { cursor(p, r.center() + vec2(-18.0, 16.0)) } else {
            let top = r.top() + 46.0;
            plate(p, pos2(r.center().x, top));
        }
    })
}

/// Two pictures with their names; a click chooses one. `draw` fills a picture.
fn cards(ui: &Ui, rows: &mut Rows, id: &str, all: [(&str, &str); 2], chosen: usize, last: bool, draw: impl Fn(&eframe::egui::Painter, usize, eframe::egui::Rect)) -> Option<usize> {
    use super::look::{corners, med, reg, BODY, PAD, SMALL};
    use eframe::egui::{pos2, vec2, Align2, Rect, Stroke, StrokeKind};
    const PICTURE: f32 = 118.0;
    let look = rows.look;
    let r = Rect::from_min_size(pos2(rows.x, rows.y), vec2(rows.w, PICTURE + 70.0));
    rows.y += r.height();
    let p = ui.painter().clone();
    p.rect_filled(r, corners(false, last), look.card);
    if !last {
        p.hline(r.left() + PAD..=r.right(), r.bottom() - 0.5, Stroke::new(1.0, look.border));
    }
    let w = (r.width() - 3.0 * PAD) / 2.0;
    let mut hit = None;
    for (k, (name, note)) in all.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(r.left() + PAD + k as f32 * (w + PAD), r.top() + 4.0), vec2(w, r.height() - 16.0));
        let b = super::kit::press(ui, cell, ui.scope_id().with((id, k)), name);
        let picture = Rect::from_min_size(cell.min, vec2(w, PICTURE));
        p.rect_filled(picture, 12.0, look.field);
        // a page of some program under it
        for (i, part) in [0.62, 0.86, 0.48].iter().enumerate() {
            let y = picture.top() + 22.0 + i as f32 * 14.0;
            p.rect_filled(Rect::from_min_size(pos2(picture.left() + 18.0, y), vec2((w - 36.0) * part, 6.0)), 3.0, look.border);
        }
        draw(&p.with_clip_rect(picture.intersect(p.clip_rect())), k, picture);
        let (ink, width) = if k == chosen { (look.accent, 2.0) } else if b.hovered() { (look.gray, 1.0) } else { (look.border, 1.0) };
        p.rect_stroke(picture, 12.0, Stroke::new(width, ink), StrokeKind::Inside);
        let mark = if k == chosen { "● " } else { "" };
        super::kit::line(&p, pos2(cell.left() + 2.0, picture.bottom() + 16.0), Align2::LEFT_CENTER, &format!("{}{}", mark, name), med(BODY), if k == chosen { look.accent } else { look.text }, w);
        super::kit::line(&p, pos2(cell.left() + 2.0, picture.bottom() + 34.0), Align2::LEFT_CENTER, note, reg(SMALL), look.gray, w);
        if b.clicked() && k != chosen {
            hit = Some(k);
        }
    }
    hit
}

/// The octopus presses a button.
fn reaches(p: &eframe::egui::Painter, r: eframe::egui::Rect, color: u32) {
    use crate::overlay::octo::{picture, sim::Act};
    let t = kept(p, &format!("octopus-{color:06x}"), || {
        let drawn = picture(color, Act::Rest, Act::Aim, (168.0, 44.0), (76.0, 82.0), (220.0, 118.0), 2.0, 0.8);
        // it cannot be drawn here: an empty picture, and the usual cursor is what will be shown
        let (w, h, mut px) = drawn.unwrap_or((1, 1, vec![0; 4]));
        crate::overlay::draw::unpremultiply(&mut px);
        (w, h, px)
    });
    p.image(t.id(), eframe::egui::Rect::from_center_size(r.center(), t.size_vec2() / 2.0), WHOLE, eframe::egui::Color32::WHITE);
}

/// The colours to choose from, and one of the person's own; the one chosen now.
fn colors(ui: &Ui, rows: &mut Rows, now: u32) -> Option<u32> {
    use crate::overlay::octo::COLORS;
    use eframe::egui::{pos2, vec2, Color32, Rect, Stroke};
    const STEP: f32 = 32.0;
    let look = rows.look;
    let top = rows.y;
    rows.row(ui, Row::new(Lead::Icon(Icon::Pencil), tr!("Colour of the octopus"), "", Tail::None), (false, false));
    let y = (top + rows.y) / 2.0;
    let right = rows.x + rows.w - super::look::PAD - 12.0;
    let p = ui.painter();
    let paint = |c: u32| {
        let [_, r, g, b] = c.to_be_bytes();
        Color32::from_rgb(r, g, b)
    };
    let mut hit = None;
    for (k, c) in COLORS.iter().enumerate() {
        let at = pos2(right - STEP * (COLORS.len() - k) as f32, y);
        let name = [tr!("Mint"), tr!("Coral"), tr!("Violet"), tr!("Blue"), tr!("Yellow"), tr!("Green")][k];
        let b = super::kit::press(ui, Rect::from_center_size(at, vec2(STEP, STEP)), ui.scope_id().with(("color", k)), name);
        p.circle_filled(at, 10.0, paint(*c));
        if *c == now || b.hovered() {
            p.circle_stroke(at, 13.0, Stroke::new(if *c == now { 2.0 } else { 1.0 }, if *c == now { look.accent } else { look.gray }));
        }
        if b.clicked() && *c != now {
            hit = Some(*c);
        }
    }
    hit.or(own_color(ui, pos2(right, y), now, !COLORS.contains(&now), &look))
}

/// The last circle: any colour, by a palette that opens under it.
fn own_color(ui: &Ui, at: eframe::egui::Pos2, now: u32, chosen: bool, look: &super::look::Look) -> Option<u32> {
    use eframe::egui::{color_picker, vec2, Color32, Popup, Rect, Stroke};
    let b = super::kit::press(ui, Rect::from_center_size(at, vec2(32.0, 32.0)), ui.scope_id().with("own-color"), tr!("Another colour"));
    let p = ui.painter();
    // a wheel of colours: this one is not one of them but all
    for k in 0..24 {
        let a = k as f32 / 24.0 * std::f32::consts::TAU;
        let c = eframe::egui::ecolor::Hsva::new(k as f32 / 24.0, 0.65, 1.0, 1.0);
        p.circle_filled(at + vec2(a.cos(), a.sin()) * 7.0, 3.0, c);
    }
    let [_, r, g, blue] = now.to_be_bytes();
    let mut c = Color32::from_rgb(r, g, blue);
    if chosen {
        p.circle_filled(at, 5.0, c);
        p.circle_stroke(at, 13.0, Stroke::new(2.0, look.accent));
    } else if b.hovered() {
        p.circle_stroke(at, 13.0, Stroke::new(1.0, look.gray));
    }
    let changed = Popup::menu(&b).close_behavior(eframe::egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| color_picker::color_picker_color32(ui, &mut c, color_picker::Alpha::Opaque)).is_some_and(|r| r.inner);
    changed.then(|| u32::from_be_bytes([0, c.r(), c.g(), c.b()]))
}

/// A picture kept under `key`, made the first time it is drawn.
fn kept(p: &eframe::egui::Painter, key: &str, make: impl FnOnce() -> (usize, usize, Vec<u8>)) -> eframe::egui::TextureHandle {
    use eframe::egui::{ColorImage, Id, TextureOptions};
    let id = Id::unique(("work-way", key));
    if let Some(t) = p.ctx().data(|d| d.get_temp::<eframe::egui::TextureHandle>(id)) {
        return t;
    }
    let (w, h, px) = make();
    let t = p.ctx().load_texture(key, ColorImage::from_rgba_unmultiplied([w, h], &px), TextureOptions::LINEAR);
    p.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

const WHOLE: eframe::egui::Rect = eframe::egui::Rect { min: eframe::egui::pos2(0.0, 0.0), max: eframe::egui::pos2(1.0, 1.0) };

/// The agent's cursor at work, with how to stop it.
fn cursor(p: &eframe::egui::Painter, at: eframe::egui::Pos2) {
    use crate::overlay::draw::{self, Look, Scene};
    use eframe::egui::{pos2, vec2, Align2, Color32, Rect};
    let t = kept(p, "cursor", || {
        let (w, h, mut px) = draw::render(Scene { look: Look::Working, phase_t: 0.6, click_age: None, opacity: 1.0, arrow: true }, 2.0);
        draw::unpremultiply(&mut px);
        (w, h, px)
    });
    let size = t.size_vec2() / 2.0;
    p.image(t.id(), Rect::from_center_size(at, size), WHOLE, Color32::WHITE);
    let words = tr!("Esc to stop");
    let font = super::look::med(11.0);
    let w = super::kit::width(p, words, font.clone()) + 16.0;
    let pill = Rect::from_min_size(pos2(at.x + 14.0, at.y - 30.0), vec2(w, 20.0));
    p.rect_filled(pill, 10.0, Color32::from_rgb(38, 38, 40));
    super::kit::line(p, pill.center(), Align2::CENTER_CENTER, words, font, Color32::WHITE, w);
}

/// The line to type or speak in, above in the middle, where it comes out; `top`: the middle of its upper edge.
fn plate(p: &eframe::egui::Painter, top: eframe::egui::Pos2) {
    use eframe::egui::{pos2, vec2, Align2, Color32, Rect, Stroke};
    // as wide as its words, whatever the language
    let (words, font) = (crate::overlay::hand::at_rest(), super::look::med(11.5));
    let w = super::kit::width(p, words, font.clone()) + 56.0;
    let r = Rect::from_min_size(top - vec2(w / 2.0, 0.0), vec2(w, 30.0));
    p.rect_filled(r, 15.0, Color32::from_rgb(32, 32, 34));
    p.rect_stroke(r, 15.0, Stroke::new(1.0, Color32::from_gray(70)), eframe::egui::StrokeKind::Inside);
    super::kit::line(p, pos2(r.left() + 13.0, r.center().y), Align2::LEFT_CENTER, words, font, Color32::from_gray(170), w);
    super::art::icon(p, Icon::Mic, pos2(r.right() - 17.0, r.center().y), 14.0, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_waits_are_among_the_choices() {
        let p = EnginePrefs::default();
        assert_eq!((p.no_effect_grace_ms, p.barrier_timeout_ms, p.expect_timeout_ms, p.no_effect_repeat_limit, p.idle_min), (1500, 3000, 3000, 2, 10), "put the new default among the choices in `more` too");
        assert_eq!(lang::with(true, || seconds(1500)), "1,5 с");
        assert_eq!(lang::with(false, || seconds(3000)), "3 s");
    }
}
