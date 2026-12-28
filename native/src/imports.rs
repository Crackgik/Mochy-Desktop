// bringing music over from files and other services and keeping up with youtube music, the pages ask here and read back where things are

use crate::sign_in::SignIn;
use mochy_core::import::account::{self, Account, Listed, Service, Trouble};
use mochy_core::import::job::{Importer, Progress, Summary};
use mochy_core::import::{csv, phone_zip, Found};
use mochy_core::library::Library;
use mochy_core::profiles;
use mochy_core::youtube::account::YouTubeAccount;
use mochy_core::youtube::innertube::InnerTube;
use mochy_core::youtube::models::SongItem;
use mochy_core::youtube::sync::{Moved, Status, YouTubeSync};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::task::AbortHandle;

// an import saves many times a second at its fastest, and drawing the whole library again each time would stutter
const REFRESH: Duration = Duration::from_secs(2);
// the first sync after a start waits until the app has settled
const AFTER_LAUNCH: Duration = Duration::from_secs(8);
const LOST: &str = "Something went wrong while bringing your music in. Try again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    // what mochy on a phone exports
    Phone,
    Csv,
}

// where bringing something in is, each one is a page of its own
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Step {
    #[default]
    Idle,
    OpeningFile(FileKind),
    SigningIn(Service),
    Loading(Service),
    Choosing { service: Service, name: Option<String>, lists: Arc<Vec<Listed>> },
    Reading { service: Service, list: String, done: usize, total: usize },
    Failed { service: Option<Service>, message: String },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Syncing {
    #[default]
    Idle,
    Running,
    Done(Moved),
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub step: Step,
    pub import: Option<Progress>,
    // how the last import ended, until it's been read
    pub result: Option<Result<Arc<Summary>, String>>,
    // playlists that couldn't be read from the account
    pub unread: Vec<String>,
    pub youtube: Status,
    pub syncing: Syncing,
    // the zip from a phone said whose it is, so nobody has to be asked
    pub brought_owner: bool,
}

// what the pages can ask for
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    PickFile(FileKind),
    SignIn(Service),
    ChooseFromYouTube,
    // the playlists that were picked
    Bring(Vec<Listed>),
    Back,
    CancelImport,
    SeenResult,
    SyncNow,
    SyncOnLaunch(bool),
    SignOut,
    PutOnYouTube(String),
}

