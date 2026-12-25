// picks playlists and songs out of what spotify's web player gets back, whose shape changes between accounts

use super::credentials::Query;
use super::http::{count, items, names, text};
use super::spotify_api::largest_image;
use super::Listed;
use crate::import::Track;
use serde_json::{json, Map, Value};

// one page of a list, with how long the whole list says it is
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Page {
    pub entries: Vec<Value>,
    pub total: Option<usize>,
}

#[derive(Default)]
pub(super) struct Shelf {
    pub playlists: Vec<Listed>,
    pub liked: Option<usize>,
}

fn library_version(name: &str) -> Option<u32> {
    name.strip_prefix("libraryV")?.parse().ok()
}

// the newest library question, a real one before a guessed one
pub(super) fn library_query(queries: &[Query]) -> Option<&Query> {
    queries.iter().filter(|q| library_version(&q.name).is_some()).max_by_key(|q| (!q.guessed, library_version(&q.name)))
}

pub(super) fn liked_queries(queries: &[Query]) -> Vec<Query> {
    let mut found: Vec<Query> = queries.iter().filter(|q| q.name.contains("LibraryTracks") || q.name.contains("LikedSongs")).cloned().collect();
    found.sort_by_key(|q| (q.guessed, q.name != "fetchLibraryTracks"));
    found
}

pub(super) fn playlist_queries(queries: &[Query]) -> Vec<Query> {
    let mut found: Vec<Query> = queries.iter().filter(|q| q.name.starts_with("fetchPlaylist") && !q.name.contains("Metadata")).cloned().collect();
    let order = ["fetchPlaylistContents", "fetchPlaylist", "fetchPlaylistWithGatedEntityRelations"];
    found.sort_by_key(|q| (q.guessed, order.iter().position(|name| *name == q.name).unwrap_or(order.len())));
    found
}

// asks for the whole library, whatever filter or folder happens to be open in the player
pub(super) fn library_variables(query: &Query, offset: usize) -> Map<String, Value> {
    let mut variables = paged(query, offset);
    for (name, value) in [("filters", json!([])), ("textFilter", json!("")), ("flatten", json!(true)), ("expandedFolders", json!([])), ("folderUri", Value::Null)] {
        if let Some(field) = variables.get_mut(name) {
            *field = value;
        }
    }
    variables
}

// no address means the liked songs
pub(super) fn track_variables(query: &Query, address: Option<&str>, offset: usize) -> Map<String, Value> {
    let mut variables = paged(query, offset);
    if let Some(address) = address {
        variables.insert("uri".into(), json!(address));
    }
    variables
}

fn paged(query: &Query, offset: usize) -> Map<String, Value> {
    let mut variables = query.usual_variables();
    variables.insert("offset".into(), json!(offset));
    variables.insert("limit".into(), json!(query.page_size()));
    variables
}

pub(super) fn library_page(answer: &Value, query: &str) -> Option<Page> {
    let me = answer.pointer("/data/me")?.as_object()?;
    [query, "libraryV3", "libraryV2", "library"].into_iter().find_map(|name| page(me.get(name)?)).or_else(|| me.values().find_map(page))
}

pub(super) fn track_page(answer: &Value, is_liked: bool) -> Option<Page> {
    let places: &[&str] = if is_liked {
        &["/data/me/library/tracks", "/data/me/libraryV3/tracks", "/data/me/tracks"]
    } else {
        &["/data/playlistV2/content", "/data/playlist/content", "/data/playlistV2/tracks", "/data/playlist/tracks"]
    };
    places.iter().find_map(|place| page(answer.pointer(place)?))
}

fn page(list: &Value) -> Option<Page> {
    Some(Page { entries: list.get("items")?.as_array()?.clone(), total: count(list, "/totalCount") })
}

// a page that repeats the one before means the player ignored where to start
pub(super) fn is_last(page: Option<&Page>, before: Option<&Page>, offset: usize, found: usize) -> bool {
    match page {
        None => found == 0,
        Some(page) if page.entries.is_empty() || before.is_some_and(|b| b.entries == page.entries) => true,
        Some(page) => page.total.is_some_and(|total| offset + page.entries.len() >= total),
    }
}

