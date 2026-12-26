// the stylesheets that decide how the window looks, a small css that knows the app's own parts instead of html

mod parse;
mod select;
mod style;
#[cfg(test)]
mod tests;
mod value;

pub use parse::{parse, Sheet};
pub use select::States;
pub use style::{Computed, Ink, Num};
pub use value::{color, Gradient};

use super::{sub, Curve, El, Id, Ui};
use crate::gfx::{Color, Rect, TextStyle, Weight};
use select::{Node, Selector};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use style::Animation;
use value::Room;

// every part a look can style, so the compiler can point out a name that matches nothing
pub const PARTS: &[&str] = &[
    "app", "main", "content", "top-fade", "back",
    "rail", "rail-corner", "rail-mark", "rail-toggle", "rail-nav", "rail-item", "rail-name", "rail-line", "rail-list", "rail-cover", "rail-profile",
    "bar", "bar-group", "bar-song", "bar-cover", "bar-words", "bar-title", "bar-artist", "bar-button", "bar-dot", "bar-line", "bar-seek", "bar-fill", "bar-time",
    "hero", "hero-shade", "hero-words", "hero-title", "hero-text", "hero-label", "hero-button", "hero-dots", "hero-dot",
    "page-title", "page-text", "chips", "chip", "button", "tile", "tile-title", "tile-text", "field",
    "shelf", "shelf-head", "shelf-title", "shelf-text", "card", "card-cover", "card-title", "card-text", "card-play", "wide-card", "tall-card",
    "track", "track-cover", "track-title", "track-text", "track-number", "track-head", "collection", "collection-cover", "collection-title", "collection-text",
    "pane", "pane-tab", "toast",
];

// a variable's text as a colour or a size, for the few places that read the look without a part of their own
pub fn shade_of(text: &str) -> Option<Color> {
    value::color(text)
}

pub fn number_of(text: &str) -> Option<f32> {
    value::number(text, Room { window: (0.0, 0.0) })
}

const MAX_CACHED: usize = 4096;

#[derive(Default)]
pub struct Css {
    // the app's own sheet first and the look that's on after it, later ones win
    sheets: Vec<Sheet>,
    settings: BTreeMap<String, String>,
    // variables the app fills in itself, like the colour of the song's cover
    vars: BTreeMap<Rc<str>, Rc<str>>,
    window: (f32, f32),
    // false stops every transition and animation at its end
    pub still: bool,
    // no glass anywhere, for people who turned blur off, and what was glass turns solid
    flat: bool,
    cache: HashMap<u64, Rc<Computed>>,
    // goes up with every change, so whoever copied values out knows to copy them again
    pub version: u64,
}

// a part's finished style, which also remembers where it sits so the parts inside it can be looked up
#[derive(Clone)]
pub struct Style {
    look: Rc<Computed>,
    node: Rc<Node>,
    // only set while something is on its way, so a resting part costs no copy
    moving: Option<Box<Computed>>,
}

impl Css {
    pub fn load(&mut self, sheets: Vec<Sheet>, settings: BTreeMap<String, String>) {
        self.sheets = sheets;
        self.settings = settings;
        self.refresh();
    }

    pub fn set_var(&mut self, name: &str, value: &str) {
        if self.vars.get(name).is_some_and(|has| &**has == value) {
            return;
        }
        self.vars.insert(name.into(), value.into());
        self.refresh();
    }

    pub fn set_window(&mut self, window: (f32, f32)) {
        if self.window != window {
            self.window = window;
            self.refresh();
        }
    }

    pub fn window(&self) -> (f32, f32) {
        self.window
    }

