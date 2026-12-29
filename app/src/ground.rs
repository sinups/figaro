//! Where to click, when the planner names the target instead of giving a point:
//! `{"do":"click","target":"button «=»"}`.
//!
//! The quickest answer first: a control in the window's Accessibility list
//! whose name matches (no model, no wait); then the vision model on the person's
//! server (Holo, ~0.2–0.4 s), if this computer has a token for it. A name in «quotes» that
//! the list lacks is read off the picture on this Mac (`by_print`). What it
//! decided goes out as a `ground` event, for comparing runs.

use crate::brain::Brain;
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

/// `click «5»`, `set «Sound» on`, `click #14`: a listed control by its name, or by its number
/// when several share the name or it has none, in place of its center. A point copied from
/// keys 36 px apart came out a key to the side in five runs of eight, a number in four; a
/// name is only repeated.
fn by_list(step: &mut Value, frame: &Value) -> Result<(), String> {
    let what = step["do"].as_str().unwrap_or("").trim().to_string();
    let Some((verb, rest)) = what.split_once(' ') else { return Ok(()) };
    let rest = rest.trim_start();
    if !matches!(verb, "click" | "doubleclick" | "double_click" | "tripleclick" | "triple_click" | "set" | "move") {
        return Ok(());
    }
    let none = Vec::new();
    let els = frame["elements"].as_array().unwrap_or(&none);
    let (e, more) = if let Some(r) = rest.strip_prefix('#') {
        let (number, more) = r.split_once(' ').unwrap_or((r, ""));
        // a number the list did not give is a guess
        let e = number.parse::<u64>().ok().and_then(|n| els.iter().find(|e| e["n"] == n)).filter(|e| !named_alone(e, els));
        (e.ok_or_else(|| format!("there is no number {} in the list: give the name", number))?, more)
    } else if let Some(r) = rest.strip_prefix('«') {
        // the text for a field may have quotes of its own
        let cut = if verb == "set" { r.find("» to ").or_else(|| r.strip_suffix("» to").map(str::len)) } else { None };
        // «Home» in «Ribbon tabs»: said the way the list shows two of one name
        let of_group = r.split_once("» in «").filter(|(name, _)| cut.is_none_or(|c| name.len() < c));
        let named = of_group.and_then(|(name, r)| r.split_once('»').map(|(g, more)| (name, g, more)));
        let group = named.map(|(_, g, _)| g);
        let Some((name, more)) = named.map(|(name, _, more)| (name, more)).or_else(|| cut.map(|i| (&r[..i], &r[i + '»'.len_utf8()..]))).or_else(|| r.rsplit_once('»')) else { return Ok(()) };
        let title = |e: &&Value| e["title"].as_str().unwrap_or("").trim().to_string();
        let mut hits: Vec<&Value> = els.iter().filter(|e| title(e) == name.trim()).collect();
        if hits.is_empty() && !norm(name).is_empty() {
            hits = els.iter().filter(|e| norm(&title(e)) == norm(name)).collect();
        }
        if let Some(g) = group {
            hits.retain(|e| norm(e["inside"].as_str().unwrap_or("")) == norm(g));
            if hits.is_empty() {
                return Err(format!("nothing in the list is called «{}» in «{}»{}", name, g, like(name, els)));
            }
        }
        if verb == "set" && hits.len() > 1 {
            // a label or a button beside the field may share its name, but only the field is set
            let sets = |e: &&Value| !matches!(e["role"].as_str(), Some("AXStaticText" | "AXButton" | "AXLink" | "AXImage" | "AXMenuItem"));
            hits.retain(sets);
            // so may the heading of a table's column; a sheet's cell is set when it is alone
            let cell = |e: &&Value| matches!(e["role"].as_str(), Some("AXCell" | "AXRow" | "AXColumn"));
            if hits.iter().any(|e| !cell(e)) {
                hits.retain(|e| !cell(e));
            }
        }
        // a browser's own tab is called as the page it shows: what is on the page is meant
        let tab = |e: &&Value| e["role"] == "AXRadioButton" && e["inside"].as_str().is_some_and(|i| !i.is_empty() && frame["ax"]["window_title"].as_str() == Some(i));
        if group.is_none() && hits.iter().any(|e| !tab(e)) {
            hits.retain(|e| !tab(e));
        }
        match hits.as_slice() {
            [e] => (*e, more),
            [] => {
                if beyond(frame, name) {
                    return Err(format!("«{}» is further along the page, out of view", name));
                }
                // words drawn on a canvas («Click to add title») are in no list, but can be read
                let Some((x, y)) = by_print(frame, name).filter(|_| verb != "set") else { return Err(format!("nothing in the list is called «{}»{}", name, like(name, els))) };
                step["do"] = json!(format!("{} {},{} {}", verb, x, y, more.trim()).trim_end());
                return Ok(());
            }
            // one thing told twice: a button and the text on it
            [e, others @ ..] if others.iter().all(|o| o["center_px"] == e["center_px"]) => (*e, more),
            // a list's cell and the links in it, all of one name: any of them opens it
            all if one_cell(all).is_some() => (one_cell(all).unwrap_or(all[0]), more),
            _ => return Err(format!("{} controls are called «{}»: give the number of the one you mean ({})", hits.len(), name, told(hits.iter().copied()))),
        }
    } else {
        return Ok(());
    };
    let (x, y) = (e["center_px"][0].as_f64().ok_or("it has no place")?, e["center_px"][1].as_f64().ok_or("it has no place")?);
    // a pop-up list has only items to choose: «set #4 Paid» can mean nothing else
    let more = more.trim();
    let item = verb == "set" && !more.is_empty() && matches!(e["role"].as_str(), Some("AXComboBox" | "AXPopUpButton")) && crate::dsl::To::parse(more).is_err();
    step["do"] = json!(format!("{} {},{} {}{}", verb, x, y, if item { "to " } else { "" }, more).trim_end());
    // what the engine looks for under the point; a long name is cut in the list
    if verb != "move" && step.get("element").is_none() {
        step["element"] = selector(e, frame);
    }
    Ok(())
}

