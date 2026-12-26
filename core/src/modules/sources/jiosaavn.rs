// jiosaavn's catalog as plain aac up to 320 kbps, no account needed and strongest on indian music, ported from the phone's module

use super::{closest, query, song, text, value, ASK_TIMEOUT};
use crate::modules::{Found, Module, Track};
use crate::youtube::models::SongItem;
use base64::Engine;
use des::cipher::{BlockDecrypt, KeyInit};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;

pub(super) const ID: &str = "source.jiosaavn";

const API: &str = "https://www.jiosaavn.com/api.php";
const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";
// the fixed key jiosaavn's own apps hide their links with
const LINK_KEY: &[u8; 8] = b"38346591";

static RENDITION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)_(12|48|96|160|320)\.(mp4|m4a|aac|mp3)([?#]|$)").expect("the pattern is written right"));

struct Link {
    hidden: String,
    has_320: bool,
}

pub(super) async fn find(http: &reqwest::Client, module: &Module, track: &Track) -> Option<Found> {
    let (songs, links) = songs_in(&search(http, &query(track), 10).await?);
    let best = closest(track, songs)?;
    let link = links.get(&best.id)?;
    let given = open_link(&link.hidden)?;
    let most = if link.has_320 { 320 } else { 160 };
    let wanted = value(module, "quality").parse::<u32>().unwrap_or(320).min(most);
    let url = match at_bitrate(&given, wanted) {
        // a file their server doesn't have would fail in the middle of a queue, so it's asked for once first
        Some(url) if url != given && answers(http, &url).await => url,
        _ => given,
    };
    Some(Found { url, module: module.name.clone(), format: "aac".into(), seconds: best.duration, ..Found::default() })
}

pub(super) async fn check(http: &reqwest::Client) -> Result<String, String> {
    let answer = search(http, "test", 1).await.ok_or("JioSaavn isn't answering right now. Try again later.")?;
    let found = answer["results"].as_array().is_some_and(|songs| !songs.is_empty());
    if found { Ok("JioSaavn answers.".into()) } else { Err("JioSaavn answers, but it has nothing to play where you are.".into()) }
}

async fn search(http: &reqwest::Client, words: &str, count: u32) -> Option<Value> {
    let count = count.to_string();
    let query = [
        ("__call", "search.getResults"), ("_format", "json"), ("_marker", "0"), ("api_version", "4"), ("ctx", "android"), ("p", "1"), ("n", &count), ("q", words),
    ];
    // the cookie lets the uncensored versions show up next to the clean ones
    let ask = http.get(API).query(&query).header("User-Agent", AGENT).header("Cookie", "explicit_content=1").timeout(ASK_TIMEOUT);
    let body = ask.send().await.ok()?.error_for_status().ok()?.text().await.ok()?;
    serde_json::from_str(&body).ok()
}

async fn answers(http: &reqwest::Client, url: &str) -> bool {
    let ask = http.get(url).header("User-Agent", AGENT).header("Range", "bytes=0-1").timeout(ASK_TIMEOUT);
    ask.send().await.is_ok_and(|answer| answer.status().is_success())
}

fn songs_in(answer: &Value) -> (Vec<SongItem>, HashMap<String, Link>) {
    let mut links = HashMap::new();
    let songs = answer["results"].as_array().into_iter().flatten().filter_map(|entry| {
        let more = &entry["more_info"];
        let id = text(&entry["id"])?;
        let hidden = text(&more["encrypted_media_url"])?;
        let artists = more.pointer("/artistMap/primary_artists").and_then(Value::as_array).into_iter().flatten();
        let artists = artists.filter_map(|artist| text(&artist["name"])).map(|name| plain(&name)).collect();
        let seconds = text(&more["duration"]).and_then(|seconds| seconds.parse().ok());
        let found = song(id.clone(), plain(&text(&entry["title"])?), artists, text(&more["album"]).map(|name| plain(&name)), seconds);
        links.insert(id, Link { hidden, has_320: text(&more["320kbps"]).is_some_and(|has| has.eq_ignore_ascii_case("true")) });
        Some(found)
    });
    (songs.collect(), links)
}

// the stream's address the way jiosaavn's own apps read it
fn open_link(hidden: &str) -> Option<String> {
    let mut bytes = base64::engine::general_purpose::STANDARD.decode(hidden.trim()).ok()?;
    if bytes.is_empty() || bytes.len() % 8 != 0 {
        return None;
    }
    let cipher = des::Des::new(LINK_KEY.into());
    for block in bytes.chunks_exact_mut(8) {
        cipher.decrypt_block(block.into());
    }
    let padding = *bytes.last()? as usize;
    if !(1..=8).contains(&padding) {
        return None;
    }
    bytes.truncate(bytes.len() - padding);
    String::from_utf8(bytes).ok().map(|link| link.trim().to_string()).filter(|link| link.starts_with("http"))
}

// the link names one bitrate's file, and the others sit beside it under the same name
fn at_bitrate(given: &str, kbps: u32) -> Option<String> {
    RENDITION.is_match(given).then(|| RENDITION.replace(given, format!("_{kbps}.$2$3")).into_owned())
}

// titles come html escaped
fn plain(text: &str) -> String {
    let mut text = text.to_string();
    for (escaped, letter) in [("&quot;", "\""), ("&#039;", "'"), ("&apos;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")] {
        text = text.replace(escaped, letter);
    }
    text.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_opens_and_other_bitrates_sit_beside_it() {
        let hidden = "ID2ieOjCrwfgWvL5sXl4B1ImC5QfbsDyRofh8YQPTqjR2tIxTYXqGEQHgqnNfsetouo4rsD0s4RZKObWAyHrEhw7tS9a8Gtq";
        let link = open_link(hidden).unwrap();
        assert!(link.starts_with("https://") && link.ends_with("_96.mp4"), "{link}");
        assert!(at_bitrate(&link, 320).unwrap().ends_with("_320.mp4"));
        assert_eq!(at_bitrate("https://a.b/c_160.mp4?x=1", 96).unwrap(), "https://a.b/c_96.mp4?x=1");
        assert!(open_link("not a link").is_none() && open_link("").is_none());
    }

    #[test]
    fn a_search_turns_into_songs_the_matcher_can_compare() {
        let answer = serde_json::json!({ "results": [
            { "id": "a", "title": "Say &quot;Hi&quot; (Remix)", "more_info": { "album": "One", "duration": "262", "encrypted_media_url": "x", "320kbps": "true", "artistMap": { "primary_artists": [{ "name": "Someone" }] } } },
            { "id": "b", "title": "Say Hi", "more_info": { "album": "One", "duration": "262", "encrypted_media_url": "x", "320kbps": "false", "artistMap": { "primary_artists": [{ "name": "Someone" }] } } },
            { "id": "c", "title": "No stream", "more_info": {} },
        ] });
        let (songs, links) = songs_in(&answer);
        assert_eq!((songs.len(), songs[0].title.as_str()), (2, "Say \"Hi\" (Remix)"));
        let track = Track { title: "Say Hi".into(), artist: "Someone".into(), album: Some("One".into()), duration_secs: Some(262) };
        let best = closest(&track, songs).unwrap();
        assert_eq!(best.id, "b");
        assert!(!links["b"].has_320);
    }
}
