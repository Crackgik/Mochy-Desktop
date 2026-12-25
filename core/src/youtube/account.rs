// talks to youtube music as a signed in person, with the cookies the sign in window got

use super::client::YouTubeClient;
use super::json::Json;
use super::models::{PlaylistItem, SongItem, YTItem};
use super::renderers;
use crate::import::account::Trouble;
use reqwest::{Client, StatusCode};
use ring::digest::{digest, SHA1_FOR_LEGACY_USE_ONLY};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const YOUTUBE: &str = "YouTube Music";
const HOME: &str = "https://music.youtube.com";
const REMIX: YouTubeClient = YouTubeClient::WEB_REMIX;
// the liked songs, and the podcast episodes saved for later, which isn't music
const LIKED: &str = "LM";
const LATER: &str = "SE";
const MOST_PAGES: usize = 400;
const TRIES: u32 = 3;
// how many songs one edit can carry
const EDITS_AT_ONCE: usize = 100;
// the cookies that sign a request, youtube takes whichever of them there are
const SIGNING: [(&str, &str); 3] = [("SAPISID", "SAPISIDHASH"), ("__Secure-1PAPISID", "SAPISID1PHASH"), ("__Secure-3PAPISID", "SAPISID3PHASH")];

// what stays signed in, kept on this computer only
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Login {
    pub cookie: String,
    pub visitor: Option<String>,
    // set when a channel of the account is used instead of the account itself
    pub channel: Option<String>,
    pub session: Option<String>,
    pub name: Option<String>,
    pub handle: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RemoteSong {
    pub song: SongItem,
    // names this one entry of the playlist, needed for taking it out
    pub entry: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteList {
    pub songs: Vec<RemoteSong>,
    // songs that are in it but can't be played right now, so they don't count as taken out
    pub greyed_out: Vec<String>,
    // the person's own playlist, so it can be changed
    pub is_mine: bool,
    // every entry could be read, so a song that isn't in it really isn't there
    pub is_whole: bool,
}

pub struct YouTubeAccount {
    http: Client,
    login: Login,
}

// true once the cookies belong to someone signed in
pub fn is_signed_in(cookies: &str) -> bool {
    SIGNING.iter().any(|(name, _)| cookie(cookies, name).is_some())
}

fn cookie<'a>(cookies: &'a str, name: &str) -> Option<&'a str> {
    cookies.split(';').filter_map(|pair| pair.trim().split_once('=')).find(|(n, value)| *n == name && !value.is_empty()).map(|(_, value)| value)
}

fn signature(cookies: &str, now: u64) -> Option<String> {
    let sign = |(name, scheme): &(&str, &str)| {
        let text = format!("{now} {} {HOME}", cookie(cookies, name)?);
        let hash: String = digest(&SHA1_FOR_LEGACY_USE_ONLY, text.as_bytes()).as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
        Some(format!("{scheme} {now}_{hash}"))
    };
    let signed: Vec<String> = SIGNING.iter().filter_map(sign).collect();
    (!signed.is_empty()).then(|| signed.join(" "))
}

// reads who's signed in out of the page, none when nobody is
fn login_from_page(page: &str, cookies: &str) -> Option<Login> {
    let settings = page.split("ytcfg.set(").skip(1).filter_map(|rest| serde_json::Deserializer::from_str(rest).into_iter::<Value>().next()?.ok());
    let mut found = serde_json::Map::new();
    for part in settings {
        found.extend(part.as_object().cloned().unwrap_or_default());
    }
    login_from(&Value::Object(found), cookies)
}

// the same settings, however they were read
fn login_from(found: &Value, cookies: &str) -> Option<Login> {
    if found.get("LOGGED_IN").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let text = |name: &str| match found.get(name)? {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    };
    // both halves are only there when a channel is used, and then the first one is the channel
    let channel = text("DATASYNC_ID").and_then(|id| id.split_once("||").filter(|(_, person)| !person.is_empty()).map(|(channel, _)| channel.to_string()));
    Some(Login {
        cookie: cookies.to_string(),
        visitor: text("VISITOR_DATA"),
        channel: text("DELEGATED_SESSION_ID").or(channel),
        session: text("SESSION_INDEX"),
        ..Login::default()
    })
}

