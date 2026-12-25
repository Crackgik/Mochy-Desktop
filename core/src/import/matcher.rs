// finds the youtube music song for a track from another service, scored on title, artist, length and album the way the phone app does it

use super::Track;
use crate::youtube::innertube::InnerTube;
use crate::youtube::models::{SongItem, YTItem};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use unicode_normalization::UnicodeNormalization;

const SONG_ACCEPT: f64 = 0.62;
const VIDEO_ACCEPT: f64 = 0.7;
const FALLBACK_ACCEPT: f64 = 0.5;
const WORST_TITLE: f64 = 0.45;
// a result this many seconds away from the track's length is taken as the same recording
const CLOSE_SECONDS: f64 = 3.0;
const OTHER_VERSION: f64 = 0.3;
const RESULTS: usize = 10;
const TRIES: u32 = 3;

const AUDIO_ONLY: &str = "MUSIC_VIDEO_TYPE_ATV";
const FAN_UPLOAD: &str = "MUSIC_VIDEO_TYPE_UGC";

const VERSION_WORDS: &[&str] = &[
    "remix", "live", "instrumental", "inst", "acoustic", "karaoke", "cover", "sped up", "slowed", "nightcore", "reverb", "8d", "stage", "dance practice",
    "practice", "performance", "fancam", "concert", "rehearsal", "reaction", "1 hour", "hour", "loop", "extended", "japanese", "korean", "english", "chinese",
];
const LIVE_ALBUM_WORDS: &[&str] = &["live", "tour", "concert", "unplugged", "session", "sessions"];

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is written right")
}

static NOISE_IN_BRACKETS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?i)[(\[][^)\]]*\b(feat|ft|with|remaster|remastered|version|edit|mono|stereo|deluxe|explicit|clean|bonus|from|official|audio|video|lyrics?|visuali[sz]er|hd|hq|4k)\b[^)\]]*[)\]]")
});
static DASH_SUFFIX: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\s[-\x{2013}\x{2014}]\s.*(remaster|version|edit|mono|stereo|mix\b|from |live at|bonus).*$"));
static FEAT_TAIL: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\s(feat\.?|ft\.?|featuring)\s.*$"));
static ARTIST_SPLIT: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\s*(,|&|;|/|\sx\s|\sand\s|\sfeat\.?\s|\sft\.?\s|\sfeaturing\s|\swith\s)\s*"));
static NON_WORD: LazyLock<Regex> = LazyLock::new(|| pattern(r"[^\p{L}\p{N}]+"));
static MARKS: LazyLock<Regex> = LazyLock::new(|| pattern(r"\p{M}+"));

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Song,
    Video,
}

// where songs are looked up, youtube music for real and a made up shelf in the tests
pub trait Catalog: Send + Sync {
    fn search(&self, query: &str, kind: Kind) -> impl Future<Output = Result<Vec<SongItem>, String>> + Send;
}

impl Catalog for InnerTube {
    async fn search(&self, query: &str, kind: Kind) -> Result<Vec<SongItem>, String> {
        let filter = if kind == Kind::Song { "songs" } else { "videos" };
        let found = InnerTube::search(self, query, filter).await?;
        Ok(found.items.into_iter().filter_map(|item| if let YTItem::Song(song) = item { Some(song) } else { None }).collect())
    }
}

// what one lookup came to, and unreachable means youtube never answered, so the track isn't missing, only unasked
#[derive(Clone, Debug, PartialEq)]
pub enum Match {
    Song(Box<SongItem>),
    Nothing,
    Unreachable,
}

// one per import, so a song that's in five playlists is only searched for once
pub struct Matcher<'a, C: Catalog> {
    catalog: &'a C,
    known: Mutex<HashMap<String, Match>>,
    // how long the first retry waits, none in the tests
    pause: Duration,
}

struct Unreachable;

impl<'a, C: Catalog> Matcher<'a, C> {
    pub fn new(catalog: &'a C) -> Self {
        Self { catalog, known: Mutex::default(), pause: Duration::from_millis(600) }
    }

    pub async fn find(&self, track: &Track) -> Match {
        if let Some(song) = track.known() {
            return Match::Song(Box::new(song));
        }
        let length = track.duration_ms.map(|ms| ms / 5000);
        let key = format!("{}|{}|{length:?}", normal_title(&track.title), normal(&track.artist));
        if let Some(known) = self.known.lock().ok().and_then(|k| k.get(&key).cloned()) {
            return known;
        }
        let found = match self.best(track).await {
            Ok(Some(song)) => Match::Song(Box::new(song)),
            Ok(None) => Match::Nothing,
            Err(Unreachable) => return Match::Unreachable,
        };
        if let Ok(mut known) = self.known.lock() {
            known.insert(key, found.clone());
        }
        found
    }

