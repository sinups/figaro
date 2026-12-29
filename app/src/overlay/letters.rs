//! Handwriting: words as pen lines, letter by letter, for what Figaro writes on the screen.
//! The shapes are in `letters.txt`, drawn for this program: Latin and Cyrillic letters with their
//! signs, digits and marks. A letter is never quite the same twice, but the same words
//! written again look the same.

use std::collections::HashMap;
use std::sync::OnceLock;

pub type P = (f32, f32);

/// The line of one stroke of the pen, dense enough to be drawn as straight pieces.
pub type Line = Vec<P>;

struct Glyph {
    strokes: Vec<Line>,
    left: f32,
    right: f32,
    top: f32,
}

/// Heights in the units of the shapes: a small letter is 5 high.
const UP: f32 = 8.6;
const DOWN: f32 = 3.0;
/// From one line of text to the next.
const LEAD: f32 = 12.6;
const GAP: f32 = 1.55;
const SPACE: f32 = 3.2;

/// A smooth curve through the points; it turns sharply where a point is a corner.
pub fn smooth(points: &[(P, bool)], step: f32) -> Line {
    let mut out = Vec::new();
    let mut from = 0;
    for i in 1..points.len() {
        if points[i].1 || i + 1 == points.len() {
            let part: Vec<P> = points[from..=i].iter().map(|p| p.0).collect();
            curve(&part, step, &mut out);
            from = i;
        }
    }
    out
}

fn curve(p: &[P], step: f32, out: &mut Line) {
    let mirror = |a: P, b: P| (2.0 * a.0 - b.0, 2.0 * a.1 - b.1);
    let n = p.len();
    if out.last() != Some(&p[0]) {
        out.push(p[0]);
    }
    for i in 0..n - 1 {
        let (b, c) = (p[i], p[i + 1]);
        let a = if i > 0 { p[i - 1] } else { mirror(b, c) };
        let d = if i + 2 < n { p[i + 2] } else { mirror(c, b) };
        let far = |a: P, b: P| (a.0 - b.0).hypot(a.1 - b.1).sqrt().max(1e-3);
        // centripetal: no loops where the points are uneven
        let (t1, t2) = (far(a, b), far(a, b) + far(b, c));
        let t3 = t2 + far(c, d);
        let k = if n == 2 { 1 } else { ((b.0 - c.0).hypot(b.1 - c.1) / step).ceil().clamp(1.0, 400.0) as usize };
        for j in 1..=k {
            let t = t1 + (t2 - t1) * j as f32 / k as f32;
            let mix = |a: P, b: P, ta: f32, tb: f32| {
                let w = (t - ta) / (tb - ta);
                (a.0 + (b.0 - a.0) * w, a.1 + (b.1 - a.1) * w)
            };
            let (a1, a2, a3) = (mix(a, b, 0.0, t1), mix(b, c, t1, t2), mix(c, d, t2, t3));
            let (b1, b2) = (mix(a1, a2, 0.0, t2), mix(a2, a3, t1, t3));
            out.push(mix(b1, b2, t1, t2));
        }
    }
}

fn strokes(text: &str) -> Vec<Line> {
    text.split(';')
        .map(|s| {
            let points: Vec<(P, bool)> = s
                .split_whitespace()
                .filter_map(|p| {
                    let corner = p.ends_with('!');
                    let (x, y) = p.trim_end_matches('!').split_once(',')?;
                    Some(((x.parse().ok()?, y.parse().ok()?), corner))
                })
                .collect();
            smooth(&points, 0.3)
        })
        .filter(|l| !l.is_empty())
        .collect()
}

fn glyph_of(strokes: Vec<Line>) -> Glyph {
    let all = || strokes.iter().flatten();
    let left = all().map(|p| p.0).fold(f32::MAX, f32::min);
    let right = all().map(|p| p.0).fold(f32::MIN, f32::max);
    let top = all().map(|p| p.1).fold(f32::MIN, f32::max);
    Glyph { strokes, left, right, top }
}

fn hand() -> &'static HashMap<char, Glyph> {
    static HAND: OnceLock<HashMap<char, Glyph>> = OnceLock::new();
    HAND.get_or_init(|| {
        let mut all: HashMap<char, Glyph> = HashMap::new();
        for l in include_str!("letters.txt").lines().filter(|l| !l.starts_with("//")) {
            let Some((names, rest)) = l.split_once(' ') else { continue };
            if names != "++" {
                for c in names.chars() {
                    all.insert(c, glyph_of(strokes(rest)));
                }
                continue;
            }
            let words: Vec<&str> = rest.split_whitespace().collect();
            for pair in words.chunks_exact(2) {
                let (Some(name), mut of) = (pair[0].chars().next(), pair[1].chars()) else { continue };
                let (Some(letter), Some(sign)) = (of.next().and_then(|c| all.get(&c)), of.next()) else { continue };
                let Some(over) = all.get(&sign) else { continue };
                let middle = (letter.left + letter.right) / 2.0;
                let top = if matches!(sign, '¸' | '˛') { 0.0 } else { letter.top.max(5.0) };
                let mut lines = letter.strokes.clone();
                lines.extend(over.strokes.iter().map(|s| s.iter().map(|p| (p.0 + middle, p.1 + top)).collect()));
                // a sign does not push the neighbours away
                let made = Glyph { strokes: lines, left: letter.left, right: letter.right, top: letter.top + 2.0 };
                all.insert(name, made);
            }
        }
        all
    })
}

