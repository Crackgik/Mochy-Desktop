// what the sign in window has seen so far, sorted into something a service can be asked with

use super::{Report, Service};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

// more tokens than a sign in ever goes through
const MOST_TOKENS: usize = 24;
const SHORTEST_TOKEN: usize = 20;

// the names the page's script reports things under, next to the real headers
const SPOTIFY_TOKEN: &str = "mochy-spotify-token";
const SPOTIFY_QUERY: &str = "mochy-web-player-query";
pub(super) const COOKIES: &str = "mochy-cookies";
const YOUTUBE_PAGE: &str = "mochy-youtube-page";

struct Token {
    text: String,
    seen: Instant,
    // the page itself said there's an account behind it
    is_sure: bool,
}

// a question the web player asks its server, which only answers when it's asked with the same fingerprint
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Query {
    pub name: String,
    pub hash: String,
    pub variables: Map<String, Value>,
    pub url: String,
    pub post: bool,
    // read out of the player's code instead of seen being asked
    pub guessed: bool,
    pub seen: Instant,
}

pub(super) struct Credentials {
    service: Service,
    // oldest first
    tokens: Vec<Token>,
    // belongs to nobody, which is what the player uses before anyone signs in
    strangers: HashSet<String>,
    tried: HashSet<String>,
    pub headers: HashMap<String, String>,
    pub queries: Vec<Query>,
    pub apple_user: Option<String>,
    pub client_id: Option<String>,
    pub client_version: Option<String>,
    pub cookies: Option<String>,
    // what the page itself says about who is signed in to youtube
    pub youtube_page: Option<Value>,
}

impl Credentials {
    pub fn new(service: Service) -> Self {
        Self {
            service,
            tokens: Vec::new(),
            strangers: HashSet::new(),
            tried: HashSet::new(),
            headers: HashMap::new(),
            queries: Vec::new(),
            apple_user: None,
            client_id: None,
            client_version: None,
            cookies: None,
            youtube_page: None,
        }
    }

    pub fn take(&mut self, report: Report) {
        // the window checks this too, but a page could have moved on in between
        if !self.service.is_player(&report.url) && !self.service.is_api(&report.url) {
            return;
        }
        let value = report.value.trim();
        match report.name.trim().to_lowercase().as_str() {
            "authorization" => {
                if let Some(token) = value.get(..7).filter(|start| start.eq_ignore_ascii_case("bearer ")).map(|_| value[7..].trim()) {
                    self.add_token(token, false);
                }
            }
            "media-user-token" if value.len() >= SHORTEST_TOKEN => self.apple_user = Some(value.to_string()),
            name @ ("client-token" | "app-platform" | "spotify-app-version") if !value.is_empty() => {
                self.headers.insert(name.to_string(), value.to_string());
            }
            SPOTIFY_TOKEN => self.take_spotify_token(value),
            SPOTIFY_QUERY => self.take_query(value),
            COOKIES => self.take_cookies(value),
            YOUTUBE_PAGE => self.youtube_page = serde_json::from_str(value).ok(),
            _ => {}
        }
    }

    fn add_token(&mut self, token: &str, is_sure: bool) {
        if token.len() < SHORTEST_TOKEN || self.strangers.contains(token) {
            return;
        }
        let old = self.tokens.iter().position(|t| t.text == token).map(|at| self.tokens.remove(at));
        let seen = old.as_ref().map_or_else(Instant::now, |t| t.seen);
        self.tokens.push(Token { text: token.to_string(), seen, is_sure: is_sure || old.is_some_and(|t| t.is_sure) });
        if self.tokens.len() > MOST_TOKENS {
            self.tokens.remove(0);
        }
    }

    fn take_spotify_token(&mut self, raw: &str) {
        let Ok(session) = serde_json::from_str::<Value>(raw) else { return };
        let field = |name: &str| session.get(name).and_then(Value::as_str).filter(|v| !v.is_empty()).map(str::to_string);
        self.client_id = field("clientId").or(self.client_id.take());
        self.client_version = field("clientVersion").or(self.client_version.take());
        let Some(token) = field("token") else { return };
        match session.get("anonymous").and_then(Value::as_bool) {
            Some(true) => self.is_stranger(&token),
            sure => self.add_token(&token, sure == Some(false)),
        }
    }

    fn take_query(&mut self, raw: &str) {
        let Ok(query) = serde_json::from_str::<Value>(raw) else { return };
        let field = |name: &str| query.get(name).and_then(Value::as_str).map(str::to_string);
        let flag = |name: &str| query.get(name).and_then(Value::as_bool).unwrap_or(false);
        let (Some(name), Some(hash), Some(url)) = (field("name"), field("hash"), field("url").filter(|url| self.service.is_api(url))) else { return };
        let variables = query.get("variables").and_then(Value::as_object).cloned().unwrap_or_default();
        let query = Query { name, hash, variables, url, post: flag("post"), guessed: flag("guessed"), seen: Instant::now() };
        match self.queries.iter_mut().find(|known| known.name == query.name) {
            // one that was really asked beats one read out of the code
            Some(known) if known.guessed && !query.guessed => *known = query,
            Some(_) => {}
            None => self.queries.push(query),
        }
    }

    fn take_cookies(&mut self, header: &str) {
        let named = |name: &str| header.split(';').filter_map(|pair| pair.trim().split_once('=')).find(|(n, v)| *n == name && !v.is_empty()).map(|(_, v)| v.to_string());
        if let Some(user) = named("media-user-token").filter(|user| user.len() >= SHORTEST_TOKEN) {
            self.apple_user = Some(user);
        }
        self.cookies = Some(header.to_string());
    }

