// looks up and adds imported songs a few at a time, written down as it goes so closing mochy halfway only pauses it

use super::matcher::{Catalog, Match, Matcher};
use super::{Found, Track, TrackList};
use crate::library::{Arrival, Brought, Library, NewList};
use crate::youtube::models::SongItem;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

// how many songs are looked up at the same time, and how many are saved at once
const AT_ONCE: usize = 5;
const BATCH: usize = 25;
// how long it waits before asking again when youtube can't be reached
const OFFLINE_WAIT: Duration = Duration::from_secs(15);
// the most songs that weren't found kept to be shown
const MOST_MISSING: usize = 500;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Job {
    // spotify, csv and so on, part of what marks a playlist as the same one next time
    from: String,
    label: String,
    started: i64,
    liked: Vec<Track>,
    playlists: Vec<TrackList>,
    // how many songs are done, counted through the likes first and the playlists after them
    done: usize,
    liked_here: usize,
    lists_here: usize,
    in_lists_here: usize,
    missing: Vec<Track>,
}

// how far the import that's running is
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub label: String,
    // the playlist being filled, none during the likes
    pub list: Option<String>,
    pub done: usize,
    pub total: usize,
    // youtube can't be reached, so it's waiting to go on
    pub waiting: bool,
}

// what an import came to
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub label: String,
    pub brought: Brought,
    pub missing: Vec<Track>,
}

pub struct Importer {
    library: Arc<Library>,
    path: PathBuf,
    jobs: Mutex<Vec<Job>>,
    progress: Mutex<Option<Progress>>,
    running: AtomicBool,
    cancelled: AtomicBool,
}

impl Importer {
    // picks up whatever was left unfinished the last time mochy was open
    pub fn new(library: Arc<Library>) -> Arc<Self> {
        let path = library.data_dir().join("Import.json");
        let jobs = std::fs::read(&path).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default();
        Arc::new(Self { library, path, jobs: Mutex::new(jobs), progress: Mutex::default(), running: AtomicBool::new(false), cancelled: AtomicBool::new(false) })
    }

    pub fn add(&self, from: &str, label: &str, found: Found) {
        let started = chrono::Utc::now().timestamp_millis();
        let job = Job { from: from.into(), label: label.into(), started, liked: found.liked, playlists: found.playlists, ..Job::default() };
        lock(&self.jobs).push(job);
        self.save();
    }

    pub fn has_work(&self) -> bool {
        !lock(&self.jobs).is_empty()
    }

    pub fn progress(&self) -> Option<Progress> {
        lock(&self.progress).clone()
    }