/// A number from 0 to 1 that depends only on its seed.
pub fn chance(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 13;
    x = x.wrapping_mul(0xc2b2_ae35);
    x ^= x >> 16;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Words on their lines: the strokes in the order they are written, y down, from the upper
/// left corner.
pub struct Written {
    pub strokes: Vec<Line>,
    pub size: (f32, f32),
}

/// How wide `text` is, in units of the shapes.
fn width(text: &str) -> f32 {
    text.chars().map(|c| if c == ' ' { SPACE } else { hand().get(&c).map_or(0.0, |g| g.right - g.left + GAP) }).sum()
}

fn lines(text: &str, most: f32) -> Vec<String> {
    let mut out = Vec::new();
    for l in text.lines() {
        let mut line = String::new();
        for w in l.split_whitespace() {
            if !line.is_empty() && width(&line) + SPACE + width(w) > most {
                out.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(w);
        }
        if !line.is_empty() {
            out.push(line);
        }
    }
    out
}

/// The letters of `text` the hand cannot write. Without them a word would be another one.
pub fn strange(text: &str) -> String {
    let mut out: Vec<char> = text.chars().filter(|c| c.is_alphanumeric() && !hand().contains_key(c)).collect();
    out.sort_unstable();
    out.dedup();
    out.into_iter().collect()
}

/// `text` in handwriting, a small letter `x` high, the lines no wider than `most`. What the
/// hand cannot write (a picture, a letter of another alphabet) is left out.
pub fn write(text: &str, x: f32, most: f32) -> Written {
    let unit = x / 5.0;
    let known: String = text.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| c.is_whitespace() || hand().contains_key(c)).collect();
    let mut strokes = Vec::new();
    let mut widest = 0.0f32;
    let lines = lines(&known, most / unit);
    let mut seed = known.chars().fold(7u32, |a, c| a.wrapping_mul(31).wrapping_add(c as u32));
    for (n, l) in lines.iter().enumerate() {
        let base = UP + LEAD * n as f32;
        let mut at = 0.0;
        for c in l.chars() {
            let Some(g) = hand().get(&c) else {
                at += SPACE;
                continue;
            };
            seed = seed.wrapping_add(1);
            let r = |k: u32| chance(seed.wrapping_mul(8).wrapping_add(k)) - 0.5;
            let (turn, size, lift) = (r(0) * 0.09, 1.0 + r(1) * 0.08, r(2) * 0.4);
            let (sin, cos) = turn.sin_cos();
            for s in &g.strokes {
                let line = s.iter().map(|p| {
                    let (px, py) = ((p.0 - g.left) * size, p.1 * size);
                    // the whole hand leans a little to the right
                    let (px, py) = (px * cos - py * sin + py * 0.06, px * sin + py * cos);
                    ((at + px) * unit, (base - py - lift) * unit)
                });
                strokes.push(line.collect());
            }
            at += (g.right - g.left) * size + GAP + r(3) * 0.3;
        }
        widest = widest.max(at - GAP);
    }
    let high = if lines.is_empty() { 0.0 } else { UP + LEAD * (lines.len() - 1) as f32 + DOWN };
    Written { strokes, size: (widest.max(0.0) * unit, high * unit) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hand_writes_every_language_of_the_program() {
        let all = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789 .,:;!?-–—+=/()\"'«»%#&@№$€ \
            АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдеёжзийклмнопрстуфхцчшщъыьэюя ăâîșțĂÂÎȘȚ áéíóúüñ¿¡ÁÉÍÓÚÜÑ àâæçèéêëîïôœùûüÿÀÂÇÈÉÊËÎÏÔÙÛÜ’…";
        let missing: String = all.chars().filter(|c| *c != ' ' && !hand().contains_key(c)).collect();
        assert_eq!(missing, "");
    }

    #[test]
    fn words_wrap_and_keep_their_place() {
        let w = write("Write the phone here", 10.0, 90.0);
        assert!(w.size.0 <= 100.0 && w.size.1 > 40.0, "{:?}", w.size);
        for p in w.strokes.iter().flatten() {
            assert!(p.0 > -3.0 && p.0 < w.size.0 + 6.0 && p.1 > -3.0 && p.1 < w.size.1 + 3.0, "{p:?} in {:?}", w.size);
        }
        assert_eq!(w.strokes, write("Write the phone here", 10.0, 90.0).strokes, "the same words look the same");
        assert!(write("😀", 10.0, 90.0).strokes.is_empty());
    }
}