/// A few controls as the list shows them, for an answer that has to name them.
fn told<'a>(els: impl Iterator<Item = &'a Value>) -> String {
    let one = |e: &Value| {
        let s = |k: &str| e[k].as_str().unwrap_or("").trim().to_string();
        let inside = Some(s("inside")).filter(|g| !g.is_empty()).map(|g| format!(" in «{}»", g)).unwrap_or_default();
        format!("#{} {} «{}»{}", e["n"], s("role").trim_start_matches("AX"), s("title"), inside)
    };
    els.take(5).map(one).collect::<Vec<_>>().join(", ")
}

/// Controls whose name holds the one asked for: «New Slide» is «New Slide (Ctrl+M)» in some
/// programs. They are only told of, never clicked: «Save» is not «Save As».
fn like(name: &str, els: &[Value]) -> String {
    let want = norm(name);
    if want.chars().count() < 3 {
        return String::new();
    }
    let near = told(els.iter().filter(|e| norm(e["title"].as_str().unwrap_or("")).contains(&want)));
    if near.is_empty() { near } else { format!("; its name may be longer: {}", near) }
}

/// Keep the identity and container from the observation through the final hit check.
///
/// A browser's buttons are in a group called as the page: a step before may open another page,
/// and «Back» in «Order 12 - Browser» would not be found in «Orders - Browser».
fn selector(e: &Value, frame: &Value) -> Value {
    let title = e["title"].as_str().unwrap_or("").trim_end_matches('…').trim();
    let mut q = json!({"role": e["role"]});
    if !title.is_empty() { q["title"] = json!(title); }
    if !title.is_empty() && !e["title"].as_str().unwrap_or("").ends_with('…') { q["exact"] = json!(true); }
    for key in ["id", "inside"] {
        if let Some(value) = e[key].as_str().filter(|s| !s.is_empty() && !(key == "inside" && page_named(s, frame))) { q[key] = json!(value); }
    }
    q
}

/// Is this group called as the window is? The list cuts a long name.
fn page_named(inside: &str, frame: &Value) -> bool {
    let title = frame["ax"]["window_title"].as_str().unwrap_or("").trim();
    let cut = inside.trim_end_matches('…').trim();
    !cut.is_empty() && (title == cut || inside.ends_with('…') && title.starts_with(cut))
}

/// The middle of the only line of the picture that says exactly this. What sends, pays or
/// deletes is not looked for: the planner has to look at it itself.
fn by_print(frame: &Value, name: &str) -> Option<(f64, f64)> {
    let want = norm(name);
    if want.chars().count() < 3 || crate::pilot::sounds_risky(name) {
        return None;
    }
    alone(&printed(frame["png"].as_str()?), &want)
}

fn alone(lines: &[(String, [f64; 4])], want: &str) -> Option<(f64, f64)> {
    let mut hits = lines.iter().filter(|(t, _)| norm(t) == want);
    let (_, b) = hits.next()?;
    hits.next().is_none().then(|| (((b[0] + b[2]) / 2.0).round(), ((b[1] + b[3]) / 2.0).round()))
}

/// The lines of text on a picture and where they are, in its pixels.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn printed(png: &str) -> Vec<(String, [f64; 4])> {
    // the first reading after a start may load its model for half a minute: the planner is quicker
    let (tx, rx) = std::sync::mpsc::channel();
    let png = png.to_string();
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        use crate::engine::macos::ocr_places;
        #[cfg(target_os = "windows")]
        use crate::engine::windows::ocr_places;
        let _ = tx.send(ocr_places(&png).unwrap_or_default());
    });
    rx.recv_timeout(Duration::from_millis(1500)).unwrap_or_default()
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn printed(_png: &str) -> Vec<(String, [f64; 4])> {
    Vec::new()
}

/// A cell or a row and what is in it, all of one name: the first link or button of them.
fn one_cell<'a>(hits: &[&'a Value]) -> Option<&'a Value> {
    let held = |e: &Value| matches!(e["role"].as_str(), Some("AXCell" | "AXRow"));
    let area = |e: &Value| -> Option<[f64; 4]> { e["box_px"].as_array()?.iter().filter_map(Value::as_f64).collect::<Vec<_>>().try_into().ok() };
    let outer = area(hits.iter().find(|e| held(e))?)?;
    let inside = |e: &&Value| area(e).is_some_and(|b| b[0] >= outer[0] - 1.0 && b[1] >= outer[1] - 1.0 && b[2] <= outer[2] + 1.0 && b[3] <= outer[3] + 1.0);
    hits.iter().all(inside).then(|| hits.iter().find(|e| !held(e)).copied()).flatten()
}

/// Is its name enough to tell this control from the others? Then the list gives no number.
pub fn named_alone(e: &Value, all: &[Value]) -> bool {
    let name = |e: &Value| e["title"].as_str().unwrap_or("").trim().to_string();
    let n = name(e);
    !n.is_empty() && all.iter().filter(|o| name(o) == n).count() == 1
}

/// The point and how it was found: `("ax"|"holo", x, y, element)`.
type Found = (&'static str, f64, f64, Option<Value>);

/// Is there a control of this name further along the page, out of view?
fn beyond(frame: &Value, name: &str) -> bool {
    frame["beyond"].as_array().is_some_and(|b| b.iter().any(|n| n.as_str() == Some(name.trim())))
}

/// The box of what a drawing is about: `#7`, `«Name»`, `«Name» in «Group»`, or words that can
/// only be read on the picture.
pub fn place_of(target: &str, frame: &Value) -> Result<[f64; 4], String> {
    let target = target.trim();
    let named = if target.starts_with(['#', '«']) { target.to_string() } else { format!("«{}»", target) };
    // the same finding as for a step that only points
    let mut step = json!({"do": format!("move {}", named)});
    by_list(&mut step, frame)?;
    let at = step["do"].as_str().and_then(|d| d.strip_prefix("move ")).and_then(|d| d.split_once(','));
    let (x, y): (f64, f64) = at.and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?))).ok_or_else(|| format!("no place for {}", target))?;
    let area = |e: &Value| -> Option<[f64; 4]> { serde_json::from_value(e["box_px"].clone()).ok() };
    let listed = frame["elements"].as_array().and_then(|els| els.iter().filter(|e| e["center_px"][0] == x && e["center_px"][1] == y).find_map(area));
    let read = || printed(frame["png"].as_str().unwrap_or("")).into_iter().map(|(_, b)| b).find(|b| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3]);
    Ok(listed.or_else(read).unwrap_or([x - 14.0, y - 9.0, x + 14.0, y + 9.0]))
}

