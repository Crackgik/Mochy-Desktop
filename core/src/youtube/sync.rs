// keeps the likes and linked playlists the same here and on youtube music

use super::account::{Login, RemoteList, YouTubeAccount};
use super::models::SongItem;
use super::sync_plan::{agreed, plan, unliked_there};
use crate::import::account::Trouble;
use crate::import::is_video_id;
use crate::library::{Library, LocalPlaylist};
use crate::storage::{atomic_write, private_write};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const ACCOUNT_FILE: &str = "YouTubeAccount.json";
const MEMORY_FILE: &str = "YouTubeSync.json";
// a short breath between likes, so a pile of them doesn't look like a robot
const BETWEEN_LIKES: Duration = Duration::from_millis(120);

// the signed in side of a sync, its own trait so the tests can stand in for youtube
pub trait Remote: Sync {
    fn liked(&self) -> impl Future<Output = Result<RemoteList, Trouble>> + Send;
    fn playlist(&self, id: &str) -> impl Future<Output = Result<RemoteList, Trouble>> + Send;
    fn like(&self, song: &str, is_liked: bool) -> impl Future<Output = Result<(), Trouble>> + Send;
    fn create_playlist(&self, name: &str) -> impl Future<Output = Result<String, Trouble>> + Send;
    fn add(&self, playlist: &str, songs: &[String]) -> impl Future<Output = Result<(), Trouble>> + Send;
    fn take_out(&self, playlist: &str, songs: &[(String, String)]) -> impl Future<Output = Result<(), Trouble>> + Send;
}

impl Remote for YouTubeAccount {
    async fn liked(&self) -> Result<RemoteList, Trouble> {
        self.liked().await
    }
    async fn playlist(&self, id: &str) -> Result<RemoteList, Trouble> {
        self.playlist(id).await
    }
    async fn like(&self, song: &str, is_liked: bool) -> Result<(), Trouble> {
        self.like(song, is_liked).await
    }
    async fn create_playlist(&self, name: &str) -> Result<String, Trouble> {
        self.create_playlist(name).await
    }
    async fn add(&self, playlist: &str, songs: &[String]) -> Result<(), Trouble> {
        self.add(playlist, songs).await
    }
    async fn take_out(&self, playlist: &str, songs: &[(String, String)]) -> Result<(), Trouble> {
        self.take_out(playlist, songs).await
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SignedIn {
    login: Login,
    // sync by itself whenever mochy opens
    on_launch: bool,
}

// what the last sync left behind, so the next one can tell which side changed
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Memory {
    // what youtube listed as liked, none before the first sync
    likes: Option<HashSet<String>>,
    // likes and unlikes made here that youtube hasn't heard of yet
    waiting: BTreeMap<String, bool>,
    // the songs both sides had, by playlist
    lists: HashMap<String, HashSet<String>>,
    last: i64,
}

// what a sync changed
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moved {
    pub to_here: usize,
    pub to_youtube: usize,
    // playlists that couldn't be read or changed this time
    pub skipped: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub is_signed_in: bool,
    pub name: Option<String>,
    pub handle: Option<String>,
    pub on_launch: bool,
    // when the last sync finished, 0 when there hasn't been one
    pub last: i64,
}

pub struct YouTubeSync {
    library: Arc<Library>,
    account: Mutex<Option<SignedIn>>,
    memory: Mutex<Memory>,
    // one at a time, since two would each write down what the other one is changing
    running: tokio::sync::Mutex<()>,
}

fn read<T: serde::de::DeserializeOwned>(path: PathBuf) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|broken| broken.into_inner())
}

// songs youtube could have, a file on this computer or a paired phone isn't one
fn is_on_youtube(song: &SongItem) -> bool {
    song.source.is_none() && is_video_id(&song.id)
}

impl YouTubeSync {
    pub fn open(library: Arc<Library>) -> Self {
        let dir = library.data_dir();
        Self {
            account: Mutex::new(read(dir.join(ACCOUNT_FILE))),
            memory: Mutex::new(read(dir.join(MEMORY_FILE)).unwrap_or_default()),
            running: tokio::sync::Mutex::new(()),
            library,
        }
    }

    pub fn status(&self) -> Status {
        let last = locked(&self.memory).last;
        match locked(&self.account).as_ref() {
            Some(SignedIn { login, on_launch }) => Status { is_signed_in: true, name: login.name.clone(), handle: login.handle.clone(), on_launch: *on_launch, last },
            None => Status::default(),
        }
    }

    // the account to ask with, none when nobody is signed in
    pub fn account(&self) -> Option<YouTubeAccount> {
        locked(&self.account).as_ref().map(|signed_in| YouTubeAccount::new(signed_in.login.clone()))
    }

