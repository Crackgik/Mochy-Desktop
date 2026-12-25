// reads an apple music library the way its web player does, with the player's own key and the person's session

use super::credentials::Credentials;
use super::http::{headers, items, text, Http, DESKTOP};
use super::{Account, Listed, Service, Source, Trouble};
use crate::import::Track;
use base64::Engine;
use regex::Regex;
use reqwest::header::HeaderMap;
use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const APPLE: &str = "Apple Music";
const API: &str = "https://amp-api.music.apple.com";
const SITE: &str = "https://music.apple.com";
const MOST_PAGES: usize = 400;

pub(super) struct Library {
    http: Http,
    headers: HeaderMap,
}

pub(super) async fn connect(http: &Http, credentials: &mut Credentials) -> Result<Option<Account>, Trouble> {
    let Some(user) = credentials.apple_user.clone() else { return Ok(None) };
    let mut keys = credentials.tokens();
    if keys.is_empty() {
        keys.extend(player_key(http).await?);
    }
    for key in keys {
        let attempt = format!("{key}|{user}");
        if credentials.is_tried(&attempt) {
            continue;
        }
        let headers = request_headers(&key, &user);
        let answer = http.get(&format!("{API}/v1/me/storefront"), &headers, APPLE).await?;
        match answer.status {
            200 => return Ok(Some(Account { service: Service::Apple, name: None, source: Source::Apple(Library { http: Http::new(), headers }) })),
            408 | 429 | 500.. => return Err(Trouble::Later(answer.pause(5))),
            _ => credentials.tried(attempt),
        }
    }
    Ok(None)
}

fn request_headers(key: &str, user: &str) -> HeaderMap {
    let key = format!("Bearer {key}");
    headers([("authorization", key.as_str()), ("media-user-token", user), ("origin", SITE), ("referer", "https://music.apple.com/"), ("accept", "application/json"), ("user-agent", DESKTOP)])
}