    async fn best(&self, track: &Track) -> Result<Option<SongItem>, Unreachable> {
        let query = query_for(track);
        let songs = self.scored(track, &query, Kind::Song).await?;
        if let Some(song) = pick(track, &songs, SONG_ACCEPT) {
            return Ok(Some(song));
        }
        // the recording's own code finds songs whose titles are written in another script here
        if let Some(isrc) = track.isrc.as_deref().map(str::trim).filter(|code| code.len() >= 10) {
            let coded = self.scored(track, isrc, Kind::Song).await?;
            if let Some(song) = pick(track, &coded, FALLBACK_ACCEPT).or_else(|| same_recording(track, &coded)) {
                return Ok(Some(song));
            }
        }
        let mut others = Vec::new();
        if let Some(second) = second_query(track, &query) {
            others = self.scored(track, &second, Kind::Song).await?;
            if let Some(song) = pick(track, &others, SONG_ACCEPT) {
                return Ok(Some(song));
            }
        }
        // some tracks are only on youtube as a video
        let videos = self.scored(track, &query, Kind::Video).await?;
        if let Some(song) = pick(track, &videos, VIDEO_ACCEPT) {
            return Ok(Some(song));
        }
        others.splice(0..0, songs);
        Ok(pick(track, &others, FALLBACK_ACCEPT))
    }

    async fn scored(&self, track: &Track, query: &str, kind: Kind) -> Result<Vec<(SongItem, f64)>, Unreachable> {
        for attempt in 1..=TRIES {
            if let Ok(found) = self.catalog.search(query, kind).await {
                return Ok(found.into_iter().take(RESULTS).map(|song| { let fit = score(track, &song); (song, fit) }).collect());
            }
            if attempt < TRIES {
                tokio::time::sleep(self.pause * attempt).await;
            }
        }
        Err(Unreachable)
    }
}

// the same recording among songs somebody else already searched for, for the modules that play from other places
pub fn best_of(track: &Track, songs: Vec<SongItem>) -> Option<SongItem> {
    let scored: Vec<(SongItem, f64)> = songs.into_iter().map(|song| { let fit = score(track, &song); (song, fit) }).collect();
    pick(track, &scored, SONG_ACCEPT)
}

fn seconds(track: &Track) -> Option<f64> {
    track.duration_ms.filter(|ms| *ms > 0).map(|ms| ms as f64 / 1000.0)
}

fn is_within(song: &SongItem, seconds: f64, most: f64) -> bool {
    song.duration.is_some_and(|d| (d as f64 - seconds).abs() <= most)
}

// the best fit that's good enough, looking first at results of the same length since a live or sped up take runs differently
fn pick(track: &Track, scored: &[(SongItem, f64)], accept: f64) -> Option<SongItem> {
    let best = |close: Option<f64>| {
        let fitting = scored.iter().filter(|(song, _)| close.is_none_or(|s| is_within(song, s, CLOSE_SECONDS)));
        // the first of two equals wins, since search already put the likelier one on top
        fitting.fold(None, |best: Option<&(SongItem, f64)>, next| if best.is_none_or(|b| next.1 > b.1) { Some(next) } else { best }).filter(|(_, fit)| *fit >= accept)
    };
    seconds(track).and_then(|s| best(Some(s))).or_else(|| best(None)).map(|(song, _)| song.clone())
}

// the studio recording a code search turned up, trusted even when nothing in its name looks alike
fn same_recording(track: &Track, coded: &[(SongItem, f64)]) -> Option<SongItem> {
    let fits = |song: &SongItem| song.music_video_type.as_deref() == Some(AUDIO_ONLY) && seconds(track).is_none_or(|s| is_within(song, s, CLOSE_SECONDS + 2.0));
    coded.iter().map(|(song, _)| song).find(|song| fits(song)).cloned()
}

fn first_artist(track: &Track) -> String {
    split_artists(&track.artist).into_iter().next().unwrap_or_default()
}

fn query_for(track: &Track) -> String {
    format!("{} {}", clean_title(&track.title), first_artist(track)).trim().to_string()
}

