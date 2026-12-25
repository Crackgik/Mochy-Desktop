// reads a tidal library with the session its web player signed in with

use super::credentials::Credentials;
use super::http::{count, headers, id_text, items, names, text, Http, DESKTOP};
use super::{Account, Listed, Service, Source, Trouble};
use crate::import::Track;
use base64::Engine;
use reqwest::header::HeaderMap;
use serde_json::Value;

const TIDAL: &str = "Tidal";
const API: &str = "https://api.tidal.com/v1";
const LIKED: &str = "tidal:liked";
const MOST_PAGES: usize = 400;
const LISTS: usize = 50;
const SONGS: usize = 100;
// tried in turn when tidal doesn't say where the account is from
const COUNTRIES: [&str; 4] = ["US", "GB", "DE", "NO"];

pub(super) struct Library {
    http: Http,
    headers: HeaderMap,
    user: String,
    country: String,
}

pub(super) async fn connect(http: &Http, credentials: &mut Credentials) -> Result<Option<Account>, Trouble> {
    for token in credentials.untried_tokens() {
        let bearer = format!("Bearer {token}");
        let headers = headers([("authorization", bearer.as_str()), ("accept", "application/json"), ("user-agent", DESKTOP)]);
        let answer = http.get(&format!("{API}/sessions"), &headers, TIDAL).await?;
        if matches!(answer.status, 429 | 500..) {
            return Err(Trouble::Later(answer.pause(5)));
        }
        let session = answer.is_ok().then(|| answer.json()).flatten().unwrap_or_default();
        let inside = token_details(&token).unwrap_or_default();
        let user = id_text(&session, "/userId").or_else(|| id_text(&inside, "/uid")).or_else(|| id_text(&inside, "/sub"));
        let Some(user) = user else {
            credentials.tried(token);
            continue;
        };
        let country = text(&session, "/countryCode").or_else(|| text(&inside, "/cc")).map(str::to_string);
        let Some(country) = working_country(http, &headers, &user, country).await? else {
            credentials.tried(token);
            continue;
        };
        let library = Library { http: Http::new(), headers, user, country };
        let name = library.account_name().await;
        return Ok(Some(Account { service: Service::Tidal, name, source: Source::Tidal(library) }));
    }
    Ok(None)
}

// the token itself says whose it is
fn token_details(token: &str) -> Option<Value> {
    let middle = token.split('.').nth(1)?.trim_end_matches('=');
    serde_json::from_slice(&base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(middle).ok()?).ok()
}

// the first country tidal shows this account's playlists for, none when the token opens nothing
async fn working_country(http: &Http, headers: &HeaderMap, user: &str, said: Option<String>) -> Result<Option<String>, Trouble> {
    let tried = said.iter().map(String::as_str).chain(COUNTRIES);
    for country in tried {
        let answer = http.get(&format!("{API}/users/{user}/playlists?limit=1&countryCode={country}"), headers, TIDAL).await?;
        match answer.status {
            200..=299 => return Ok(Some(country.to_string())),
            429 | 500.. => return Err(Trouble::Later(answer.pause(5))),
            _ => {}
        }
    }
    Ok(None)
}

impl Library {
    async fn account_name(&self) -> Option<String> {
        let me = self.http.read(&format!("{API}/users/{}?countryCode={}", self.user, self.country), &self.headers, TIDAL).await.ok()??;
        ["/firstName", "/username", "/email"].iter().find_map(|path| text(&me, path)).map(str::to_string)
    }

    pub async fn playlists(&self) -> Result<Vec<Listed>, Trouble> {
        let likes = format!("{API}/users/{}/favorites/tracks?countryCode={}&limit=1&offset=0", self.user, self.country);
        let likes = self.http.read(&likes, &self.headers, TIDAL).await?;
        let songs = likes.and_then(|page| count(&page, "/totalNumberOfItems"));
        let mut found = vec![Listed { id: LIKED.into(), name: "Liked Songs".into(), songs, is_liked: true, ..Listed::default() }];
        for part in ["playlists", "favorites/playlists"] {
            for entry in self.everything(&format!("users/{}/{part}", self.user), "", LISTS).await? {
                let list = playlist(entry.get("item").unwrap_or(&entry));
                found.extend(list.filter(|list| !found.iter().any(|known| known.id == list.id)));
            }
        }
        Ok(found)
    }

