// reads a spotify library the way its own web player does, asking the same questions with the same session

use super::credentials::{Credentials, Query};
use super::http::{busy, headers, refused, text, Http, DESKTOP};
use super::spotify_api::{self, liked_songs, Api};
use super::spotify_pages::{collect_playlists, collect_tracks, is_last, library_page, library_query, library_variables, liked_queries, playlist_queries, track_page, track_variables, Page, Shelf};
use super::{Account, Listed, Service, Source, Trouble};
use crate::import::Track;
use reqwest::header::HeaderMap;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::time::Duration;

const SPOTIFY: &str = "Spotify";
const HOME: &str = "https://open.spotify.com";
const CLIENT_TOKEN: &str = "https://clienttoken.spotify.com/v1/clienttoken";
const TRIES: u32 = 5;
const MOST_PAGES: usize = 400;
// how long the player gets to ask for the likes and a playlist itself, once its library showed up
const WAIT_FOR_QUESTIONS: Duration = Duration::from_secs(8);
const WAIT_FOR_CLIENT: Duration = Duration::from_secs(5);

pub(super) struct Player {
    http: Http,
    token: String,
    headers: HashMap<String, String>,
    queries: Vec<Query>,
    api: Api,
}

pub(super) async fn connect(http: &Http, credentials: &mut Credentials) -> Result<Option<Account>, Trouble> {
    if let Some(account) = connect_player(http, credentials).await? {
        return Ok(Some(account));
    }
    let found = spotify_api::connect(http, credentials).await?;
    Ok(found.map(|(api, name)| Account { service: Service::Spotify, name, source: Source::SpotifyApi(api) }))
}

async fn connect_player(http: &Http, credentials: &mut Credentials) -> Result<Option<Account>, Trouble> {
    let Some(library) = library_query(&credentials.queries).cloned() else { return Ok(None) };
    let tokens = credentials.tokens();
    let Some(newest) = tokens.first() else { return Ok(None) };
    if !has_client_token(http, credentials).await && credentials.age_of(newest) < WAIT_FOR_CLIENT {
        return Err(Trouble::Later(Duration::from_secs(1)));
    }
    let client = credentials.headers.get("client-token").cloned().unwrap_or_default();
    for token in tokens {
        // a token that failed gets another go once the other pieces it needs have changed
        let attempt = format!("{token}|{client}|{}", library.hash);
        if credentials.is_tried(&attempt) {
            continue;
        }
        let player = Player::new(&token, credentials);
        let first = match player.ask(&library, library_variables(&library, 0)).await {
            Ok(first) => first,
            Err(Trouble::Offline(message)) => return Err(Trouble::Offline(message)),
            Err(trouble) => {
                credentials.tried(attempt);
                if matches!(trouble, Trouble::SignedOut(_)) {
                    continue;
                }
                return Ok(None);
            }
        };
        // nobody is signed in when the answer has no me in it
        if !first.pointer("/data/me").is_some_and(Value::is_object) {
            credentials.is_stranger(&token);
            continue;
        }
        if is_missing_questions(&player, &first) && library.seen.elapsed() < WAIT_FOR_QUESTIONS {
            return Err(Trouble::Later(Duration::from_secs(2)));
        }
        let name = player.account_name().await;
        return Ok(Some(Account { service: Service::Spotify, name, source: Source::Spotify(Box::new(player)) }));
    }
    Ok(None)
}

fn is_missing_questions(player: &Player, first: &Value) -> bool {
    let mut shelf = Shelf::default();
    collect_playlists(first, None, &mut shelf);
    liked_queries(&player.queries).is_empty() || (!shelf.playlists.is_empty() && playlist_queries(&player.queries).is_empty())
}

// the player sends a second token along, and asks for one itself when the page hasn't been seen using it
async fn has_client_token(http: &Http, credentials: &mut Credentials) -> bool {
    if credentials.headers.contains_key("client-token") {
        return true;
    }
    let Some(token) = new_client_token(http, credentials).await else { return false };
    credentials.headers.insert("client-token".into(), token);
    true
}