pub(super) fn playlist_id(address: &str) -> Option<&str> {
    let rest = address.strip_prefix("spotify:")?;
    let id = match rest.strip_prefix("user:") {
        Some(owned) => owned.split_once(":playlist:")?.1,
        None => rest.strip_prefix("playlist:")?,
    };
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric())).then_some(id)
}

// finds every playlist at any depth, the address can sit next to the name or one level up
pub(super) fn collect_playlists(value: &Value, above: Option<&str>, shelf: &mut Shelf) {
    let entry = match value {
        Value::Array(list) => return list.iter().for_each(|item| collect_playlists(item, None, shelf)),
        Value::Object(entry) => entry,
        _ => return,
    };
    let address = text(value, "/uri").or(above);
    let is_liked = address.is_some_and(|a| a == "spotify:collection:tracks" || a.ends_with(":collection")) || text(value, "/__typename") == Some("PseudoPlaylist");
    if is_liked {
        shelf.liked = count(value, "/count").or(shelf.liked);
    }
    if let (Some(id), Some(name)) = (address.and_then(playlist_id), text(value, "/name")) {
        if !shelf.playlists.iter().any(|known| known.id == id) {
            shelf.playlists.push(playlist(value, id, name));
        }
        return;
    }
    for (key, child) in entry {
        collect_playlists(child, (key == "data").then(|| text(value, "/_uri")).flatten(), shelf);
    }
}

fn playlist(value: &Value, id: &str, name: &str) -> Listed {
    let owner = ["/ownerV2/data/name", "/owner/display_name", "/owner/name"].iter().find_map(|path| text(value, path));
    let cover = largest_image(items(value, "/images/items/0/sources")).or_else(|| largest_image(items(value, "/images")));
    Listed {
        id: id.to_string(),
        name: name.to_string(),
        songs: count(value, "/content/totalCount").or_else(|| count(value, "/tracks/totalCount")),
        owner: owner.map(str::to_string),
        cover,
        is_liked: false,
    }
}

// finds every song at any depth, leaving podcast episodes out
pub(super) fn collect_tracks(value: &Value, above: Option<&str>, found: &mut Vec<Track>) {
    let entry = match value {
        Value::Array(list) => return list.iter().for_each(|item| collect_tracks(item, None, found)),
        Value::Object(entry) => entry,
        _ => return,
    };
    let address = text(value, "/uri").or(above).unwrap_or_default();
    let kind = text(value, "/__typename").unwrap_or_default();
    if kind == "Episode" || address.starts_with("spotify:episode:") {
        return;
    }
    let is_local = kind == "LocalTrack" || address.starts_with("spotify:local:");
    if is_local || kind == "Track" || address.starts_with("spotify:track:") {
        if let Some(title) = text(value, "/name") {
            found.push(track(value, title));
            return;
        }
    }
    for (key, child) in entry {
        collect_tracks(child, (key == "data").then(|| text(value, "/_uri")).flatten(), found);
    }
}

