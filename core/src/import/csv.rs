// reads playlist csvs from tunemymusic, exportify, soundiiz and mochy's own export, finding the columns by name since every one orders them differently

use super::{is_video_id, Found, Track, TrackList};

const TITLE: &[&str] = &["track name", "track", "title", "song", "song name", "name"];
const ARTIST: &[&str] = &["artist name", "artist name(s)", "artist", "artists", "artist names"];
const ALBUM: &[&str] = &["album", "album name", "album title"];
const PLAYLIST: &[&str] = &["playlist name", "playlist"];
const KIND: &[&str] = &["type"];
const MILLIS: &[&str] = &["duration (ms)", "duration ms", "track duration (ms)"];
const LENGTH: &[&str] = &["duration", "length", "time"];
const ISRC: &[&str] = &["isrc"];
const VIDEO: &[&str] = &["video id", "youtube id", "videoid"];
const PICTURE: &[&str] = &["thumbnail", "thumbnail url"];

// fallback names the playlist for files that hold only one and don't say which
pub fn read(bytes: &[u8], fallback: &str) -> Result<Found, String> {
    let rows = rows(&decode(bytes));
    let mut rows = rows.into_iter().filter(|row| row.iter().any(|cell| !cell.trim().is_empty()));
    let header: Vec<String> = rows.next().unwrap_or_default().iter().map(|name| header_name(name)).collect();
    let column = |names: &[&str]| names.iter().find_map(|name| header.iter().position(|h| h == name));
    let title = column(TITLE).ok_or("This file has no column with song names, so Mochy can't tell what's in it.")?;
    let (artist, album, playlist, kind) = (column(ARTIST), column(ALBUM), column(PLAYLIST), column(KIND));
    let (millis, length, isrc, video, picture) = (column(MILLIS), column(LENGTH), column(ISRC), column(VIDEO), column(PICTURE));

    let mut found = Found::default();
    for row in rows {
        let cell = |at: Option<usize>| at.and_then(|at| row.get(at)).map(|c| c.trim()).filter(|c| !c.is_empty());
        let kind = cell(kind).map(str::to_lowercase);
        let liked = matches!(kind.as_deref(), Some("favorite" | "favorites" | "liked" | "liked songs"));
        // these files list followed albums and artists too, and only songs can be brought in
        if !liked && !matches!(kind.as_deref(), None | Some("playlist" | "track" | "song")) {
            continue;
        }
        let named = cell(playlist);
        let Some(title) = cell(Some(title)) else {
            // a playlist without a song on its row is an empty one worth keeping
            if let (false, Some(name)) = (liked, named) {
                list(&mut found, name);
            }
            continue;
        };
        let video_id = cell(video).filter(|id| is_video_id(id)).map(str::to_string);
        let artist = cell(artist).unwrap_or_default().to_string();
        // a title alone could be anyone's song, so it only counts when the exact one is known
        if artist.is_empty() && video_id.is_none() {
            continue;
        }
        let track = Track {
            title: title.to_string(),
            artist,
            album: cell(album).map(str::to_string),
            duration_ms: cell(millis).and_then(|ms| ms.parse().ok()).or_else(|| cell(length).and_then(clock_ms)).filter(|ms| *ms > 0),
            isrc: cell(isrc).map(str::to_string),
            video_id,
            thumbnail: cell(picture).filter(|url| url.starts_with("https://")).map(str::to_string),
            song: None,
        };
        if liked {
            found.liked.push(track);
        } else {
            list(&mut found, named.unwrap_or(fallback)).tracks.push(track);
        }
    }
    if found.is_empty() {
        return Err("There are no songs in this file.".into());
    }
    Ok(found)
}

// the playlist of that name, made the first time it comes up
fn list<'a>(found: &'a mut Found, name: &str) -> &'a mut TrackList {
    let at = found.playlists.iter().position(|p| p.name == name).unwrap_or_else(|| {
        found.playlists.push(TrackList { key: name.to_string(), name: name.to_string(), ..TrackList::default() });
        found.playlists.len() - 1
    });
    &mut found.playlists[at]
}