    // how much there is, never what it says, for the log
    pub fn in_short(&self) -> String {
        let is_there = |there: bool| if there { "yes" } else { "no" };
        let page = self.youtube_page.is_some();
        format!("tokens {}, questions {}, headers {}, cookies {}, user key {}, page {}", self.tokens.len(), self.queries.len(), self.headers.len(), is_there(self.cookies.is_some()), is_there(self.apple_user.is_some()), is_there(page))
    }

    // the tokens that could belong to an account, the surest and newest first
    pub fn tokens(&self) -> Vec<String> {
        let newest = |sure: bool| self.tokens.iter().rev().filter(move |t| t.is_sure == sure).map(|t| t.text.clone());
        newest(true).chain(newest(false)).collect()
    }

    pub fn untried_tokens(&self) -> Vec<String> {
        self.tokens().into_iter().filter(|token| !self.tried.contains(token)).collect()
    }

    pub fn age_of(&self, token: &str) -> Duration {
        self.tokens.iter().find(|t| t.text == token).map_or(Duration::ZERO, |t| t.seen.elapsed())
    }

    pub fn is_stranger(&mut self, token: &str) {
        self.strangers.insert(token.to_string());
        self.tokens.retain(|t| t.text != token);
    }

    pub fn is_tried(&self, what: &str) -> bool {
        self.tried.contains(what)
    }

    pub fn tried(&mut self, what: String) {
        self.tried.insert(what);
    }
}

impl Query {
    // what it was asked with, or what it's usually asked with when only its name is known
    pub fn usual_variables(&self) -> Map<String, Value> {
        if !self.guessed {
            return self.variables.clone();
        }
        let usual = match self.name.as_str() {
            name if name.starts_with("libraryV") => json!({
                "filters": [], "order": null, "textFilter": "", "limit": 50, "offset": 0, "flatten": true, "expandedFolders": [], "folderUri": null, "includeFoldersWhenFlattening": true,
                "features": ["LIKED_SONGS", "YOUR_EPISODES_V2", "PRERELEASES", "PRERELEASES_V2", "CLIPS", "EVENTS"],
            }),
            "fetchPlaylist" | "fetchPlaylistWithGatedEntityRelations" => json!({ "offset": 0, "limit": 100, "enableWatchFeedEntrypoint": false }),
            "fetchPlaylistContents" => json!({ "offset": 0, "limit": 100 }),
            _ => json!({ "offset": 0, "limit": 50 }),
        };
        usual.as_object().cloned().unwrap_or_default()
    }

    pub fn page_size(&self) -> usize {
        self.usual_variables().get("limit").and_then(Value::as_u64).map_or(50, |n| n.clamp(10, 100) as usize)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(crate) fn report(name: &str, value: &str, url: &str) -> Report {
        Report { name: name.into(), value: value.into(), url: url.into() }
    }

    const API: &str = "https://api-partner.spotify.com/pathfinder/v2/query";
    const MINE: &str = "a-token-of-a-signed-in-person";
    const NOBODY: &str = "a-token-that-belongs-to-nobody";

    #[test]
    fn tokens_of_nobody_never_count_and_sure_ones_come_first() {
        let mut seen = Credentials::new(Service::Spotify);
        seen.take(report("Authorization", &format!("Bearer {NOBODY}"), API));
        seen.take(report(SPOTIFY_TOKEN, &json!({ "token": MINE, "anonymous": false, "clientId": "id" }).to_string(), "https://open.spotify.com/"));
        seen.take(report("Authorization", "Bearer another-token-nobody-is-sure-about", API));
        assert_eq!(seen.tokens(), [MINE, "another-token-nobody-is-sure-about", NOBODY]);
        seen.take(report(SPOTIFY_TOKEN, &json!({ "token": NOBODY, "anonymous": true }).to_string(), "https://open.spotify.com/"));
        seen.take(report("Authorization", &format!("Bearer {NOBODY}"), API));
        assert!(!seen.tokens().iter().any(|t| t == NOBODY));
        assert_eq!(seen.client_id.as_deref(), Some("id"));
    }

    #[test]
    fn other_sites_cannot_slip_anything_in() {
        let mut seen = Credentials::new(Service::Spotify);
        seen.take(report("Authorization", &format!("Bearer {MINE}"), "https://evil.com/"));
        seen.take(report(SPOTIFY_QUERY, &json!({ "name": "libraryV3", "hash": "x", "url": "https://evil.com/steal" }).to_string(), API));
        assert!(seen.tokens().is_empty() && seen.queries.is_empty());
        // odd bytes where the word bearer should be mustn't trip it up
        seen.take(report("Authorization", "ßßßßßßßßßßßßßßßßßß", API));
    }

    #[test]
    fn a_question_really_asked_replaces_a_guessed_one() {
        let mut seen = Credentials::new(Service::Spotify);
        let query = |hash: &str, guessed: bool| report(SPOTIFY_QUERY, &json!({ "name": "libraryV3", "hash": hash, "url": API, "post": true, "guessed": guessed, "variables": { "limit": 20 } }).to_string(), API);
        seen.take(query("guess", true));
        assert_eq!(seen.queries[0].page_size(), 50);
        seen.take(query("real", false));
        seen.take(query("guess", true));
        assert_eq!((seen.queries.len(), seen.queries[0].hash.as_str(), seen.queries[0].page_size()), (1, "real", 20));
    }

    #[test]
    fn apples_user_token_is_found_in_the_cookies() {
        let mut seen = Credentials::new(Service::Apple);
        seen.take(report(COOKIES, "geo=US; media-user-token=0.a-long-token-from-apple=; x=y", "https://music.apple.com/"));
        assert_eq!(seen.apple_user.as_deref(), Some("0.a-long-token-from-apple="));
    }
}
