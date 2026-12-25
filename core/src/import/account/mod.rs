// signing in to another music service and reading what's saved there, the sign in page itself is shown by the app and only reports back here

mod apple;
mod credentials;
mod http;
mod spotify;
mod spotify_api;
mod spotify_pages;
mod tidal;
mod youtube;

use super::{Track, TrackList};
use credentials::Credentials;
use http::Http;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedReceiver;

// how soon a sign in that failed for no clear reason is tried again
const TRY_AGAIN: Duration = Duration::from_secs(5);
// how long signing in may keep going wrong before the person hears why
const LONGEST_TROUBLE: Duration = Duration::from_secs(25);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Service {
    Spotify,
    Apple,
    Tidal,
    YouTube,
}

impl Service {
    pub const ALL: [Self; 4] = [Self::Spotify, Self::Apple, Self::Tidal, Self::YouTube];

    pub fn key(self) -> &'static str {
        match self {
            Self::Spotify => "spotify",
            Self::Apple => "apple",
            Self::Tidal => "tidal",
            Self::YouTube => "youtube",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|service| service.key() == key)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify",
            Self::Apple => "Apple Music",
            Self::Tidal => "Tidal",
            Self::YouTube => "YouTube Music",
        }
    }

    // the page the sign in window opens on
    pub fn login_url(self) -> &'static str {
        match self {
            Self::Spotify => "https://accounts.spotify.com/login?continue=https%3A%2F%2Fopen.spotify.com%2F",
            Self::Apple => "https://music.apple.com/",
            Self::Tidal => "https://listen.tidal.com/login",
            Self::YouTube => "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F",
        }
    }

    // the only pages whose requests are listened to, so nothing typed on a sign in page is ever seen
    pub fn player_hosts(self) -> &'static [&'static str] {
        match self {
            Self::Spotify => &["open.spotify.com"],
            Self::Apple => &["music.apple.com"],
            Self::Tidal => &["listen.tidal.com", "tidal.com"],
            Self::YouTube => &["music.youtube.com"],
        }
    }

    // where those pages send the signed in requests to
    fn api_domain(self) -> &'static str {
        match self {
            Self::Spotify => "spotify.com",
            Self::Apple => "apple.com",
            Self::Tidal => "tidal.com",
            Self::YouTube => "youtube.com",
        }
    }

    // true for a page of the player itself, compared as a whole host so a look-alike address never passes
    pub fn is_player(self, address: &str) -> bool {
        host_of(address).is_some_and(|host| self.player_hosts().contains(&host.as_str()))
    }

    fn is_api(self, address: &str) -> bool {
        host_of(address).is_some_and(|host| host == self.api_domain() || host.ends_with(&format!(".{}", self.api_domain())))
    }
}

fn host_of(address: &str) -> Option<String> {
    let address = url::Url::parse(address).ok()?;
    (address.scheme() == "https" && address.port_or_known_default() == Some(443)).then(|| address.host_str().map(|h| h.trim_end_matches('.').to_lowercase())).flatten()
}

// something the sign in window saw, a header the player sent or its cookies
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub name: String,
    pub value: String,
    pub url: String,
}

// a playlist in the account, ready to be ticked
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub songs: Option<usize>,
    // whose it is, when it isn't just the person's own
    pub owner: Option<String>,
    pub cover: Option<String>,
    // goes into the liked songs here instead of becoming a playlist
    pub is_liked: bool,
}

// why something didn't work
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    // the session ended, so it needs a new sign in
    SignedOut(String),
    // worth trying again after this long
    Later(Duration),
    // nothing answered at all, so it says nothing about the account
    Offline(String),
    Other(String),
}

impl Trouble {
    pub fn message(&self) -> String {
        match self {
            Self::SignedOut(message) | Self::Offline(message) | Self::Other(message) => message.clone(),
            Self::Later(_) => "It's taking a break from answering. Try again in a minute.".into(),
        }
    }
}

// a signed in account, kept only for as long as its import takes
pub struct Account {
    pub service: Service,
    pub name: Option<String>,
    source: Source,
}

enum Source {
    Spotify(Box<spotify::Player>),
    SpotifyApi(spotify_api::Api),
    Apple(apple::Library),
    Tidal(tidal::Library),
    YouTube(Box<crate::youtube::account::YouTubeAccount>),
}

impl Account {
    pub async fn playlists(&self) -> Result<Vec<Listed>, Trouble> {
        match &self.source {
            Source::Spotify(player) => player.playlists().await,
            Source::SpotifyApi(api) => api.playlists().await,
            Source::Apple(library) => library.playlists().await,
            Source::Tidal(library) => library.playlists().await,
            Source::YouTube(account) => youtube::playlists(account).await,
        }
    }