/// The name this step gives, when it is that of a control out of view, which can be brought into it.
pub fn out_of_view(step: &Value, frame: &Value) -> Option<String> {
    let (verb, rest) = step["do"].as_str()?.trim().split_once(' ')?;
    if !matches!(verb, "click" | "doubleclick" | "double_click" | "set") {
        return None;
    }
    let (name, more) = rest.trim_start().strip_prefix('«')?.split_once('»')?;
    (!more.trim_start().starts_with("in «") && beyond(frame, name)).then(|| name.trim().to_string())
}

/// Turn every named-target click into a click at a point, on this frame.
/// Stops at the first target nobody could find and gives its index and why:
/// that step must not run, since a click without a point lands wherever the
/// pointer happens to be.
pub fn resolve(steps: &mut [Value], frame: &Value, brain: &Brain, emit: &dyn Fn(Value)) -> Option<(usize, String)> {
    let mut moved = false;
    for (i, s) in steps.iter_mut().enumerate() {
        if let Err(e) = by_list(s, frame) {
            emit(json!({"type": "ground", "target": s["do"], "via": "none", "error": e}));
            return Some((i, e));
        }
        let what = s.get("do").and_then(|d| d.as_str()).unwrap_or("").trim().to_string();
        // some planners name the control in "element" and give no point: the same thing,
        // unless a `move` has just put the pointer where the click goes
        let name = |v: Option<&Value>| v.and_then(|t| t.as_str()).filter(|t| !t.trim().is_empty()).map(str::to_string);
        let named = name(s.get("target")).or_else(|| name(s.get("element").and_then(|e| e.get("title"))).filter(|_| !moved));
        moved = what.starts_with("move ");
        let at = what.split_once(' ').filter(|(verb, _)| matches!(*verb, "click" | "doubleclick" | "double_click" | "tripleclick" | "triple_click" | "set"));
        if let Some(e) = at.filter(|_| s.get("element").is_none()).and_then(|(_, rest)| at_center(frame, rest)) {
            s["element"] = e;
            continue;
        }
        let Some(target) = named else { continue };
        // only a click or a `set` with no point of its own
        let (verb, rest) = match what.as_str() {
            s if s.strip_prefix("set ").is_some_and(|to| to.starts_with("to ") || !to.contains(',')) => ("set", &s[3..]),
            "click" | "click left" => ("click", ""),
            "double click" | "doubleclick" | "double_click" => ("doubleclick", ""),
            "triple click" | "tripleclick" | "triple_click" => ("tripleclick", ""),
            "right click" | "click right" => ("click", " right"),
            _ => continue,
        };
        let t0 = Instant::now();
        let r = by_name(frame, &target).map(Ok).unwrap_or_else(|| by_vision(frame, &target, brain));
        match r {
            Ok((via, x, y, element)) => {
                s["do"] = json!(format!("{} {},{}{}", verb, x.round(), y.round(), rest));
                if let Some(mut e) = element {
                    if let Some(original) = s.get("element").and_then(Value::as_object) {
                        // the caller's name may be a part of the whole one
                        if original.get("title").is_some_and(|t| !t.is_null()) { e.as_object_mut().map(|e| e.remove("exact")); }
                        for (key, value) in original { if !value.is_null() { e[key] = value.clone(); } }
                    }
                    s["element"] = e;
                }
                emit(json!({"type": "ground", "target": target, "via": via, "x": x.round(), "y": y.round(), "ms": t0.elapsed().as_millis() as u64}));
            }
            Err(e) => {
                emit(json!({"type": "ground", "target": target, "via": "none", "error": e, "ms": t0.elapsed().as_millis() as u64}));
                return Some((i, e));
            }
        }
    }
    None
}

/// `X,Y` of a step that goes to a point, and what follows it.
fn point_of(step: &Value) -> Option<(f64, f64, &str, &str)> {
    let (verb, rest) = step["do"].as_str()?.trim().split_once(' ')?;
    if !matches!(verb, "click" | "doubleclick" | "double_click" | "tripleclick" | "triple_click" | "set" | "move") {
        return None;
    }
    let (at, more) = rest.trim_start().split_once(' ').unwrap_or((rest.trim_start(), ""));
    let (x, y) = at.split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?, verb, more))
}

fn near(a: &Value, b: &Value) -> bool {
    (0..4).all(|i| matches!((a["box_px"][i].as_f64(), b["box_px"][i].as_f64()), (Some(a), Some(b)) if (a - b).abs() <= 3.0))
}

/// Is a point chosen on `old` still good on `new`? Everything listed then is where it was,
/// and no other control has come over the point: only a drawing around it changed.
fn still(old: &Value, new: &Value, x: f64, y: f64) -> bool {
    let (Some(then), Some(now)) = (old["elements"].as_array(), new["elements"].as_array()) else { return false };
    let place = |f: &Value| ["window_title", "window_kind"].map(|k| f["ax"][k].clone());
    if then.is_empty() || old["more_elements"] == true || new["more_elements"] == true || place(old) != place(new) {
        return false;
    }
    let same = |a: &Value, b: &Value| a["role"] == b["role"] && a["title"] == b["title"] && near(a, b);
    let over = |e: &Value| {
        let b = |i: usize| e["box_px"][i].as_f64().unwrap_or(0.0);
        b(0) <= x && x <= b(2) && b(1) <= y && y <= b(3)
    };
    let field = |e: &Value| e["role"].as_str().is_some_and(|r| crate::engine::probes::TEXT_FIELDS.contains(&r));
    then.iter().all(|a| now.iter().any(|b| same(a, b))) && now.iter().filter(|e| over(e) && !field(e)).all(|e| then.iter().any(|a| same(a, e)))
}