// the key every visitor's player uses is written into its script
async fn player_key(http: &Http) -> Result<Option<String>, Trouble> {
    let browser = headers([("user-agent", DESKTOP)]);
    let page = http.get(&format!("{SITE}/us/new"), &browser, APPLE).await?;
    for script in scripts(&page.body) {
        let code = http.get(&format!("{SITE}{script}"), &browser, APPLE).await?;
        if let Some(key) = key_in(&code.body, now()) {
            return Ok(Some(key));
        }
    }
    Err(Trouble::Later(Duration::from_secs(5)))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

fn scripts(page: &str) -> Vec<String> {
    let name = Regex::new(r"/assets/index(?:-legacy)?[~-][a-zA-Z0-9_-]+\.js").expect("a fixed pattern");
    let mut found: Vec<String> = Vec::new();
    for script in name.find_iter(page).map(|m| m.as_str().to_string()) {
        if !found.contains(&script) {
            found.push(script);
        }
    }
    found
}

// a key that still works, the web player's own before any other that happens to be in there
fn key_in(code: &str, now: u64) -> Option<String> {
    let shape = Regex::new(r"eyJ[A-Za-z0-9_-]+\.eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+").expect("a fixed pattern");
    let inside = |key: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(key.split('.').nth(1)?).ok();
    let works = |key: &str| {
        let details: Value = serde_json::from_slice(&inside(key)?).ok()?;
        (details.get("exp")?.as_u64()? > now + 60).then(|| details.to_string().contains("AMPWebPlay"))
    };
    let keys = shape.find_iter(code).filter_map(|m| Some((works(m.as_str())?, m.as_str())));
    keys.max_by_key(|(is_players, _)| *is_players).map(|(_, key)| key.to_string())
}

impl Library {
    pub async fn playlists(&self) -> Result<Vec<Listed>, Trouble> {
        let entries = self.everything("/v1/me/library/playlists?limit=100".into()).await?;
        let mut found: Vec<Listed> = entries.iter().filter_map(playlist).collect();
        // the favourites go first, like the liked songs of every other service
        found.sort_by_key(|list| !list.is_liked);
        Ok(found)
    }

    pub async fn tracks(&self, list: &Listed) -> Result<Vec<Track>, Trouble> {
        let entries = self.everything(format!("/v1/me/library/playlists/{}/tracks?limit=100&include=catalog", list.id)).await?;
        Ok(entries.iter().filter_map(track).collect())
    }

    // follows the pages of a list to its end, an empty playlist answers that it isn't there
    async fn everything(&self, first: String) -> Result<Vec<Value>, Trouble> {
        let mut entries = Vec::new();
        let mut next = Some(first);
        for _ in 0..MOST_PAGES {
            let Some(path) = next.take() else { break };
            let Some(page) = self.http.read(&format!("{API}{path}"), &self.headers, APPLE).await? else { break };
            entries.extend(items(&page, "/data").iter().cloned());
            next = next_page(&page);
        }
        Ok(entries)
    }
}

// the address of the next page leaves out how much to send, and the songs' codes with it
fn next_page(page: &Value) -> Option<String> {
    let path = text(page, "/next").filter(|path| path.starts_with("/v1/"))?;
    let mut path = path.to_string();
    for (name, value) in [("limit=", "limit=100"), ("include=", "include=catalog")] {
        if !path.contains(name) && (name == "limit=" || path.contains("/tracks")) {
            path.push(if path.contains('?') { '&' } else { '?' });
            path.push_str(value);
        }
    }
    Some(path)
}

fn playlist(entry: &Value) -> Option<Listed> {
    let name = text(entry, "/attributes/name").unwrap_or("Untitled playlist");
    let is_liked = entry.pointer("/attributes/isFavoriteSongs").and_then(Value::as_bool).unwrap_or(false) || matches!(name.to_lowercase().as_str(), "favorite songs" | "favourite songs");
    let cover = text(entry, "/attributes/artwork/url").map(|url| url.replace("{w}", "600").replace("{h}", "600").replace("{c}", "bb").replace("{f}", "jpg"));
    Some(Listed { id: text(entry, "/id")?.to_string(), name: name.to_string(), cover, is_liked, ..Listed::default() })
}

fn track(entry: &Value) -> Option<Track> {
    if text(entry, "/type").is_some_and(|kind| kind.contains("video")) {
        return None;
    }
    Some(Track {
        title: text(entry, "/attributes/name")?.to_string(),
        artist: text(entry, "/attributes/artistName").unwrap_or_default().to_string(),
        album: text(entry, "/attributes/albumName").map(str::to_string),
        duration_ms: entry.pointer("/attributes/durationInMillis").and_then(Value::as_i64),
        isrc: text(entry, "/attributes/isrc").or_else(|| text(entry, "/relationships/catalog/data/0/attributes/isrc")).map(str::to_string),
        ..Track::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn key(details: Value) -> String {
        let part = |v: &Value| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v.to_string());
        format!("{}.{}.sig_nature", part(&json!({ "alg": "ES256" })), part(&details))
    }

    #[test]
    fn takes_the_players_key_that_still_works() {
        let (old, other, mine) = (key(json!({ "exp": 100, "iss": "AMPWebPlay" })), key(json!({ "exp": 9000, "iss": "x" })), key(json!({ "exp": 9000, "iss": "AMPWebPlay" })));
        assert_eq!(key_in(&format!("a=\"{old}\";b=\"{mine}\";c=\"{other}\""), 1000), Some(mine));
        assert_eq!(key_in(&format!("a=\"{old}\""), 1000), None);
        assert_eq!(scripts("<script src=\"/assets/index~abc_1.js\"><link href=\"/assets/index~abc_1.js\"><script src=\"/assets/index-legacy-x9.js\">"), ["/assets/index~abc_1.js", "/assets/index-legacy-x9.js"]);
    }

    #[test]
    fn reads_favourites_songs_and_next_pages() {
        let list = playlist(&json!({ "id": "p.1", "attributes": { "name": "Favourite Songs", "artwork": { "url": "https://x/{w}x{h}{c}.{f}" } } })).unwrap();
        assert!(list.is_liked && list.cover.as_deref() == Some("https://x/600x600bb.jpg"));
        let song = track(&json!({ "type": "library-songs", "attributes": { "name": "One", "artistName": "A", "albumName": "X", "durationInMillis": 5 }, "relationships": { "catalog": { "data": [{ "attributes": { "isrc": "US1" } }] } } })).unwrap();
        assert_eq!((song.title.as_str(), song.isrc.as_deref()), ("One", Some("US1")));
        assert_eq!(next_page(&json!({ "next": "/v1/me/library/playlists/p.1/tracks?offset=100" })).unwrap(), "/v1/me/library/playlists/p.1/tracks?offset=100&limit=100&include=catalog");
        assert_eq!(next_page(&json!({ "next": "/v1/me/library/playlists?offset=100" })).unwrap(), "/v1/me/library/playlists?offset=100&limit=100");
        assert_eq!(next_page(&json!({ "next": "https://evil.com" })), None);
    }

    // asks apple's real site, so it only runs by hand
    #[tokio::test]
    #[ignore]
    async fn finds_the_key_on_the_real_page() {
        assert!(player_key(&Http::new()).await.unwrap().is_some());
    }
}