    pub fn sign_in(&self, login: Login) -> Result<(), String> {
        let mut account = locked(&self.account);
        let who = |login: &Login| (login.handle.clone(), login.name.clone());
        let is_same = account.as_ref().is_some_and(|old| who(&old.login) == who(&login));
        let on_launch = account.as_ref().is_none_or(|old| old.on_launch);
        let signed_in = SignedIn { login, on_launch };
        self.save_account(&signed_in)?;
        *account = Some(signed_in);
        // what another account had says nothing about this one
        if !is_same {
            self.remember(|memory| *memory = Memory::default());
        }
        Ok(())
    }

    // songs and playlists stay here, only the account goes
    pub fn sign_out(&self) {
        *locked(&self.account) = None;
        let _ = std::fs::remove_file(self.library.data_dir().join(ACCOUNT_FILE));
        self.remember(|memory| *memory = Memory::default());
    }

    pub fn sync_on_launch(&self, on_launch: bool) -> Result<(), String> {
        let mut account = locked(&self.account);
        let Some(signed_in) = account.as_mut() else { return Ok(()) };
        signed_in.on_launch = on_launch;
        self.save_account(signed_in)
    }

    fn save_account(&self, signed_in: &SignedIn) -> Result<(), String> {
        let failed = "Couldn't keep you signed in. Check that there's enough space on this computer.";
        let raw = serde_json::to_vec(signed_in).map_err(|_| failed)?;
        private_write(&self.library.data_dir().join(ACCOUNT_FILE), &raw).map_err(|_| failed.to_string())
    }

    fn remember(&self, change: impl FnOnce(&mut Memory)) {
        let mut memory = locked(&self.memory);
        change(&mut memory);
        if let Ok(raw) = serde_json::to_vec(&*memory) {
            // a lost note only makes the next sync more careful, so it isn't worth stopping for
            let _ = atomic_write(&self.library.data_dir().join(MEMORY_FILE), &raw);
        }
    }

    // a like or unlike made here, true when there's an account that should hear about it
    pub fn note_like(&self, song: &SongItem, is_liked: bool) -> bool {
        if locked(&self.account).is_none() || !is_on_youtube(song) {
            return false;
        }
        self.remember(|memory| {
            memory.waiting.insert(song.id.clone(), is_liked);
        });
        true
    }

    // sends the likes made here on their way without a whole sync
    pub async fn push_likes(&self, remote: &impl Remote) -> Result<(), Trouble> {
        let _running = self.running.lock().await;
        self.send_likes(remote, None).await.map(|_| ())
    }

    // there is what youtube lists, so a like it already has isn't sent again
    async fn send_likes(&self, remote: &impl Remote, mut there: Option<&mut HashSet<String>>) -> Result<usize, Trouble> {
        let waiting = locked(&self.memory).waiting.clone();
        let mut sent = 0;
        for (id, is_liked) in waiting {
            if there.as_ref().is_none_or(|there| there.contains(&id) != is_liked) {
                match remote.like(&id, is_liked).await {
                    Ok(()) => sent += 1,
                    // this one song isn't taken, so it waits for the next sync
                    Err(Trouble::Other(_)) => continue,
                    Err(trouble) => return Err(trouble),
                }
                tokio::time::sleep(BETWEEN_LIKES).await;
            }
            let mark = |ids: &mut HashSet<String>| if is_liked { ids.insert(id.clone()) } else { ids.remove(&id) };
            there.as_mut().map(|there| mark(there));
            self.remember(|memory| {
                // it may have changed again while this was on its way
                if memory.waiting.get(&id) == Some(&is_liked) {
                    memory.waiting.remove(&id);
                }
                memory.likes.as_mut().map(mark);
            });
        }
        Ok(sent)
    }

    pub async fn run(&self, remote: &impl Remote) -> Result<Moved, Trouble> {
        let _running = self.running.lock().await;
        let mut moved = Moved::default();
        self.sync_likes(remote, &mut moved).await?;
        let lists: Vec<LocalPlaylist> = self.library.own_playlists().await.into_iter().map(|(list, _)| list).collect();
        for list in &lists {
            let Some(youtube_id) = list.youtube_id() else { continue };
            match self.sync_list(remote, list, youtube_id, &mut moved).await {
                Ok(()) => {}
                Err(Trouble::Other(_) | Trouble::Later(_)) => moved.skipped.push(list.name.clone()),
                Err(trouble) => return Err(trouble),
            }
        }
        self.remember(|memory| {
            memory.lists.retain(|id, _| lists.iter().any(|list| list.id == *id));
            memory.last = chrono::Utc::now().timestamp_millis();
        });
        Ok(moved)
    }