    pub fn set_flat(&mut self, flat: bool) {
        if self.flat != flat {
            self.flat = flat;
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        self.cache.clear();
        self.version += 1;
    }

    fn compute(&mut self, node: &Rc<Node>) -> Rc<Computed> {
        if let Some(found) = self.cache.get(&node.key) {
            return found.clone();
        }
        let mut own = match &node.parent {
            Some(parent) => Computed::child_of(&self.compute(parent)),
            None => self.root(),
        };
        let room = Room { window: self.window };
        for rule in self.fitting(node) {
            for declaration in &rule.declarations {
                // the compiler already showed these mistakes to whoever wrote the look
                let _ = own.apply(declaration, room);
            }
        }
        if self.flat && own.nums[Num::Blur as usize].take().is_some() {
            if let Some(fill) = &mut own.inks[Ink::Background as usize] {
                fill.a = fill.a.max(0.97);
            }
        }
        if self.cache.len() >= MAX_CACHED {
            self.cache.clear();
        }
        let own = Rc::new(own);
        self.cache.insert(node.key, own.clone());
        own
    }

    fn root(&self) -> Computed {
        let mut vars: HashMap<Rc<str>, Rc<str>> = self.settings.iter().map(|(key, value)| (format!("--{key}").into(), value.as_str().into())).collect();
        vars.extend(self.vars.iter().map(|(name, value)| (name.clone(), value.clone())));
        Computed { vars: Rc::new(vars), ..Computed::default() }
    }

    // the rules for a part in the order they apply, the more exact ones last and between equals the look after the app's own sheet
    fn fitting(&self, node: &Node) -> Vec<&parse::Rule> {
        let mut found: Vec<(usize, u32, &parse::Rule)> = Vec::new();
        for (layer, sheet) in self.sheets.iter().enumerate() {
            for rule in sheet.rules.iter().filter(|rule| rule.media.is_none_or(|media| media.fits(self.window))) {
                let weight = rule.selectors.iter().filter(|s| s.matches(node, &self.settings)).map(|s: &Selector| s.weight).max();
                if let Some(weight) = weight {
                    found.push((layer, weight, rule));
                }
            }
        }
        // a stable sort, so equal rules keep the order they were written in
        found.sort_by_key(|(layer, weight, _)| (*weight, *layer));
        found.into_iter().map(|(_, _, rule)| rule).collect()
    }

    fn keyframes(&self, name: &str) -> Option<&Vec<parse::Frame>> {
        self.sheets.iter().rev().find_map(|sheet| sheet.keyframes.get(name))
    }

    // the part's look at this moment of its animation, and whether it still has some way to go
    fn animated(&self, base: &Computed, animation: &Animation, age: f32) -> Option<(Computed, bool)> {
        let frames = self.keyframes(&animation.name)?;
        let age = age - animation.timing.delay;
        let length = animation.timing.seconds.max(0.001);
        let turns = (age / length).max(0.0);
        let done = animation.rounds.is_some_and(|rounds| turns >= rounds);
        let turns = animation.rounds.map_or(turns, |rounds| turns.min(rounds));
        let mut along = if done && turns.fract() == 0.0 { 1.0 } else { turns.fract() };
        let odd = if done { (turns.ceil() as i64 - 1) % 2 == 1 } else { turns as i64 % 2 == 1 };
        if animation.back_and_forth && odd {
            along = 1.0 - along;
        }
        let room = Room { window: self.window };
        let after = frames.iter().position(|frame| frame.at >= along).unwrap_or(frames.len().checked_sub(1)?);
        let before = after.saturating_sub(1);
        let pose = |frame: &parse::Frame| {
            let mut look = base.clone();
            for declaration in &frame.declarations {
                let _ = look.apply(declaration, room);
            }
            // moves count from resting, so a frame can name only what it changes
            for num in [Num::X, Num::Y] {
                look.nums[num as usize].get_or_insert(0.0);
            }
            for num in [Num::Scale, Num::Opacity] {
                look.nums[num as usize].get_or_insert(1.0);
            }
            look
        };
        let (from, to) = (&frames[before], &frames[after]);
        let span = to.at - from.at;
        let t = if span > 0.0 { animation.timing.curve.at((along - from.at) / span) } else { 1.0 };
        let (from, to) = (pose(from), pose(to));
        let mut look = to.clone();
        look.blend(&from, &to, t);
        Some((look, !done))
    }
}

impl Ui {
    // the style of a part inside another one, and with an id it also follows the pointer and moves the way the look asks
    pub fn style(&mut self, inside: Option<&Style>, tag: &'static str, me: Option<Id>, states: States) -> Style {
        self.styled(inside, tag, "", me, states)
    }