fn offline(_: reqwest::Error) -> Trouble {
    Trouble::Offline(format!("Couldn't reach {YOUTUBE}. Check your connection and try again."))
}

fn signed_out() -> Trouble {
    Trouble::SignedOut(format!("{YOUTUBE} signed you out. Sign in again."))
}

fn unreadable() -> Trouble {
    Trouble::Other(format!("{YOUTUBE} sent something Mochy couldn't read."))
}

impl YouTubeAccount {
    pub fn new(login: Login) -> Self {
        let http = Client::builder().connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(30)).build();
        Self { http: http.expect("the http client starts"), login }
    }

    // seen is what the page in the sign in window said about itself, and none comes back when nobody is signed in yet
    pub async fn sign_in(cookies: &str, seen: &Value) -> Result<Option<Self>, Trouble> {
        let login = match login_from(seen, cookies) {
            Some(login) => Some(login),
            None => Self::look_up(cookies).await?,
        };
        let Some(login) = login else { return Ok(None) };
        let mut account = Self::new(login);
        let (name, handle) = account.who().await?;
        account.login.name = name;
        account.login.handle = handle;
        Ok(Some(account))
    }

    // opens the front page with the cookies to see whose they are
    async fn look_up(cookies: &str) -> Result<Option<Login>, Trouble> {
        let account = Self::new(Login { cookie: cookies.to_string(), ..Login::default() });
        let page = account.http.get(format!("{HOME}/")).header("Cookie", cookies).header("User-Agent", REMIX.user_agent).header("Accept-Language", "en-US,en;q=0.9");
        let page = page.send().await.map_err(offline)?.text().await.map_err(offline)?;
        Ok(login_from_page(&page, cookies))
    }

    pub fn login(&self) -> &Login {
        &self.login
    }

    // the name and handle on the account, and someone without either of them is still signed in
    async fn who(&self) -> Result<(Option<String>, Option<String>), Trouble> {
        let answer = self.ask("account/account_menu", json!({ "deviceTheme": "DEVICE_THEME_SELECTED", "userInterfaceTheme": "USER_INTERFACE_THEME_DARK" }), &[]).await?;
        let popup = answer.get("actions").first().get("openPopupAction").get("popup");
        let header = popup.get("multiPageMenuRenderer").get("header").get("activeAccountHeaderRenderer");
        Ok((header.get("accountName").text(), header.get("channelHandle").text().or_else(|| header.get("email").text())))
    }

    async fn ask(&self, endpoint: &str, mut body: Value, query: &[(&str, &str)]) -> Result<Json, Trouble> {
        let mut context = REMIX.context(self.login.visitor.as_deref());
        if let Some(channel) = &self.login.channel {
            context["user"] = json!({ "onBehalfOfUser": channel });
        }
        body["context"] = context;
        for attempt in 0..TRIES {
            let answer = self.request(endpoint, query).json(&body).send().await.map_err(offline)?;
            match answer.status() {
                StatusCode::UNAUTHORIZED => return Err(signed_out()),
                StatusCode::TOO_MANY_REQUESTS | StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE => tokio::time::sleep(Duration::from_secs(2 << attempt)).await,
                status if status.is_success() => {
                    let answer = Json::from_slice(&answer.bytes().await.map_err(offline)?).map_err(|_| unreadable())?;
                    return if is_logged_out(&answer) { Err(signed_out()) } else { Ok(answer) };
                }
                StatusCode::NOT_FOUND => return Err(Trouble::Other(format!("{YOUTUBE} doesn't have this anymore."))),
                status => return Err(Trouble::Other(format!("{YOUTUBE} answered with an error ({}).", status.as_u16()))),
            }
        }
        Err(Trouble::Other(format!("{YOUTUBE} is busy right now. Try again in a minute.")))
    }

    fn request(&self, endpoint: &str, query: &[(&str, &str)]) -> reqwest::RequestBuilder {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
        let mut request = self.http.post(format!("{HOME}/youtubei/v1/{endpoint}")).query(&[("prettyPrint", "false")]).query(query);
        let fixed = [
            ("User-Agent", REMIX.user_agent),
            ("Accept-Language", "en-US,en;q=0.9"),
            ("X-Goog-Api-Format-Version", REMIX.api_format_version),
            ("X-YouTube-Client-Name", REMIX.id),
            ("X-YouTube-Client-Version", REMIX.version),
            ("Origin", HOME),
            ("X-Origin", HOME),
            ("Referer", "https://music.youtube.com/"),
        ];
        for (name, value) in fixed {
            request = request.header(name, value);
        }
        let login = &self.login;
        // which of the browser's accounts it is, a channel without a number counts as the first one
        let index = login.session.clone().or_else(|| login.channel.as_ref().map(|_| "0".to_string()));
        let personal = [("Cookie", Some(login.cookie.clone())), ("Authorization", signature(&login.cookie, now)), ("X-Goog-Visitor-Id", login.visitor.clone()), ("X-Goog-AuthUser", index), ("X-Goog-PageId", login.channel.clone())];
        for (name, value) in personal {
            if let Some(value) = value {
                request = request.header(name, value);
            }
        }
        request
    }

    // the playlists in the account's library, its own and the ones it saved
    pub async fn playlists(&self) -> Result<Vec<PlaylistItem>, Trouble> {
        let mut answer = self.ask("browse", json!({ "browseId": "FEmusic_liked_playlists" }), &[]).await?;
        let mut found: Vec<PlaylistItem> = Vec::new();
        for _ in 0..MOST_PAGES {
            let Some(grid) = grid(&answer) else { break };
            for list in grid.get("items").children("musicTwoRowItemRenderer").into_iter().filter_map(renderers::two_row_item) {
                if let YTItem::Playlist(list) = list {
                    if ![LIKED, LATER].contains(&list.id.as_str()) && !found.iter().any(|known| known.id == list.id) {
                        found.push(list);
                    }
                }
            }
            let Some(next) = grid.continuation().or_else(|| grid.get("items").continuation()) else { break };
            answer = self.next_page(&next).await?;
        }
        Ok(found)
    }

    async fn next_page(&self, token: &str) -> Result<Json, Trouble> {
        self.ask("browse", json!({}), &[("continuation", token), ("ctoken", token)]).await
    }

    pub async fn liked(&self) -> Result<RemoteList, Trouble> {
        self.playlist(LIKED).await
    }

    // reads a playlist to its very end or not at all, since half of one would look like songs were taken out
    pub async fn playlist(&self, id: &str) -> Result<RemoteList, Trouble> {
        let mut answer = self.ask("browse", json!({ "browseId": format!("VL{}", id.trim_start_matches("VL")) }), &[]).await?;
        let mut list = RemoteList { is_mine: is_editable(&answer), is_whole: true, ..RemoteList::default() };
        let mut asked: HashSet<String> = HashSet::new();
        for _ in 0..MOST_PAGES {
            let Some((rows, next)) = rows(&answer) else {
                // an own playlist without songs has no list at all, anything else is an answer that got lost
                return if asked.is_empty() && list.is_mine { Ok(list) } else { Err(unreadable()) };
            };
            rows.into_iter().for_each(|row| list.take(row));
            let Some(next) = next else { return Ok(list) };
            if !asked.insert(next.clone()) {
                break;
            }
            answer = self.next_page(&next).await?;
        }
        Err(unreadable())
    }

    pub async fn like(&self, song: &str, is_liked: bool) -> Result<(), Trouble> {
        let endpoint = if is_liked { "like/like" } else { "like/removelike" };
        self.ask(endpoint, json!({ "target": { "videoId": song } }), &[]).await.map(|_| ())
    }

    // makes a playlist only its owner can see
    pub async fn create_playlist(&self, name: &str) -> Result<String, Trouble> {
        let answer = self.ask("playlist/create", json!({ "title": name, "privacyStatus": "PRIVATE" }), &[]).await?;
        answer.get("playlistId").string().ok_or_else(unreadable)
    }

    pub async fn add(&self, playlist: &str, songs: &[String]) -> Result<(), Trouble> {
        self.edit(playlist, songs.iter().map(|id| json!({ "action": "ACTION_ADD_VIDEO", "addedVideoId": id, "dedupeOption": "DEDUPE_OPTION_SKIP" })).collect()).await
    }

    // songs with the name of their entry
    pub async fn take_out(&self, playlist: &str, songs: &[(String, String)]) -> Result<(), Trouble> {
        self.edit(playlist, songs.iter().map(|(id, entry)| json!({ "action": "ACTION_REMOVE_VIDEO", "removedVideoId": id, "setVideoId": entry })).collect()).await
    }

    async fn edit(&self, playlist: &str, actions: Vec<Value>) -> Result<(), Trouble> {
        for actions in actions.chunks(EDITS_AT_ONCE) {
            let answer = self.ask("browse/edit_playlist", json!({ "playlistId": playlist.trim_start_matches("VL"), "actions": actions }), &[]).await?;
            if answer.get("status").str() != Some("STATUS_SUCCEEDED") {
                return Err(Trouble::Other(format!("{YOUTUBE} didn't take the change to this playlist.")));
            }
        }
        Ok(())
    }
}

