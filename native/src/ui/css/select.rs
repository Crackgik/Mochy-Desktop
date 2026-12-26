// which rules a part of the window gets, tags with classes, states and settings, and the parts they sit in

use std::collections::BTreeMap;
use std::rc::Rc;

// what a part is doing right now, as css names it after a colon
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct States(u16);

impl States {
    pub const NONE: States = States(0);
    pub const HOVER: States = States(1);
    pub const ACTIVE: States = States(1 << 1);
    pub const SELECTED: States = States(1 << 2);
    pub const FOCUS: States = States(1 << 3);
    pub const PLAYING: States = States(1 << 4);
    pub const OPEN: States = States(1 << 5);
    pub const EMPTY: States = States(1 << 6);
    pub const DISABLED: States = States(1 << 7);
    pub const LOADING: States = States(1 << 8);

    // these states when it's true, otherwise nothing
    pub fn when(self, on: bool) -> States {
        if on { self } else { States::NONE }
    }

    pub fn and(self, other: States) -> States {
        States(self.0 | other.0)
    }

    fn has(self, wanted: States) -> bool {
        self.0 & wanted.0 == wanted.0
    }

    fn named(name: &str) -> Option<States> {
        Some(match name {
            "hover" => States::HOVER,
            "active" => States::ACTIVE,
            "selected" | "checked" => States::SELECTED,
            "focus" => States::FOCUS,
            "playing" => States::PLAYING,
            "open" => States::OPEN,
            "empty" => States::EMPTY,
            "disabled" => States::DISABLED,
            "loading" => States::LOADING,
            _ => return None,
        })
    }
}

// one part and the parts around it, from the inside out
#[derive(Debug)]
pub(super) struct Node {
    pub tag: &'static str,
    pub class: &'static str,
    pub states: States,
    pub parent: Option<Rc<Node>>,
    // the same for any part that would get the same style
    pub key: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Simple {
    // none is the star
    tag: Option<Rc<str>>,
    classes: Vec<Rc<str>>,
    states: States,
    not: States,
    settings: Vec<(Rc<str>, Option<Rc<str>>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Selector {
    // from the outermost part to the one being styled, and whether each has to sit directly in the one before
    steps: Vec<(Simple, bool)>,
    pub weight: u32,
}

impl Selector {
    pub fn tags(&self) -> impl Iterator<Item = &str> {
        self.steps.iter().filter_map(|(simple, _)| simple.tag.as_deref())
    }

    pub fn matches(&self, node: &Node, settings: &BTreeMap<String, String>) -> bool {
        fits(&self.steps, node, settings)
    }
}

fn fits(steps: &[(Simple, bool)], node: &Node, settings: &BTreeMap<String, String>) -> bool {
    let Some(((last, direct), outer)) = steps.split_last() else { return true };
    if !last.fits(node, settings) {
        return false;
    }
    if outer.is_empty() {
        return true;
    }
    let mut above = node.parent.as_deref();
    while let Some(parent) = above {
        if fits(outer, parent, settings) {
            return true;
        }
        if *direct {
            return false;
        }
        above = parent.parent.as_deref();
    }
    false
}

impl Simple {
    fn fits(&self, node: &Node, settings: &BTreeMap<String, String>) -> bool {
        self.tag.as_deref().is_none_or(|tag| tag == node.tag)
            && self.classes.iter().all(|class| node.class.split(' ').any(|has| has == &**class))
            && node.states.has(self.states)
            && (self.not == States::NONE || !node.states.has(self.not))
            && self.settings.iter().all(|(key, wanted)| match (settings.get(&**key), wanted) {
                (Some(value), Some(wanted)) => value == &**wanted,
                (Some(value), None) => value != "false" && !value.is_empty(),
                (None, _) => false,
            })
    }

    fn weight(&self) -> u32 {
        let states = self.states.0.count_ones() + self.not.0.count_ones();
        (self.classes.len() as u32 + states + self.settings.len() as u32) * 100 + self.tag.is_some() as u32
    }
}

pub(super) fn parse_selectors(head: &str) -> Result<Vec<Selector>, String> {
    head.split(',').map(|one| parse_selector(one.trim())).collect()
}

fn parse_selector(text: &str) -> Result<Selector, String> {
    if text.is_empty() {
        return Err("a rule is missing the part it's for".into());
    }
    let mut steps = Vec::new();
    let mut direct = false;
    for word in text.replace('>', " > ").split_whitespace() {
        if word == ">" {
            direct = true;
            continue;
        }
        steps.push((parse_simple(word)?, std::mem::take(&mut direct)));
    }
    let weight = steps.iter().map(|(simple, _)| simple.weight()).sum();
    Ok(Selector { steps, weight })
}

fn parse_simple(word: &str) -> Result<Simple, String> {
    let mut simple = Simple::default();
    let mut rest = word;
    let tag_len = rest.find(['.', ':', '[']).unwrap_or(rest.len());
    match &rest[..tag_len] {
        "" | "*" => {}
        tag => simple.tag = Some(tag.into()),
    }
    rest = &rest[tag_len..];
    while let Some(kind) = rest.chars().next() {
        let body = &rest[1..];
        if kind == '[' {
            let (inside, after) = body.split_once(']').ok_or_else(|| format!("\"{word}\" is missing its closing bracket"))?;
            let (key, value) = match inside.split_once('=') {
                Some((key, value)) => (key, Some(value.trim().trim_matches(['"', '\'']).into())),
                None => (inside, None),
            };
            simple.settings.push((key.trim().into(), value));
            rest = after;
            continue;
        }
        if let Some(inside) = body.strip_prefix("not(").filter(|_| kind == ':') {
            let (state, after) = inside.split_once(')').ok_or_else(|| format!("\"{word}\" is missing its closing bracket"))?;
            let state = States::named(state.trim().trim_start_matches(':')).ok_or_else(|| format!("nothing here can be \"{state}\""))?;
            simple.not = simple.not.and(state);
            rest = after;
            continue;
        }
        let len = body.find(['.', ':', '[']).unwrap_or(body.len());
        let name = &body[..len];
        match kind {
            '.' if !name.is_empty() => simple.classes.push(name.into()),
            // the root is the whole app, which is how most stylesheets start
            ':' if name == "root" => simple.tag = Some("app".into()),
            ':' => simple.states = simple.states.and(States::named(name).ok_or_else(|| format!("nothing here can be \":{name}\""))?),
            _ => return Err(format!("\"{word}\" isn't a part of the window")),
        }
        rest = &body[len..];
    }
    Ok(simple)
}
