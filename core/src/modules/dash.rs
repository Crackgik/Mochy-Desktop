// songs that come cut into many small pieces, a dash list says where each one is and in which order they go

use futures_util::StreamExt;
use reqwest::Url;
use roxmltree::{Document, Node};
use std::time::Duration;

const LIST_TIMEOUT: Duration = Duration::from_secs(10);
const PIECE_TIMEOUT: Duration = Duration::from_secs(25);
const TRIES: u32 = 3;
// a few pieces come at once, one by one the gaps between them add up on a slow line
const AT_ONCE: usize = 4;
const MOST_PIECES: u64 = 20_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Pieces {
    pub urls: Vec<String>,
    // a generous guess, the decoder wants to know where the end is before the last piece is here
    pub size: u64,
}

// reads the list at this link, none when it's locked, unreadable or in a sound format the app can't play
pub async fn read(http: &reqwest::Client, link: &str) -> Option<Pieces> {
    let answer = http.get(link).timeout(LIST_TIMEOUT).send().await.ok()?.error_for_status().ok()?;
    let base = answer.url().clone();
    parse(&answer.text().await.ok()?, &base)
}

pub async fn piece(http: &reqwest::Client, link: &str) -> Option<Vec<u8>> {
    for attempt in 1..=TRIES {
        if let Ok(answer) = http.get(link).timeout(PIECE_TIMEOUT).send().await.and_then(|r| r.error_for_status()) {
            if let Ok(bytes) = answer.bytes().await {
                return Some(bytes.to_vec());
            }
        }
        if attempt < TRIES {
            tokio::time::sleep(Duration::from_millis(300 * attempt as u64)).await;
        }
    }
    None
}

// hands the pieces over in order, and stops early when one can't be had or keep says it's enough
pub async fn fetch(http: reqwest::Client, links: Vec<String>, mut keep: impl FnMut(&[u8]) -> bool) -> bool {
    let ask = |link: String| {
        let http = http.clone();
        async move { piece(&http, &link).await }
    };
    let mut arriving = futures_util::stream::iter(links).map(ask).buffered(AT_ONCE);
    while let Some(bytes) = arriving.next().await {
        if !bytes.is_some_and(|bytes| keep(&bytes)) {
            return false;
        }
    }
    true
}

fn parse(text: &str, list: &Url) -> Option<Pieces> {
    let document = Document::parse(text).ok()?;
    let root = document.root_element();
    // a locked song would only decode to noise
    if root.descendants().any(|node| node.is_a("ContentProtection")) {
        return None;
    }
    let best = root.descendants().filter(|node| node.is_a("Representation") && is_playable(node))
        .max_by_key(|node| number(node, "bandwidth").unwrap_or(0))?;
    let length = root.attribute("mediaPresentationDuration").and_then(seconds)?;
    let base = base_of(&best, list)?;
    let urls = match inherited(&best, "SegmentTemplate") {
        Some(template) => from_template(&template, &best, &base, length)?,
        // no template means the whole song sits behind one link
        None => vec![base.to_string()],
    };
    let bits = number(&best, "bandwidth").unwrap_or(2_000_000);
    Some(Pieces { urls, size: (bits as f64 / 8.0 * length * 2.0) as u64 + 4 * 1024 * 1024 })
}

fn from_template(template: &Node, sound: &Node, base: &Url, length: f64) -> Option<Vec<String>> {
    let media = template.attribute("media")?;
    let first = number(template, "startNumber").unwrap_or(1);
    let link = |pattern: &str, number: u64, time: u64| base.join(&fill(pattern, sound, number, time)).ok().map(|url| url.to_string());
    let mut urls = Vec::new();
    if let Some(start) = template.attribute("initialization") {
        urls.push(link(start, 0, 0)?);
    }
    for (at, time) in starts(template, length)?.into_iter().enumerate() {
        urls.push(link(media, first + at as u64, time)?);
    }
    Some(urls)
}

// when each piece begins, some lists only name the pieces by that
fn starts(template: &Node, length: f64) -> Option<Vec<u64>> {
    let end = length * number(template, "timescale").unwrap_or(1) as f64;
    let mut all = Vec::new();
    let mut time = 0u64;
    let Some(timeline) = template.children().find(|node| node.is_a("SegmentTimeline")) else {
        let each = number(template, "duration").filter(|each| *each > 0)?;
        let count = (end / each as f64).ceil() as u64;
        return (count <= MOST_PIECES).then(|| (0..count).map(|at| at * each).collect());
    };
    for run in timeline.children().filter(|node| node.is_a("S")) {
        let each = number(&run, "d").filter(|each| *each > 0)?;
        time = number(&run, "t").unwrap_or(time);
        let more = match run.attribute("r").map(|r| r.parse::<i64>()) {
            Some(Ok(more)) if more >= 0 => more as u64,
            // a negative repeat runs until the song is over
            Some(_) => (((end - time as f64) / each as f64).ceil() as u64).saturating_sub(1),
            None => 0,
        };
        if all.len() as u64 + more >= MOST_PIECES {
            return None;
        }
        for _ in 0..=more {
            all.push(time);
            time = time.checked_add(each)?;
        }
    }
    (!all.is_empty()).then_some(all)
}