struct Desk {
    library: Arc<Library>,
    importer: Arc<Importer>,
    youtube: YouTubeSync,
    state: Mutex<State>,
    // signed in only until its songs are read
    account: Mutex<Option<Arc<Account>>>,
    busy: Mutex<Option<AbortHandle>>,
    // the sync that's going on, which goes on by itself while other things start and end
    syncing: Mutex<Option<AbortHandle>>,
    refreshed: Mutex<Option<Instant>>,
    wake: crate::backend::Wake,
    // asks for a fresh look at the library and the settings
    refresh: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub struct Imports {
    desk: Arc<Desk>,
    runtime: Handle,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl Imports {
    pub(crate) fn new(library: Arc<Library>, runtime: Handle, wake: crate::backend::Wake, refresh: Box<dyn Fn() + Send + Sync>) -> Self {
        let youtube = YouTubeSync::open(library.clone());
        let state = State { youtube: youtube.status(), ..State::default() };
        let desk = Desk { importer: Importer::new(library.clone()), youtube, library, state: Mutex::new(state), account: Mutex::default(), busy: Mutex::default(), syncing: Mutex::default(), refreshed: Mutex::default(), wake, refresh };
        Self { desk: Arc::new(desk), runtime }
    }

    pub fn state(&self) -> State {
        lock(&self.desk.state).clone()
    }

    pub fn ask(&self, ask: Ask) {
        match ask {
            Ask::PickFile(kind) => self.pick_file(kind),
            Ask::SignIn(service) => self.sign_in(service),
            Ask::ChooseFromYouTube => self.choose_from_youtube(),
            Ask::Bring(picked) => self.bring(picked),
            Ask::Back => self.back(),
            Ask::CancelImport => self.cancel_import(),
            Ask::SeenResult => self.seen_result(),
            Ask::SyncNow => self.sync_now(),
            Ask::SyncOnLaunch(on_launch) => self.sync_on_launch(on_launch),
            Ask::SignOut => self.sign_out(),
            Ask::PutOnYouTube(playlist) => self.put_on_youtube(playlist),
        }
    }

    // goes on with an import that was cut short, and catches up with youtube music
    pub(crate) fn resume(&self) {
        if self.desk.importer.has_work() {
            self.work();
        }
        if self.desk.youtube.status().on_launch {
            let desk = self.desk.clone();
            self.runtime.spawn(async move {
                tokio::time::sleep(AFTER_LAUNCH).await;
                desk.sync().await;
            });
        }
    }

    // only one of these goes on at a time, a new one ends the one before it and closes its sign in page
    fn begin<F: Future<Output = ()> + Send + 'static>(&self, work: impl FnOnce(Arc<Desk>) -> F) {
        self.back();
        let task = self.runtime.spawn(work(self.desk.clone()));
        *lock(&self.desk.busy) = Some(task.abort_handle());
    }

    // back to the start, whatever was going on
    fn back(&self) {
        if let Some(busy) = lock(&self.desk.busy).take() {
            busy.abort();
        }
        *lock(&self.desk.account) = None;
        self.desk.step(Step::Idle);
    }

    fn pick_file(&self, kind: FileKind) {
        let imports = self.clone();
        self.begin(move |desk| async move {
            let picked = tokio::task::spawn_blocking(move || match kind {
                FileKind::Phone => crate::system::pick_file_now("Choose your Mochy backup", "Mochy backup", &["zip"]),
                FileKind::Csv => crate::system::pick_file_now("Choose a CSV file", "CSV file", &["csv", "tsv", "txt"]),
            });
            if let Ok(Some(path)) = picked.await {
                imports.open_file(&desk, kind, path).await;
            }
        });
    }

    // a file that was dropped on the window
    pub fn drop_file(&self, path: PathBuf) {
        let Some(kind) = kind_of(&path) else { return };
        let imports = self.clone();
        self.begin(move |desk| async move { imports.open_file(&desk, kind, path).await });
    }

    async fn open_file(&self, desk: &Arc<Desk>, kind: FileKind, path: PathBuf) {
        desk.step(Step::OpeningFile(kind));
        let opened = match kind {
            FileKind::Phone => desk.bring_phone(path).await,
            FileKind::Csv => desk.bring_csv(path).await,
        };
        match opened {
            Ok(()) => {
                desk.step(Step::Idle);
                self.work();
            }
            Err(message) => desk.step(Step::Failed { service: None, message }),
        }
    }

    fn sign_in(&self, service: Service) {
        self.begin(move |desk| async move { desk.sign_in(service).await });
    }

    // the youtube account is already signed in, so this goes straight to its playlists
    fn choose_from_youtube(&self) {
        self.begin(|desk| async move {
            let Some(youtube) = desk.youtube.account() else { return desk.sign_in(Service::YouTube).await };
            desk.list(Account::from(youtube)).await;
        });
    }

    // reads the picked playlists and hands them to the import
    fn bring(&self, picked: Vec<Listed>) {
        let Some(account) = lock(&self.desk.account).take() else { return };
        let imports = self.clone();
        self.begin(move |desk| async move {
            if desk.read(&account, picked).await {
                imports.work();
            }
        });
    }

    // once both sides have the same songs from youtube, the first sync can remember what they agree on
    fn work(&self) {
        let imports = self.clone();
        self.runtime.spawn(async move {
            if imports.desk.work().await {
                imports.sync_now();
            }
        });
    }

    fn cancel_import(&self) {
        self.desk.importer.cancel();
        self.desk.change(|state| state.import = None);
        (self.desk.refresh)();
    }

    // another mochy is about to open this library, so nothing here may write to it anymore
    pub fn pause(&self) {
        self.back();
        self.desk.importer.pause();
        if let Some(syncing) = lock(&self.desk.syncing).take() {
            syncing.abort();
        }
    }

    fn seen_result(&self) {
        self.desk.change(|state| {
            state.result = None;
            state.unread.clear();
        });
    }

    fn sync_now(&self) {
        if self.state().syncing != Syncing::Running {
            let desk = self.desk.clone();
            let task = self.runtime.spawn(async move { desk.sync().await });
            *lock(&self.desk.syncing) = Some(task.abort_handle());
        }
    }

    fn sync_on_launch(&self, on_launch: bool) {
        if let Err(message) = self.desk.youtube.sync_on_launch(on_launch) {
            self.desk.change(|state| state.syncing = Syncing::Failed(message));
        }
        self.desk.show_youtube();
    }

    fn sign_out(&self) {
        self.desk.youtube.sign_out();
        self.desk.change(|state| state.syncing = Syncing::Idle);
        self.desk.show_youtube();
    }

    fn put_on_youtube(&self, playlist: String) {
        if self.state().syncing != Syncing::Running {
            let desk = self.desk.clone();
            let task = self.runtime.spawn(async move { desk.put_on_youtube(&playlist).await });
            *lock(&self.desk.syncing) = Some(task.abort_handle());
        }
    }

    // a like or unlike made here goes up right away, and waits for the next sync when that doesn't work
    pub(crate) async fn liked(&self, song: &SongItem, is_liked: bool) {
        if self.desk.youtube.note_like(song, is_liked) {
            if let Some(account) = self.desk.youtube.account() {
                let _ = self.desk.youtube.push_likes(&account).await;
            }
        }
    }

    // the name and photo someone picked for themselves
    pub fn introduce(&self, name: String, photo: Option<Vec<u8>>) {
        let desk = self.desk.clone();
        self.runtime.spawn(async move {
            desk.introduce(Some(&name), photo.as_deref(), true).await;
            (desk.refresh)();
        });
    }
}

impl Desk {
    fn change(&self, change: impl FnOnce(&mut State)) {
        change(&mut lock(&self.state));
        (self.wake)();
    }