    pub async fn tracks(&self, list: &Listed) -> Result<Vec<Track>, Trouble> {
        let entries = if list.is_liked {
            self.everything(&format!("users/{}/favorites/tracks", self.user), "&order=DATE&orderDirection=DESC", SONGS).await?
        } else {
            self.everything(&format!("playlists/{}/items", list.id), "", SONGS).await?
        };
        Ok(entries.iter().filter_map(track).collect())
    }

    // reads a list to its end
    async fn everything(&self, path: &str, order: &str, size: usize) -> Result<Vec<Value>, Trouble> {
        let mut entries: Vec<Value> = Vec::new();
        let mut offset = 0;
        for _ in 0..MOST_PAGES {
            let url = format!("{API}/{path}?countryCode={}{order}&limit={size}&offset={offset}", self.country);
            let Some(page) = self.http.read(&url, &self.headers, TIDAL).await? else { break };
            let found = items(&page, "/items");
            entries.extend(found.iter().cloned());
            offset += found.len();
            if found.is_empty() || count(&page, "/totalNumberOfItems").is_some_and(|total| offset >= total) {
                break;
            }
        }
        Ok(entries)
    }
}

fn playlist(entry: &Value) -> Option<Listed> {
    let picture = |path: &str, size: &str| text(entry, path).map(|id| format!("https://resources.tidal.com/images/{}/{size}.jpg", id.replace('-', "/")));
    Some(Listed {
        id: text(entry, "/uuid")?.to_string(),
        name: text(entry, "/title").unwrap_or("Untitled playlist").to_string(),
        songs: count(entry, "/numberOfTracks"),
        owner: text(entry, "/creator/name").map(str::to_string),
        cover: picture("/squareImage", "640x640").or_else(|| picture("/image", "750x500")),
        is_liked: false,
    })
}

fn track(entry: &Value) -> Option<Track> {
    let song = entry.get("item").unwrap_or(entry);
    let kind = text(entry, "/type").or_else(|| text(song, "/type"));
    if kind.is_some_and(|kind| kind.to_lowercase().contains("video")) {
        return None;
    }
    let title = text(song, "/title")?;
    // tidal keeps the live, remix or remaster part of a name on its own
    let title = match text(song, "/version") {
        Some(version) if !title.to_lowercase().contains(&version.to_lowercase()) => format!("{title} ({version})"),
        _ => title.to_string(),
    };
    let artists = names(items(song, "/artists"), "/name");
    Some(Track {
        title,
        artist: if artists.is_empty() { text(song, "/artist/name").unwrap_or_default().to_string() } else { artists },
        album: text(song, "/album/title").map(str::to_string),
        duration_ms: song.get("duration").and_then(Value::as_i64).map(|seconds| seconds * 1000),
        isrc: text(song, "/isrc").map(str::to_string),
        ..Track::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_songs_with_their_version_and_skips_videos() {
        let song = track(&json!({ "type": "track", "item": { "title": "One", "version": "Live", "duration": 61, "isrc": "US1", "artists": [{ "name": "A" }, { "name": "B" }], "album": { "title": "X" } } })).unwrap();
        assert_eq!((song.title.as_str(), song.artist.as_str(), song.duration_ms), ("One (Live)", "A, B", Some(61_000)));
        assert!(track(&json!({ "type": "video", "item": { "title": "Clip" } })).is_none());
        // a liked song's own type says how it was mastered in some answers, never that it's a track
        assert!(track(&json!({ "created": "2026", "item": { "title": "Two", "artist": { "name": "C" } } })).is_some_and(|t| t.artist == "C"));
    }

    #[test]
    fn reads_playlists_and_whose_token_it_is() {
        let list = playlist(&json!({ "uuid": "u-1", "title": "Run", "numberOfTracks": 3, "squareImage": "aa-bb" })).unwrap();
        assert_eq!((list.songs, list.cover.as_deref()), (Some(3), Some("https://resources.tidal.com/images/aa/bb/640x640.jpg")));
        let token = format!("x.{}.y", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"uid":77,"cc":"SE"}"#));
        assert_eq!(id_text(&token_details(&token).unwrap(), "/uid").as_deref(), Some("77"));
        assert!(token_details("not-a-token").is_none());
    }
}