async fn new_client_token(http: &Http, credentials: &Credentials) -> Option<String> {
    let id = credentials.client_id.as_deref()?;
    let version = match &credentials.client_version {
        Some(version) => version.clone(),
        None => client_version(http).await?,
    };
    let device = json!({ "device_brand": "unknown", "device_model": "unknown", "os": "windows", "os_version": "NT 10.0", "device_id": uuid::Uuid::new_v4().to_string(), "device_type": "computer" });
    let body = json!({ "client_data": { "client_version": version, "client_id": id, "js_sdk_data": device } });
    let answer = http.post(CLIENT_TOKEN, &headers([("accept", "application/json"), ("user-agent", DESKTOP)]), &body, SPOTIFY).await.ok()?;
    text(&answer.json()?, "/granted_token/token").map(str::to_string)
}

// the player's version is written into its page
async fn client_version(http: &Http) -> Option<String> {
    use base64::Engine;
    let page = http.get(&format!("{HOME}/"), &headers([("user-agent", DESKTOP)]), SPOTIFY).await.ok()?.body;
    let settings = page.split_once(r#"<script id="appServerConfig" type="text/plain">"#)?.1.split_once("</script>")?.0;
    let settings = base64::engine::general_purpose::STANDARD.decode(settings.trim()).ok()?;
    text(&serde_json::from_slice(&settings).ok()?, "/clientVersion").map(str::to_string)
}

impl Player {
    fn new(token: &str, credentials: &Credentials) -> Self {
        Self { http: Http::new(), token: token.to_string(), headers: credentials.headers.clone(), queries: credentials.queries.clone(), api: Api::new(token) }
    }

    fn request_headers(&self) -> HeaderMap {
        let token = format!("Bearer {}", self.token);
        let mine = [("authorization", token.as_str()), ("accept", "application/json"), ("origin", HOME), ("referer", "https://open.spotify.com/"), ("user-agent", DESKTOP)];
        headers(self.headers.iter().map(|(name, value)| (name.as_str(), value.as_str())).chain(mine))
    }

    // asks one of the player's questions, the fingerprint stands in for its text
    async fn ask(&self, query: &Query, variables: Map<String, Value>) -> Result<Value, Trouble> {
        let variables = Value::Object(variables);
        let extensions = json!({ "persistedQuery": { "version": 1, "sha256Hash": query.hash } });
        for attempt in 0..TRIES {
            let answer = if query.post {
                let body = json!({ "variables": variables, "operationName": query.name, "extensions": extensions });
                self.http.post(&query.url, &self.request_headers(), &body, SPOTIFY).await?
            } else {
                let parts = [("operationName", query.name.clone()), ("variables", variables.to_string()), ("extensions", extensions.to_string())];
                let url = url::Url::parse_with_params(&query.url, parts).map_err(|_| unreadable())?;
                self.http.get(url.as_str(), &self.request_headers(), SPOTIFY).await?
            };
            match answer.status {
                429 | 502 | 503 => tokio::time::sleep(answer.pause(2 << attempt)).await,
                // a question it doesn't know comes back as a success with nothing in it
                _ if answer.is_ok() => return answer.json().filter(|page| page.get("data").is_some_and(Value::is_object)).ok_or_else(unreadable),
                status => return Err(refused(SPOTIFY, status)),
            }
        }
        Err(busy(SPOTIFY))
    }

    async fn account_name(&self) -> Option<String> {
        if let Some(query) = self.queries.iter().find(|q| q.name == "profileAttributes") {
            let page = self.ask(query, Map::new()).await.ok();
            let name = page.as_ref().and_then(|page| text(page, "/data/me/profile/name").or_else(|| text(page, "/data/me/profile/username")));
            if let Some(name) = name {
                return Some(name.to_string());
            }
        }
        self.api.account_name().await
    }

    pub async fn playlists(&self) -> Result<Vec<Listed>, Trouble> {
        let Some(query) = library_query(&self.queries) else { return self.api.playlists().await };
        match self.whole_library(query).await {
            Err(Trouble::Other(_)) => self.api.playlists().await,
            result => result,
        }
    }

    async fn whole_library(&self, query: &Query) -> Result<Vec<Listed>, Trouble> {
        let mut shelf = Shelf::default();
        let mut before: Option<Page> = None;
        let mut offset = 0;
        for _ in 0..MOST_PAGES {
            let answer = self.ask(query, library_variables(query, offset)).await?;
            let known = shelf.playlists.len();
            collect_playlists(&answer, None, &mut shelf);
            let page = library_page(&answer, &query.name);
            if is_last(page.as_ref(), before.as_ref(), offset, shelf.playlists.len() - known) {
                break;
            }
            offset += page.as_ref().map_or(query.page_size(), |page| page.entries.len());
            before = page;
        }
        Ok(std::iter::once(liked_songs(shelf.liked)).chain(shelf.playlists).collect())
    }

    // goes through every way of asking before giving up on a list
    pub async fn tracks(&self, list: &Listed) -> Result<Vec<Track>, Trouble> {
        let ways = if list.is_liked { liked_queries(&self.queries) } else { playlist_queries(&self.queries) };
        for query in &ways {
            match self.tracks_by(query, list).await {
                // an empty answer for a list that says it has songs means this way doesn't work
                Ok(tracks) if tracks.is_empty() && list.songs.unwrap_or(0) > 0 => {}
                Err(Trouble::Other(_)) => {}
                result => return result,
            }
        }
        self.api.tracks(list).await
    }

    async fn tracks_by(&self, query: &Query, list: &Listed) -> Result<Vec<Track>, Trouble> {
        let address = (!list.is_liked).then(|| format!("spotify:playlist:{}", list.id));
        let mut tracks: Vec<Track> = Vec::new();
        let mut before: Option<Page> = None;
        let mut last_found: Vec<Track> = Vec::new();
        let mut offset = 0;
        for _ in 0..MOST_PAGES {
            let answer = self.ask(query, track_variables(query, address.as_deref(), offset)).await?;
            let page = track_page(&answer, list.is_liked);
            let mut found = Vec::new();
            match &page {
                Some(page) => page.entries.iter().for_each(|entry| collect_tracks(entry, None, &mut found)),
                None => collect_tracks(&answer["data"], None, &mut found),
            }
            // the same page twice means it ignored where to start, so there's nothing new in it
            let is_repeat = match (&page, &before) {
                (Some(page), Some(before)) => page.entries == before.entries,
                (None, _) => !found.is_empty() && found == last_found,
                _ => false,
            };
            if is_repeat {
                break;
            }
            tracks.extend(found.iter().cloned());
            if is_last(page.as_ref(), before.as_ref(), offset, found.len()) {
                break;
            }
            offset += page.as_ref().map_or(query.page_size(), |page| page.entries.len());
            (before, last_found) = (page, found);
        }
        Ok(tracks)
    }
}

fn unreadable() -> Trouble {
    Trouble::Other("Spotify sent something Mochy couldn't read.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::account::Report;

    // asks the real spotify with what its page said without anyone signed in, so it only runs by hand
    #[tokio::test]
    #[ignore]
    async fn reads_a_public_playlist_for_real() {
        let seen = std::fs::read_to_string(std::env::var("MOCHY_SPOTIFY_REPORTS").unwrap()).unwrap();
        let mut credentials = Credentials::new(Service::Spotify);
        let mut token = String::new();
        for report in seen.lines().map(|line| serde_json::from_str::<Report>(line).unwrap()) {
            token = report.value.strip_prefix("Bearer ").map_or(token, str::to_string);
            credentials.take(report);
        }
        let player = Player::new(&token, &credentials);
        let list = Listed { id: "37i9dQZF1DXcBWIGoYBM5M".into(), songs: Some(50), ..Listed::default() };
        for query in playlist_queries(&player.queries) {
            let tracks = player.tracks_by(&query, &list).await;
            println!("{} {}: {:?}", query.name, query.guessed, tracks.as_ref().map(Vec::len));
            let tracks = tracks.unwrap();
            println!("{:?}", tracks.iter().take(3).collect::<Vec<_>>());
            assert!(tracks.len() >= 40 && tracks.iter().all(|t| !t.artist.is_empty() && t.duration_ms.is_some()));
        }
        assert!(connect_player(&Http::new(), &mut credentials).await.unwrap().is_none());
    }
}