// the untouched title when cleaning changed it, or the album, for names that didn't lead anywhere
fn second_query(track: &Track, first: &str) -> Option<String> {
    let raw = format!("{} {}", track.title, first_artist(track)).trim().to_string();
    if !raw.is_empty() && raw.to_lowercase() != first.to_lowercase() {
        return Some(raw);
    }
    let album = track.album.as_deref().map(str::trim).filter(|a| !a.is_empty() && a.to_lowercase() != track.title.to_lowercase())?;
    Some(format!("{} {album}", clean_title(&track.title)).trim().to_string())
}

// how well a search result fits, about one for the very same song
fn score(track: &Track, song: &SongItem) -> f64 {
    let (wanted, offered) = (normal_title(&track.title), normal_title(&song.title));
    let mut title = similarity(&wanted, &offered);
    let artists: Vec<String> = split_artists(&track.artist).iter().map(|a| normal(a)).filter(|a| !a.is_empty()).collect();
    let offered_artists: Vec<String> = song.artists.iter().map(|a| normal(&a.name)).filter(|a| !a.is_empty()).collect();
    let best = |target: &String| offered_artists.iter().map(|a| similarity(target, a)).fold(0.0, f64::max);
    let mut artist = if artists.is_empty() { 0.5 } else { artists.iter().map(best).fold(0.0, f64::max) };

    // videos are often called artist, a dash and then the title
    if artist < 0.6 && artists.iter().any(|a| offered.contains(a.as_str())) {
        artist = 0.8;
        let rest = artists.iter().fold(offered.clone(), |title, a| title.replace(a.as_str(), " "));
        title = title.max(similarity(&wanted, rest.trim()));
    }
    if title < WORST_TITLE {
        return 0.0;
    }
    // two songs can share a name and a length, so an unrelated artist has to weigh more
    let stranger = if !artists.is_empty() && !offered_artists.is_empty() && artist < 0.2 { 0.45 } else { 0.0 };
    title * 0.5 + artist * 0.25 + length_score(track, song) * 0.25 + album_score(track, song) + upload_score(song) - version_penalty(&track.title, &song.title) - stranger
}

// a remix or live take nobody asked for is another song, compared as whole words since live also sits inside alive
fn version_penalty(wanted: &str, offered: &str) -> f64 {
    let (wanted, offered) = (padded(wanted), padded(offered));
    let differs = |word: &&&str| has_word(&wanted, word) != has_word(&offered, word);
    VERSION_WORDS.iter().filter(differs).count() as f64 * OTHER_VERSION
}

fn padded(text: &str) -> String {
    format!(" {} ", normal(text))
}

fn has_word(padded: &str, word: &str) -> bool {
    padded.contains(&format!(" {word} "))
}

// live albums often leave live out of the song titles, so the album has to tell
fn album_score(track: &Track, song: &SongItem) -> f64 {
    let Some(offered) = song.album.as_ref().map(|a| padded(&a.name)).filter(|a| !a.trim().is_empty()) else { return 0.0 };
    let wanted = padded(track.album.as_deref().unwrap_or_default());
    if LIVE_ALBUM_WORDS.iter().any(|w| has_word(&offered, w) && !has_word(&wanted, w)) {
        return -OTHER_VERSION;
    }
    if !wanted.trim().is_empty() && similarity(wanted.trim(), offered.trim()) >= 0.8 { 0.05 } else { 0.0 }
}

// the artist's own audio is the album's version, a fan's upload often isn't
fn upload_score(song: &SongItem) -> f64 {
    match song.music_video_type.as_deref() {
        Some(AUDIO_ONLY) => 0.05,
        Some(FAN_UPLOAD) => -0.08,
        None if song.album.is_some() => 0.05,
        _ => 0.0,
    }
}

fn length_score(track: &Track, song: &SongItem) -> f64 {
    let (Some(wanted), Some(offered)) = (seconds(track), song.duration.filter(|d| *d > 0)) else { return 0.5 };
    match (wanted - offered as f64).abs() {
        d if d <= CLOSE_SECONDS => 1.0,
        d if d <= 8.0 => 0.6,
        d if d <= 20.0 => 0.1,
        d if d <= 60.0 => -0.3,
        _ => -1.0,
    }
}

pub fn split_artists(artist: &str) -> Vec<String> {
    let artist = artist.replace('\u{a0}', " ");
    ARTIST_SPLIT.split(&artist).map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect()
}

