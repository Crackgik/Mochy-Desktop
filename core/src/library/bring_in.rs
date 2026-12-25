// takes in what an import brought, only ever adding to the library and never taking anything out of it

use super::{Library, LocalPlaylist, PlayEvent, StoreData, MAX_EVENTS};
use crate::youtube::models::SongItem;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

// where an imported playlist came from, kept on it so importing again adds to it instead of making a second one
const CAME_FROM: &str = "importedFrom";
// the playlist it stays in step with on youtube music
const ON_YOUTUBE: &str = "youtubeId";

// a playlist that should exist here
#[derive(Clone, Debug, Default)]
pub struct NewList {
    pub key: String,
    pub name: String,
    pub description: Option<String>,
    pub cover: Option<String>,
    pub youtube_id: Option<String>,
}

// one load of songs for the likes or for one playlist
#[derive(Clone, Debug, Default)]
pub struct Arrival {
    // none for the liked songs
    pub list: Option<NewList>,
    pub songs: Vec<SongItem>,
    // when each was liked, only read for the likes
    pub liked_at: Vec<i64>,
    // more songs the library should know about, without liking them or putting them anywhere
    pub known: Vec<SongItem>,
    // song, when it was played and how long it was heard
    pub plays: Vec<(String, i64, i64)>,
    // the paired devices should hear about these likes too
    pub tell_devices: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Brought {
    pub liked: usize,
    pub playlists: usize,
    pub in_playlists: usize,
    pub plays: usize,
}

impl std::ops::AddAssign for Brought {
    fn add_assign(&mut self, more: Self) {
        self.liked += more.liked;
        self.playlists += more.playlists;
        self.in_playlists += more.in_playlists;
        self.plays += more.plays;
    }
}

impl LocalPlaylist {
    pub fn came_from(&self) -> Option<&str> {
        self.extra.get(CAME_FROM)?.as_str()
    }

    pub fn youtube_id(&self) -> Option<&str> {
        self.extra.get(ON_YOUTUBE)?.as_str()
    }
}

impl Library {
    // everything goes in with one save, so a failed one leaves the library as it was
    pub async fn bring_in(&self, arrivals: Vec<Arrival>) -> Result<Brought, String> {
        let mut current = self.data.write().await;
        let mut store = current.clone();
        let mut brought = Brought::default();
        for arrival in arrivals {
            for song in arrival.songs.iter().chain(&arrival.known) {
                Self::upsert_song(&mut store, song);
            }
            match &arrival.list {
                Some(list) => fill_list(&mut store, list, &arrival.songs, &mut brought),
                None => like_all(&mut store, &arrival, &mut brought),
            }
            brought.plays += add_plays(&mut store, arrival.plays);
        }
        self.commit(&mut current, store)?;
        Ok(brought)
    }