    pub async fn tracks(&self, list: &Listed) -> Result<Vec<Track>, Trouble> {
        match &self.source {
            Source::Spotify(player) => player.tracks(list).await,
            Source::SpotifyApi(api) => api.tracks(list).await,
            Source::Apple(library) => library.tracks(list).await,
            Source::Tidal(library) => library.tracks(list).await,
            Source::YouTube(account) => youtube::tracks(account, list).await,
        }
    }

    // what keeps the youtube account signed in for syncing, none for the other services
    pub fn youtube_login(&self) -> Option<crate::youtube::account::Login> {
        if let Source::YouTube(account) = &self.source { Some(account.login().clone()) } else { None }
    }
}

// the account that's kept signed in for syncing can be read from like any other
impl From<crate::youtube::account::YouTubeAccount> for Account {
    fn from(account: crate::youtube::account::YouTubeAccount) -> Self {
        Self { service: Service::YouTube, name: account.login().name.clone(), source: Source::YouTube(Box::new(account)) }
    }
}

impl Listed {
    pub fn into_list(self, tracks: Vec<Track>) -> TrackList {
        // apple lends out pictures of someone's own playlists at links that stop working after a while
        let cover = self.cover.filter(|url| !url.contains("blobstore"));
        TrackList { key: self.id, name: self.name, cover, tracks }
    }
}

// listens to the sign in window until what it saw belongs to a signed in account, none when the window was closed first
pub async fn sign_in(service: Service, reports: &mut UnboundedReceiver<Report>, note: fn(&str)) -> Result<Option<Account>, Trouble> {
    let http = Http::new();
    let mut credentials = Credentials::new(service);
    let mut wait: Option<Duration> = None;
    let mut wrong_since: Option<Instant> = None;
    let mut noted = String::new();
    loop {
        let report = match wait {
            Some(wait) => tokio::time::timeout(wait, reports.recv()).await,
            None => Ok(reports.recv().await),
        };
        match report {
            Ok(Some(report)) => {
                credentials.take(report);
                while let Ok(report) = reports.try_recv() {
                    credentials.take(report);
                }
            }
            Ok(None) => return Ok(None),
            // nothing new came in, so it's simply time to try again
            Err(_) => {}
        }
        let connected = connect(service, &http, &mut credentials).await;
        let so_far = format!("{}, {}", credentials.in_short(), outcome(&connected));
        if so_far != noted {
            note(&format!("[sign in] {} has {so_far}", service.name()));
            noted = so_far;
        }
        wait = match connected {
            Ok(Some(account)) => return Ok(Some(account)),
            Ok(None) => {
                wrong_since = None;
                None
            }
            Err(Trouble::Later(pause)) => {
                // apple's page reports all the time, which would talk right over the break it asked for
                if service == Service::Apple {
                    tokio::time::sleep(pause).await;
                }
                Some(pause)
            }
            Err(trouble) => {
                if wrong_since.get_or_insert_with(Instant::now).elapsed() > LONGEST_TROUBLE {
                    return Err(trouble);
                }
                Some(TRY_AGAIN)
            }
        };
    }
}

fn outcome(connected: &Result<Option<Account>, Trouble>) -> String {
    match connected {
        Ok(Some(_)) => "it worked".into(),
        Ok(None) => "no account yet".into(),
        Err(trouble) => trouble.message(),
    }
}

async fn connect(service: Service, http: &Http, credentials: &mut Credentials) -> Result<Option<Account>, Trouble> {
    match service {
        Service::Spotify => spotify::connect(http, credentials).await,
        Service::Apple => apple::connect(http, credentials).await,
        Service::Tidal => tidal::connect(http, credentials).await,
        Service::YouTube => youtube::connect(credentials).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_real_player_is_listened_to() {
        assert!(Service::Spotify.is_player("https://open.spotify.com/collection/tracks"));
        for fake in ["https://open.spotify.com.evil.com/", "http://open.spotify.com/", "https://accounts.spotify.com/login", "https://evil.com/?https://open.spotify.com", "https://open.spotify.com:8443/"] {
            assert!(!Service::Spotify.is_player(fake), "{fake}");
        }
        assert!(Service::Apple.is_api("https://amp-api.music.apple.com/v1/me") && !Service::Apple.is_api("https://notapple.com/"));
        assert!(Service::ALL.into_iter().all(|s| Service::from_key(s.key()) == Some(s)));
    }

    #[tokio::test]
    async fn closing_the_window_ends_the_sign_in() {
        let (tell, mut reports) = tokio::sync::mpsc::unbounded_channel();
        tell.send(Report { name: "authorization".into(), value: "Bearer short".into(), url: "https://api.spotify.com/v1".into() }).unwrap();
        drop(tell);
        assert!(sign_in(Service::Spotify, &mut reports, |_| {}).await.unwrap().is_none());
    }
}
