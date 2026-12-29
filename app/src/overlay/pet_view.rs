//! How the line at hand looks on Windows: a line to type in, a question over that
//! line, or a pill with a few words, on a see-through window that is always as large as the
//! plate can be. Nothing here asks the system anything; `pet_win` decides where the window is
//! and what it shows.

use super::hand::{self, CARD, Far, Form, Tint, BARS, CROSS, DOT, HIGH, KNOB, MARGIN, PAD as SIDE, REAR, TALL, WIDE};
use crate::logo;
use crate::tr;
use cpui::{Color, FontWeight, IconName, Key, Rect, Response, Style, Theme, Ui};

/// The window: the plate at its largest, and the margin round it.
pub const WINDOW: (f64, f64) = (WIDE + 2.0 * MARGIN, 2.0 * TALL + 2.0 * EDGE + CHOICE + FIELD + 2.0 * MARGIN);
const FONT: f64 = 14.0;
/// Under a question: the row with two buttons, the line to type in without its text's own
/// height, and what is left round the edges.
const CHOICE: f64 = 38.0;
const FIELD: f64 = HIGH - 18.0;
const EDGE: f64 = 14.0;
/// A button with a word on it.
const ANSWER: f64 = 28.0;

/// What the buttons under the words are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// An answer in words.
    Words,
    /// To be confirmed: "Yes" and "No".
    Confirm,
    /// Nothing is asked: it is told, and goes by itself.
    Told,
    /// The same, with a task to go on with.
    GoOn,
    /// The same, with files to put back.
    PutBack,
}

impl Choice {
    pub fn asks(self) -> bool {
        matches!(self, Choice::Words | Choice::Confirm)
    }

    fn buttons(self) -> bool {
        !matches!(self, Choice::Words | Choice::Told)
    }
}

/// A question or a note over the line.
#[derive(Clone, Copy)]
pub struct Asks<'a> {
    pub words: &'a str,
    pub choice: Choice,
}

/// How tall the texts are: of the line and of the question.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tall {
    pub line: f64,
    /// How wide the line's text would be on one row.
    pub wide: f64,
    pub asks: f64,
}

impl Tall {
    pub const ONE: Tall = Tall { line: 18.0, wide: 0.0, asks: 18.0 };

    /// The plate with a question on it.
    pub fn form(self, choice: Choice) -> Form {
        let choice = if choice.buttons() { CHOICE } else { 0.0 };
        Form { w: CARD, h: EDGE + self.asks + 12.0 + choice + self.line + FIELD + 8.0, line: 1.0, pill: 0.0 }
    }

    /// The same with room for words so wide.
    pub fn over(self, wide: f64) -> Tall {
        Tall { wide: self.wide.max(wide), ..self }
    }

    /// The line with `draft` in it.
    pub fn open(self, draft: &str, hears: bool) -> Form {
        Form::open(self.wide, self.line, hand::many(self.wide, draft), hears)
    }
}

/// What is on the window now.
pub struct Show<'a> {
    pub form: Form,
    /// How it unfolds from its place.
    pub far: Far,
    /// The words of the running phrase, after what is typed: they are seen as they are said.
    pub live: Option<&'a str>,
    /// The line has the keyboard, 0..1: the ring round it comes out of a glow.
    pub focus: f64,
    /// The system is dark.
    pub dark: bool,
    /// It hears.
    pub hears: bool,
    /// What was said is being recognized.
    pub recognizes: bool,
    /// The agent works: the button stops it.
    pub works: bool,
    pub level: f64,
    /// Seconds, for the bars.
    pub t: f64,
    pub words: &'a str,
    pub asks: Option<Asks<'a>>,
    /// The line has the keyboard: it was unfolded. Under a question it waits for a click.
    pub open: bool,
    /// Nothing goes on: the small field says what it is for.
    pub idle: bool,
    /// As it was at the last frame.
    pub tall: Tall,
    /// The pointer is on it: the cross is there.
    pub near: f64,
    /// 0: out of sight.
    pub alpha: f64,
    /// The line has just been unfolded: it takes the keyboard.
    pub fresh: bool,
}

/// What was pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Send,
    Fold,
    Talk,
    Hush,
    /// Stop the agent.
    Stop,
    Yes,
    No,
    GoOn,
    PutBack,
    /// The mouse went down on the plate.
    Grab,
    /// Pressed and let go there, or on the line under a question.
    Tap,
}

/// The colours, as the system has them. The plate is solid: Windows does not blur what is
/// behind such a window, and bare text would show through.
pub fn theme(dark: bool) -> Theme {
    let ink = Color::hex(hand::tint(dark).ink);
    let base = if dark { Theme::dark() } else { Theme::light() };
    Theme { foreground: ink, muted_foreground: ink.alpha(0.6), selection: orange().alpha(0.35), font_size: FONT as f32, ..base.with_accent(orange()) }
}

