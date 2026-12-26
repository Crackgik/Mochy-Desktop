// your own navidrome or any other subsonic server, ported from the phone's module

use super::{closest, query, song, text, value, ASK_TIMEOUT};
use crate::modules::{Found, Module, Track};
use serde_json::Value;

pub(super) const ID: &str = "source.navidrome";

const CLIENT: &str = "Mochy";
const API_VERSION: &str = "1.16.1";

struct Server {
    base: String,
    user: String,
    password: String,
}

pub(super) fn is_set_up(module: &Module) -> bool {
    server(module).is_some()
}

pub(super) async fn find(http: &reqwest::Client, module: &Module, track: &Track) -> Option<Found> {
    let server = server(module)?;
    let answer = ask(http, &server, "search3", &[("query", &query(track)), ("songCount", "20"), ("artistCount", "0"), ("albumCount", "0")]).await.ok()?;
    let entries = answer.pointer("/searchResult3/song").and_then(Value::as_array)?;
    let songs = entries.iter().filter_map(|entry| {
        let artist = text(&entry["artist"]).unwrap_or_default();
        Some(song(text(&entry["id"])?, text(&entry["title"])?, crate::import::matcher::split_artists(&artist), text(&entry["album"]), entry["duration"].as_i64()))
    });
    let best = closest(track, songs.collect())?;
    let suffix = entries.iter().find(|entry| text(&entry["id"]).as_ref() == Some(&best.id)).and_then(|entry| text(&entry["suffix"])).unwrap_or_default();
    let (picked, format) = match value(module, "quality").as_str() {
        "320" => (vec![("format", "mp3"), ("maxBitRate", "320")], "mp3".to_string()),
        "192" => (vec![("format", "mp3"), ("maxBitRate", "192")], "mp3".to_string()),
        // raw is the file just as it sits on the server
        _ => (vec![("format", "raw")], suffix),
    };
    let mut query = server.sign_in(&salt());
    let seconds = best.duration;
    query.push(("id".into(), best.id));
    query.extend(picked.into_iter().map(|(key, value)| (key.to_string(), value.to_string())));
    let url = reqwest::Url::parse_with_params(&server.address("stream"), &query).ok()?;
    Some(Found { url: url.into(), module: module.name.clone(), format, seconds, ..Found::default() })
}

pub(super) async fn check(http: &reqwest::Client, module: &Module) -> Result<String, String> {
    let server = server(module).ok_or("Fill in your server, name and password first.")?;
    ask(http, &server, "ping", &[]).await.map(|_| "Your server answers.".into())
}

fn server(module: &Module) -> Option<Server> {
    let base = tidy_address(&value(module, "server"))?;
    let (user, password) = (value(module, "user").trim().to_string(), value(module, "password"));
    (!user.is_empty() && !password.is_empty()).then_some(Server { base, user, password })
}

// people type the address without its https, with a slash at the end, or paste the whole web page's address
fn tidy_address(typed: &str) -> Option<String> {
    let typed = typed.trim().trim_end_matches('/');
    if typed.is_empty() {
        return None;
    }
    let full = if typed.contains("://") { typed.to_string() } else { format!("{}://{typed}", if is_at_home(typed) { "http" } else { "https" }) };
    let url = reqwest::Url::parse(&full).ok().filter(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())?;
    let path = url.path().trim_end_matches('/');
    let path = path.strip_suffix("/app").or_else(|| path.strip_suffix("/rest")).unwrap_or(path);
    Some(format!("{}{path}", url.origin().ascii_serialization()))
}

// servers on the home network rarely have a certificate
fn is_at_home(address: &str) -> bool {
    let host = address.split(['/', ':']).next().unwrap_or(address);
    host == "localhost" || host.ends_with(".local") || host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_private() || ip.is_loopback())
}

async fn ask(http: &reqwest::Client, server: &Server, what: &str, extra: &[(&str, &str)]) -> Result<Value, String> {
    let mut query = server.sign_in(&salt());
    query.extend(extra.iter().map(|(key, value)| (key.to_string(), value.to_string())));
    // the address carries the sign in, so the error never goes along with what's shown
    let answer = http.get(server.address(what)).query(&query).timeout(ASK_TIMEOUT).send().await.map_err(|_| "Couldn't reach your server. Check its address and that it's on.")?;
    let body = answer.text().await.map_err(|_| "Your server stopped in the middle of its answer.")?;
    let json: Value = serde_json::from_str(&body).map_err(|_| "Something answers there, but it isn't a Navidrome server.")?;
    let inside = json.get("subsonic-response").ok_or("Something answers there, but it isn't a Navidrome server.")?;
    if inside["status"].as_str() == Some("ok") {
        return Ok(inside.clone());
    }
    Err(match inside.pointer("/error/code").and_then(Value::as_i64) {
        Some(40 | 41) => "Your server doesn't know that name and password.".into(),
        _ => "Your server said no. Check it and try again.".into(),
    })
}

fn salt() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

impl Server {
    fn address(&self, what: &str) -> String {
        format!("{}/rest/{what}.view", self.base)
    }

    // the password never travels, only a token made from it and a word that's new each time
    fn sign_in(&self, salt: &str) -> Vec<(String, String)> {
        let token = format!("{:x}", md5::compute(format!("{}{salt}", self.password)));
        [("u", self.user.as_str()), ("t", &token), ("s", salt), ("v", API_VERSION), ("c", CLIENT), ("f", "json")]
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_come_out_the_same_however_they_are_typed() {
        for typed in ["music.example.org", "https://music.example.org/", "https://music.example.org/app/", " music.example.org/rest "] {
            assert_eq!(tidy_address(typed).as_deref(), Some("https://music.example.org"), "{typed}");
        }
        assert_eq!(tidy_address("192.168.1.4:4533").as_deref(), Some("http://192.168.1.4:4533"));
        assert_eq!(tidy_address("https://a.b/music").as_deref(), Some("https://a.b/music"));
        assert!(tidy_address("").is_none() && tidy_address("ftp://a.b").is_none());
    }

    #[test]
    fn the_token_is_the_one_from_the_subsonic_docs() {
        let server = Server { base: "https://a.b".into(), user: "joe".into(), password: "sesame".into() };
        let query = server.sign_in("c19b2d");
        assert!(query.contains(&("t".into(), "26719a1196d2a940705a59634eb18eab".into())));
        assert!(!query.iter().any(|(_, value)| value.contains("sesame")));
    }
}