// an ended session still answers, only with everything personal missing and a word that says so
fn is_logged_out(answer: &Json) -> bool {
    let words = answer.get("responseContext").get("serviceTrackingParams").array();
    words.iter().flat_map(|service| service.get("params").array()).any(|word| word.get("key").str() == Some("logged_in") && word.get("value").str() == Some("0"))
}

fn grid(answer: &Json) -> Option<&Json> {
    let more = answer.get("continuationContents").get("gridContinuation");
    if more.exists() {
        return Some(more);
    }
    let sections = answer.get("contents").get("singleColumnBrowseResultsRenderer").get("tabs").first().get("tabRenderer").get("content").get("sectionListRenderer").get("contents");
    let direct = sections.children("gridRenderer").into_iter().next();
    direct.or_else(|| sections.children("itemSectionRenderer").into_iter().find_map(|section| section.get("contents").children("gridRenderer").into_iter().next()))
}

fn list_header(answer: &Json) -> &Json {
    answer.get("contents").get("twoColumnBrowseResultsRenderer").get("tabs").first().get("tabRenderer").get("content").get("sectionListRenderer").get("contents").first()
}

fn is_editable(answer: &Json) -> bool {
    list_header(answer).get("musicEditablePlaylistDetailHeaderRenderer").exists()
}