fn rgb([r, g, b]: [f32; 3]) -> Color {
    Color::hex((r as u32) << 16 | (g as u32) << 8 | b as u32)
}

fn orange() -> Color {
    rgb(logo::ORANGE)
}

fn at(x: f64, y: f64, w: f64, h: f64) -> Style {
    Style::row().absolute().left(x as f32).top(y as f32).w(w as f32).h(h as f32)
}

fn touched(r: &Response) -> Option<Press> {
    match (r.pressed(), r.clicked()) {
        (true, _) => Some(Press::Grab),
        (_, true) => Some(Press::Tap),
        _ => None,
    }
}

/// A round button; true when it was pressed and let go.
fn knob(ui: &mut Ui<'_>, (x, y, side): (f64, f64, f64), icon: (IconName, f32), (behind, front): (Color, Color), alpha: f64, says: &str) -> bool {
    let mut clicked = false;
    ui.container(at(x, y, side, side).opacity(alpha as f32)).children(|ui| {
        let side = side as f32;
        let r = ui.canvas(side, side).focusable().aria_role(cpui::accesskit::Role::Button).aria_label(says).rounded(side / 2.0).paint(|p| {
            p.rounded(Rect::new(0.0, 0.0, side, side), side / 2.0, lit(behind, front, p.response().hovered()));
            let gap = (side - icon.1) / 2.0;
            let inner = Rect::new(gap, gap, icon.1, icon.1);
            if icon.0 == IconName::Stop {
                p.rounded(inner, 2.0, front); // the library's is an outline
            } else {
                p.icon(icon.0, inner, front);
            }
        });
        clicked = r.clicked();
        ui.tooltip(&r, says);
    });
    clicked
}

/// Under the pointer a button takes a little of the colour of what is on it.
fn lit(c: Color, front: Color, hovered: bool) -> Color {
    if hovered { c.mix(front, 0.14) } else { c }
}

/// A button with a word, as wide as the word needs; says how wide that is and whether it was
/// pressed.
fn choice(ui: &mut Ui<'_>, (x, y): (f64, f64), (behind, front): (Color, Color), alpha: f64, says: &str) -> (f64, bool) {
    let wide = width(ui, says) + 30.0;
    let mut clicked = false;
    let font = cpui::Font::ui(ui.theme().font_size).weight(FontWeight::MEDIUM);
    ui.container(at(x, y, wide, ANSWER).opacity(alpha as f32)).children(|ui| {
        let r = ui.canvas(wide as f32, ANSWER as f32).focusable().aria_role(cpui::accesskit::Role::Button).aria_label(says).rounded(ANSWER as f32 / 2.0).paint(|p| {
            p.rounded(Rect::new(0.0, 0.0, wide as f32, ANSWER as f32), ANSWER as f32 / 2.0, lit(behind, front, p.response().hovered()));
            p.text(font, (17.5, (ANSWER as f32 - font.size * 1.3) / 2.0), says, front);
        });
        clicked = r.clicked();
    });
    (wide, clicked)
}

