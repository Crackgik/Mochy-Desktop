// runs whole syncs against a made up youtube

use super::*;
use crate::youtube::account::RemoteSong;

#[derive(Default)]
struct Fake {
    likes: Mutex<Vec<String>>,
    lists: Mutex<BTreeMap<String, Vec<String>>>,
    is_someone_elses: bool,
    is_broken: bool,
    refuses_changes: bool,
}

fn song(id: &str) -> SongItem {
    SongItem { id: full(id), title: id.into(), artists: Vec::new(), album: None, duration: None, thumbnail: String::new(), explicit: false, music_video_type: None, source: None }
}

// ids are eleven letters long on youtube
fn full(id: &str) -> String {
    format!("{id:_<11}")
}

fn all(ids: &str) -> Vec<String> {
    ids.split_whitespace().map(full).collect()
}

impl Fake {
    fn page(&self, ids: &[String]) -> RemoteList {
        let song = |id: &String| RemoteSong { song: song(id), entry: Some(format!("entry {id}")) };
        RemoteList { songs: ids.iter().map(song).collect(), greyed_out: Vec::new(), is_mine: !self.is_someone_elses, is_whole: true }
    }

    fn list(&self, id: &str) -> Vec<String> {
        self.lists.lock().unwrap()[id].clone()
    }

    fn check(&self) -> Result<(), Trouble> {
        if self.refuses_changes { Err(Trouble::Other("no".into())) } else { Ok(()) }
    }
}

impl Remote for Fake {
    async fn liked(&self) -> Result<RemoteList, Trouble> {
        if self.is_broken { Err(Trouble::Offline("offline".into())) } else { Ok(self.page(&self.likes.lock().unwrap())) }
    }
    async fn playlist(&self, id: &str) -> Result<RemoteList, Trouble> {
        self.lists.lock().unwrap().get(id).map(|ids| self.page(ids)).ok_or(Trouble::Other("gone".into()))
    }
    async fn like(&self, song: &str, is_liked: bool) -> Result<(), Trouble> {
        self.check()?;
        let mut likes = self.likes.lock().unwrap();
        likes.retain(|id| id != song);
        if is_liked {
            likes.insert(0, song.to_string());
        }
        Ok(())
    }
    async fn create_playlist(&self, name: &str) -> Result<String, Trouble> {
        self.lists.lock().unwrap().insert(format!("PL{name}"), Vec::new());
        Ok(format!("PL{name}"))
    }
    async fn add(&self, playlist: &str, songs: &[String]) -> Result<(), Trouble> {
        self.check()?;
        self.lists.lock().unwrap().get_mut(playlist).unwrap().extend(songs.iter().cloned());
        Ok(())
    }
    async fn take_out(&self, playlist: &str, songs: &[(String, String)]) -> Result<(), Trouble> {
        self.check()?;
        assert!(songs.iter().all(|(id, entry)| *entry == format!("entry {id}")));
        self.lists.lock().unwrap().get_mut(playlist).unwrap().retain(|id| !songs.iter().any(|(gone, _)| gone == id));
        Ok(())
    }
}

struct Here {
    library: Arc<Library>,
    sync: YouTubeSync,
}

impl Here {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("mochy-sync-{}", uuid::Uuid::new_v4()));
        let library = Library::open(dir.join("Library.json"));
        let sync = YouTubeSync::open(library.clone());
        sync.sign_in(Login { cookie: "SAPISID=x".into(), handle: Some("@sam".into()), ..Login::default() }).unwrap();
        Self { library, sync }
    }

    async fn toggle(&self, id: &str) {
        let is_liked = self.library.toggle_like(song(id)).await.unwrap();
        assert!(self.sync.note_like(&song(id), is_liked));
    }

    async fn likes(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.library.all_liked().await.into_iter().map(|(song, _)| song.id).collect();
        ids.sort();
        ids
    }

    async fn songs(&self, list: &str) -> Vec<String> {
        self.library.playlist_songs(list).await.unwrap().3.into_iter().map(|song| song.id).collect()
    }

    async fn playlist(&self, ids: &str) -> String {
        let list = self.library.create_playlist("mine".into(), "Mine".into(), None, None).await.unwrap().id;
        self.library.add_all_to_playlist(ids.split_whitespace().map(song).collect(), &list).await.unwrap();
        list
    }
}

impl Drop for Here {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.library.data_dir());
    }
}

#[tokio::test]
async fn likes_travel_both_ways_and_imports_stay_here() {
    let here = Here::new();
    let there = Fake { likes: Mutex::new(all("a b")), ..Fake::default() };
    // this one came from an import, so nobody asked for it to go up
    here.library.toggle_like(song("imported")).await.unwrap();
    here.toggle("mine").await;
    here.sync.run(&there).await.unwrap();
    assert_eq!(here.likes().await, all("a b imported mine"));
    assert_eq!(*there.likes.lock().unwrap(), all("mine a b"));

    // unliked on youtube, and another one unliked here
    there.likes.lock().unwrap().retain(|id| *id != full("a"));
    here.toggle("b").await;
    here.sync.run(&there).await.unwrap();
    assert_eq!(here.likes().await, all("imported mine"));
    assert_eq!(*there.likes.lock().unwrap(), all("mine"));
    assert_eq!(here.sync.run(&there).await.unwrap(), Moved::default());
}