/// The rest of a plan made on the frame `old`, for the screen as it is now: as many steps
/// as can be carried out, and why the next one cannot. A name is looked up now, so a
/// control may have moved or only just come; a number or a point means what was there
/// when it was chosen.
pub fn carry_on(plan: &[Value], old: &Value, new: &Value, brain: &Brain, emit: &dyn Fn(Value)) -> (Vec<Value>, Option<String>) {
    let mut out = Vec::new();
    if old["ax"]["bundle"] != new["ax"]["bundle"] || old["ax"]["app"] != new["ax"]["app"] {
        return (out, Some("another program is in front".into()));
    }
    let gone = || Some("the screen has changed there since you chose it".to_string());
    for s in plan {
        let mut s = s.clone();
        let numbered = s["do"].as_str().is_some_and(|d| d.contains(" #") && d.split_whitespace().nth(1).is_some_and(|w| w.starts_with('#')));
        if numbered && by_list(&mut s, old).is_err() {
            return (out, gone());
        }
        let Some((x, y, verb, more)) = point_of(&s).map(|(x, y, v, m)| (x, y, v.to_string(), m.to_string())) else {
            if let Some((_, why)) = resolve(std::slice::from_mut(&mut s), new, brain, emit) {
                return (out, Some(why));
            }
            out.push(s);
            continue;
        };
        if s.get("element").is_none() && verb != "move" {
            if let Some(e) = at_center(old, &format!("{},{}", x, y)) {
                s["element"] = e;
            }
        }
        let name = s["element"]["title"].as_str().map(str::to_string);
        if let Some(name) = name {
            let cut = |e: &Value| e["title"].as_str().unwrap_or("").trim_end_matches('…').trim().to_string();
            let none = Vec::new();
            let hits: Vec<&Value> = new["elements"].as_array().unwrap_or(&none).iter().filter(|e| cut(e) == name && (s["element"]["role"].is_null() || s["element"]["role"] == e["role"])).collect();
            let at = |e: &Value| Some((e["center_px"][0].as_f64()?, e["center_px"][1].as_f64()?));
            let here = hits.iter().any(|e| at(e).is_some_and(|(a, b)| (a - x).abs() <= 2.0 && (b - y).abs() <= 2.0));
            if !here {
                let [e] = hits.as_slice() else { return (out, gone()) };
                let Some((a, b)) = at(e) else { return (out, gone()) };
                s["do"] = json!(format!("{} {},{} {}", verb, a, b, more).trim_end());
            }
        } else if !still(old, new, x, y) {
            return (out, gone());
        }
        out.push(s);
    }
    (out, None)
}

/// The listed control whose center the planner gave as the point. It need not write the
/// name out (a third of a reply went on that): the engine still checks that this very
/// control is there when the click comes.
fn at_center(frame: &Value, rest: &str) -> Option<Value> {
    let (x, y) = rest.split_whitespace().next()?.split_once(',')?;
    let (x, y) = (x.parse::<f64>().ok()?, y.parse::<f64>().ok()?);
    let here = |e: &&Value| {
        let c = |i: usize| e["center_px"][i].as_f64();
        matches!((c(0), c(1)), (Some(a), Some(b)) if (a - x).abs() <= 1.0 && (b - y).abs() <= 1.0)
    };
    let named = |e: &&Value| e["title"].as_str().is_some_and(|t| !t.trim_end_matches('…').trim().is_empty());
    let mut found = frame["elements"].as_array()?.iter().filter(here).filter(named);
    let e = found.next()?;
    // two in one place: which one is meant is not known
    if found.next().is_some() {
        return None;
    }
    // a long name is cut in the list: what is left of it still has to be there
    Some(selector(e, frame))
}

/// Lower case, quotes and spaces gone: «Save» and "save " are one name.
fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric() || matches!(c, '=' | '+' | '-' | '×' | '÷' | '*' | '/' | '.' | ',')).flat_map(char::to_lowercase).collect()
}

/// The name inside quotes in a target like `button «Save»`, or the whole target.
fn quoted(target: &str) -> String {
    for (a, b) in [('«', '»'), ('"', '"'), ('“', '”'), ('\'', '\'')] {
        if let Some(i) = target.find(a) {
            let rest = &target[i + a.len_utf8()..];
            if let Some(j) = rest.find(b) {
                return rest[..j].to_string();
            }
        }
    }
    target.to_string()
}

/// Is a control of this name, one only, in the frame's list? A recipe's step goes
/// on only then: it is not guessed on the picture.
pub fn listed(frame: &Value, target: &str) -> bool {
    by_name(frame, target).is_some()
}

/// One control whose name is the target's name. Two or more with that name:
/// ambiguous, left to the vision model, which sees where they are.
fn by_name(frame: &Value, target: &str) -> Option<Found> {
    let want = norm(&quoted(target));
    if want.is_empty() {
        return None;
    }
    let els = frame.get("elements")?.as_array()?;
    let hits: Vec<&Value> = els.iter().filter(|e| e.get("title").and_then(|t| t.as_str()).map(norm).as_deref() == Some(want.as_str())).collect();
    let [e] = hits.as_slice() else { return None };
    let c = e.get("center_px")?.as_array()?;
    let (x, y) = (c.first()?.as_f64()?, c.get(1)?.as_f64()?);
    let element = selector(e, frame);
    Some(("ax", x, y, Some(element)))
}

/// The control the person named, to press it with no planner: `(x, y, element)`. Only when nothing
/// has to be guessed: the list is whole, one control has exactly this name, it can be pressed, and
/// the picture says the name nowhere else.
pub fn pressable(frame: &Value, name: &str) -> Option<(f64, f64, Value)> {
    let e = the_one(frame, name)?;
    let lines = printed(frame["png"].as_str()?);
    written_only_on(&e, &lines, name).then_some(())?;
    Some((e["center_px"][0].as_f64()?, e["center_px"][1].as_f64()?, selector(&e, frame)))
}