// the songs of one page and where the next one is
fn rows(answer: &Json) -> Option<(Vec<&Json>, Option<String>)> {
    const ROW: &str = "musicResponsiveListItemRenderer";
    let appended = answer.get("onResponseReceivedActions").first().get("appendContinuationItemsAction").get("continuationItems");
    if appended.exists() {
        return Some((appended.children(ROW), appended.continuation()));
    }
    let more = answer.get("continuationContents").get("musicPlaylistShelfContinuation");
    let sections = answer.get("contents").get("twoColumnBrowseResultsRenderer").get("secondaryContents").get("sectionListRenderer").get("contents");
    let shelf = if more.exists() { more } else { sections.children("musicPlaylistShelfRenderer").into_iter().next()? };
    let contents = shelf.get("contents");
    Some((contents.children(ROW), contents.continuation().or_else(|| shelf.continuation())))
}

impl RemoteList {
    fn take(&mut self, row: &Json) {
        if let Some(song) = remote_song(row) {
            self.songs.push(song);
        } else if let Some(id) = greyed_out(row) {
            self.greyed_out.push(id);
        } else {
            self.is_whole = false;
        }
    }
}

// a song that can't be played has no link to it, but its entry or its like button still says which one it is
fn greyed_out(row: &Json) -> Option<String> {
    let buttons = row.get("menu").get("menuRenderer").get("topLevelButtons").children("likeButtonRenderer");
    let liked = buttons.into_iter().find_map(|button| button.get("target").get("videoId").string());
    row.get("playlistItemData").get("videoId").string().or(liked)
}

