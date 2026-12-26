// reads a stylesheet into rules, and whatever it can't use becomes a friendly complaint with its line

use super::select::{parse_selectors, Selector};
use std::collections::BTreeMap;
use std::rc::Rc;

// nesting deeper than this is a runaway file, not a look
const MAX_RULES: usize = 4000;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Declaration {
    pub name: Rc<str>,
    pub value: Rc<str>,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub(super) struct Rule {
    pub selectors: Vec<Selector>,
    pub declarations: Vec<Declaration>,
    pub media: Option<Media>,
}

// the window sizes a group of rules is for
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Media {
    pub width: (Option<f32>, Option<f32>),
    pub height: (Option<f32>, Option<f32>),
}

impl Media {
    pub fn fits(&self, window: (f32, f32)) -> bool {
        let within = |(least, most): (Option<f32>, Option<f32>), size: f32| least.is_none_or(|v| size >= v) && most.is_none_or(|v| size <= v);
        within(self.width, window.0) && within(self.height, window.1)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Frame {
    // from 0 to 1 along the animation
    pub at: f32,
    pub declarations: Vec<Declaration>,
}

#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub(super) rules: Vec<Rule>,
    pub(super) keyframes: BTreeMap<Rc<str>, Vec<Frame>>,
    pub complaints: Vec<String>,
}

pub fn parse(source: &str) -> Sheet {
    let mut sheet = Sheet::default();
    let text = without_comments(source);
    let mut from = Cursor { text: &text, at: 0 };
    while sheet.rules.len() < MAX_RULES {
        from.skip_space();
        if from.done() {
            break;
        }
        block(&mut from, &mut sheet, None);
    }
    sheet
}

// one rule, one set of keyframes, or a media block with rules of its own
fn block(from: &mut Cursor<'_>, sheet: &mut Sheet, media: Option<Media>) {
    let line = from.line();
    let head = from.until('{').trim();
    let Some(body) = from.braces() else {
        sheet.complaints.push(format!("line {line}: \"{}\" has no closing brace", short(head)));
        from.at = from.text.len();
        return;
    };
    let body_line = line_of(from.text, body.0);
    let body = &from.text[body.0..body.1];
    if let Some(name) = head.strip_prefix("@keyframes") {
        let frames = keyframes(body, body_line, &mut sheet.complaints);
        sheet.keyframes.insert(name.trim().into(), frames);
    } else if let Some(query) = head.strip_prefix("@media") {
        let Some(media) = parse_media(query) else {
            sheet.complaints.push(format!("line {line}: only min and max width or height work in @media"));
            return;
        };
        let mut inner = Cursor { text: body, at: 0 };
        let before = sheet.complaints.len();
        loop {
            inner.skip_space();
            if inner.done() {
                break;
            }
            block(&mut inner, sheet, Some(media));
        }
        // lines inside the block were counted from its own start
        for complaint in &mut sheet.complaints[before..] {
            *complaint = shift_line(complaint, body_line - 1);
        }
    } else if head.starts_with('@') {
        sheet.complaints.push(format!("line {line}: {} isn't something a look can use", short(head)));
    } else {
        match parse_selectors(head) {
            Ok(selectors) => {
                let declarations = declarations(body, body_line, &mut sheet.complaints);
                sheet.rules.push(Rule { selectors, declarations, media });
            }
            Err(reason) => sheet.complaints.push(format!("line {line}: {reason}")),
        }
    }
}

fn declarations(body: &str, first_line: usize, complaints: &mut Vec<String>) -> Vec<Declaration> {
    let mut found = Vec::new();
    let mut at = 0;
    for piece in split_outside(body, ';') {
        let lead = piece.len() - piece.trim_start().len();
        let line = first_line + body[..at + lead].matches('\n').count();
        at += piece.len() + 1;
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        let Some((name, value)) = piece.split_once(':') else {
            complaints.push(format!("line {line}: \"{}\" is missing its colon", short(piece)));
            continue;
        };
        let name = name.trim();
        // custom names keep their case, like css does
        let name = if name.starts_with("--") { name.to_string() } else { name.to_ascii_lowercase() };
        let value = value.trim().trim_end_matches("!important").trim();
        found.push(Declaration { name: name.into(), value: value.into(), line });
    }
    found
}

fn keyframes(body: &str, first_line: usize, complaints: &mut Vec<String>) -> Vec<Frame> {
    let mut frames = Vec::new();
    let mut from = Cursor { text: body, at: 0 };
    loop {
        from.skip_space();
        if from.done() {
            break;
        }
        let head = from.until('{').trim();
        let Some((start, end)) = from.braces() else { break };
        let line = first_line + line_of(body, start) - 1;
        let declarations = declarations(&body[start..end], line, complaints);
        for stop in head.split(',').map(str::trim) {
            let at = match stop {
                "from" => Some(0.0),
                "to" => Some(1.0),
                _ => stop.strip_suffix('%').and_then(|n| n.trim().parse::<f32>().ok()).map(|n| n / 100.0),
            };
            match at {
                Some(at) => frames.push(Frame { at: at.clamp(0.0, 1.0), declarations: declarations.clone() }),
                None => complaints.push(format!("line {line}: \"{}\" isn't a step in an animation", short(stop))),
            }
        }
    }
    frames.sort_by(|a: &Frame, b: &Frame| a.at.total_cmp(&b.at));
    frames
}

fn parse_media(query: &str) -> Option<Media> {
    let mut media = Media::default();
    for part in query.split(" and ") {
        let (name, value) = part.trim().strip_prefix('(')?.strip_suffix(')')?.split_once(':')?;
        let size = value.trim().trim_end_matches("px").trim().parse::<f32>().ok()?;
        match name.trim() {
            "min-width" => media.width.0 = Some(size),
            "max-width" => media.width.1 = Some(size),
            "min-height" => media.height.0 = Some(size),
            "max-height" => media.height.1 = Some(size),
            _ => return None,
        }
    }
    Some(media)
}

// splits on a letter that isn't inside brackets or quotes
pub(super) fn split_outside(text: &str, on: char) -> Vec<&str> {
    let (mut parts, mut depth, mut quote, mut start) = (Vec::new(), 0i32, None, 0);
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, _) if c == on && depth <= 0 => {
                parts.push(&text[start..at]);
                start = at + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

// comments turn into spaces but keep their line breaks, so the line numbers stay right
fn without_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let end = rest[start + 2..].find("*/").map_or(rest.len(), |end| start + 2 + end + 2);
        out.extend(rest[start..end].chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn line_of(text: &str, at: usize) -> usize {
    text[..at].matches('\n').count() + 1
}

fn shift_line(complaint: &str, by: usize) -> String {
    let parts = complaint.strip_prefix("line ").and_then(|rest| rest.split_once(':'));
    match parts.and_then(|(line, rest)| Some((line.parse::<usize>().ok()?, rest))) {
        Some((line, rest)) => format!("line {}:{rest}", line + by),
        None => complaint.to_string(),
    }
}

fn short(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > 40 { format!("{}…", text.chars().take(40).collect::<String>()) } else { text }
}

struct Cursor<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Cursor<'a> {
    fn done(&self) -> bool {
        self.at >= self.text.len()
    }

    fn line(&self) -> usize {
        line_of(self.text, self.at)
    }

    fn skip_space(&mut self) {
        let rest = &self.text[self.at..];
        self.at += rest.len() - rest.trim_start_matches(|c: char| c.is_whitespace() || c == '}' || c == ';').len();
    }

    // everything up to a letter, which stays unread
    fn until(&mut self, stop: char) -> &'a str {
        let rest = &self.text[self.at..];
        let len = rest.find(stop).unwrap_or(rest.len());
        self.at += len;
        &rest[..len]
    }

    // where the text between the next pair of braces starts and ends
    fn braces(&mut self) -> Option<(usize, usize)> {
        let start = self.at + 1;
        let mut depth = 0;
        for (offset, c) in self.text[self.at..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                let end = self.at + offset;
                self.at = end + 1;
                return (end >= start).then_some((start, end));
            }
        }
        None
    }
}
