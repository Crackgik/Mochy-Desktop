// what the sign in page of each service needs, whichever kind of window shows it

use mochy_core::import::account::{Report, Service};
use std::time::Duration;

// how often the page is looked at while it's open
pub(super) const TICK: Duration = Duration::from_millis(700);

const HOOK: &str = include_str!("hook.js");
const SPOTIFY: &str = include_str!("spotify.js");
const APPLE: &str = include_str!("apple.js");
const YOUTUBE: &str = include_str!("youtube.js");
// where the page is, for the log
pub(super) const SEEN: &str = "mochy-seen";
// opening the liked songs makes spotify's player ask everything that's needed
const SPOTIFY_LIBRARY: &str = "https://open.spotify.com/collection/tracks";

pub(super) struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
}

// what to do with the page after a look at it
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Step {
    Open(&'static str),
    Run(&'static str),
    Tell(Report),
}

pub(super) struct Page {
    service: Service,
    opened_library: bool,
    // the cookies that were passed on last, so they only go once
    told: Option<String>,
    // where it was the last time
    seen: String,
}

fn host(address: &str) -> String {
    let rest = address.strip_prefix("https://").unwrap_or_default();
    rest.split(['/', '?', '#', ':']).next().unwrap_or_default().to_lowercase()
}

// runs before anything on the page does, post is how this window gets words out of a page
pub(super) fn script(service: Service, post: &str) -> String {
    let players = serde_json::json!(service.player_hosts()).to_string();
    HOOK.replacen("PLAYERS", &players, 1).replacen("POST(", &format!("{post}("), 1)
}

// a page may only move on to other web pages, never open another app
#[cfg(any(target_os = "macos", windows, test))]
pub(super) fn may_open(address: &str) -> bool {
    ["https://", "about:", "blob:https://", "data:"].iter().any(|start| address.starts_with(start))
}

impl Page {
    pub fn new(service: Service) -> Self {
        Self { service, opened_library: false, told: None, seen: String::new() }
    }

    // the site and path it's on now, once for every move, without the part of the address that can hold something private
    pub fn moved(&mut self, address: &str) -> Option<Step> {
        let place = address.split(['?', '#']).next().unwrap_or_default().trim_start_matches("https://");
        let place = place.split('/').take(5).collect::<Vec<_>>().join("/");
        if place.is_empty() || place == self.seen {
            return None;
        }
        self.seen = place.clone();
        Some(Step::Tell(Report { name: SEEN.into(), value: place, url: String::new() }))
    }

    pub fn look(&mut self, address: &str, cookies: &[Cookie]) -> Vec<Step> {
        let is_player = self.service.is_player(address);
        match self.service {
            Service::Spotify => {
                // set once someone is signed in, and emptied again when they aren't
                let is_signed_in = cookies.iter().any(|c| c.name == "sp_dc" && !c.value.is_empty());
                let is_done = is_player || (host(address) == "accounts.spotify.com" && address.contains("/status"));
                if is_signed_in && is_done && !self.opened_library {
                    self.opened_library = true;
                    return vec![Step::Open(SPOTIFY_LIBRARY)];
                }
                if is_player { vec![Step::Run(SPOTIFY)] } else { Vec::new() }
            }
            Service::Apple if is_player => std::iter::once(Step::Run(APPLE)).chain(self.tell_cookies(cookies, "music.apple.com", &["media-user-token"])).collect(),
            Service::YouTube if is_player => std::iter::once(Step::Run(YOUTUBE)).chain(self.tell_cookies(cookies, "music.youtube.com", &["SAPISID", "__Secure-3PAPISID"])).collect(),
            _ => Vec::new(),
        }
    }

    // passes on what the site itself would be sent, once one of the cookies that mean signed in is there
    fn tell_cookies(&mut self, cookies: &[Cookie], site: &str, signed_in: &[&str]) -> Option<Step> {
        let belongs = |c: &&Cookie| {
            let domain = c.domain.trim_start_matches('.');
            !c.value.is_empty() && (domain == site || site.ends_with(&format!(".{domain}")))
        };
        let mine: Vec<&Cookie> = cookies.iter().filter(belongs).collect();
        if !mine.iter().any(|c| signed_in.contains(&c.name.as_str())) {
            return None;
        }
        let header = mine.iter().map(|c| format!("{}={}", c.name, c.value)).collect::<Vec<_>>().join("; ");
        if self.told.as_ref() == Some(&header) {
            return None;
        }
        self.told = Some(header.clone());
        Some(Step::Tell(Report { name: "mochy-cookies".into(), value: header, url: format!("https://{site}/") }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(name: &str, value: &str, domain: &str) -> Cookie {
        Cookie { name: name.into(), value: value.into(), domain: domain.into() }
    }

    #[test]
    fn spotifys_library_opens_once_after_signing_in() {
        let mut page = Page::new(Service::Spotify);
        let signed_in = [cookie("sp_dc", "x", ".spotify.com")];
        assert!(page.look("https://accounts.spotify.com/login", &signed_in).is_empty());
        assert_eq!(page.look("https://open.spotify.com/", &[cookie("sp_dc", "", ".spotify.com")]), [Step::Run(SPOTIFY)]);
        assert_eq!(page.look("https://accounts.spotify.com/en/status", &signed_in), [Step::Open(SPOTIFY_LIBRARY)]);
        assert_eq!(page.look(SPOTIFY_LIBRARY, &signed_in), [Step::Run(SPOTIFY)]);
    }

    #[test]
    fn only_the_sites_own_cookies_are_passed_on() {
        let mut page = Page::new(Service::YouTube);
        let cookies = [cookie("SAPISID", "a", ".youtube.com"), cookie("SID", "b", ".google.com"), cookie("x", "c", "music.youtube.com"), cookie("y", "d", "tube.com")];
        assert!(page.look("https://accounts.google.com/", &cookies).is_empty());
        let steps = page.look("https://music.youtube.com/", &cookies);
        assert!(matches!(&steps[..], [Step::Run(YOUTUBE), Step::Tell(report)] if report.value == "SAPISID=a; x=c"));
        assert_eq!(page.look("https://music.youtube.com/", &cookies), [Step::Run(YOUTUBE)]);
        assert_eq!(page.look("https://music.youtube.com/", &cookies[1..]), [Step::Run(YOUTUBE)]);
    }

    #[test]
    fn the_script_only_wakes_up_on_the_player() {
        let script = script(Service::Tidal, "window.ipc.postMessage");
        assert!(script.contains(r#"["listen.tidal.com","tidal.com"].includes(location.hostname)"#) && script.contains("window.ipc.postMessage(JSON"));
        assert!(may_open("https://a.com") && !may_open("spotify:track:1") && !may_open("http://a.com") && !may_open("file:///etc/passwd"));
    }

    #[test]
    fn the_log_never_gets_the_private_part_of_an_address() {
        let mut page = Page::new(Service::YouTube);
        let place = |step: Option<Step>| if let Some(Step::Tell(report)) = step { report.value } else { String::new() };
        assert_eq!(place(page.moved("https://accounts.google.com/v3/signin/identifier?Email=a@b.c#x")), "accounts.google.com/v3/signin/identifier");
        assert!(page.moved("https://accounts.google.com/v3/signin/identifier?other=1").is_none());
        assert_eq!(place(page.moved("https://music.youtube.com/")), "music.youtube.com/");
    }
}