    // the style of the whole app, which every part below sits in, set once at the start of a frame
    pub fn dress(&mut self, class: &'static str, states: States) -> Style {
        let app = self.styled(None, "app", class, None, states);
        self.app = Some(app.clone());
        app
    }

    pub fn part(&mut self, tag: &'static str, me: Option<Id>, states: States) -> Style {
        let app = self.app.clone();
        self.styled(app.as_ref(), tag, "", me, states)
    }

    pub fn part_as(&mut self, tag: &'static str, class: &'static str, me: Option<Id>, states: States) -> Style {
        let app = self.app.clone();
        self.styled(app.as_ref(), tag, class, me, states)
    }

    pub fn styled(&mut self, inside: Option<&Style>, tag: &'static str, class: &'static str, me: Option<Id>, states: States) -> Style {
        let mut states = states;
        if let Some(me) = me {
            states = states.and(States::HOVER.when(self.under_pointer(me))).and(States::ACTIVE.when(self.pressed(me)));
        }
        let parent = inside.map(|style| style.node.clone());
        let key = node_key(tag, class, states, parent.as_deref());
        let node = Rc::new(Node { tag, class, states, parent, key });
        let look = self.css.compute(&node);
        let moving = me.filter(|_| !self.css.still).and_then(|me| self.on_the_way(&look, me));
        Style { look, node, moving }
    }

    // where a part with transitions or an animation is right now, none when it's at rest
    fn on_the_way(&mut self, look: &Rc<Computed>, me: Id) -> Option<Box<Computed>> {
        if look.transitions.is_empty() && look.animation.is_none() {
            return None;
        }
        let mut now = Box::new((**look).clone());
        for transition in &look.transitions {
            let (seconds, curve) = (transition.timing.seconds, transition.timing.curve);
            let wants = |num| transition.names.is_none_or(|names| names.has_num(num));
            for (at, num) in style::every_num().filter(|(at, _)| wants(*at)) {
                // a move or a fade that isn't written down yet still starts from resting
                let target = look.nums[at].or(match num {
                    Num::Scale | Num::Opacity => Some(1.0),
                    Num::X | Num::Y => Some(0.0),
                    _ => None,
                });
                if let Some(target) = target {
                    now.nums[at] = Some(self.anim(sub(me, 0x100 + at as u64), target, seconds, curve));
                }
            }
            for (at, _) in style::every_ink().filter(|(at, _)| transition.names.is_none_or(|names| names.has_ink(*at))) {
                if look.gradient.is_none() || at != Ink::Background as usize {
                    now.inks[at] = self.fading_ink(look.inks[at], sub(me, 0x140 + at as u64), seconds, curve);
                }
            }
        }
        if let Some(animation) = &look.animation {
            let time = self.time();
            let started = *self.memory::<Option<f32>>(sub(me, 0x150)).get_or_insert(time);
            if let Some((posed, more)) = self.css.animated(&now, animation, time - started) {
                *now = posed;
                if more {
                    self.keep_moving();
                }
            }
        }
        Some(now)
    }

    // a missing colour fades as if it were clear, so a hover fill comes in without going through black
    fn fading_ink(&mut self, target: Option<Color>, me: Id, seconds: f32, curve: Curve) -> Option<Color> {
        let last = self.memory::<Option<Color>>(me);
        let solid = target.or(*last)?;
        *last = Some(solid);
        let alpha = target.map_or(0.0, |ink| ink.a);
        let mut channel = |part: u64, value: f32| self.anim(sub(me, part), value, seconds, curve);
        Some(Color::rgba(channel(1, solid.r), channel(2, solid.g), channel(3, solid.b), channel(4, alpha)))
    }
}

fn node_key(tag: &str, class: &str, states: States, parent: Option<&Node>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    (tag, class, states, parent.map(|parent| parent.key)).hash(&mut hasher);
    hasher.finish()
}

impl Style {
    fn now(&self) -> &Computed {
        self.moving.as_deref().unwrap_or(&self.look)
    }

    pub fn num(&self, num: Num, otherwise: f32) -> f32 {
        self.now().num(num).unwrap_or(otherwise)
    }

    pub fn maybe(&self, num: Num) -> Option<f32> {
        self.now().num(num)
    }

    pub fn ink(&self, ink: Ink) -> Option<Color> {
        self.now().ink(ink)
    }