    fn step(&self, step: Step) {
        self.change(|state| state.step = step);
    }

    fn show_youtube(&self) {
        let status = self.youtube.status();
        self.change(|state| state.youtube = status);
    }

    async fn introduce(&self, name: Option<&str>, photo: Option<&[u8]>, replace: bool) {
        if let Err(message) = self.library.introduce(name, photo, replace).await {
            crate::diag::log(&message);
            return;
        }
        // the profile has a name of its own in the list of profiles, which should say the same
        let name = name.map(str::trim).filter(|name| !name.is_empty()).map(str::to_string);
        if let Some(name) = name {
            let _ = tokio::task::spawn_blocking(move || profiles::rename(&profiles::load().active, &name)).await;
        }
    }

    async fn bring_phone(&self, path: PathBuf) -> Result<(), String> {
        let covers = self.library.covers_dir();
        let backup = tokio::task::spawn_blocking(move || phone_zip::open(&path, &covers)).await.map_err(|_| LOST)??;
        let brought = self.library.bring_in(backup.arrivals).await?;
        let owner = backup.owner;
        if !self.library.has_owner().await {
            self.introduce(owner.name.as_deref(), owner.photo.as_deref(), false).await;
        }
        let summary = Summary { label: "Mochy".into(), brought, missing: Vec::new() };
        self.change(|state| {
            state.brought_owner |= owner.name.is_some();
            state.result = Some(Ok(Arc::new(summary)));
        });
        (self.refresh)();
        Ok(())
    }

    async fn bring_csv(&self, path: PathBuf) -> Result<(), String> {
        let name = path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let raw = tokio::fs::read(&path).await.map_err(|_| "Couldn't open that file. Check that it's still there and try again.")?;
        let fallback = name.clone();
        let found = tokio::task::spawn_blocking(move || csv::read(&raw, &fallback)).await.map_err(|_| LOST)??;
        self.importer.add("csv", &name, found);
        Ok(())
    }

