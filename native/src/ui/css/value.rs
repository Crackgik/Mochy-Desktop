// the values a stylesheet can hold, sizes with a little arithmetic, colours, gradients, shadows and timings

use super::parse::split_outside;
use crate::gfx::Color;
use crate::ui::Curve;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub round: bool,
    // the direction it runs in, css degrees where 90 goes to the right
    pub angle: f32,
    pub stops: Rc<[(Color, f32)]>,
}

impl Gradient {
    // the same fade in another colour
    pub fn tinted(&self, color: Color) -> Self {
        Self { stops: self.stops.iter().map(|(stop, at)| (color.with_alpha(stop.a), *at)).collect(), ..self.clone() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Timing {
    pub seconds: f32,
    pub delay: f32,
    pub curve: Curve,
}

// what a size is measured against
#[derive(Clone, Copy)]
pub(super) struct Room {
    pub window: (f32, f32),
}

// a plain number or one with a unit, or css arithmetic over them
pub(super) fn number(text: &str, room: Room) -> Option<f32> {
    let text = text.trim();
    for (name, pick) in [("min(", f32::min as fn(f32, f32) -> f32), ("max(", f32::max)] {
        if let Some(inside) = call(text, name) {
            return split_outside(inside, ',').into_iter().map(|part| number(part, room)).reduce(|a, b| Some(pick(a?, b?)))?;
        }
    }
    if let Some(inside) = call(text, "clamp(") {
        let parts: Vec<f32> = split_outside(inside, ',').into_iter().map(|part| number(part, room)).collect::<Option<_>>()?;
        return match parts[..] {
            [least, wanted, most] => Some(wanted.min(most).max(least)),
            _ => None,
        };
    }
    if let Some(inside) = call(text, "calc(") {
        return sum(inside, room);
    }
    if text.starts_with('(') && text.ends_with(')') {
        return sum(&text[1..text.len() - 1], room);
    }
    let unit_at = text.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(text.len());
    let value: f32 = text[..unit_at].parse().ok()?;
    Some(match &text[unit_at..] {
        "" | "px" | "em" | "deg" | "s" => value,
        "ms" => value / 1000.0,
        "%" => value / 100.0,
        "vw" => value * room.window.0 / 100.0,
        "vh" => value * room.window.1 / 100.0,
        _ => return None,
    })
}

// plus and minus need spaces around them, the same rule css has, so a negative number stays one word
fn sum(text: &str, room: Room) -> Option<f32> {
    let mut total = 0.0;
    let mut sign = 1.0;
    for word in terms(text) {
        match word.as_str() {
            "+" => sign = 1.0,
            "-" => sign = -1.0,
            term => total += sign * product(term, room)?,
        }
    }
    Some(total)
}

fn terms(text: &str) -> Vec<String> {
    let mut found: Vec<String> = vec![String::new()];
    for word in split_outside(text, ' ').into_iter().filter(|word| !word.is_empty()) {
        if word == "+" || word == "-" {
            found.extend([word.to_string(), String::new()]);
        } else {
            found.last_mut().expect("there's always a last term").push_str(word);
        }
    }
    found.retain(|term| !term.is_empty());
    found
}

fn product(text: &str, room: Room) -> Option<f32> {
    let mut parts = split_outside(text, '*').into_iter();
    let mut total = quotient(parts.next()?, room)?;
    for part in parts {
        total *= quotient(part, room)?;
    }
    Some(total)
}

fn quotient(text: &str, room: Room) -> Option<f32> {
    let mut parts = split_outside(text, '/').into_iter();
    let mut total = number(parts.next()?, room)?;
    for part in parts {
        total /= Some(number(part, room)?).filter(|by| *by != 0.0)?;
    }
    Some(total)
}

// the inside of a function when the whole text is that one call
pub(super) fn call<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let inside = text.strip_prefix(name)?.strip_suffix(')')?;
    let mut depth = 0;
    for c in inside.chars() {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        if depth < 0 {
            return None;
        }
    }
    Some(inside)
}

pub fn color(text: &str) -> Option<Color> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        return hex_color(hex);
    }
    if let Some(inside) = call(text, "rgba(").or_else(|| call(text, "rgb(")) {
        let parts: Vec<&str> = inside.split([',', '/', ' ']).map(str::trim).filter(|part| !part.is_empty()).collect();
        let channel = |part: &str| part.parse::<f32>().ok().map(|v| (v / 255.0).clamp(0.0, 1.0));
        let [r, g, b, rest @ ..] = &parts[..] else { return None };
        let alpha = rest.first().map_or(Some(1.0), |part| fraction(part))?;
        return Some(Color::rgba(channel(r)?, channel(g)?, channel(b)?, alpha));
    }
    // a colour at another strength, which is what a tint from a variable needs
    if let Some(inside) = call(text, "alpha(") {
        let (base, strength) = inside.rsplit_once(',')?;
        let base = color(base)?;
        return Some(base.with_alpha(base.a * fraction(strength.trim())?));
    }
    if let Some(inside) = call(text, "mix(") {
        let parts = split_outside(inside, ',');
        let [from, to, amount] = &parts[..] else { return None };
        return Some(color(from)?.lerp(color(to)?, fraction(amount.trim())?));
    }
    Some(match text {
        "transparent" | "none" => Color::TRANSPARENT,
        "white" => Color::WHITE,
        "black" => Color::BLACK,
        _ => return None,
    })
}