// the title without featured names, remaster notes and the like, which only confuse a search
pub fn clean_title(title: &str) -> String {
    let title_only = NOISE_IN_BRACKETS.replace_all(title, " ");
    let title_only = DASH_SUFFIX.replace(&title_only, "");
    let title_only = FEAT_TAIL.replace(&title_only, "").split_whitespace().collect::<Vec<_>>().join(" ");
    if title_only.is_empty() { title.to_string() } else { title_only }
}

fn normal_title(title: &str) -> String {
    normal(&clean_title(title))
}

// lower case without accents, full width letters or punctuation, so the same name always reads the same
pub(crate) fn normal(text: &str) -> String {
    let folded: String = text.to_lowercase().nfkd().collect();
    NON_WORD.replace_all(&MARKS.replace_all(&folded, ""), " ").trim().to_string()
}

// the best of shared words and letters in place, so reordered words and scripts without spaces are both judged fairly
fn similarity(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let (words_a, words_b): (HashSet<&str>, HashSet<&str>) = (a.split(' ').collect(), b.split(' ').collect());
    let shared = words_a.intersection(&words_b).count();
    let words = shared as f64 / (words_a.len() + words_b.len() - shared) as f64;
    let squeeze = |text: &str| text.chars().filter(|c| *c != ' ').collect::<Vec<char>>();
    let (a, b) = (squeeze(a), squeeze(b));
    let letters = 1.0 - edits(&a, &b) as f64 / a.len().max(b.len()) as f64;
    // one title inside the other is close but not the same
    let inside = a.len() >= 3 && b.len() >= 3 && (contains(&a, &b) || contains(&b, &a));
    words.max(letters).max(if inside { 0.8 } else { 0.0 })
}

fn contains(whole: &[char], part: &[char]) -> bool {
    whole.windows(part.len()).any(|w| w == part)
}