fn remote_song(row: &Json) -> Option<RemoteSong> {
    let song = renderers::list_item(row, None)?.song().cloned()?;
    Some(RemoteSong { song, entry: row.get("playlistItemData").get("playlistSetVideoId").string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const COOKIES: &str = "PREF=a; SAPISID=abc/def; __Secure-3PAPISID=abc/def; SID=x";

    #[test]
    fn signs_with_every_cookie_there_is() {
        let signed = signature(COOKIES, 1_700_000_000).unwrap();
        let hash = "SAPISIDHASH 1700000000_";
        assert!(signed.starts_with(hash) && signed.contains(" SAPISID3PHASH 1700000000_") && !signed.contains("1PHASH"));
        assert_eq!(signed[hash.len()..].split(' ').next().unwrap().len(), 40);
        assert!(is_signed_in(COOKIES) && !is_signed_in("PREF=a; SAPISID=") && signature("PREF=a", 1).is_none());
    }

    #[test]
    fn reads_who_is_signed_in_from_the_page() {
        let page = r#"<script>ytcfg.set({"LOGGED_IN":true,"VISITOR_DATA":"Cgt","SESSION_INDEX":"0"});</script><script>ytcfg.set({"DATASYNC_ID":"chan||person"}); more()</script>"#;
        let login = login_from_page(page, COOKIES).unwrap();
        assert_eq!((login.visitor.as_deref(), login.channel.as_deref(), login.session.as_deref()), (Some("Cgt"), Some("chan"), Some("0")));
        let alone = login_from_page(&page.replace("chan||person", "person||"), COOKIES).unwrap();
        assert_eq!(alone.channel, None);
        assert!(login_from_page(&page.replace("true", "false"), COOKIES).is_none());
    }

    fn row(id: &str, entry: &str) -> Value {
        json!({ "musicResponsiveListItemRenderer": {
            "playlistItemData": { "videoId": id, "playlistSetVideoId": entry },
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Song", "navigationEndpoint": { "watchEndpoint": { "videoId": id } } }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Artist" }] } } },
            ],
        } })
    }

    #[test]
    fn reads_songs_with_their_entries_and_the_next_page() {
        let next = json!({ "continuationItemRenderer": { "continuationEndpoint": { "continuationCommand": { "token": "more" } } } });
        let answer = Json(json!({ "contents": { "twoColumnBrowseResultsRenderer": {
            "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": { "contents": [{ "musicEditablePlaylistDetailHeaderRenderer": { "x": 1 } }] } } } }],
            "secondaryContents": { "sectionListRenderer": { "contents": [{ "musicPlaylistShelfRenderer": { "contents": [row("aaaaaaaaaaa", "E1"), next] } }] } },
        } } }));
        let (songs, token) = rows(&answer).unwrap();
        assert_eq!((songs.len(), token.as_deref()), (1, Some("more")));
        let song = remote_song(songs[0]).unwrap();
        assert_eq!((song.song.id.as_str(), song.entry.as_deref()), ("aaaaaaaaaaa", Some("E1")));
        assert!(is_editable(&answer));
        let last = Json(json!({ "onResponseReceivedActions": [{ "appendContinuationItemsAction": { "continuationItems": [row("bbbbbbbbbbb", "E2")] } }] }));
        assert_eq!(rows(&last).unwrap().1, None);
        assert!(rows(&Json(json!({}))).is_none());
    }

    #[test]
    fn a_greyed_out_song_still_counts_as_there() {
        let mut list = RemoteList { is_whole: true, ..RemoteList::default() };
        list.take(&Json(json!({ "menu": { "menuRenderer": { "topLevelButtons": [{ "likeButtonRenderer": { "target": { "videoId": "ccccccccccc" } } }] } } })));
        assert_eq!((list.greyed_out.as_slice(), list.is_whole), (["ccccccccccc".to_string()].as_slice(), true));
        list.take(&Json(json!({ "flexColumns": [] })));
        assert!(!list.is_whole && list.songs.is_empty());
    }

    #[test]
    fn notices_an_ended_session() {
        let answer = |value: &str| Json(json!({ "responseContext": { "serviceTrackingParams": [{ "params": [{ "key": "logged_in", "value": value }] }] } }));
        assert!(is_logged_out(&answer("0")) && !is_logged_out(&answer("1")) && !is_logged_out(&Json(json!({}))));
    }

    // asks the real youtube music without an account, so it only runs by hand
    #[tokio::test]
    #[ignore]
    async fn made_up_cookies_are_nobody() {
        assert!(YouTubeAccount::sign_in(COOKIES, &Value::Null).await.unwrap().is_none());
        let account = YouTubeAccount::new(Login { cookie: COOKIES.into(), ..Login::default() });
        assert!(matches!(account.playlists().await, Err(Trouble::SignedOut(_))));
    }
}