fn track(value: &Value, title: &str) -> Track {
    let artists = items(value, "/artists/items");
    let written = ["/profile/name", "/data/profile/name", "/name"].iter().map(|path| names(artists, path)).find(|names| !names.is_empty());
    let artist = written.or_else(|| text(value, "/artistName").map(str::to_string));
    let length = ["/trackDuration/totalMilliseconds", "/duration/totalMilliseconds", "/localTrackDuration/totalMilliseconds", "/duration_ms"];
    Track {
        title: title.to_string(),
        artist: artist.unwrap_or_default(),
        album: ["/albumOfTrack/name", "/album/name", "/albumName"].iter().find_map(|path| text(value, path)).map(str::to_string),
        duration_ms: length.iter().find_map(|path| value.pointer(path)?.as_i64()),
        ..Track::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn query(name: &str, guessed: bool, variables: Value) -> Query {
        Query { name: name.into(), hash: "h".into(), variables: variables.as_object().cloned().unwrap_or_default(), url: String::new(), post: true, guessed, seen: Instant::now() }
    }

    #[test]
    fn picks_the_newest_real_question() {
        let queries = [query("libraryV2", false, json!({})), query("libraryV4", true, json!({})), query("libraryV3", false, json!({})), query("libraryVersion", false, json!({}))];
        assert_eq!(library_query(&queries).unwrap().name, "libraryV3");
        let lists = [query("fetchPlaylistMetadata", false, json!({})), query("fetchPlaylist", false, json!({})), query("fetchPlaylistContents", true, json!({}))];
        assert_eq!(playlist_queries(&lists).iter().map(|q| q.name.as_str()).collect::<Vec<_>>(), ["fetchPlaylist", "fetchPlaylistContents"]);
    }

    #[test]
    fn an_open_filter_does_not_hide_playlists() {
        let open = query("libraryV3", false, json!({ "filters": ["Albums"], "textFilter": "x", "limit": 500, "order": "Recents" }));
        let asked = Value::Object(library_variables(&open, 100));
        assert_eq!(asked, json!({ "filters": [], "textFilter": "", "limit": 100, "offset": 100, "order": "Recents" }));
        assert_eq!(track_variables(&open, Some("spotify:playlist:1"), 0)["uri"], "spotify:playlist:1");
    }

    #[test]
    fn finds_playlists_inside_folders_and_counts_the_likes() {
        let answer = json!({ "data": { "me": { "libraryV3": { "totalCount": 3, "items": [
            { "item": { "_uri": "spotify:collection:tracks", "data": { "__typename": "PseudoPlaylist", "count": 42, "name": "Liked Songs", "uri": "spotify:collection:tracks" } } },
            { "item": { "_uri": "spotify:playlist:abc1", "data": { "name": "Drive", "ownerV2": { "data": { "name": "Sam" } }, "images": { "items": [{ "sources": [{ "url": "small", "width": 60 }, { "url": "big", "width": 640 }] }] } } } },
            { "item": { "data": { "name": "Folder", "uri": "spotify:user:me:folder:1", "inside": [{ "uri": "spotify:user:me:playlist:def2", "name": "Old" }] } } },
        ] } } } });
        let mut shelf = Shelf::default();
        collect_playlists(&answer, None, &mut shelf);
        assert_eq!(shelf.liked, Some(42));
        assert_eq!(shelf.playlists.iter().map(|p| (p.id.as_str(), p.name.as_str())).collect::<Vec<_>>(), [("abc1", "Drive"), ("def2", "Old")]);
        assert_eq!((shelf.playlists[0].owner.as_deref(), shelf.playlists[0].cover.as_deref()), (Some("Sam"), Some("big")));
        assert_eq!(library_page(&answer, "libraryV3").unwrap().total, Some(3));
    }

    #[test]
    fn reads_songs_and_leaves_episodes_out() {
        let answer = json!({ "data": { "playlistV2": { "content": { "totalCount": 3, "items": [
            { "itemV2": { "data": { "__typename": "Track", "uri": "spotify:track:1", "name": "One", "artists": { "items": [{ "profile": { "name": "A" } }, { "profile": { "name": "B" } }] }, "albumOfTrack": { "name": "X" }, "trackDuration": { "totalMilliseconds": 1000 } } } },
            { "itemV2": { "data": { "__typename": "Episode", "name": "Talk" } } },
            { "itemV2": { "data": { "__typename": "LocalTrack", "name": "Mine", "artistName": "Me" } } },
        ] } } } });
        let page = track_page(&answer, false).unwrap();
        let mut found = Vec::new();
        page.entries.iter().for_each(|entry| collect_tracks(entry, None, &mut found));
        assert_eq!(found.iter().map(|t| (t.title.as_str(), t.artist.as_str())).collect::<Vec<_>>(), [("One", "A, B"), ("Mine", "Me")]);
        assert_eq!((found[0].album.as_deref(), found[0].duration_ms), (Some("X"), Some(1000)));
        assert!(is_last(Some(&page), None, 0, 2) && is_last(Some(&page), Some(&page), 0, 2) && is_last(None, None, 0, 0));
        let more = Page { total: Some(9), ..page };
        assert!(!is_last(Some(&more), None, 0, 0));
    }

    #[test]
    fn only_real_playlist_addresses_count() {
        assert_eq!(playlist_id("spotify:user:sam:playlist:abc"), Some("abc"));
        for odd in ["spotify:playlist:", "spotify:playlist:a/b", "spotify:album:abc", "playlist:abc"] {
            assert_eq!(playlist_id(odd), None, "{odd}");
        }
    }
}