#[tokio::test]
async fn an_empty_answer_never_unlikes_everything() {
    let here = Here::new();
    let there = Fake { likes: Mutex::new(all("a b c")), ..Fake::default() };
    here.sync.run(&there).await.unwrap();
    let full_list = std::mem::take(&mut *there.likes.lock().unwrap());
    here.sync.run(&there).await.unwrap();
    assert_eq!(here.likes().await, all("a b c"));
    // and once the list is back a real unlike is still noticed
    *there.likes.lock().unwrap() = full_list[1..].to_vec();
    here.sync.run(&there).await.unwrap();
    assert_eq!(here.likes().await, all("b c"));
}

#[tokio::test]
async fn likes_made_offline_wait_for_the_next_sync() {
    let here = Here::new();
    let mut there = Fake { is_broken: true, ..Fake::default() };
    here.toggle("a").await;
    assert!(matches!(here.sync.run(&there).await, Err(Trouble::Offline(_))));
    // a restart in between doesn't forget them
    let sync = YouTubeSync::open(here.library.clone());
    there.is_broken = false;
    sync.run(&there).await.unwrap();
    assert_eq!(*there.likes.lock().unwrap(), all("a"));
}

#[tokio::test]
async fn a_playlist_goes_up_once_and_stays_in_step() {
    let here = Here::new();
    let there = Fake::default();
    let list = here.playlist("a b c").await;
    let file = SongItem { source: Some("local".into()), ..song("file") };
    here.library.add_all_to_playlist(vec![file], &list).await.unwrap();
    assert_eq!(here.sync.put_on_youtube(&there, &list).await.unwrap(), 1);
    assert_eq!(here.sync.put_on_youtube(&there, &list).await.unwrap(), 0);
    assert_eq!(there.lists.lock().unwrap().len(), 1);
    assert_eq!(there.list("PLMine"), all("a b c"));

    here.library.add_all_to_playlist(vec![song("new")], &list).await.unwrap();
    here.library.remove_from_playlist(&full("a"), &list).await.unwrap();
    *there.lists.lock().unwrap().get_mut("PLMine").unwrap() = all("a b fresh");
    here.sync.run(&there).await.unwrap();
    assert_eq!(here.songs(&list).await, all("b file new fresh"));
    assert_eq!(there.list("PLMine"), all("b fresh new"));
    assert_eq!(here.sync.run(&there).await.unwrap(), Moved::default());
}

#[tokio::test]
async fn a_refused_change_is_tried_again() {
    let here = Here::new();
    let mut there = Fake::default();
    let list = here.playlist("a b").await;
    here.sync.put_on_youtube(&there, &list).await.unwrap();
    here.library.remove_from_playlist(&full("a"), &list).await.unwrap();
    there.refuses_changes = true;
    assert_eq!(here.sync.run(&there).await.unwrap().skipped, ["Mine"]);
    assert_eq!(here.songs(&list).await, all("b"));
    there.refuses_changes = false;
    here.sync.run(&there).await.unwrap();
    assert_eq!(there.list("PLMine"), all("b"));
}

#[tokio::test]
async fn someone_elses_playlist_is_only_followed() {
    let here = Here::new();
    let there = Fake { is_someone_elses: true, lists: Mutex::new(BTreeMap::from([("PLtheirs".to_string(), all("a b"))])), ..Fake::default() };
    let list = here.playlist("a mine").await;
    here.library.link_to_youtube(&list, Some("PLtheirs")).await.unwrap();
    here.sync.run(&there).await.unwrap();
    assert_eq!(here.songs(&list).await, all("a mine b"));
    here.library.remove_from_playlist(&full("b"), &list).await.unwrap();
    here.sync.run(&there).await.unwrap();
    assert_eq!(here.songs(&list).await, all("a mine"));
    assert_eq!(there.list("PLtheirs"), all("a b"));
}

#[tokio::test]
async fn the_session_is_private_and_goes_on_sign_out() {
    let here = Here::new();
    let path = here.library.data_dir().join(ACCOUNT_FILE);
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
    here.sync.sync_on_launch(false).unwrap();
    let status = YouTubeSync::open(here.library.clone()).status();
    assert_eq!((status.is_signed_in, status.handle.as_deref(), status.on_launch), (true, Some("@sam"), false));
    here.toggle("a").await;
    here.sync.sign_out();
    assert!(!path.exists() && !here.sync.status().is_signed_in);
    assert!(!here.sync.note_like(&song("a"), true));
    assert_eq!(here.likes().await, all("a"));
}