/// As people say it: «ё» is said and heard as «е».
fn spoken(s: &str) -> String {
    norm(s).replace('ё', "е")
}

fn the_one(frame: &Value, name: &str) -> Option<Value> {
    const PRESSED: &[&str] = &["AXButton", "AXLink", "AXMenuItem", "AXMenuBarItem", "AXMenuButton", "AXPopUpButton", "AXTab", "AXRadioButton", "AXCheckBox"];
    let want = spoken(name);
    if want.is_empty() || frame["more_elements"] == true {
        return None;
    }
    let hits: Vec<&Value> = frame["elements"].as_array()?.iter().filter(|e| spoken(e["title"].as_str().unwrap_or("")) == want).collect();
    // one thing told twice: a button and the text on it
    if hits.iter().any(|e| e["center_px"] != hits[0]["center_px"]) {
        return None;
    }
    hits.into_iter().find(|e| PRESSED.contains(&e["role"].as_str().unwrap_or("")) && e["state"] != "disabled").cloned()
}

/// A picture nothing was read on tells nothing: then the planner looks.
fn written_only_on(e: &Value, lines: &[(String, [f64; 4])], name: &str) -> bool {
    let want = spoken(name);
    let side = |i: usize| e["box_px"][i].as_f64().unwrap_or(0.0);
    let on_it = |b: &[f64; 4]| {
        let (x, y) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
        x >= side(0) && x <= side(2) && y >= side(1) && y <= side(3)
    };
    !lines.is_empty() && lines.iter().filter(|(t, _)| spoken(t) == want).all(|(_, b)| on_it(b))
}