/// Draws it and says what was pressed and how tall its texts are.
pub fn view(ui: &mut Ui<'_>, s: &Show, draft: &mut String) -> (Option<Press>, Tall) {
    let mut press = None;
    let mut tall = s.tall;
    if s.alpha < 0.01 {
        return (None, tall);
    }
    let Form { w, h, line, pill, .. } = s.form;
    let free = (WINDOW.0 - 2.0 * MARGIN - w, WINDOW.1 - 2.0 * MARGIN - h);
    let (x, y) = (MARGIN + free.0 * s.far.0, if s.far.1 { MARGIN + free.1 } else { MARGIN });
    let Tint { paper, ink, quiet, edge, .. } = hand::tint(s.dark);
    let (paper, ink, quiet, white) = (Color::hex(paper), Color::hex(ink), Color::hex(quiet), Color::hex(0xffffff));
    // before the field, which would take them; Shift with Return begins a new line
    if s.open && line > 0.5 {
        if !ui.input().shift && ui.take_key(Key::Enter) {
            press = Some(Press::Send);
        }
        if ui.take_key(Key::Escape) {
            press = Some(Press::Fold);
        }
    }
    ui.stack().fill().opacity(s.alpha as f32).children(|ui| {
        let round = s.form.round();
        // a soft shadow: the plate would be lost on a page of its own colour
        const SOFT: f64 = 9.0;
        let around = (w + 2.0 * SOFT, h + 2.0 * SOFT);
        let solid = s.form.plate() as f32;
        ui.container(at(x - SOFT, y - SOFT, around.0, around.1).opacity(solid)).children(|ui| {
            ui.canvas(around.0 as f32, around.1 as f32).pointer_events_none().paint(|p| {
                for k in 1..=7 {
                    let (k, from) = (k as f32, (SOFT - k as f64) as f32);
                    p.rounded(Rect::new(from, from + 2.0, w as f32 + 2.0 * k, h as f32 + 2.0 * k), round as f32 + k, Color::hex(0).alpha(0.016));
                }
                // the line has the keyboard: a ring comes out of a wide soft glow
                let (out, seen) = hand::ring(s.focus);
                if seen > 0.0 {
                    let from = (SOFT - out) as f32;
                    p.rounded(Rect::new(from, from, (w + 2.0 * out) as f32, (h + 2.0 * out) as f32), (round + out) as f32, orange().alpha(seen as f32));
                }
            });
        });
        // everything on the plate but the line and the buttons is for clicking and dragging
        let plate = at(x, y, w, h).rounded(round as f32).bg(paper).border(1, ink.alpha((edge * (1.0 - s.focus)) as f32)).opacity(solid);
        let (_, body) = ui.container(plate).children_with_response(|_| {});
        press = press.or(touched(&body));

        let shown = s.form.inside();
        // the line is a field of its own under a question, and the plate itself without one
        let field = (s.tall.line + FIELD, y + h - 8.0 - s.tall.line - FIELD);
        let many = s.asks.is_none() && hand::many(s.tall.wide, s.live.unwrap_or(draft));
        let (left, right, knobs) = match s.asks {
            Some(_) => (x + 8.0 + 12.0, x + w - 8.0 - REAR, y + h - 8.0 - REAR - KNOB),
            None => (x + SIDE, x + w - REAR, y + h - REAR - KNOB),
        };
        if let Some(asks) = s.asks.filter(|_| shown > 0.0) {
            let beside = x + 20.0;
            let room = w - 40.0;
            let above = field.1 - 12.0 - if asks.choice.buttons() { CHOICE } else { 0.0 };
            // long words are scrolled
            let high = (above - y - EDGE).max(1.0);
            ui.container(at(beside, y + EDGE, room, high).opacity(shown as f32)).children(|ui| {
                ui.scroll().w(room as f32).h(high as f32).scrollbar(cpui::Scrollbar::Auto).children(|ui| {
                    let (_, r) = ui.container(Style::column().w(room as f32 - 8.0)).children_with_response(|ui| {
                        ui.text(asks.words).font_weight(FontWeight::MEDIUM);
                    });
                    tall.asks = (r.rect().h as f64).clamp(18.0, TALL);
                });
            });
            if asks.choice.buttons() {
                let row = field.1 - 12.0 - ANSWER;
                let (first, says) = match asks.choice {
                    Choice::GoOn => (Press::GoOn, tr!("Go on  Enter")),
                    Choice::PutBack => (Press::PutBack, tr!("Put back as it was")),
                    _ => (Press::Yes, tr!("Yes  Enter")),
                };
                let (wide, yes) = choice(ui, (beside, row), (orange(), white), shown, says);
                if yes {
                    press = Some(first);
                }
                if asks.choice == Choice::Confirm && choice(ui, (beside + wide + 8.0, row), (quiet, ink), shown, tr!("No  Esc")).1 {
                    press = Some(Press::No);
                }
            }
            ui.container(at(x + 8.0, field.1, w - 16.0, field.0).opacity(shown as f32)).children(|ui| {
                let r = ui.canvas((w - 16.0) as f32, field.0 as f32).rounded(14.0).paint(|p| {
                    p.rounded(Rect::new(0.0, 0.0, (w - 16.0) as f32, field.0 as f32), 14.0, quiet.alpha(0.7));
                });
                if r.clicked() && !s.open {
                    press = Some(Press::Tap);
                }
            });
        }
        let button = right - KNOB;
        // with no button there the loudness is in its place
        let waves = s.hears || (s.recognizes && s.live.is_some());
        let bars = if s.hears { button - 8.0 - BARS.0 } else { right - 6.0 - BARS.0 };

        if shown > 0.0 {
            let end = if waves { bars } else { button } - 10.0;
            // the button of a tall line is under its text, which has all of the width
            let room = if many { WIDE - 2.0 * SIDE } else { (end - left).max(1.0) };
            let hint = match s.asks {
                Some(a) if a.choice == Choice::Confirm => tr!("Or write what to change"),
                Some(a) if a.choice.asks() => tr!("Write or say the answer"),
                _ => tr!("Talk or type"),
            };
            let (top, high) = if s.asks.is_some() { (field.1, field.0) } else if many { (y, h - KNOB) } else { (y, h) };
            ui.container(at(left, top, room, high.max(1.0)).items_center().opacity(shown as f32)).children(|ui| {
                if let Some(live) = s.live {
                    // the last words stay in sight when there are more than fit
                    let seen = s.tall.line;
                    ui.container(Style::column().w(room as f32).h(seen as f32).overflow_hidden()).children(|ui| {
                        let (_, r) = ui.container(Style::column().absolute().left(0).bottom(0).w(room as f32)).children_with_response(|ui| {
                            ui.text(live);
                        });
                        tall.line = (r.rect().h as f64).clamp(18.0, TALL);
                    });
                    tall.wide = ui.font_system().measure(cpui::Font::ui(FONT as f32), live) as f64 + 6.0;
                } else if s.open {
                    let field = ui.textarea(draft).multiline(1).max_rows(8).unframed().w_fill().placeholder(hint).aria_label(tr!("What to do")).response();
                    if s.fresh {
                        ui.focus(&field);
                    }
                    tall.line = (field.rect().h as f64).clamp(18.0, TALL);
                    // a row more of room than the text needs, or its last word would jump
                    tall.wide = ui.font_system().measure(cpui::Font::ui(FONT as f32), draft) as f64 + 6.0;
                } else {
                    (tall.line, tall.wide) = (18.0, 0.0);
                    ui.text(hint).muted().truncate();
                }
            });
        }
        if pill > 0.02 && line < 0.5 {
            let room = w - 14.0 - if s.hears || s.works || s.idle { 9.0 + DOT + 4.0 } else { 14.0 };
            ui.container(at(x + 14.0, y, room.max(1.0), h).items_center().opacity(pill as f32)).children(|ui| {
                let words = ui.text(s.words).font_weight(FontWeight::MEDIUM);
                if s.idle { words.muted().truncate() } else { words.truncate() };
            });
        }
        if waves && shown > 0.0 {
            ui.container(at(bars, knobs + (KNOB - BARS.1) / 2.0, BARS.0, BARS.1).opacity(shown as f32)).children(|ui| {
                ui.canvas(BARS.0 as f32, BARS.1 as f32).pointer_events_none().paint(|p| {
                    for k in 0..4 {
                        let high = if s.hears { hand::bar(k, s.level, s.t) } else { hand::wave(k, s.t) };
                        p.rounded(Rect::new(k as f32 * 4.7, ((BARS.1 - high) / 2.0) as f32, 2.6, high as f32), 1.3, ink);
                    }
                });
            });
        }
        // one button in one place: what it does is what there is to do now
        let side = DOT + (KNOB - DOT) * line;
        let small = (right - side + (REAR - 4.0) * (1.0 - line), y + h - side - REAR * line - 4.0 * (1.0 - line), side);
        let place = (button, knobs, KNOB);
        let typed = s.open && s.live.is_none() && !draft.trim().is_empty();
        let pressed = if s.hears {
            knob(ui, small, (IconName::Stop, 8.0), (ink, paper), shown.max(pill), tr!("That is all, carry it out")).then_some(Press::Hush)
        } else if s.works {
            knob(ui, small, (IconName::Stop, 8.0), (ink, paper), shown.max(pill), tr!("Stop (Esc)")).then_some(Press::Stop)
        } else if typed {
            knob(ui, place, (IconName::ArrowUp, 14.0), (orange(), white), shown, tr!("Send (Enter)")).then_some(Press::Send)
        } else if s.idle {
            knob(ui, small, (IconName::Mic, 12.0), (paper, ink), shown.max(pill), tr!("Speak")).then_some(Press::Talk)
        } else if shown > 0.02 && s.live.is_none() {
            let behind = if s.asks.is_some() { quiet } else { paper };
            knob(ui, place, (IconName::Mic, 15.0), (behind, ink), shown, tr!("Speak")).then_some(Press::Talk)
        } else {
            None
        };
        press = pressed.or(press);
        let (aside, above) = hand::CORNER;
        // a question waits for its answer, and the work has its own button
        let near = if s.works || s.asks.is_some_and(|a| a.choice.asks()) && !s.open { 0.0 } else { shown.max(pill) * s.near };
        if near > 0.02 && knob(ui, (x + aside, y - above, CROSS), (IconName::Close, 10.0), (quiet, ink), near, tr!("Close")) {
            press = Some(Press::Fold);
        }
    });
    (press, tall)
}

/// How wide the pill's words are, with a little room to spare.
pub fn width(ui: &Ui<'_>, words: &str) -> f64 {
    ui.font_system().measure(cpui::Font::ui(ui.theme().font_size).weight(FontWeight::MEDIUM), words) as f64 + 5.0
}