    // stops the import and forgets the rest of it, what's already here stays
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        lock(&self.jobs).clear();
        self.save();
    }

    // stops after the songs it's busy with and keeps the rest for the next start
    pub fn pause(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    // works through everything waiting, tell hears about every step and done about every finished import, and a second call while one runs does nothing
    pub async fn run<C: Catalog>(&self, catalog: &C, tell: impl Fn() + Sync, done: impl Fn(Result<Summary, String>) + Sync) {
        self.run_with(&Matcher::new(catalog), OFFLINE_WAIT, tell, done).await;
    }

    async fn run_with<C: Catalog>(&self, matcher: &Matcher<'_, C>, wait: Duration, tell: impl Fn() + Sync, done: impl Fn(Result<Summary, String>) + Sync) {
        if self.running.swap(true, Ordering::AcqRel) {
            return;
        }
        self.cancelled.store(false, Ordering::Release);
        while let Some(job) = self.next() {
            let result = self.work(job, matcher, wait, &tell).await;
            *lock(&self.progress) = None;
            // a cancelled one already said goodbye, and its queue is empty
            let Some(result) = result.transpose() else { break };
            let failed = result.is_err();
            if !failed {
                self.finish_first();
            }
            done(result);
            // the library couldn't be saved, so trying the rest now would only fail the same way
            if failed {
                break;
            }
        }
        self.running.store(false, Ordering::Release);
        tell();
    }

    // none when it was cancelled
    async fn work<C: Catalog>(&self, mut job: Job, matcher: &Matcher<'_, C>, wait: Duration, tell: &(impl Fn() + Sync)) -> Result<Option<Summary>, String> {
        if job.done == 0 {
            self.make_lists(&mut job).await?;
        }
        while let Some((list, tracks)) = job.next_batch() {
            self.report(&job, list, false);
            tell();
            let looks: Vec<_> = tracks.iter().map(|track| matcher.find(track)).collect();
            let looked_up: Vec<Match> = futures_util::stream::iter(looks).buffered(AT_ONCE).collect().await;
            // only the songs before the first one youtube didn't answer for count, so the order stays right
            let answered = looked_up.iter().position(|m| *m == Match::Unreachable).unwrap_or(looked_up.len());
            if self.cancelled.load(Ordering::Acquire) {
                return Ok(None);
            }
            self.take(&mut job, list, tracks, looked_up.into_iter().take(answered)).await?;
            if !self.remember(&job) {
                return Ok(None);
            }
            if answered == 0 {
                self.report(&job, list, true);
                tell();
                tokio::time::sleep(wait).await;
            }
        }
        let brought = Brought { liked: job.liked_here, playlists: job.lists_here, in_playlists: job.in_lists_here, plays: 0 };
        Ok(Some(Summary { label: job.label, brought, missing: job.missing }))
    }

    // the playlists show up right away, still empty, so it's clear what's coming
    async fn make_lists(&self, job: &mut Job) -> Result<(), String> {
        let lists = job.playlists.iter().map(|list| Arrival { list: Some(job.list(list)), ..Arrival::default() }).collect();
        job.lists_here = self.library.bring_in(lists).await?.playlists;
        Ok(())
    }

    async fn take(&self, job: &mut Job, list: Option<usize>, tracks: Vec<Track>, found: impl Iterator<Item = Match>) -> Result<(), String> {
        let first = job.done;
        let (mut songs, mut liked_at): (Vec<SongItem>, Vec<i64>) = Default::default();
        for (track, found) in tracks.into_iter().zip(found) {
            job.done += 1;
            match found {
                Match::Song(song) => {
                    // liked one after another just before now, so they keep their order and a paired phone counts them as new
                    liked_at.push(job.started - (first + liked_at.len()) as i64);
                    songs.push(*song);
                }
                _ if job.missing.len() < MOST_MISSING => job.missing.push(track),
                _ => {}
            }
        }
        let arrival = Arrival { list: list.map(|at| job.list(&job.playlists[at])), songs, liked_at, tell_devices: true, ..Arrival::default() };
        let brought = self.library.bring_in(vec![arrival]).await?;
        job.liked_here += brought.liked;
        job.in_lists_here += brought.in_playlists;
        Ok(())
    }

    fn report(&self, job: &Job, list: Option<usize>, waiting: bool) {
        let list = list.map(|at| job.playlists[at].name.clone());
        *lock(&self.progress) = Some(Progress { label: job.label.clone(), list, done: job.done, total: job.total(), waiting });
    }

    fn next(&self) -> Option<Job> {
        lock(&self.jobs).first().cloned()
    }

    // writes down how far it got, false when it was cancelled in the meantime
    fn remember(&self, job: &Job) -> bool {
        match lock(&self.jobs).first_mut() {
            Some(first) => first.clone_from(job),
            None => return false,
        }
        self.save();
        true
    }

    fn finish_first(&self) {
        let mut jobs = lock(&self.jobs);
        if !jobs.is_empty() {
            jobs.remove(0);
        }
        drop(jobs);
        self.save();
    }

    // losing this only means an interrupted import has to be started again
    fn save(&self) {
        let jobs = lock(&self.jobs);
        if jobs.is_empty() {
            let _ = std::fs::remove_file(&self.path);
        } else if let Ok(raw) = serde_json::to_vec(&*jobs) {
            let _ = crate::storage::atomic_write(&self.path, &raw);
        }
    }
}

impl Job {
    fn total(&self) -> usize {
        self.liked.len() + self.playlists.iter().map(|p| p.tracks.len()).sum::<usize>()
    }

    // the next few songs and the playlist they go into, none for the likes
    fn next_batch(&self) -> Option<(Option<usize>, Vec<Track>)> {
        let lists = std::iter::once((None, &self.liked)).chain(self.playlists.iter().enumerate().map(|(i, p)| (Some(i), &p.tracks)));
        let mut skip = self.done;
        for (at, tracks) in lists {
            if skip < tracks.len() {
                return Some((at, tracks[skip..].iter().take(BATCH).cloned().collect()));
            }
            skip -= tracks.len();
        }
        None
    }