    // leaves one colour out, for a part that paints its own there
    pub fn clear(&mut self, ink: Ink) {
        let mut now = self.now().clone();
        now.inks[ink as usize] = None;
        self.moving = Some(Box::new(now));
    }

    pub fn clear_glass(&mut self) {
        let mut now = self.now().clone();
        now.nums[Num::Blur as usize] = None;
        self.moving = Some(Box::new(now));
    }

    // the colour writing and icons take here
    pub fn color(&self) -> Color {
        self.ink(Ink::Text).unwrap_or(Color::WHITE)
    }

    // its gradient, in the page's own colour when the look asks for that
    pub fn gradient(&self, page: Color) -> Option<Gradient> {
        self.look.gradient.as_ref().map(|gradient| if self.is("tint", "page") { gradient.tinted(page) } else { gradient.clone() })
    }

    // a word like the layout a part picks, empty when the look doesn't say
    pub fn word(&self, name: &str) -> &str {
        self.look.word(name)
    }

    pub fn is(&self, name: &str, word: &str) -> bool {
        self.look.word(name) == word
    }

    pub fn var(&self, name: &str) -> Option<&str> {
        self.look.var(name)
    }

    pub fn hidden(&self) -> bool {
        self.is("display", "none")
    }

    // where a part with sides or a size of its own goes in the room it has
    pub fn place(&self, room: Rect) -> Rect {
        let side = |num| self.maybe(num);
        let (top, right, bottom, left) = (side(Num::Top), side(Num::Right), side(Num::Bottom), side(Num::Left));
        let along = |start: Option<f32>, end: Option<f32>, size: Option<f32>, from: f32, space: f32| match (start, end, size) {
            (Some(start), _, Some(size)) => (from + start, size),
            (None, Some(end), Some(size)) => (from + space - end - size, size),
            (None, None, Some(size)) => (from + (space - size) * 0.5, size),
            (start, end, None) => (from + start.unwrap_or(0.0), (space - start.unwrap_or(0.0) - end.unwrap_or(0.0)).max(0.0)),
        };
        let (x, w) = along(left, right, side(Num::Width), room.x, room.w);
        let (y, h) = along(top, bottom, side(Num::Height), room.y, room.h);
        Rect::new(x, y, w, h)
    }

    pub fn sides(&self, first: Num) -> [f32; 4] {
        [0, 1, 2, 3].map(|side| self.now().nums[first as usize + side].unwrap_or(0.0))
    }

    // one of the app's icons in the size, the colour and the weight the look gives it
    pub fn icon<'a>(&self, name: &'static str, size: f32) -> El<'a> {
        super::layout::weighted_icon(name, self.num(Num::IconSize, size), self.color(), self.num(Num::IconWeight, 0.0))
    }

    pub fn text(&self) -> TextStyle {
        let now = self.now();
        let size = self.num(Num::FontSize, 13.0);
        let mut style = TextStyle::new(size, now.weight.unwrap_or(Weight::SemiBold), self.color());
        if let Some(tracking) = now.num(Num::Tracking) {
            style = style.tracking(tracking);
        }
        if let Some(line) = now.num(Num::LineHeight) {
            style = style.line_height(line);
        }
        style
    }
}

