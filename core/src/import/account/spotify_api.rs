// spotify's public web api, the second way in for when the web player's own questions can't be asked

use super::credentials::Credentials;
use super::http::{count, headers, items, names, text, Http};
use super::{Listed, Trouble};
use crate::import::Track;
use reqwest::header::HeaderMap;
use serde_json::Value;
use std::time::Duration;

const API: &str = "https://api.spotify.com/v1";
const SPOTIFY: &str = "Spotify";
pub(super) const LIKED: &str = "spotify:liked";
const MOST_PAGES: usize = 400;
// the web player's questions usually show up well before this
const PLAYER_FIRST: Duration = Duration::from_secs(12);

pub(super) struct Api {
    http: Http,
    headers: HeaderMap,
}

// tries the tokens that were seen, an account without a name behind it isn't one
pub(super) async fn connect(http: &Http, credentials: &mut Credentials) -> Result<Option<(Api, Option<String>)>, Trouble> {
    let Some(newest) = credentials.tokens().into_iter().next() else { return Ok(None) };
    let age = credentials.age_of(&newest);
    if age < PLAYER_FIRST {
        return Err(Trouble::Later((PLAYER_FIRST - age).clamp(Duration::from_secs(2), Duration::from_secs(5))));
    }
    for token in credentials.untried_tokens() {
        let api = Api::new(&token);
        let answer = http.get(&format!("{API}/me"), &api.headers, SPOTIFY).await?;
        match answer.status {
            200 => match answer.json().as_ref().and_then(account_name) {
                Some(name) => return Ok(Some((api, Some(name)))),
                None => credentials.is_stranger(&token),
            },
            429 => return Err(Trouble::Later(answer.pause(5))),
            _ => credentials.tried(token),
        }
    }
    Ok(None)
}

fn account_name(me: &Value) -> Option<String> {
    let id = text(me, "/id")?;
    Some(text(me, "/display_name").unwrap_or(id).to_string())
}

impl Api {
    pub fn new(token: &str) -> Self {
        Self { http: Http::new(), headers: headers([("authorization", format!("Bearer {token}").as_str()), ("accept", "application/json")]) }
    }

    pub async fn account_name(&self) -> Option<String> {
        let answer = self.http.get(&format!("{API}/me"), &self.headers, SPOTIFY).await.ok()?;
        answer.json().as_ref().and_then(account_name)
    }

    pub async fn playlists(&self) -> Result<Vec<Listed>, Trouble> {
        let liked = self.http.read(&format!("{API}/me/tracks?limit=1"), &self.headers, SPOTIFY).await;
        if let Err(Trouble::SignedOut(message)) = liked {
            return Err(Trouble::SignedOut(message));
        }
        let mut found = vec![liked_songs(liked.ok().flatten().and_then(|page| count(&page, "/total")))];
        let mut next = Some(format!("{API}/me/playlists?limit=50"));
        for _ in 0..MOST_PAGES {
            let Some(url) = next.take() else { break };
            let Some(page) = self.http.read(&url, &self.headers, SPOTIFY).await? else { break };
            found.extend(items(&page, "/items").iter().filter_map(playlist));
            next = next_page(&page);
        }
        Ok(found)
    }

    pub async fn tracks(&self, list: &Listed) -> Result<Vec<Track>, Trouble> {
        if list.is_liked {
            return self.all_tracks(format!("{API}/me/tracks?limit=50")).await.map(Option::unwrap_or_default);
        }
        let at = |part: &str| format!("{API}/playlists/{}/{part}?limit=100", list.id);
        // the list of songs moved to a new address, and which one works depends on the account
        match self.all_tracks(at("tracks")).await {
            Ok(Some(tracks)) => Ok(tracks),
            Err(Trouble::SignedOut(message)) => Err(Trouble::SignedOut(message)),
            _ => self.all_tracks(at("items")).await.map(Option::unwrap_or_default),
        }
    }

    // none when the list itself isn't there
    async fn all_tracks(&self, first: String) -> Result<Option<Vec<Track>>, Trouble> {
        let mut tracks = Vec::new();
        let mut next = Some(first);
        for page_number in 0..MOST_PAGES {
            let Some(url) = next.take() else { break };
            let Some(page) = self.http.read(&url, &self.headers, SPOTIFY).await? else {
                if page_number == 0 {
                    return Ok(None);
                }
                break;
            };
            tracks.extend(items(&page, "/items").iter().filter_map(track));
            next = next_page(&page);
        }
        Ok(Some(tracks))
    }
}

pub(super) fn liked_songs(songs: Option<usize>) -> Listed {
    Listed { id: LIKED.into(), name: "Liked Songs".into(), songs, is_liked: true, ..Listed::default() }
}

// only follows a next page that is still spotify's own
fn next_page(page: &Value) -> Option<String> {
    text(page, "/next").filter(|url| url.starts_with(&format!("{API}/"))).map(str::to_string)
}

fn playlist(entry: &Value) -> Option<Listed> {
    Some(Listed {
        id: text(entry, "/id")?.to_string(),
        name: text(entry, "/name").unwrap_or("Untitled playlist").to_string(),
        songs: count(entry, "/tracks/total").or_else(|| count(entry, "/items/total")),
        owner: text(entry, "/owner/display_name").map(str::to_string),
        cover: largest_image(items(entry, "/images")),
        is_liked: false,
    })
}

fn track(entry: &Value) -> Option<Track> {
    let track = entry.get("track").filter(|t| t.is_object()).or_else(|| entry.get("item"))?;
    // podcast episodes can sit in a playlist too, and they aren't music
    if text(track, "/type") == Some("episode") {
        return None;
    }
    Some(Track {
        title: text(track, "/name")?.to_string(),
        artist: names(items(track, "/artists"), "/name"),
        album: text(track, "/album/name").map(str::to_string),
        duration_ms: track.get("duration_ms").and_then(Value::as_i64),
        isrc: text(track, "/external_ids/isrc").map(str::to_string),
        ..Track::default()
    })
}

pub(super) fn largest_image(sources: &[Value]) -> Option<String> {
    let widest = sources.iter().rev().max_by_key(|image| image.get("width").and_then(Value::as_u64).unwrap_or(0))?;
    text(widest, "/url").map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_songs_under_both_names_and_skips_podcasts() {
        let song = json!({ "name": "One", "type": "track", "artists": [{ "name": "A" }, { "name": "B" }], "album": { "name": "X" }, "duration_ms": 1000, "external_ids": { "isrc": "US1" } });
        let read = track(&json!({ "track": song })).unwrap();
        assert_eq!((read.title.as_str(), read.artist.as_str(), read.isrc.as_deref(), read.duration_ms), ("One", "A, B", Some("US1"), Some(1000)));
        assert_eq!(track(&json!({ "track": null, "item": song })).unwrap(), read);
        assert!(track(&json!({ "track": { "name": "Talk", "type": "episode" } })).is_none());
        assert!(track(&json!({ "track": null })).is_none());
    }

    #[test]
    fn the_next_page_has_to_be_spotifys() {
        assert!(next_page(&json!({ "next": "https://api.spotify.com/v1/me/playlists?offset=50" })).is_some());
        assert!(next_page(&json!({ "next": "https://api.spotify.com.evil.com/v1/x" })).is_none());
        assert!(next_page(&json!({ "next": null })).is_none());
    }
}