    fn list(&self, list: &TrackList) -> NewList {
        // a playlist from youtube keeps in step with the one there later on
        let youtube_id = (self.from == "youtube").then(|| list.key.clone());
        NewList { key: format!("{}:{}", self.from, list.key), name: list.name.clone(), cover: list.cover.clone(), youtube_id, description: None }
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::super::matcher::tests::{song, track, Shelf};
    use super::super::matcher::Kind;
    use super::*;

    fn library(name: &str) -> (Arc<Library>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mochy-import-job-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (Library::open(dir.join("Library.json")), dir)
    }

    fn shelf() -> Shelf {
        let songs = ["Alpha", "Bravo", "Candy", "Delta"];
        Shelf { songs: songs.iter().map(|name| (*name, Kind::Song, song(&name.repeat(3)[..11.min(name.len() * 3)], name, "Someone", 180))).collect(), ..Shelf::default() }
    }

    fn found() -> Found {
        let tracks = |names: &[&str]| names.iter().map(|name| track(name, "Someone", 180)).collect::<Vec<_>>();
        Found { liked: tracks(&["Alpha", "Zebra", "Bravo"]), playlists: vec![TrackList { key: "1".into(), name: "Mix".into(), tracks: tracks(&["Delta", "Alpha"]), cover: None }, TrackList { key: "2".into(), name: "Empty".into(), ..TrackList::default() }] }
    }

    async fn run(importer: &Importer, shelf: &Shelf) -> Vec<Result<Summary, String>> {
        let results = Mutex::new(Vec::new());
        importer.run_with(&Matcher::hurried(shelf), Duration::ZERO, || {}, |result| lock(&results).push(result)).await;
        results.into_inner().unwrap()
    }

    #[tokio::test]
    async fn songs_arrive_in_order_and_the_missing_ones_are_named() {
        let (library, dir) = library("order");
        let importer = Importer::new(library.clone());
        importer.add("csv", "my file", found());
        let summary = run(&importer, &shelf()).await.remove(0).unwrap();
        assert_eq!(summary.brought, Brought { liked: 2, playlists: 2, in_playlists: 2, plays: 0 });
        assert_eq!(summary.missing.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Zebra"]);
        let snapshot = library.snapshot().await;
        assert_eq!(snapshot.liked_songs.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Alpha", "Bravo"]);
        assert_eq!(library.own_playlists().await.iter().map(|(p, songs)| (p.name.as_str(), songs.len())).collect::<Vec<_>>(), [("Mix", 2), ("Empty", 0)]);
        assert!(!importer.has_work() && importer.progress().is_none() && !dir.join("Import.json").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn an_interrupted_import_goes_on_where_it_stopped() {
        let (library, dir) = library("resume");
        let first = Importer::new(library.clone());
        first.add("csv", "my file", found());
        let mut job = first.next().unwrap();
        first.make_lists(&mut job).await.unwrap();
        first.take(&mut job, None, found().liked, [Match::Song(Box::new(song("AlphaAlphaA", "Alpha", "Someone", 180)))].into_iter()).await.unwrap();
        assert!(first.remember(&job));
        drop(first);
        let again = Importer::new(library.clone());
        assert!(again.has_work());
        let summary = run(&again, &shelf()).await.remove(0).unwrap();
        assert_eq!((summary.brought.liked, summary.brought.playlists), (2, 2));
        assert_eq!(library.own_playlists().await.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn being_offline_only_holds_it_up() {
        let (library, dir) = library("offline");
        let importer = Importer::new(library);
        importer.add("csv", "my file", found());
        let shelf = shelf();
        *shelf.failures.lock().unwrap() = 40;
        let summary = run(&importer, &shelf).await.remove(0).unwrap();
        assert_eq!((summary.brought.liked, summary.missing.len()), (2, 1));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn cancelling_keeps_what_is_here_and_forgets_the_rest() {
        let (library, dir) = library("cancel");
        let importer = Importer::new(library);
        importer.add("csv", "my file", found());
        let job = importer.next().unwrap();
        importer.cancel();
        assert!(!importer.remember(&job) && !importer.has_work() && !dir.join("Import.json").exists());
        assert!(run(&importer, &shelf()).await.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