// excel saves unicode text as utf-16, everything else sends utf-8
fn decode(bytes: &[u8]) -> String {
    let wide = |read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|b| read([b[0], b[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').to_string(),
    }
}

fn header_name(name: &str) -> String {
    name.to_lowercase().replace('_', " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

// 3 25 or 1 02 03 with colons between, or plain seconds
fn clock_ms(text: &str) -> Option<i64> {
    let parts: Vec<i64> = text.split(':').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    if parts.len() > 3 {
        return None;
    }
    Some(parts.iter().fold(0i64, |sum, part| sum.saturating_mul(60).saturating_add(*part)).saturating_mul(1000))
}

// excel in some countries puts semicolons between the cells, and unicode text has tabs, so whichever the header uses most wins
fn separator(text: &str) -> char {
    let header = text.lines().next().unwrap_or_default();
    let count = |c: char| header.matches(c).count();
    [';', '\t'].into_iter().fold(',', |best, c| if count(c) > count(best) { c } else { best })
}

fn rows(text: &str) -> Vec<Vec<String>> {
    let separator = separator(text);
    let (mut rows, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // two quotes in a row inside a quoted cell are one written quote
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' => quoted = !quoted,
            c if quoted => cell.push(c),
            c if c == separator => row.push(std::mem::take(&mut cell)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tunemymusic_file_keeps_likes_and_playlists_apart() {
        let file = "Track name,Artist name,Album,Playlist name,Type,ISRC,Apple - id\r\n\
            Ditto,NewJeans,OMG,,Favorite,USA2P2300001,1\r\n\
            \"Hello, Goodbye\",\"The \"\"Beatles\"\"\",Mystery,Road trip,Playlist,,2\r\n\
            Some album,Someone,,,Album,,3\r\n\
            ,,,Empty one,Playlist,,\r\n";
        let found = read(file.as_bytes(), "Imported").unwrap();
        assert_eq!(found.liked.len(), 1);
        assert_eq!(found.liked[0].isrc.as_deref(), Some("USA2P2300001"));
        assert_eq!(found.playlists.iter().map(|p| (p.name.as_str(), p.tracks.len())).collect::<Vec<_>>(), [("Road trip", 1), ("Empty one", 0)]);
        assert_eq!((found.playlists[0].tracks[0].title.as_str(), found.playlists[0].tracks[0].artist.as_str()), ("Hello, Goodbye", "The \"Beatles\""));
    }

    #[test]
    fn an_exportify_file_becomes_one_playlist() {
        let file = "\u{feff}Track URI;Track Name;Artist Name(s);Album Name;Track Duration (ms)\nspotify:1;Bite Me;ENHYPEN;DARK BLOOD;157000\nspotify:2;No artist;;;\n";
        let found = read(file.as_bytes(), "my file").unwrap();
        assert_eq!((found.playlists[0].name.as_str(), found.playlists[0].tracks.len()), ("my file", 1));
        assert_eq!(found.playlists[0].tracks[0].duration_ms, Some(157_000));
    }

    #[test]
    fn mochys_own_export_brings_exact_songs_back() {
        let file = "Type,Playlist name,Track name,Artist name,Album,Duration (ms),Video ID,Thumbnail\r\nPlaylist,Mine,Song,,,,dQw4w9WgXcQ,https://a/b.jpg\r\nPlaylist,Mine,Other,Me,,,not-an-id,http://a/b.jpg\r\n";
        let found = read(file.as_bytes(), "x").unwrap();
        let [first, second] = &found.playlists[0].tracks[..] else { panic!("two songs expected") };
        assert_eq!(first.known().unwrap().id, "dQw4w9WgXcQ");
        assert!(second.video_id.is_none() && second.thumbnail.is_none());
    }

    #[test]
    fn lengths_and_wide_text_are_understood() {
        assert_eq!((clock_ms("3:25"), clock_ms("1:02:03"), clock_ms("90"), clock_ms("a:b")), (Some(205_000), Some(3_723_000), Some(90_000), None));
        let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain("Title\tArtist\n봄날\tBTS\n".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(read(&wide, "x").unwrap().playlists[0].tracks[0].title, "봄날");
    }

    #[test]
    fn a_file_without_songs_says_so() {
        assert!(read(b"", "x").is_err());
        assert!(read(b"Some,Thing\n1,2\n", "x").is_err());
        assert!(read(b"Title,Artist\n", "x").is_err());
    }

    // run with MOCHY_CSV pointing at a real file to see what comes out of it
    #[test]
    #[ignore]
    fn a_real_file_reads() {
        let found = read(&std::fs::read(std::env::var("MOCHY_CSV").expect("a file to read")).unwrap(), "x").unwrap();
        let coded = found.liked.iter().chain(found.playlists.iter().flat_map(|p| &p.tracks)).filter(|t| t.isrc.is_some()).count();
        println!("{} liked, {} playlists, {} songs, {coded} with a code", found.liked.len(), found.playlists.len(), found.songs());
    }
}
