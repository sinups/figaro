//! What a planner or an agent writes to draw on the screen, made into marks: a target given by
//! the list's number, by its name or by pixels of the screenshot. `overlay/ink.rs` draws them.

use crate::overlay::ink::{Ink, Kind, Mark};
use crate::overlay::letters;
use serde_json::Value;

const KINDS: [(&str, Kind); 9] = [
    ("circle", Kind::Circle),
    ("box", Kind::Box),
    ("underline", Kind::Underline),
    ("highlight", Kind::Highlight),
    ("cross", Kind::Cross),
    ("check", Kind::Check),
    ("arrow", Kind::Arrow),
    ("line", Kind::Line),
    ("write", Kind::Write),
];

/// One entry of a `draw` line, in the pixels of `frame`.
pub fn mark(v: &Value, frame: &Value) -> Result<Mark, String> {
    let (at, kind) = KINDS.iter().find_map(|(name, k)| v.get(name).map(|at| (at, *k))).ok_or_else(|| format!("nothing to draw in {}", v))?;
    let text = v["text"].as_str().unwrap_or("").trim().to_string();
    let numbers = |v: &Value| v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<f64>>());
    let at = match (at, numbers(at)) {
        // a point is something small there
        (_, Some(p)) if p.len() == 2 && kind != Kind::Write => vec![p[0] - 9.0, p[1] - 9.0, p[0] + 9.0, p[1] + 9.0],
        (_, Some(p)) => p,
        (Value::String(name), _) => crate::ground::place_of(name, frame)?.to_vec(),
        _ => return Err(format!("no place to draw at in {}", v)),
    };
    let strange = letters::strange(&text);
    if !strange.is_empty() {
        return Err(format!("the hand has no letters «{}»: draw without \"text\" and say it in the answer", strange));
    }
    let from = numbers(&v["from"]).and_then(|p| <[f64; 2]>::try_from(p).ok());
    let color = serde_json::from_value::<Ink>(v["color"].clone()).unwrap_or_default();
    let m = Mark { kind, at, from, text, color };
    if m.whole() { Ok(m) } else { Err(format!("a box is [x0,y0,x1,y1] and a point [x,y], with words for \"write\": {}", v)) }
}

/// Draws what a `draw` line says over `frame`; no marks: wipes the drawing.
pub fn draw(marks: &[Value], frame: &Value) -> Result<(), String> {
    let marks = marks.iter().map(|m| mark(m, frame)).collect::<Result<Vec<_>, _>>()?;
    // the made-up screens of a comparison are not on any display
    if crate::compare::on() {
        return Ok(());
    }
    crate::engine::daemon::request_draw(&marks, frame["frame_id"].as_u64()).map(|_| ())
}

/// "Clear the drawing": said while there is one, no planner is needed.
pub fn asks_wipe(phrase: &str) -> bool {
    let filler = lang::words("ink.filler");
    let said: Vec<String> = phrase.to_lowercase().replace('ё', "е").split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !filler.contains(w)).map(String::from).collect();
    lang::words("ink.wipe").contains(&said.join(" ").as_str())
}

/// Wipes the drawing the person sees; false: there is none.
pub fn wipe() -> bool {
    crate::engine::daemon::request_wipe_seen().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn targets_are_numbers_names_and_pixels() {
        let frame = json!({"elements": [
            {"n": 1, "role": "AXTextField", "title": "Phone", "box_px": [100, 200, 300, 230], "center_px": [200, 215]},
            {"n": 2, "role": "AXButton", "title": "Edit", "box_px": [10, 20, 60, 40], "center_px": [35, 30]},
            {"n": 3, "role": "AXButton", "title": "Edit", "box_px": [10, 60, 60, 80], "center_px": [35, 70]},
        ]});
        let at = |v: Value| mark(&v, &frame).map(|m| m.at);
        assert_eq!(at(json!({"circle": "«Phone»", "text": "here"})), Ok(vec![100.0, 200.0, 300.0, 230.0]));
        assert_eq!(at(json!({"arrow": "Phone"})), Ok(vec![100.0, 200.0, 300.0, 230.0]));
        assert_eq!(at(json!({"box": "#3"})), Ok(vec![10.0, 60.0, 60.0, 80.0]));
        assert_eq!(at(json!({"arrow": [50, 60]})), Ok(vec![41.0, 51.0, 59.0, 69.0]));
        assert_eq!(at(json!({"write": [5, 6], "text": "Hi"})), Ok(vec![5.0, 6.0]));
        assert!(at(json!({"circle": "«Edit»"})).is_err(), "two of them");
        assert!(at(json!({"write": [5, 6]})).is_err(), "no words");
        assert!(at(json!({"circle": [1, 2, 3]})).is_err());
        assert!(at(json!({"do": "click 1,2"})).is_err());
        assert!(at(json!("«Phone»")).is_err());
        assert!(at(json!({"write": [5, 6], "text": "Натисніть"})).is_err(), "it would be misspelled");
        assert!(at(json!({"write": [5, 6], "text": "Нажмите → “OK” ✨"})).is_ok(), "a sign more or less is no matter");
        assert_eq!(mark(&json!({"cross": [0, 0, 9, 9], "color": "blue"}), &frame).map(|m| m.color), Ok(Ink::Blue));
        assert_eq!(mark(&json!({"cross": [0, 0, 9, 9], "color": "teal"}), &frame).map(|m| m.color), Ok(Ink::Green));
    }

    #[test]
    fn wiping_is_said_in_any_language() {
        for t in ["Clear the drawing", "erase it", "Сотри, пожалуйста", "убери рисунок", "borra el dibujo", "efface le dessin", "șterge desenul"] {
            assert!(asks_wipe(t), "{}", t);
        }
        for t in ["clear the form", "сотри текст в поле", "erase the disk", "delete the drawing file"] {
            assert!(!asks_wipe(t), "{}", t);
        }
    }
}
