// makes the likes and one playlist here match what a sync worked out, as small changes so anything done meanwhile stays

use super::Library;
use crate::youtube::models::SongItem;
use std::collections::HashSet;

impl Library {
    pub async fn match_likes(&self, like: &[SongItem], unlike: &HashSet<String>) -> Result<(), String> {
        if like.is_empty() && unlike.is_empty() {
            return Ok(());
        }
        let mut current = self.data.write().await;
        let mut store = current.clone();
        let now = Self::now_ms();
        for (i, song) in like.iter().enumerate() {
            let entry = Self::upsert_song(&mut store, song);
            if entry.liked_at.is_none() {
                // youtube lists the newest first, and this keeps them in that order
                let at = now - i as i64;
                entry.liked_at = Some(at);
                Self::journal(&mut store, "like", &song.id, at, 0);
            }
        }
        for id in unlike {
            if store.songs.get_mut(id).and_then(|entry| entry.liked_at.take()).is_some() {
                Self::journal(&mut store, "unlike", id, now, 0);
            }
        }
        self.commit(&mut current, store)
    }

    pub async fn match_playlist(&self, id: &str, add: &[SongItem], take_out: &HashSet<String>) -> Result<(), String> {
        if add.is_empty() && take_out.is_empty() {
            return Ok(());
        }
        let mut current = self.data.write().await;
        let mut store = current.clone();
        for song in add {
            Self::upsert_song(&mut store, song);
        }
        let Some(list) = store.playlists.iter_mut().find(|list| list.id == id) else { return Ok(()) };
        list.song_ids.retain(|song| !take_out.contains(song));
        for song in add {
            if !list.song_ids.contains(&song.id) {
                list.song_ids.push(song.id.clone());
            }
        }
        self.commit(&mut current, store)
    }
}