    async fn sync_likes(&self, remote: &impl Remote, moved: &mut Moved) -> Result<(), Trouble> {
        let found = remote.liked().await?;
        let mut there: HashSet<String> = found.songs.iter().map(|s| s.song.id.clone()).chain(found.greyed_out).collect();
        moved.to_youtube += self.send_likes(remote, Some(&mut there)).await?;
        let here: HashSet<String> = self.library.all_liked().await.into_iter().filter(|(song, _)| is_on_youtube(song)).map(|(song, _)| song.id).collect();
        // read again since a like may have been changed while the list was loading
        let (seen, waiting) = {
            let memory = locked(&self.memory);
            (memory.likes.clone(), memory.waiting.clone())
        };
        let unliked = unliked_there(&here, &there, seen.as_ref(), found.is_whole);
        let mut take_off = unliked.clone().unwrap_or_default();
        take_off.retain(|id| !waiting.contains_key(id));
        let like: Vec<SongItem> = found.songs.into_iter().map(|s| s.song).filter(|song| there.contains(&song.id) && !here.contains(&song.id) && !waiting.contains_key(&song.id)).collect();
        self.library.match_likes(&like, &take_off).await.map_err(Trouble::Other)?;
        moved.to_here += like.len() + take_off.len();
        self.remember(|memory| {
            let before = memory.likes.take().filter(|_| unliked.is_none()).unwrap_or_default();
            memory.likes = Some(there.into_iter().chain(before).collect());
        });
        Ok(())
    }

    async fn sync_list(&self, remote: &impl Remote, list: &LocalPlaylist, youtube_id: &str, moved: &mut Moved) -> Result<(), Trouble> {
        let found = remote.playlist(youtube_id).await?;
        let mut there: HashSet<String> = found.songs.iter().map(|s| s.song.id.clone()).chain(found.greyed_out).collect();
        let songs = self.library.playlist_songs(&list.id).await.map(|(_, _, _, songs)| songs).unwrap_or_default();
        let songs: Vec<String> = songs.into_iter().filter(is_on_youtube).map(|song| song.id).collect();
        let mut here: HashSet<String> = songs.iter().cloned().collect();
        let both = locked(&self.memory).lists.get(&list.id).cloned();
        let plan = plan(&here, &there, both.as_ref(), found.is_mine, found.is_whole);

        let mut added = HashSet::new();
        let add: Vec<SongItem> = found.songs.iter().map(|s| &s.song).filter(|song| plan.add_here.contains(&song.id) && added.insert(song.id.clone())).cloned().collect();
        self.library.match_playlist(&list.id, &add, &plan.take_here).await.map_err(Trouble::Other)?;
        moved.to_here += add.len() + plan.take_here.len();
        here.extend(added);
        here.retain(|id| !plan.take_here.contains(id));

        // in the order they have here
        let send: Vec<String> = songs.into_iter().filter(|id| plan.add_there.contains(id)).collect();
        let take_out: Vec<(String, String)> = found.songs.iter().filter(|s| plan.take_there.contains(&s.song.id)).filter_map(|s| Some((s.song.id.clone(), s.entry.clone()?))).collect();
        let mut trouble = None;
        if !send.is_empty() {
            match remote.add(youtube_id, &send).await {
                Ok(()) => there.extend(send.iter().cloned()),
                Err(why) => trouble = Some(why),
            }
        }
        if trouble.is_none() && !take_out.is_empty() {
            match remote.take_out(youtube_id, &take_out).await {
                Ok(()) => there.retain(|id| !take_out.iter().any(|(gone, _)| gone == id)),
                Err(why) => trouble = Some(why),
            }
        }
        if trouble.is_none() {
            moved.to_youtube += send.len() + take_out.len();
        }
        // written down even when youtube refused, since the changes here did happen
        self.remember(|memory| {
            memory.lists.insert(list.id.clone(), agreed(&here, &there, both.as_ref()));
        });
        trouble.map_or(Ok(()), Err)
    }

    // makes a private copy of a playlist on youtube music and keeps the two in step from then on, giving back how many songs can't go there
    pub async fn put_on_youtube(&self, remote: &impl Remote, id: &str) -> Result<usize, Trouble> {
        let _running = self.running.lock().await;
        let Some(list) = self.library.own_playlists().await.into_iter().map(|(list, _)| list).find(|list| list.id == id) else {
            return Err(Trouble::Other("That playlist isn't here anymore.".into()));
        };
        if list.youtube_id().is_some() {
            return Ok(0);
        }
        let songs = self.library.playlist_songs(id).await.map(|(_, _, _, songs)| songs).unwrap_or_default();
        let sent: Vec<String> = songs.iter().filter(|song| is_on_youtube(song)).map(|song| song.id.clone()).collect();
        let youtube_id = remote.create_playlist(&list.name).await?;
        // linked before the songs go up, so a sync later finishes what gets interrupted here instead of making a second copy
        self.library.link_to_youtube(id, Some(&youtube_id)).await.map_err(Trouble::Other)?;
        if !sent.is_empty() {
            remote.add(&youtube_id, &sent).await?;
        }
        self.remember(|memory| {
            memory.lists.insert(id.to_string(), sent.iter().cloned().collect());
        });
        Ok(songs.len() - sent.len())
    }
}

#[cfg(test)]
mod tests;
