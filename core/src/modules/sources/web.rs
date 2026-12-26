// songs from a module somebody added by link, a small service that answers search and stream

use super::{closest, song, song_name, text};
use crate::import::matcher::split_artists;
use crate::modules::{dash, is_http, Found, Module, Track, ASK_TIMEOUT};
use reqwest::Url;
use serde_json::Value;

const NO_ANSWER: &str = "it didn't answer";
const NOT_THERE: &str = "it doesn't have this song";
const CANT_PLAY: &str = "it has this song in a format the app can't play yet";

type Params = Vec<(String, String)>;

pub(super) async fn find(http: &reqwest::Client, module: &Module, track: &Track) -> Result<Found, String> {
    let params = module.params();
    let rows = search(http, module, track, &params).await?;
    let songs = rows.iter().enumerate().filter_map(|(at, row)| listed(at, row)).collect();
    let song = closest(track, songs).ok_or(NOT_THERE)?;
    let row = song.id.parse::<usize>().ok().and_then(|at| rows.get(at)).ok_or(NOT_THERE)?;
    let found = fetch(http, module, row, &params).await?;
    Ok(Found { seconds: song.duration, ..found })
}

// what a search row plays from, its own link when it brought one and otherwise what the module says about it
async fn fetch(http: &reqwest::Client, module: &Module, row: &Value, params: &Params) -> Result<Found, String> {
    if let Some(url) = row.get("streamURL").or_else(|| row.get("streamUrl")).and_then(Value::as_str) {
        return playable(http, module, row, url).await.ok_or_else(|| CANT_PLAY.into());
    }
    let id = row.get("id").and_then(text).ok_or(NOT_THERE)?;
    let answer = stream(http, module, &id, params).await?;
    if let Some(found) = answered(http, module, &answer).await {
        return Ok(found);
    }
    // a picked quality the app can't play, atmos for one, gives way to the module's own choice
    let usual: Params = module.settings.iter().map(|setting| (setting.key.clone(), setting.default.clone())).collect();
    if usual == *params {
        return Err(CANT_PLAY.into());
    }
    let answer = stream(http, module, &id, &usual).await?;
    answered(http, module, &answer).await.ok_or_else(|| CANT_PLAY.into())
}

async fn search(http: &reqwest::Client, module: &Module, track: &Track, params: &Params) -> Result<Vec<Value>, String> {
    let url = module.url("search", "search").ok_or(NO_ANSWER)?;
    let title = song_name(track);
    let artist = split_artists(&track.artist).into_iter().next().unwrap_or_default();
    let query = [("q", format!("{artist} {title}").trim().to_string()), ("title", title), ("artist", artist)];
    let mut found = ask(http.get(url).query(&query).query(params)).await?;
    let rows = ["tracks", "results"].iter().find_map(|key| found.get_mut(*key).filter(|rows| rows.is_array()).map(Value::take));
    match rows {
        Some(Value::Array(rows)) => Ok(rows),
        _ => Err(NOT_THERE.into()),
    }
}

async fn stream(http: &reqwest::Client, module: &Module, id: &str, params: &Params) -> Result<Value, String> {
    let mut url = module.url("stream", "stream").and_then(|url| Url::parse(&url).ok()).ok_or(NO_ANSWER)?;
    url.path_segments_mut().map_err(|_| NO_ANSWER)?.push(id);
    ask(http.get(url).query(params)).await
}

async fn ask(request: reqwest::RequestBuilder) -> Result<Value, String> {
    let answer = request.timeout(ASK_TIMEOUT).send().await.map_err(|_| NO_ANSWER)?;
    let status = answer.status();
    if !status.is_success() {
        return Err(format!("it answered with an error ({})", status.as_u16()));
    }
    answer.json().await.map_err(|_| "its answer made no sense".into())
}

// a search row in the shape the matcher compares, with its place in the answer as the id
fn listed(at: usize, row: &Value) -> Option<crate::youtube::models::SongItem> {
    let artists = row.get("artist").and_then(Value::as_str).map(split_artists).unwrap_or_default();
    // some services count in milliseconds
    let seconds = row.get("duration").and_then(Value::as_f64).filter(|length| *length > 0.0).map(|length| if length > 10_000.0 { length / 1000.0 } else { length });
    let album = row.get("album").and_then(Value::as_str).map(str::to_string);
    Some(song(at.to_string(), row.get("title")?.as_str()?.to_string(), artists, album, seconds.map(|length| length.round() as i64)))
}

async fn answered(http: &reqwest::Client, module: &Module, answer: &Value) -> Option<Found> {
    playable(http, module, answer, answer.get("url")?.as_str()?).await
}

async fn playable(http: &reqwest::Client, module: &Module, answer: &Value, url: &str) -> Option<Found> {
    if is_locked(answer) || !is_http(url) {
        return None;
    }
    let said = |key: &str| answer.get(key).and_then(Value::as_str).unwrap_or("").to_lowercase();
    let kind = format!("{} {} {}", said("manifest"), said("mediaType"), said("format"));
    let is = |words: [&str; 2]| words.iter().any(|word| kind.contains(word) || url.contains(&format!(".{word}")));
    if is(["hls", "m3u8"]) {
        return None;
    }
    let mut found = Found { url: url.into(), module: module.name.clone(), format: said(if answer.get("codec").is_some() { "codec" } else { "format" }), ..Found::default() };
    found.sample_rate = answer.get("sampleRate").and_then(Value::as_f64).map(|rate| if rate < 1000.0 { rate * 1000.0 } else { rate } as i64);
    if is(["dash", "mpd"]) {
        let mut pieces = dash::read(http, url).await?;
        // the first piece comes along now, so a song whose pieces are out of reach still goes to the next source
        found.start = dash::piece(http, &pieces.urls.remove(0)).await?;
        found.pieces = Some(pieces);
    }
    Some(found)
}

fn is_locked(answer: &Value) -> bool {
    match answer.get("encrypted") {
        Some(Value::Bool(locked)) => *locked,
        Some(Value::String(how)) => !matches!(how.as_str(), "" | "false" | "none"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_studio_take_wins_over_a_live_one_that_came_first() {
        let rows = [json!({"title": "Yellow (Live)", "artist": "Coldplay", "duration": 412}), json!({"title": "Yellow", "artist": "Coldplay", "duration": 267_000})];
        let track = Track { title: "Yellow".into(), artist: "Coldplay".into(), duration_secs: Some(267), ..Default::default() };
        let songs = rows.iter().enumerate().filter_map(|(at, row)| listed(at, row)).collect();
        assert_eq!(closest(&track, songs).map(|song| song.id).as_deref(), Some("1"));
    }

    #[test]
    fn only_a_song_without_a_lock_is_played() {
        assert!(is_locked(&json!({"encrypted": true})) && is_locked(&json!({"encrypted": "cenc"})));
        assert!(!is_locked(&json!({"encrypted": false})) && !is_locked(&json!({"encrypted": "none"})) && !is_locked(&json!({})));
    }
}