// puts the real values into a link pattern, where a number can ask for leading zeros
fn fill(pattern: &str, sound: &Node, number: u64, time: u64) -> String {
    let mut out = String::new();
    for (at, part) in pattern.split('$').enumerate() {
        if at % 2 == 0 {
            out.push_str(part);
            continue;
        }
        let (name, width) = part.split_once("%0").unwrap_or((part, ""));
        let width = width.trim_end_matches('d').parse::<usize>().unwrap_or(0).min(20);
        match name {
            "Number" => out.push_str(&format!("{number:0width$}")),
            "Time" => out.push_str(&format!("{time:0width$}")),
            "RepresentationID" => out.push_str(sound.attribute("id").unwrap_or("")),
            "Bandwidth" => out.push_str(sound.attribute("bandwidth").unwrap_or("")),
            // two in a row stand for a real dollar sign
            _ => out.push('$'),
        }
    }
    out
}

fn is_playable(sound: &Node) -> bool {
    let above = |name: &str| sound.ancestors().take(2).find_map(|node| node.attribute(name));
    if above("contentType").or(above("mimeType")).is_some_and(|kind| !kind.starts_with("audio")) {
        return false;
    }
    let codec = above("codecs").unwrap_or("").to_lowercase();
    ["flac", "mp4a", "alac", "opus"].iter().any(|known| codec.starts_with(known))
}

fn inherited<'a, 'input>(sound: &Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    sound.ancestors().find_map(|node| node.children().find(|child| child.is_a(name)))
}

// every level may add a bit to the link the pieces hang off
fn base_of(sound: &Node, list: &Url) -> Option<Url> {
    let mut levels: Vec<_> = sound.ancestors().filter_map(|node| node.children().find(|child| child.is_a("BaseURL"))?.text()).collect();
    levels.reverse();
    levels.iter().try_fold(list.clone(), |base, part| base.join(part.trim()).ok())
}

fn number(node: &Node, name: &str) -> Option<u64> {
    node.attribute(name)?.parse().ok()
}

// a length like PT4M26.773S in seconds
fn seconds(text: &str) -> Option<f64> {
    let mut total = 0.0;
    let mut digits = String::new();
    for c in text.strip_prefix("PT")?.chars() {
        let worth = match c {
            'H' => 3600.0,
            'M' => 60.0,
            'S' => 1.0,
            _ => {
                digits.push(c);
                continue;
            }
        };
        total += digits.parse::<f64>().ok()? * worth;
        digits.clear();
    }
    (total > 0.0 && total < 86_400.0).then_some(total)
}

// dash lists carry a namespace, and its version doesn't matter here
trait Called {
    fn is_a(&self, name: &str) -> bool;
}

impl Called for Node<'_, '_> {
    fn is_a(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(inside: &str) -> Option<Pieces> {
        let text = format!(r#"<MPD xmlns="urn:mpeg:dash:schema:mpd:2011" mediaPresentationDuration="PT1M10.5S"><Period><AdaptationSet contentType="audio">{inside}</AdaptationSet></Period></MPD>"#);
        parse(&text, &Url::parse("https://example.org/songs/list.mpd").unwrap())
    }

    #[test]
    fn a_timeline_names_every_piece_in_order() {
        let found = list(r#"<Representation id="low" codecs="mp4a.40.2" bandwidth="96000"/><Representation id="best" codecs="flac" bandwidth="800000"><SegmentTemplate timescale="10" initialization="0.mp4?k=a&amp;b=c" media="$Number$.mp4?k=a&amp;b=c" startNumber="1"><SegmentTimeline><S d="300" r="1"/><S d="105"/></SegmentTimeline></SegmentTemplate></Representation>"#).unwrap();
        assert_eq!(found.urls, ["0", "1", "2", "3"].map(|n| format!("https://example.org/songs/{n}.mp4?k=a&b=c")));
        assert!(found.size > 800_000 / 8 * 70);
    }

    #[test]
    fn a_plain_length_and_padded_numbers_work_too() {
        let found = list(r#"<BaseURL>cdn/</BaseURL><SegmentTemplate duration="30" media="$RepresentationID$-$Number%03d$-$Time$.m4s"/><Representation id="a" codecs="mp4a.40.2" bandwidth="96000"/>"#).unwrap();
        assert_eq!(found.urls, ["a-001-0", "a-002-30", "a-003-60"].map(|n| format!("https://example.org/songs/cdn/{n}.m4s")));
    }

    #[test]
    fn a_locked_or_unplayable_song_is_left_alone() {
        assert_eq!(list(r#"<ContentProtection/><Representation id="a" codecs="flac" bandwidth="1"><BaseURL>a.mp4</BaseURL></Representation>"#), None);
        assert_eq!(list(r#"<Representation id="a" codecs="ec-3" bandwidth="1"><BaseURL>a.mp4</BaseURL></Representation>"#), None);
        assert_eq!(list(r#"<SegmentTemplate media="$Number$"><SegmentTimeline><S d="1" r="99999999"/></SegmentTimeline></SegmentTemplate><Representation codecs="flac"/>"#), None);
        assert_eq!(list(r#"<Representation id="a" codecs="flac" bandwidth="1"><BaseURL>a.mp4</BaseURL></Representation>"#).unwrap().urls, ["https://example.org/songs/a.mp4"]);
    }
}