fn fraction(text: &str) -> Option<f32> {
    let value = match text.strip_suffix('%') {
        Some(percent) => percent.trim().parse::<f32>().ok()? / 100.0,
        None => text.parse().ok()?,
    };
    Some(value.clamp(0.0, 1.0))
}

fn hex_color(hex: &str) -> Option<Color> {
    if !hex.is_ascii() {
        return None;
    }
    let wide: String = if hex.len() <= 4 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.to_string() };
    let channel = |at: usize| wide.get(at..at + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok()).map(|v| v as f32 / 255.0);
    match wide.len() {
        6 => Some(Color::rgba(channel(0)?, channel(2)?, channel(4)?, 1.0)),
        8 => Some(Color::rgba(channel(0)?, channel(2)?, channel(4)?, channel(6)?)),
        _ => None,
    }
}

pub(super) fn gradient(text: &str) -> Option<Gradient> {
    let (inside, round) = match call(text, "linear-gradient(") {
        Some(inside) => (inside, false),
        None => (call(text, "radial-gradient(")?, true),
    };
    let mut parts = split_outside(inside, ',');
    let mut angle = 180.0;
    if let Some(turned) = parts.first().and_then(|first| direction(first.trim())) {
        angle = turned;
        parts.remove(0);
    }
    if parts.len() < 2 {
        return None;
    }
    let last = parts.len() - 1;
    let mut stops: Vec<(Color, Option<f32>)> = Vec::new();
    for part in &parts {
        let part = part.trim();
        let (paint, at) = match part.rsplit_once(' ') {
            Some((paint, at)) if at.ends_with('%') => (paint, Some(at.trim_end_matches('%').parse::<f32>().ok()? / 100.0)),
            _ => (part, None),
        };
        stops.push((color(paint)?, at));
    }
    stops[0].1.get_or_insert(0.0);
    stops[last].1.get_or_insert(1.0);
    Some(Gradient { round, angle, stops: spread(stops).into() })
}

fn direction(text: &str) -> Option<f32> {
    if let Some(degrees) = text.strip_suffix("deg") {
        return degrees.trim().parse::<f32>().ok().map(|v| v.rem_euclid(360.0));
    }
    Some(match text {
        "to top" => 0.0,
        "to right" => 90.0,
        "to bottom" => 180.0,
        "to left" => 270.0,
        "circle" | "ellipse" => 180.0,
        _ => return None,
    })
}

// stops without a place sit evenly between the ones that have one
fn spread(stops: Vec<(Color, Option<f32>)>) -> Vec<(Color, f32)> {
    let mut placed: Vec<(Color, f32)> = Vec::with_capacity(stops.len());
    for (at, (paint, place)) in stops.iter().enumerate() {
        let place = place.unwrap_or_else(|| {
            let before = placed.last().map_or(0.0, |stop| stop.1);
            let (steps, after) = stops[at..].iter().enumerate().find_map(|(step, stop)| Some((step, stop.1?))).unwrap_or((1, 1.0));
            before + (after - before) / (steps + 1) as f32
        });
        placed.push((*paint, place));
    }
    placed
}

// a time, a second time that waits, and a curve, in any order
pub(super) fn timing(words: &[&str], room: Room) -> Option<Timing> {
    let mut times = Vec::new();
    let mut found = Curve::Ease;
    for word in words {
        if let Some(named) = curve(word) {
            found = named;
        } else if word.ends_with('s') {
            times.push(number(word, room)?);
        } else {
            return None;
        }
    }
    Some(Timing { seconds: *times.first()?, delay: times.get(1).copied().unwrap_or(0.0), curve: found })
}

pub(super) fn curve(word: &str) -> Option<Curve> {
    if let Some(inside) = call(word, "cubic-bezier(") {
        let points: Vec<f32> = inside.split(',').map(|part| part.trim().parse().ok()).collect::<Option<_>>()?;
        let [x1, y1, x2, y2] = points[..] else { return None };
        return Some(Curve::Bezier(x1.clamp(0.0, 1.0), y1, x2.clamp(0.0, 1.0), y2));
    }
    Some(match word {
        "linear" => Curve::Linear,
        "ease" => Curve::Ease,
        "ease-in" => Curve::Bezier(0.42, 0.0, 1.0, 1.0),
        "ease-out" => Curve::Bezier(0.0, 0.0, 0.58, 1.0),
        "ease-in-out" => Curve::Bezier(0.42, 0.0, 0.58, 1.0),
        // apple's push curve, which the rest of the app moves with
        "smooth" => Curve::Ios,
        _ => return None,
    })
}