    // ties a playlist here to one on youtube music, or lets go of it
    pub async fn link_to_youtube(&self, id: &str, youtube_id: Option<&str>) -> Result<(), String> {
        let mut current = self.data.write().await;
        let mut store = current.clone();
        let Some(list) = store.playlists.iter_mut().find(|p| p.id == id) else { return Ok(()) };
        match youtube_id {
            Some(youtube_id) => list.extra.insert(ON_YOUTUBE.into(), Value::from(youtube_id)),
            None => list.extra.remove(ON_YOUTUBE),
        };
        self.commit(&mut current, store)
    }
}

fn like_all(store: &mut StoreData, arrival: &Arrival, brought: &mut Brought) {
    let now = Library::now_ms();
    for (i, song) in arrival.songs.iter().enumerate() {
        let at = arrival.liked_at.get(i).copied().filter(|at| *at > 0).unwrap_or(now - i as i64);
        let Some(entry) = store.songs.get_mut(&song.id).filter(|e| e.liked_at.is_none()) else { continue };
        entry.liked_at = Some(at);
        brought.liked += 1;
        if arrival.tell_devices && Library::journaled(song) {
            Library::journal(store, "like", &song.id, at, 0);
        }
    }
}

fn fill_list(store: &mut StoreData, list: &NewList, songs: &[SongItem], brought: &mut Brought) {
    let linked = |p: &LocalPlaylist| list.youtube_id.is_some() && p.youtube_id() == list.youtube_id.as_deref();
    let at = store.playlists.iter().position(|p| p.came_from() == Some(&list.key) || linked(p)).unwrap_or_else(|| {
        brought.playlists += 1;
        store.playlists.push(make_list(list));
        store.playlists.len() - 1
    });
    let playlist = &mut store.playlists[at];
    let mut have: HashSet<String> = playlist.song_ids.iter().cloned().collect();
    for song in songs {
        if have.insert(song.id.clone()) {
            playlist.song_ids.push(song.id.clone());
            brought.in_playlists += 1;
        }
    }
}

fn make_list(list: &NewList) -> LocalPlaylist {
    let mut extra = HashMap::from([(CAME_FROM.to_string(), Value::from(list.key.as_str()))]);
    if let Some(id) = &list.youtube_id {
        extra.insert(ON_YOUTUBE.into(), Value::from(id.as_str()));
    }
    LocalPlaylist {
        id: super::new_playlist_id(),
        name: list.name.clone(),
        created_at: Library::now_ms(),
        song_ids: Vec::new(),
        // a whole library arriving would push everything else off the home page
        is_pinned: false,
        cover: list.cover.clone(),
        description: list.description.clone(),
        extra,
    }
}

// plays already here are left alone, so the same file can come in twice
fn add_plays(store: &mut StoreData, plays: Vec<(String, i64, i64)>) -> usize {
    if plays.is_empty() {
        return 0;
    }
    let mut have: HashSet<(String, i64)> = store.events.iter().map(|e| (e.song_id.clone(), e.played_at)).collect();
    let mut added = 0;
    for (id, at, heard) in plays {
        let Some(entry) = store.songs.get_mut(&id) else { continue };
        if !have.insert((id.clone(), at)) {
            continue;
        }
        entry.play_count += 1;
        entry.last_played_at = entry.last_played_at.max(Some(at));
        store.events.push(PlayEvent { song_id: id, played_at: at, play_time: heard });
        added += 1;
    }
    store.events.sort_by_key(|e| e.played_at);
    let too_many = store.events.len().saturating_sub(MAX_EVENTS);
    store.events.drain(..too_many);
    added
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::matcher::tests::song;

    fn songs(ids: &[&str]) -> Vec<SongItem> {
        ids.iter().map(|id| song(id, id, "Someone", 180)).collect()
    }

    fn library(name: &str) -> (std::sync::Arc<Library>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("mochy-bring-in-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (Library::open(dir.join("Library.json")), dir)
    }

    #[tokio::test]
    async fn the_same_import_twice_changes_nothing_the_second_time() {
        let (library, dir) = library("twice");
        let list = NewList { key: "csv:Road trip".into(), name: "Road trip".into(), ..NewList::default() };
        let load = vec![
            Arrival { songs: songs(&["a", "b"]), plays: vec![("a".into(), 1000, 5), ("missing".into(), 1000, 5)], tell_devices: true, ..Arrival::default() },
            Arrival { list: Some(list), songs: songs(&["b", "c", "b"]), ..Arrival::default() },
        ];
        let first = library.bring_in(load.clone()).await.unwrap();
        assert_eq!(first, Brought { liked: 2, playlists: 1, in_playlists: 2, plays: 1 });
        assert_eq!(library.bring_in(load).await.unwrap(), Brought::default());
        let snapshot = library.snapshot().await;
        assert_eq!(snapshot.liked_songs.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(library.journal_since(0).await.0.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn a_playlist_tied_to_youtube_is_found_again_by_that() {
        let (library, dir) = library("tied");
        let made = library.create_playlist("own".into(), "Mine".into(), None, None).await.unwrap();
        library.link_to_youtube(&made.id, Some("PL1")).await.unwrap();
        let list = NewList { key: "youtube:PL1".into(), name: "Mine there".into(), youtube_id: Some("PL1".into()), ..NewList::default() };
        let brought = library.bring_in(vec![Arrival { list: Some(list), songs: songs(&["a"]), ..Arrival::default() }]).await.unwrap();
        assert_eq!((brought.playlists, brought.in_playlists), (0, 1));
        // what ties it survives closing the app
        let again = Library::open(dir.join("Library.json"));
        assert_eq!(again.own_playlists().await[0].0.youtube_id(), Some("PL1"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