// how many letters have to change to turn one into the other
fn edits(a: &[char], b: &[char]) -> usize {
    if a.len() > 200 || b.len() > 200 {
        return a.len().abs_diff(b.len());
    }
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut row = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            row.push((row[j] + 1).min(last[j + 1] + 1).min(last[j] + usize::from(x != y)));
        }
        last = row;
    }
    last[b.len()]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::youtube::models::{AlbumRef, ArtistRef};

    pub(crate) fn song(id: &str, title: &str, artist: &str, seconds: i64) -> SongItem {
        SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: artist.into(), id: None }],
            album: None,
            duration: Some(seconds),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: Some(AUDIO_ONLY.into()),
            source: None,
        }
    }

    pub(crate) fn track(title: &str, artist: &str, seconds: i64) -> Track {
        Track { title: title.into(), artist: artist.into(), duration_ms: Some(seconds * 1000), ..Track::default() }
    }

    // answers every search with the songs whose key is in the query, and fails the first few times when told to
    #[derive(Default)]
    pub(crate) struct Shelf {
        pub songs: Vec<(&'static str, Kind, SongItem)>,
        pub failures: Mutex<u32>,
        pub asked: Mutex<Vec<String>>,
    }

    impl Catalog for Shelf {
        async fn search(&self, query: &str, kind: Kind) -> Result<Vec<SongItem>, String> {
            self.asked.lock().unwrap().push(query.to_string());
            let mut failures = self.failures.lock().unwrap();
            if *failures > 0 {
                *failures -= 1;
                return Err("offline".into());
            }
            Ok(self.songs.iter().filter(|(key, k, _)| *k == kind && query.contains(key)).map(|(_, _, song)| song.clone()).collect())
        }
    }

    impl<'a> Matcher<'a, Shelf> {
        pub(crate) fn hurried(catalog: &'a Shelf) -> Self {
            Self { catalog, known: Mutex::default(), pause: Duration::ZERO }
        }
    }

    fn id(found: Match) -> Option<String> {
        if let Match::Song(song) = found { Some(song.id) } else { None }
    }

    #[test]
    fn titles_lose_what_confuses_a_search() {
        assert_eq!(clean_title("Ditto (feat. Someone) [Remastered 2020]"), "Ditto");
        assert_eq!(clean_title("Yesterday - Remastered 2009"), "Yesterday");
        assert_eq!(clean_title("(Official Video)"), "(Official Video)");
        assert_eq!(normal("Beyoncé – ＨＡＬＯ!"), "beyonce halo");
        assert_eq!(split_artists("A & B feat. C, D"), ["A", "B", "C", "D"]);
        assert_eq!(split_artists("Alexandra"), ["Alexandra"]);
    }

    #[test]
    fn alike_names_score_high_and_strangers_low() {
        assert_eq!(similarity("same", "same"), 1.0);
        assert_eq!(similarity("one two", "two one"), 1.0);
        assert!((similarity("song", "song pt 1") - 0.8).abs() < 1e-9);
        assert!(similarity("ditto", "attention") < 0.4);
        assert_eq!(edits(&['a', 'b', 'c'], &['a', 'x', 'c', 'd']), 2);
    }

    #[test]
    fn a_live_take_never_beats_the_studio_one() {
        let wanted = track("Bite Me", "ENHYPEN", 157);
        let studio = song("studio", "Bite Me", "ENHYPEN", 158);
        let live = song("live", "Bite Me (Live)", "ENHYPEN", 157);
        let mut tour = song("tour", "Bite Me", "ENHYPEN", 157);
        tour.album = Some(AlbumRef { name: "World Tour".into(), id: String::new() });
        assert!(score(&wanted, &studio) > score(&wanted, &live).max(score(&wanted, &tour)));
        assert!(score(&wanted, &song("x", "Bite Me", "Someone Else", 157)) < SONG_ACCEPT);
        assert_eq!(score(&wanted, &song("x", "Fever", "ENHYPEN", 157)), 0.0);
    }

    #[tokio::test]
    async fn the_same_length_wins_and_repeats_are_searched_once() {
        let shelf = Shelf { songs: vec![("Ditto", Kind::Song, song("long", "Ditto", "NewJeans", 300)), ("Ditto", Kind::Song, song("right", "Ditto", "NewJeans", 186))], ..Shelf::default() };
        let matcher = Matcher::hurried(&shelf);
        assert_eq!(id(matcher.find(&track("Ditto", "NewJeans", 185)).await).as_deref(), Some("right"));
        assert_eq!(id(matcher.find(&track("Ditto (feat. Nobody)", "NewJeans", 185)).await).as_deref(), Some("right"));
        assert_eq!(shelf.asked.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_recording_code_and_videos_are_tried_too() {
        let shelf = Shelf { songs: vec![("JPB602300001", Kind::Song, song("coded", "夜に駆ける", "YOASOBI", 261)), ("Rare", Kind::Video, song("video", "Me - Rare", "uploader", 200))], ..Shelf::default() };
        let matcher = Matcher::hurried(&shelf);
        let coded = Track { isrc: Some("JPB602300001".into()), ..track("Racing into the Night", "YOASOBI", 261) };
        assert_eq!(id(matcher.find(&coded).await).as_deref(), Some("coded"));
        assert_eq!(id(matcher.find(&track("Rare", "Me", 200)).await).as_deref(), Some("video"));
        assert_eq!(matcher.find(&track("Nowhere", "Nobody", 100)).await, Match::Nothing);
    }

    #[tokio::test]
    async fn a_lost_connection_is_not_a_missing_song() {
        let shelf = Shelf { songs: vec![("Ditto", Kind::Song, song("right", "Ditto", "NewJeans", 186))], failures: Mutex::new(3), ..Shelf::default() };
        let matcher = Matcher::hurried(&shelf);
        assert_eq!(matcher.find(&track("Ditto", "NewJeans", 185)).await, Match::Unreachable);
        assert_eq!(id(matcher.find(&track("Ditto", "NewJeans", 185)).await).as_deref(), Some("right"));
    }

    // asks the real youtube music for songs everyone knows, to see that the scores still fit what it answers
    #[tokio::test]
    #[ignore]
    async fn well_known_songs_are_found_for_real() {
        let youtube = InnerTube::new();
        let matcher = Matcher::new(youtube.as_ref());
        let wanted = [("Bohemian Rhapsody - Remastered 2011", "Queen", 354), ("Dynamite", "BTS", 199), ("Blinding Lights", "The Weeknd", 200), ("夜に駆ける", "YOASOBI", 261), ("Despacito (feat. Daddy Yankee)", "Luis Fonsi", 228), ("Take On Me", "a-ha", 225), ("Hotel California - Live", "Eagles", 432)];
        for (title, artist, seconds) in wanted {
            let found = matcher.find(&track(title, artist, seconds)).await;
            let Match::Song(song) = found else { panic!("{title} wasn't found, {found:?}") };
            println!("{title} by {artist} ({seconds}) is {} by {} ({:?}) {:?}", song.title, song.artist_names(), song.duration, song.album.map(|a| a.name));
        }
    }
}