impl El<'_> {
    // only what lifts a picture off the page, for ones whose size and corners the page decides
    pub fn raised(mut self, style: &Style) -> Self {
        let now = style.now();
        if let Some(color) = now.ink(Ink::Shadow) {
            self = self.shadow(now.num(Num::ShadowY).unwrap_or(0.0), now.num(Num::ShadowBlur).unwrap_or(0.0), color);
        }
        if let (Some(width), Some(color)) = (now.num(Num::Border).filter(|width| *width > 0.0), now.ink(Ink::Border)) {
            self = self.stroke(width, color);
        }
        if let Some(scale) = now.num(Num::Scale) {
            self = self.scale(scale);
        }
        self
    }

    // lays a part's style on a box, touching only what the look says something about
    pub fn styled(mut self, style: &Style) -> Self {
        let now = style.now();
        let get = |num| now.num(num);
        for (num, set) in [
            (Num::Width, El::w as fn(Self, f32) -> Self),
            (Num::WidthPart, El::w_pct),
            (Num::Height, El::h),
            (Num::MinWidth, El::min_w),
            (Num::MaxWidth, El::max_w),
            (Num::MinHeight, El::min_h),
            (Num::MaxHeight, El::max_h),
            (Num::Gap, El::gap),
            (Num::Grow, El::grow),
            (Num::Radius, El::radius),
            (Num::Opacity, El::opacity),
            (Num::Scale, El::scale),
        ] {
            if let Some(value) = get(num) {
                self = set(self, value);
            }
        }
        self = match style.word("flex-direction") {
            "row" => self.flex_row(),
            "column" => self.flex_col(),
            _ => self,
        };
        self = match style.word("align-items") {
            "start" | "flex-start" => self.align_start(),
            "center" => self.align_center(),
            "end" | "flex-end" => self.align_end(),
            _ => self,
        };
        self = match style.word("justify-content") {
            "center" => self.justify_center(),
            "end" | "flex-end" => self.justify_end(),
            "space-between" => self.justify_between(),
            _ => self,
        };
        let sides = |first: [Num; 4]| {
            let sides = first.map(get);
            sides.iter().any(Option::is_some).then(|| sides.map(|side| side.unwrap_or(0.0)))
        };
        if let Some([top, right, bottom, left]) = sides([Num::PadTop, Num::PadRight, Num::PadBottom, Num::PadLeft]) {
            self = self.pad(top, right, bottom, left);
        }
        if let Some([top, right, bottom, left]) = sides([Num::MarginTop, Num::MarginRight, Num::MarginBottom, Num::MarginLeft]) {
            self = self.margin(top, right, bottom, left);
        }
        if let Some(fill) = now.ink(Ink::Background) {
            self = self.bg(fill);
        }
        if let Some(gradient) = &now.gradient {
            self = self.gradient(gradient.clone());
        }
        if let (Some(width), Some(color)) = (get(Num::Border).filter(|width| *width > 0.0), now.ink(Ink::Border)) {
            self = self.stroke(width, color);
        }
        if let Some(blur) = get(Num::Blur).filter(|blur| *blur > 0.0) {
            self = self.glass(blur, get(Num::Saturate).unwrap_or(1.0));
        }
        if let Some(color) = now.ink(Ink::Shadow) {
            self = self.shadow(get(Num::ShadowY).unwrap_or(0.0), get(Num::ShadowBlur).unwrap_or(0.0), color);
        }
        if get(Num::X).is_some() || get(Num::Y).is_some() {
            self = self.offset(get(Num::X).unwrap_or(0.0), get(Num::Y).unwrap_or(0.0));
        }
        self
    }
}

// everything that's wrong with a stylesheet, with its line, for whoever is writing it
pub fn check(source: &str, settings: &BTreeMap<String, String>, base: &str) -> Vec<String> {
    let sheet = parse(source);
    let mut complaints = sheet.complaints.clone();
    for rule in &sheet.rules {
        for tag in rule.selectors.iter().flat_map(Selector::tags).filter(|tag| !PARTS.contains(tag)) {
            let line = rule.declarations.first().map_or(0, |declaration| declaration.line);
            complaints.push(format!("line {line}: there's no part called \"{tag}\""));
        }
    }
    let mut css = Css { window: (1440.0, 900.0), ..Css::default() };
    css.load(vec![parse(base), sheet.clone()], settings.clone());
    let root = Rc::new(Node { tag: "app", class: "", states: States::NONE, parent: None, key: 1 });
    let app = css.compute(&root);
    let room = Room { window: css.window };
    let frames = sheet.keyframes.values().flatten().flat_map(|frame| &frame.declarations);
    for declaration in sheet.rules.iter().flat_map(|rule| &rule.declarations).chain(frames) {
        if let Err(reason) = Computed::child_of(&app).apply(declaration, room) {
            complaints.push(format!("line {}: {reason}", declaration.line));
        }
    }
    complaints.sort_by_key(|complaint| complaint.trim_start_matches("line ").split(':').next().and_then(|line| line.parse::<usize>().ok()).unwrap_or(0));
    complaints.dedup();
    complaints
}
