// bringing music in from somewhere else, the phone app's zip, a csv, or an account on another service

pub mod account;
pub mod csv;
pub mod job;
pub mod matcher;
mod mend;
pub mod phone_zip;

use crate::youtube::models::{ArtistRef, SongItem};
use serde::{Deserialize, Serialize};

// a song as another service names it, before it's known which youtube music song it is
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<i64>,
    pub isrc: Option<String>,
    // already known on youtube, so nothing has to be searched for
    pub video_id: Option<String>,
    pub thumbnail: Option<String>,
    // the whole song when it comes from youtube music itself, with its artists and album still linked
    #[serde(skip_serializing_if = "Option::is_none")]
    pub song: Option<Box<SongItem>>,
}

// one playlist to bring in, and key says which one it was there so a second import adds to the same playlist here
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackList {
    pub key: String,
    pub name: String,
    pub cover: Option<String>,
    pub tracks: Vec<Track>,
}

// everything found in a file or an account
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub liked: Vec<Track>,
    pub playlists: Vec<TrackList>,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.liked.is_empty() && self.playlists.is_empty()
    }

    pub fn songs(&self) -> usize {
        self.liked.len() + self.playlists.iter().map(|p| p.tracks.len()).sum::<usize>()
    }
}

impl From<SongItem> for Track {
    fn from(song: SongItem) -> Self {
        let artist = song.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
        Self { title: song.title.clone(), artist, duration_ms: song.duration.map(|s| s * 1000), video_id: Some(song.id.clone()), song: Some(Box::new(song)), ..Self::default() }
    }
}

impl Track {
    // the song when its youtube id came along, with youtube's own picture if the file had none
    fn known(&self) -> Option<SongItem> {
        if let Some(song) = &self.song {
            return Some((**song).clone());
        }
        let id = self.video_id.clone()?;
        let thumbnail = self.thumbnail.clone().unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"));
        Some(SongItem {
            id,
            title: self.title.clone(),
            artists: matcher::split_artists(&self.artist).into_iter().map(|name| ArtistRef { name, id: None }).collect(),
            album: None,
            duration: self.duration_ms.map(|ms| ms / 1000).filter(|s| *s > 0),
            thumbnail,
            explicit: false,
            music_video_type: None,
            source: None,
        })
    }
}

// true for something that can be a youtube video id, eleven letters, digits, dashes or underscores
pub fn is_video_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