    async fn sign_in(&self, service: Service) {
        self.step(Step::SigningIn(service));
        let failed = |message| self.step(Step::Failed { service: Some(service), message });
        let (tell, mut reports) = tokio::sync::mpsc::unbounded_channel();
        let page = match SignIn::open(service, tell) {
            Ok(page) => page,
            Err(message) => return failed(message),
        };
        let account = match account::sign_in(service, &mut reports, crate::diag::log).await {
            Ok(Some(account)) => account,
            Ok(None) => return page.trouble().map_or_else(|| self.step(Step::Idle), failed),
            Err(trouble) => return failed(trouble.message()),
        };
        drop(page);
        if let Some(login) = account.youtube_login() {
            if let Err(message) = self.youtube.sign_in(login) {
                return failed(message);
            }
            self.change(|state| state.syncing = Syncing::Idle);
            self.show_youtube();
        }
        self.list(account).await;
    }

    async fn list(&self, account: Account) {
        let service = account.service;
        self.step(Step::Loading(service));
        match account.playlists().await {
            Ok(lists) => {
                let name = account.name.clone();
                *lock(&self.account) = Some(Arc::new(account));
                self.step(Step::Choosing { service, name, lists: Arc::new(lists) });
            }
            Err(trouble) => self.step(Step::Failed { service: Some(service), message: trouble.message() }),
        }
    }

    // true once everything that could be read is waiting to be imported
    async fn read(&self, account: &Account, picked: Vec<Listed>) -> bool {
        let service = account.service;
        let (mut found, mut unread) = (Found::default(), Vec::new());
        let total = picked.len();
        for (done, list) in picked.into_iter().enumerate() {
            self.step(Step::Reading { service, list: list.name.clone(), done, total });
            match account.tracks(&list).await {
                Ok(tracks) if list.is_liked => found.liked.extend(tracks),
                Ok(tracks) => found.playlists.push(list.into_list(tracks)),
                Err(trouble @ (Trouble::SignedOut(_) | Trouble::Offline(_))) => {
                    self.step(Step::Failed { service: Some(service), message: trouble.message() });
                    return false;
                }
                Err(_) => unread.push(list.name),
            }
        }
        if found.is_empty() {
            self.step(Step::Failed { service: Some(service), message: format!("Couldn't read those playlists from {}. Try again in a minute.", service.name()) });
            return false;
        }
        self.importer.add(service.key(), service.name(), found);
        self.change(|state| {
            state.unread = unread;
            state.step = Step::Idle;
        });
        true
    }

    // brings in everything that's waiting, true when some of it came from youtube
    async fn work(&self) -> bool {
        let innertube = InnerTube::new();
        let from_youtube = Mutex::new(false);
        let tell = || {
            let progress = self.importer.progress();
            self.change(|state| state.import = progress);
            let mut last = lock(&self.refreshed);
            if last.is_none_or(|last| last.elapsed() > REFRESH) {
                *last = Some(Instant::now());
                (self.refresh)();
            }
        };
        let done = |result: Result<Summary, String>| {
            *lock(&from_youtube) |= result.as_ref().is_ok_and(|summary| summary.label == Service::YouTube.name());
            self.change(|state| state.result = Some(result.map(Arc::new)));
            (self.refresh)();
        };
        self.importer.run(&*innertube, tell, done).await;
        from_youtube.into_inner().unwrap_or_default()
    }

    async fn sync(&self) {
        let Some(account) = self.youtube.account() else { return };
        if lock(&self.state).syncing == Syncing::Running {
            return;
        }
        self.change(|state| state.syncing = Syncing::Running);
        let moved = self.youtube.run(&account).await;
        self.finish_sync(moved);
    }

    fn finish_sync(&self, moved: Result<Moved, Trouble>) {
        let syncing = moved.map_or_else(|trouble| Syncing::Failed(trouble.message()), Syncing::Done);
        self.change(|state| state.syncing = syncing);
        self.show_youtube();
        (self.refresh)();
    }

    async fn put_on_youtube(&self, playlist: &str) {
        let Some(account): Option<YouTubeAccount> = self.youtube.account() else { return };
        self.change(|state| state.syncing = Syncing::Running);
        let put = self.youtube.put_on_youtube(&account, playlist).await;
        self.finish_sync(put.map(|_| Moved::default()));
    }
}

// the extension of a file dropped on the window says what it is
fn kind_of(path: &Path) -> Option<FileKind> {
    match path.extension()?.to_str()?.to_lowercase().as_str() {
        "zip" => Some(FileKind::Phone),
        "csv" | "tsv" => Some(FileKind::Csv),
        _ => None,
    }
}
