// what one part of the window looks like once every rule that fits it has been laid on

use super::parse::{split_outside, Declaration};
use super::value::{call, color, curve, gradient, number, timing, Gradient, Room, Timing};
use crate::gfx::{Color, Weight};
use crate::ui::Curve;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Num {
    Width, Height, MinWidth, MaxWidth, MinHeight, MaxHeight,
    PadTop, PadRight, PadBottom, PadLeft,
    MarginTop, MarginRight, MarginBottom, MarginLeft,
    Top, Right, Bottom, Left,
    Gap, Radius, Border, Opacity,
    FontSize, Tracking, LineHeight, IconSize, IconWeight,
    Blur, Saturate,
    Scale, X, Y,
    ShadowY, ShadowBlur,
    Grow, WidthPart,
}

pub(super) const NUMS: usize = Num::WidthPart as usize + 1;

const ALL_NUMS: [Num; NUMS] = [
    Num::Width, Num::Height, Num::MinWidth, Num::MaxWidth, Num::MinHeight, Num::MaxHeight,
    Num::PadTop, Num::PadRight, Num::PadBottom, Num::PadLeft,
    Num::MarginTop, Num::MarginRight, Num::MarginBottom, Num::MarginLeft,
    Num::Top, Num::Right, Num::Bottom, Num::Left,
    Num::Gap, Num::Radius, Num::Border, Num::Opacity,
    Num::FontSize, Num::Tracking, Num::LineHeight, Num::IconSize, Num::IconWeight,
    Num::Blur, Num::Saturate,
    Num::Scale, Num::X, Num::Y,
    Num::ShadowY, Num::ShadowBlur,
    Num::Grow, Num::WidthPart,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Ink {
    Text,
    Background,
    Border,
    Shadow,
}

pub(super) const INKS: usize = 4;
const ALL_INKS: [Ink; INKS] = [Ink::Text, Ink::Background, Ink::Border, Ink::Shadow];

// words the app understands, each one picks between ways of drawing it already has
const WORD_NAMES: [&str; 8] = ["layout", "display", "position", "flex-direction", "align-items", "justify-content", "content", "tint"];

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Transition {
    // none is everything
    pub names: Option<Names>,
    pub timing: Timing,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Animation {
    pub name: Rc<str>,
    pub timing: Timing,
    // none goes on for as long as the part is on screen
    pub rounds: Option<f32>,
    pub back_and_forth: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Computed {
    pub(super) nums: [Option<f32>; NUMS],
    pub(super) inks: [Option<Color>; INKS],
    pub weight: Option<Weight>,
    pub gradient: Option<Gradient>,
    pub(super) words: Vec<(&'static str, Rc<str>)>,
    pub(super) transitions: Vec<Transition>,
    pub(super) animation: Option<Animation>,
    pub(super) vars: Rc<HashMap<Rc<str>, Rc<str>>>,
}

impl Default for Computed {
    fn default() -> Self {
        Self {
            nums: [None; NUMS],
            inks: [None; INKS],
            weight: None,
            gradient: None,
            words: Vec::new(),
            transitions: Vec::new(),
            animation: None,
            vars: Rc::default(),
        }
    }
}

impl Computed {
    // only the writing goes down to the parts inside, the rest starts fresh, the way css does it
    pub(super) fn child_of(parent: &Computed) -> Self {
        let mut own = Self { weight: parent.weight, vars: parent.vars.clone(), ..Self::default() };
        for num in [Num::FontSize, Num::Tracking, Num::LineHeight, Num::IconSize, Num::IconWeight] {
            own.nums[num as usize] = parent.nums[num as usize];
        }
        own.inks[Ink::Text as usize] = parent.inks[Ink::Text as usize];
        own
    }

    pub fn num(&self, num: Num) -> Option<f32> {
        self.nums[num as usize]
    }

    pub fn ink(&self, ink: Ink) -> Option<Color> {
        self.inks[ink as usize]
    }

    pub fn word(&self, name: &str) -> &str {
        self.words.iter().find(|(known, _)| *known == name).map_or("", |(_, word)| word)
    }

    pub fn var(&self, name: &str) -> Option<&str> {
        self.vars.get(name).map(|value| &**value)
    }

    // lays one declaration on top, and says so when it makes no sense
    pub(super) fn apply(&mut self, declaration: &Declaration, room: Room) -> Result<(), String> {
        let name = &*declaration.name;
        let value = expand(&declaration.value, &self.vars, 0).ok_or_else(|| format!("{} uses a variable that isn't there", declaration.value))?;
        let value = value.trim();
        self.set(name, value, room).ok_or_else(|| match is_known(name) {
            true => format!("\"{value}\" doesn't work for {name}"),
            false => format!("{name} isn't something a look can change"),
        })
    }

    fn set(&mut self, name: &str, value: &str, room: Room) -> Option<()> {
        let one = |own: &mut Self, num: Num| {
            own.nums[num as usize] = if matches!(value, "auto" | "none") { None } else { Some(number(value, room)?) };
            Some(())
        };
        let ink = |own: &mut Self, ink: Ink| {
            own.inks[ink as usize] = Some(color(value)?);
            Some(())
        };
        match name {
            // a share of the box around it, anything else is a size
            "width" if value.ends_with('%') => {
                self.nums[Num::Width as usize] = None;
                one(self, Num::WidthPart)
            }
            "width" => {
                self.nums[Num::WidthPart as usize] = None;
                one(self, Num::Width)
            }
            "height" => one(self, Num::Height),
            "min-width" => one(self, Num::MinWidth),
            "max-width" => one(self, Num::MaxWidth),
            "min-height" => one(self, Num::MinHeight),
            "max-height" => one(self, Num::MaxHeight),
            "padding" => self.sides(Num::PadTop, value, room),
            "padding-top" => one(self, Num::PadTop),
            "padding-right" => one(self, Num::PadRight),
            "padding-bottom" => one(self, Num::PadBottom),
            "padding-left" => one(self, Num::PadLeft),
            "margin" => self.sides(Num::MarginTop, value, room),
            "margin-top" => one(self, Num::MarginTop),
            "margin-right" => one(self, Num::MarginRight),
            "margin-bottom" => one(self, Num::MarginBottom),
            "margin-left" => one(self, Num::MarginLeft),
            "inset" => self.sides(Num::Top, value, room),
            "top" => one(self, Num::Top),
            "right" => one(self, Num::Right),
            "bottom" => one(self, Num::Bottom),
            "left" => one(self, Num::Left),
            "gap" => one(self, Num::Gap),
            "flex-grow" => one(self, Num::Grow),
            // half of anything is a full circle here, since a radius never goes past half the box
            "border-radius" if value.ends_with('%') => {
                self.nums[Num::Radius as usize] = Some(9999.0);
                Some(())
            }
            "border-radius" => one(self, Num::Radius),
            "border-width" => one(self, Num::Border),
            "border-color" => ink(self, Ink::Border),
            "border" => self.border(value, room),
            "opacity" => one(self, Num::Opacity),
            "color" => ink(self, Ink::Text),
            "font-size" => one(self, Num::FontSize),
            "font-weight" => {
                self.weight = Some(weight(value)?);
                Some(())
            }
            "letter-spacing" => one(self, Num::Tracking),
            "line-height" => one(self, Num::LineHeight),
            "icon-size" => one(self, Num::IconSize),
            "icon-weight" => one(self, Num::IconWeight),
            "background-color" => ink(self, Ink::Background),
            "background" | "background-image" => self.background(value),
            "box-shadow" => self.shadow(value, room),
            "backdrop-filter" => self.glass(value, room),
            "transform" => self.transform(value, room),
            "transition" => self.transition(value, room),
            "animation" => self.animate(value, room),
            name if name.starts_with("--") => {
                Rc::make_mut(&mut self.vars).insert(name.into(), value.into());
                Some(())
            }
            name => {
                let known = WORD_NAMES.iter().find(|known| **known == name)?;
                self.words.retain(|(has, _)| has != known);
                self.words.push((known, value.trim_matches(['"', '\'']).into()));
                Some(())
            }
        }
    }

    // one to four sizes, going round from the top the way css does
    fn sides(&mut self, first: Num, value: &str, room: Room) -> Option<()> {
        let sizes: Vec<Option<f32>> = split_outside(value, ' ')
            .into_iter()
            .filter(|word| !word.is_empty())
            .map(|word| if word == "auto" { Some(None) } else { number(word, room).map(Some) })
            .collect::<Option<_>>()?;
        let round = match sizes[..] {
            [all] => [all; 4],
            [y, x] => [y, x, y, x],
            [top, x, bottom] => [top, x, bottom, x],
            [top, right, bottom, left] => [top, right, bottom, left],
            _ => return None,
        };
        self.nums[first as usize..first as usize + 4].copy_from_slice(&round);
        Some(())
    }

    fn border(&mut self, value: &str, room: Room) -> Option<()> {
        if value == "none" {
            self.nums[Num::Border as usize] = Some(0.0);
            return Some(());
        }
        for word in split_outside(value, ' ').into_iter().filter(|word| !word.is_empty() && *word != "solid") {
            match (number(word, room), color(word)) {
                (Some(width), _) => self.nums[Num::Border as usize] = Some(width),
                (None, Some(paint)) => self.inks[Ink::Border as usize] = Some(paint),
                _ => return None,
            }
        }
        Some(())
    }

    fn background(&mut self, value: &str) -> Option<()> {
        self.gradient = None;
        if let Some(paint) = color(value) {
            self.inks[Ink::Background as usize] = Some(paint);
            return Some(());
        }
        self.gradient = Some(gradient(value)?);
        self.inks[Ink::Background as usize] = None;
        Some(())
    }

    fn shadow(&mut self, value: &str, room: Room) -> Option<()> {
        if value == "none" {
            self.inks[Ink::Shadow as usize] = None;
            return Some(());
        }
        let mut sizes = Vec::new();
        for word in split_outside(value, ' ').into_iter().filter(|word| !word.is_empty()) {
            match number(word, room) {
                Some(size) => sizes.push(size),
                None => self.inks[Ink::Shadow as usize] = Some(color(word)?),
            }
        }
        // the sideways part is read so real css pastes in, but every shadow here falls straight down
        let [_, down, blur, ..] = sizes[..] else { return None };
        self.nums[Num::ShadowY as usize] = Some(down);
        self.nums[Num::ShadowBlur as usize] = Some(blur);
        Some(())
    }

    fn glass(&mut self, value: &str, room: Room) -> Option<()> {
        self.nums[Num::Blur as usize] = None;
        if value == "none" {
            return Some(());
        }
        for word in split_outside(value, ' ').into_iter().filter(|word| !word.is_empty()) {
            if let Some(inside) = call(word, "blur(") {
                self.nums[Num::Blur as usize] = Some(number(inside, room)?);
            } else {
                self.nums[Num::Saturate as usize] = Some(number(call(word, "saturate(")?, room)?);
            }
        }
        Some(())
    }

    fn transform(&mut self, value: &str, room: Room) -> Option<()> {
        for num in [Num::Scale, Num::X, Num::Y] {
            self.nums[num as usize] = None;
        }
        if value == "none" {
            return Some(());
        }
        for word in split_outside(value, ' ').into_iter().filter(|word| !word.is_empty()) {
            if let Some(inside) = call(word, "scale(") {
                self.nums[Num::Scale as usize] = Some(number(inside, room)?);
            } else if let Some(inside) = call(word, "translateX(") {
                self.nums[Num::X as usize] = Some(number(inside, room)?);
            } else if let Some(inside) = call(word, "translateY(") {
                self.nums[Num::Y as usize] = Some(number(inside, room)?);
            } else {
                let parts = split_outside(call(word, "translate(")?, ',');
                self.nums[Num::X as usize] = Some(number(parts.first()?, room)?);
                self.nums[Num::Y as usize] = parts.get(1).map_or(Some(0.0), |part| number(part, room));
            }
        }
        Some(())
    }

    fn transition(&mut self, value: &str, room: Room) -> Option<()> {
        self.transitions.clear();
        if value == "none" {
            return Some(());
        }
        for part in split_outside(value, ',') {
            let words: Vec<&str> = split_outside(part.trim(), ' ').into_iter().filter(|word| !word.is_empty()).collect();
            let is_time = |word: &str| curve(word).is_some() || number(word, room).is_some();
            let (names, rest) = match words.split_first() {
                Some((first, rest)) if !is_time(first) => (if *first == "all" { None } else { Some(names_of(first)?) }, rest),
                Some(_) => (None, &words[..]),
                None => return None,
            };
            self.transitions.push(Transition { names, timing: timing(rest, room)? });
        }
        Some(())
    }

    fn animate(&mut self, value: &str, room: Room) -> Option<()> {
        self.animation = None;
        if value == "none" {
            return Some(());
        }
        let (mut name, mut rounds, mut back_and_forth, mut times) = (None, Some(1.0), false, Vec::new());
        for word in split_outside(value, ' ').into_iter().filter(|word| !word.is_empty()) {
            match word {
                "infinite" => rounds = None,
                "alternate" => back_and_forth = true,
                "both" | "forwards" | "backwards" | "normal" => {}
                word if curve(word).is_some() || (word.ends_with('s') && number(word, room).is_some()) => times.push(word),
                word if word.parse::<f32>().is_ok() => rounds = word.parse().ok(),
                word => name = Some(word.into()),
            }
        }
        self.animation = Some(Animation { name: name?, timing: timing(&times, room)?, rounds, back_and_forth });
        Some(())
    }

    // which numbers and colours a set of declarations touched, for animations that only change a few
    pub(super) fn blend(&mut self, from: &Computed, to: &Computed, t: f32) {
        for num in 0..NUMS {
            if let (Some(a), Some(b)) = (from.nums[num], to.nums[num]) {
                self.nums[num] = Some(a + (b - a) * t);
            }
        }
        for ink in 0..INKS {
            if let (Some(a), Some(b)) = (from.inks[ink], to.inks[ink]) {
                self.inks[ink] = Some(a.lerp(b, t));
            }
        }
    }
}

// the numbers and colours one css name stands for, as bits
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Names {
    nums: u64,
    inks: u8,
}

impl Names {
    pub fn has_num(&self, num: usize) -> bool {
        self.nums & (1 << num) != 0
    }

    pub fn has_ink(&self, ink: usize) -> bool {
        self.inks & (1 << ink) != 0
    }
}

fn names_of(name: &str) -> Option<Names> {
    let mut found = Names::default();
    let nums: &[Num] = match name {
        "width" => &[Num::Width],
        "height" => &[Num::Height],
        "padding" => &[Num::PadTop, Num::PadRight, Num::PadBottom, Num::PadLeft],
        "margin" => &[Num::MarginTop, Num::MarginRight, Num::MarginBottom, Num::MarginLeft],
        "inset" => &[Num::Top, Num::Right, Num::Bottom, Num::Left],
        "top" => &[Num::Top],
        "right" => &[Num::Right],
        "bottom" => &[Num::Bottom],
        "left" => &[Num::Left],
        "gap" => &[Num::Gap],
        "border-radius" => &[Num::Radius],
        "border" | "border-color" | "border-width" => &[Num::Border],
        "opacity" => &[Num::Opacity],
        "font-size" => &[Num::FontSize],
        "icon-size" => &[Num::IconSize],
        "backdrop-filter" => &[Num::Blur, Num::Saturate],
        "transform" => &[Num::Scale, Num::X, Num::Y],
        "box-shadow" => &[Num::ShadowY, Num::ShadowBlur],
        "color" | "background" | "background-color" => &[],
        _ => return None,
    };
    for num in nums {
        found.nums |= 1 << *num as u8;
    }
    let ink = match name {
        "color" => Some(Ink::Text),
        "background" | "background-color" => Some(Ink::Background),
        "border" | "border-color" => Some(Ink::Border),
        "box-shadow" => Some(Ink::Shadow),
        _ => None,
    };
    found.inks = ink.map_or(0, |ink| 1 << ink as u8);
    Some(found)
}

fn weight(value: &str) -> Option<Weight> {
    Some(match value {
        "bold" => Weight::Bold,
        "normal" => Weight::SemiBold,
        // the app's font comes in two weights, so everything lands on the nearer one
        _ if value.parse::<u32>().ok()? < 650 => Weight::SemiBold,
        _ => Weight::Bold,
    })
}

// puts variables in place of their names, and gives up on ones that go round in circles
pub(super) fn expand(value: &str, vars: &HashMap<Rc<str>, Rc<str>>, depth: u8) -> Option<String> {
    let Some(start) = value.find("var(") else { return Some(value.to_string()) };
    if depth > 16 {
        return None;
    }
    let mut level = 0;
    let end = value[start + 3..].char_indices().find_map(|(at, c)| {
        level += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        (level == 0).then_some(start + 3 + at)
    })?;
    let inside = &value[start + 4..end];
    let (name, fallback) = match split_outside(inside, ',')[..] {
        [name] => (name.trim(), None),
        [name, ..] => (name.trim(), Some(inside[name.len() + 1..].trim())),
        [] => return None,
    };
    let found = vars.get(name).map(|value| &**value).or(fallback)?;
    let found = expand(found, vars, depth + 1)?;
    expand(&format!("{}{found}{}", &value[..start], &value[end + 1..]), vars, depth + 1)
}

fn is_known(name: &str) -> bool {
    let own = names_of(name).is_some() || WORD_NAMES.contains(&name);
    let more = [
        "min-width", "max-width", "min-height", "max-height", "padding-top", "padding-right", "padding-bottom", "padding-left", "margin-top",
        "margin-right", "margin-bottom", "margin-left", "font-weight", "letter-spacing", "line-height",
        "flex-grow", "background-image", "transition", "animation",
    ];
    own || more.contains(&name)
}

pub(super) fn every_num() -> impl Iterator<Item = (usize, Num)> {
    ALL_NUMS.into_iter().enumerate()
}

pub(super) fn every_ink() -> impl Iterator<Item = (usize, Ink)> {
    ALL_INKS.into_iter().enumerate()
}

impl Default for Transition {
    fn default() -> Self {
        Self { names: None, timing: Timing { seconds: 0.0, delay: 0.0, curve: Curve::Ease } }
    }
}