/// Ask the person's own server where the target is on this frame's screenshot.
fn by_vision(frame: &Value, target: &str, brain: &Brain) -> Result<Found, String> {
    if !brain.ground_with_gpu {
        return Err("no control with that name, and finding it on the picture is off (How it works → Your own server)".into());
    }
    let (url, token) = brain.server().ok_or("no control with that name, and no server to find it on the picture (server/README.md)")?;
    let png = frame.get("png").and_then(|p| p.as_str()).ok_or("the frame has no screenshot")?;
    let bytes = std::fs::read(Path::new(png)).map_err(|e| format!("{}: {}", png, e))?;
    use base64::Engine as _;
    let body = json!({"image": base64::engine::general_purpose::STANDARD.encode(bytes), "target": target});
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).http_status_as_error(false).build().into();
    let mut r = agent
        .post(&format!("{}/v1/ground", url))
        .header("Authorization", &format!("Bearer {}", token))
        .send_json(&body)
        .map_err(|e| format!("your server: {}", e))?;
    let status = r.status().as_u16();
    let v: Value = r.body_mut().read_json().map_err(|e| format!("your server: {}", e))?;
    if status != 200 {
        return Err(format!("your server {}: {}", status, v.get("error").and_then(|e| e.as_str()).unwrap_or("")));
    }
    // the server answers in the picture's pixels, the same as the frame's
    Ok(("holo", v["x"].as_f64().ok_or("no point")?, v["y"].as_f64().ok_or("no point")?, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grounding_preserves_observed_identity_and_explicit_caller_constraints() {
        let frame = json!({"elements":[{"n":1,"role":"AXButton","title":"Save","id":"save-main","inside":"Editor","center_px":[100,50]}]});
        let brain = Brain { ground_with_gpu: false, ..Brain::default() };
        let mut steps = vec![json!({"do":"click «Save»"})];
        assert!(resolve(&mut steps, &frame, &brain, &|_| {}).is_none());
        assert_eq!(steps[0]["element"]["id"], "save-main");
        assert_eq!(steps[0]["element"]["inside"], "Editor");
        assert_eq!(steps[0]["element"]["exact"], true);
        let mut explicit = vec![json!({"do":"click","target":"Save","element":{"id":"save-other"}})];
        assert!(resolve(&mut explicit, &frame, &brain, &|_| {}).is_none());
        assert_eq!(explicit[0]["element"]["id"], "save-other", "grounding must not replace the caller's constraint");
        // a part of the name was enough before `exact`, and still is
        let wide = json!({"elements":[{"n":1,"role":"AXButton","title":"Save document","id":"save-main","center_px":[100,50]}]});
        let mut part = vec![json!({"do":"click","target":"Save document","element":{"title":"Save"}})];
        assert!(resolve(&mut part, &wide, &brain, &|_| {}).is_none());
        assert_eq!((&part[0]["element"]["title"], &part[0]["element"]["exact"]), (&json!("Save"), &Value::Null));
        assert_eq!(part[0]["element"]["id"], "save-main");
        let mut whole = vec![json!({"do":"click","target":"Save document","element":{"title":"Save","exact":true}})];
        assert!(resolve(&mut whole, &wide, &brain, &|_| {}).is_none());
        assert_eq!(whole[0]["element"]["exact"], true, "asked for by the caller");
    }

    fn frame() -> Value {
        json!({"elements": [
            {"n": 1, "role": "AXButton", "title": "Equals", "center_px": [486, 520]},
            {"n": 2, "role": "AXButton", "title": "Save", "center_px": [100, 50]},
            {"n": 3, "role": "AXButton", "title": "OK", "center_px": [10, 10]},
            {"n": 4, "role": "AXButton", "title": "OK", "center_px": [20, 10]},
        ]})
    }

    #[test]
    fn a_control_further_along_the_page_is_told_from_one_that_is_nowhere() {
        let f = json!({"elements": [{"n": 1, "role": "AXButton", "title": "Save", "center_px": [10, 10]}], "beyond": ["Delete draft"]});
        let named = |d: &str| out_of_view(&json!({"do": d}), &f);
        assert_eq!(named("click «Delete draft»").as_deref(), Some("Delete draft"));
        assert_eq!(named("set «Delete draft» on").as_deref(), Some("Delete draft"));
        for d in ["click «Save»", "click «Archive»", "click 10,20", "click #1", "move «Delete draft»", "click «Delete draft» in «List»"] {
            assert_eq!(named(d), None, "{d}");
        }
        let why = |d: &str| by_list(&mut json!({"do": d}), &f).unwrap_err();
        assert!(why("click «Delete draft»").contains("out of view"));
        assert!(why("click «Archive»").contains("nothing in the list"));
    }

    #[test]
    fn a_browsers_button_is_not_tied_to_the_page_it_was_seen_on() {
        let f = json!({"ax": {"window_title": "Orders - Browser"}});
        let e = |inside: &str| json!({"role": "AXButton", "title": "Back", "inside": inside});
        assert!(selector(&e("Orders - Browser"), &f).get("inside").is_none());
        assert!(selector(&e("Orders - Bro…"), &f).get("inside").is_none());
        assert_eq!(selector(&e("Filters"), &f)["inside"], "Filters");
    }

    #[test]
    fn a_cell_and_the_links_in_it_are_one_thing() {
        let e = |n: u64, role: &str, b: [f64; 4]| json!({"n": n, "role": role, "title": "Order 12", "box_px": b, "center_px": [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]});
        let go = |els: Vec<Value>| {
            let mut s = json!({"do": "click «Order 12»"});
            by_list(&mut s, &json!({"elements": els})).map(|()| s["do"].clone())
        };
        let cell = e(1, "AXCell", [0.0, 0.0, 200.0, 20.0]);
        assert_eq!(go(vec![cell.clone(), e(2, "AXLink", [0.0, 0.0, 20.0, 20.0]), e(3, "AXLink", [30.0, 0.0, 90.0, 20.0])]), Ok(json!("click 10,10")));
        // the browser's own tab is not what is meant on the page
        let mut tab = e(4, "AXRadioButton", [300.0, 0.0, 400.0, 20.0]);
        tab["inside"] = json!("Order 12 - Browser");
        let mut s = json!({"do": "click «Order 12»"});
        by_list(&mut s, &json!({"ax": {"window_title": "Order 12 - Browser"}, "elements": [tab, e(5, "AXLink", [0.0, 0.0, 20.0, 20.0])]})).unwrap();
        assert_eq!(s["do"], "click 10,10");
        // a browser's button is not tied to the page that was open
        let mut back = e(6, "AXButton", [0.0, 0.0, 20.0, 20.0]);
        back["inside"] = json!("Order 12 - Browser");
        for (window, tied) in [("Order 12 - Browser", false), ("Orders", true)] {
            let q = selector(&back, &json!({"ax": {"window_title": window}}));
            assert_eq!(q.get("inside").is_some(), tied, "{}", window);
        }
        // another row's link of the same name is another thing
        assert!(go(vec![cell, e(2, "AXLink", [0.0, 0.0, 20.0, 20.0]), e(3, "AXLink", [30.0, 40.0, 90.0, 60.0])]).is_err());
    }

    #[test]
    fn a_named_control_is_pressed_only_when_it_is_the_only_one() {
        let e = |role: &str, title: &str, x: f64| json!({"role": role, "title": title, "box_px": [x, 40.0, x + 60.0, 60.0], "center_px": [x + 30.0, 50.0]});
        let f = json!({"elements": [e("AXButton", "Save", 100.0), e("AXStaticText", "Save", 100.0), e("AXButton", "Save As…", 200.0), e("AXButton", "OK", 300.0), e("AXLink", "OK", 400.0), e("AXStaticText", "Total", 500.0)]});
        assert_eq!(the_one(&f, "save").map(|e| e["role"].clone()), Some(json!("AXButton")));
        assert!(the_one(&f, "save as").is_some());
        for name in ["ok", "total", "sav", "close", ""] {
            assert!(the_one(&f, name).is_none(), "{name}");
        }
        let mut cut = f.clone();
        cut["more_elements"] = json!(true);
        assert!(the_one(&cut, "save").is_none());
        let off = json!({"elements": [{"role": "AXButton", "title": "Save", "state": "disabled", "center_px": [1, 1]}]});
        assert!(the_one(&off, "save").is_none());

        let save = the_one(&f, "save").unwrap();
        let line = |t: &str, x: f64| (t.to_string(), [x, 42.0, x + 40.0, 58.0]);
        assert!(written_only_on(&save, &[line("Save", 110.0), line("Save As…", 210.0)], "save"));
        assert!(written_only_on(&save, &[line("Total", 510.0)], "save"), "an icon with no words");
        assert!(!written_only_on(&save, &[line("Save", 110.0), line("Save", 700.0)], "save"), "a second one the list does not have");
        assert!(!written_only_on(&save, &[], "save"));
    }

    #[test]
    fn a_named_control_is_clicked_at_its_center_without_a_model() {
        let brain = Brain { ground_with_gpu: false, ..Brain::default() };
        let mut steps = vec![json!({"do": "click", "target": "button «save»"}), json!({"do": "text 1"})];
        assert!(resolve(&mut steps, &frame(), &brain, &|_| {}).is_none());
        assert_eq!(steps[0]["do"], "click 100,50");
        assert_eq!(steps[0]["element"]["title"], "Save");
        assert_eq!(steps[1]["do"], "text 1");
    }

    #[test]
    fn words_on_the_picture_are_clicked_when_only_one_line_says_them() {
        let lines = [("Slide title".to_string(), [100.0, 40.0, 301.0, 60.0]), ("Plan".into(), [0.0, 0.0, 10.0, 10.0]), ("Plan".into(), [50.0, 0.0, 60.0, 10.0])];
        assert_eq!(alone(&lines, &norm("slide title")), Some((201.0, 50.0)));
        assert_eq!(alone(&lines, &norm("Plan")), None);
        assert_eq!(alone(&lines, &norm("Slide")), None);
        assert_eq!(by_print(&json!({"png": "/nowhere.png"}), "Delete all"), None);
    }

    #[test]
    fn a_listed_control_is_clicked_by_name_or_number() {
        let brain = Brain { ground_with_gpu: false, ..Brain::default() };
        let go = |what: &str| {
            let mut steps = vec![json!({"do": what})];
            let lost = resolve(&mut steps, &frame(), &brain, &|_| {});
            (steps[0]["do"].as_str().unwrap().to_string(), steps[0]["element"]["title"].as_str().map(str::to_string), lost)
        };
        assert_eq!(go("click «Save» right"), ("click 100,50 right".into(), Some("Save".into()), None));
        assert_eq!(go("move #3"), ("move 10,10".into(), None, None));
        // two of that name: the number says which
        assert_eq!(go("click #4"), ("click 20,10".into(), Some("OK".into()), None));
        for wrong in ["click #1", "click #9", "click #", "click #x"] {
            assert_eq!(go(wrong).2.map(|(i, _)| i), Some(0), "{wrong}");
        }
        assert_eq!(go("click «Equals»"), ("click 486,520".into(), Some("Equals".into()), None));
        assert_eq!(go("doubleclick «save»").0, "doubleclick 100,50");
        assert_eq!(go("set «Save» on").0, "set 100,50 on");
        assert_eq!(go("set «Save» to «A», b").0, "set 100,50 to «A», b");
        assert_eq!(go("set «Save» to").0, "set 100,50 to");
        assert!(go("click «OK»").2.unwrap().1.contains("number"));
        assert!(go("click «Cancel»").2.is_some());
        for text in ["text #2", "text «OK»"] {
            assert_eq!(go(text).0, text);
        }
    }

    #[test]
    fn one_of_two_same_names_is_told_by_its_group() {
        let el = |n: u64, title: &str, inside: &str, x: u64| json!({"n": n, "role": "AXButton", "title": title, "inside": inside, "center_px": [x, 10]});
        let frame = json!({"elements": [el(1, "Home", "Ribbon tabs", 10), el(2, "Home", "Navigation", 90), el(3, "Size", "Font", 50), el(4, "New Slide (Ctrl+M)", "Slides", 70)]});
        let brain = Brain { ground_with_gpu: false, ..Brain::default() };
        let go = |what: &str| {
            let mut steps = vec![json!({"do": what})];
            match resolve(&mut steps, &frame, &brain, &|_| {}) {
                Some((_, why)) => Err(why),
                None => Ok(steps[0]["do"].as_str().unwrap().to_string()),
            }
        };
        assert_eq!(go("click «Home» in «Navigation»"), Ok("click 90,10".into()));
        assert_eq!(go("click «Home» in «ribbon tabs» right"), Ok("click 10,10 right".into()));
        assert_eq!(go("set «Size» in «Font» to 12"), Ok("set 50,10 to 12".into()));
        // the words for the field are not a group
        assert_eq!(go("set «Size» to «a» in «b»"), Ok("set 50,10 to «a» in «b»".into()));
        assert!(go("click «Home» in «Footer»").is_err());
        // which ones there are is said at once
        let why = go("click «Home»").unwrap_err();
        assert!(why.contains("#1 Button «Home» in «Ribbon tabs»") && why.contains("#2 Button «Home» in «Navigation»"), "{why}");
        // a longer name is told of, not clicked
        assert!(go("click «New Slide»").unwrap_err().contains("#4 Button «New Slide (Ctrl+M)»"));
        assert!(!go("click «Table»").unwrap_err().contains('#'));
    }

    #[test]
    fn the_rest_of_a_plan_goes_on_when_the_screen_has_moved() {
        let el = |n: u64, role: &str, title: &str, x: u64| json!({"n": n, "role": role, "title": title, "center_px": [x, 10], "box_px": [x - 5, 5, x + 5, 15]});
        let frame = |els: Vec<Value>| json!({"ax": {"app": "A", "bundle": "a", "window_title": "W"}, "elements": els});
        let old = frame(vec![el(1, "AXButton", "Home", 20), el(2, "AXButton", "Layout", 90), el(3, "AXButton", "Same", 200), el(4, "AXButton", "Same", 300)]);
        let brain = Brain { ground_with_gpu: false, ..Brain::default() };
        let go = |plan: &[&str], new: &Value| {
            let plan: Vec<Value> = plan.iter().map(|d| json!({"do": d})).collect();
            let (steps, why) = carry_on(&plan, &old, new, &brain, &|_| {});
            (steps.iter().map(|s| s["do"].as_str().unwrap().to_string()).collect::<Vec<_>>(), why.is_some())
        };
        // another place, and a control that was not there when the plan was made
        let moved = frame(vec![el(1, "AXButton", "Home", 20), el(2, "AXButton", "Layout", 60), el(3, "AXMenuItem", "Two columns", 120)]);
        assert_eq!(go(&["click «Layout»", "click «Two columns»", "text a"], &moved), (vec!["click 60,10".into(), "click 120,10".into(), "text a".into()], false));
        // the point meant Layout, which is elsewhere now; a bare point there is no longer safe
        assert_eq!(go(&["click 90,10"], &moved), (vec!["click 60,10".into()], false));
        assert_eq!(go(&["click «Layout»", "click 400,400"], &moved), (vec!["click 60,10".into()], true));
        // a number is the old list's
        assert_eq!(go(&["click #3"], &moved), (vec![], true));
        assert_eq!(go(&["click #3"], &old), (vec!["click 200,10".into()], false));
        // only a drawing changed, or a text field came: the point stands
        assert_eq!(go(&["click 400,400"], &old).0.len(), 1);
        let with = |role: &str| {
            let mut f = old.clone();
            f["elements"].as_array_mut().unwrap().push(json!({"n": 5, "role": role, "title": "x", "center_px": [400, 400], "box_px": [300, 300, 500, 500]}));
            f
        };
        assert_eq!(go(&["click 400,400"], &with("AXTextArea")).0.len(), 1);
        assert_eq!(go(&["click 400,400"], &with("AXButton")).0.len(), 0, "something came over it");
        let mut other = old.clone();
        other["ax"]["bundle"] = json!("b");
        assert_eq!(go(&["click «Layout»"], &other), (vec![], true));
    }

    #[test]
    fn a_label_does_not_hide_the_field_of_its_name() {
        let el = |n: u64, role: &str, x: u64| json!({"n": n, "role": role, "title": "City", "center_px": [x, 10]});
        let frame = json!({"elements": [el(1, "AXStaticText", 10), el(2, "AXTextField", 90)]});
        let brain = Brain { ground_with_gpu: false, ..Brain::default() };
        let go = |what: &str| {
            let mut steps = vec![json!({"do": what})];
            let lost = resolve(&mut steps, &frame, &brain, &|_| {}).is_some();
            (!lost).then(|| steps[0]["do"].clone())
        };
        assert_eq!(go("set «City» to Orhei"), Some(json!("set 90,10 to Orhei")));
        assert_eq!(go("click «City»"), None);
    }

    #[test]
    fn an_ambiguous_or_unknown_name_is_not_clicked() {
        let brain = Brain { ground_with_gpu: false, ..Brain::default() };
        for target in ["«OK»", "the red icon"] {
            let mut steps = vec![json!({"do": "key tab"}), json!({"do": "click", "target": target}), json!({"do": "text 1"})];
            let events = std::cell::RefCell::new(Vec::new());
            let lost = resolve(&mut steps, &frame(), &brain, &|e| events.borrow_mut().push(e));
            assert_eq!(lost.map(|(i, _)| i), Some(1));
            assert_eq!(events.borrow()[0]["via"], "none");
        }
    }

    #[test]
    fn every_kind_of_named_click_is_a_command_the_engine_knows() {
        let brain = Brain { ground_with_gpu: false, ..Brain::default() };
        let mut steps = vec![json!({"do": "set on", "target": "Save"}), json!({"do": "set 5,6 on", "target": "Save"}), json!({"do": "set to Chisinau, 1", "target": "Save"})];
        assert!(resolve(&mut steps, &frame(), &brain, &|_| {}).is_none());
        assert_eq!((steps[0]["do"].as_str(), steps[1]["do"].as_str()), (Some("set 100,50 on"), Some("set 5,6 on")));
        assert_eq!(steps[2]["do"], "set 100,50 to Chisinau, 1");
        for what in ["click", "click left", "double click", "doubleclick", "right click", "click right"] {
            let mut steps = vec![json!({"do": what, "target": "«Save»"})];
            assert!(resolve(&mut steps, &frame(), &brain, &|_| {}).is_none());
            let made = steps[0]["do"].as_str().unwrap();
            assert!(made.contains("100,50") && crate::dsl::parse_line(made).is_ok(), "{} became {}", what, made);
        }
    }

    #[test]
    fn a_control_named_only_in_element_is_the_target() {
        let brain = Brain { ground_with_gpu: false, ..Brain::default() };
        let click = json!({"do": "click", "element": {"role": "AXButton", "title": "Save"}});
        let mut steps = vec![click.clone()];
        assert!(resolve(&mut steps, &frame(), &brain, &|_| {}).is_none());
        assert_eq!(steps[0]["do"], "click 100,50");
        let mut steps = vec![json!({"do": "move 7,7"}), click];
        assert!(resolve(&mut steps, &frame(), &brain, &|_| {}).is_none());
        assert_eq!(steps[1]["do"], "click");
    }

    #[test]
    fn a_click_at_a_listed_center_gets_the_controls_name() {
        let brain = Brain { ground_with_gpu: false, ..Brain::default() };
        let mut frame = frame();
        frame["elements"].as_array_mut().unwrap().extend([
            json!({"n": 5, "role": "AXButton", "title": "A long na…", "center_px": [300, 300]}),
            json!({"n": 6, "role": "AXGroup", "title": "Card", "center_px": [400, 400]}),
            json!({"n": 7, "role": "AXButton", "title": "Open", "center_px": [400, 400]}),
            json!({"n": 8, "role": "AXButton", "title": "", "center_px": [500, 500]}),
        ]);
        let named = |step: Value| {
            let mut steps = vec![step.clone()];
            assert!(resolve(&mut steps, &frame, &brain, &|_| {}).is_none());
            assert_eq!(steps[0]["do"], step["do"]);
            steps[0]["element"]["title"].as_str().map(str::to_string)
        };
        assert_eq!(named(json!({"do": "click 100,50"})).as_deref(), Some("Save"));
        assert_eq!(named(json!({"do": "click 100,50 right"})).as_deref(), Some("Save"));
        assert_eq!(named(json!({"do": "set 100,50 on"})).as_deref(), Some("Save"));
        assert_eq!(named(json!({"do": "click 300,300"})).as_deref(), Some("A long na"));
        // the planner's own words stay
        assert_eq!(named(json!({"do": "click 100,50", "element": {"title": "Save it"}})).as_deref(), Some("Save it"));
        // beside a control, two in one place, without a name, not a click
        for what in ["click 110,50", "click 400,400", "click 500,500", "move 100,50", "text 100,50"] {
            assert_eq!(named(json!({"do": what})), None, "{}", what);
        }
    }

    #[test]
    fn a_list_is_set_and_not_the_heading_of_its_name() {
        let frame = json!({"elements": [
            {"n": 1, "role": "AXComboBox", "title": "Status", "center_px": [50, 10]},
            {"n": 2, "role": "AXCell", "title": "Status", "center_px": [90, 80]},
        ]});
        let go = |d: &str| {
            let mut s = json!({"do": d});
            by_list(&mut s, &frame).map(|_| s["do"].as_str().unwrap_or("").to_string())
        };
        assert_eq!(go("set «Status» to Paid"), Ok("set 50,10 to Paid".into()));
        assert_eq!(go("set #1 Paid"), Ok("set 50,10 to Paid".into()));
        assert!(go("click «Status»").is_err(), "a click may mean either");
    }

    #[test]
    fn a_click_with_its_own_point_is_not_touched() {
        let mut steps = vec![json!({"do": "click 5,5", "target": "Save"})];
        resolve(&mut steps, &frame(), &Brain::default(), &|_| {});
        assert_eq!(steps[0]["do"], "click 5,5");
    }
}
