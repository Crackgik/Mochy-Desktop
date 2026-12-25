// several people on one computer, each with their own library, settings and logins, kept in one shared list like the phone's profiles

use serde::{Deserialize, Serialize};
use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

pub const PASSCODE_LENGTH: usize = 6;
const ROUNDS: u32 = 120_000;
const FREE_TRIES: u32 = 5;
const FIRST_WAIT_MS: i64 = 30_000;
const LONGEST_WAIT_MS: i64 = 15 * 60_000;
pub const PRIMARY: &str = "primary";
// an empty file that says setup already ran on this computer
const SET_UP: &str = "setup.done";
// a note naming the folder the data lives in, when another one was picked while installing
const MOVED: &str = "data-folder.txt";

// a passcode as it's kept, never the digits, only a slow salted hash of them
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SaltedHash {
    pub salt: String,
    pub hash: String,
    pub rounds: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    // a colour for the initials badge, picked when the profile is made
    #[serde(default)]
    pub tint: u32,
    #[serde(default)]
    pub passcode: Option<SaltedHash>,
    #[serde(default)]
    pub failed_tries: u32,
    #[serde(default)]
    pub locked_until: i64,
}

impl Profile {
    pub fn locked(&self) -> bool {
        self.passcode.is_some()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registry {
    pub active: String,
    pub profiles: Vec<Profile>,
}

// how a passcode try went
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    Right,
    Wrong { tries_left: u32 },
    Waiting { until_ms: i64 },
}

// where mochy always looks first, it holds the lock and the note that the data is somewhere else
pub fn home_dir() -> PathBuf {
    let folder = if std::env::var("MOCHY_TOUR_DIR").is_ok() { "Mochy-tour" } else { "Mochy" };
    // android has no shared data folder, so the app hands over its own private one
    let root = std::env::var_os("MOCHY_DATA_DIR").map(PathBuf::from).or_else(dirs::data_dir);
    root.unwrap_or_else(|| PathBuf::from(".")).join(folder)
}

// the folder every profile lives under, and the first one's data stays right here so nothing moves for people upgrading
pub fn base_dir() -> PathBuf {
    let home = home_dir();
    moved_to(&home).unwrap_or(home)
}

// only a full path counts, so a damaged note never sends the library somewhere odd
fn moved_to(home: &Path) -> Option<PathBuf> {
    let folder = PathBuf::from(fs::read_to_string(home.join(MOVED)).ok()?.trim());
    folder.is_absolute().then_some(folder)
}

// the data folder when the drive it's on isn't there, since opening anyway would look like an empty library
pub fn unplugged() -> Option<PathBuf> {
    let folder = moved_to(&home_dir())?;
    let drive = folder.ancestors().last()?;
    (!drive.exists()).then_some(folder)
}

// uses this folder for the data from now on, only for a computer without a library yet since saved covers remember their full path
pub fn keep_data_in(folder: &Path) -> std::io::Result<()> {
    point_at(&home_dir(), folder)
}

fn point_at(home: &Path, folder: &Path) -> std::io::Result<()> {
    let name = folder.to_str().ok_or(std::io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    // proves mochy can write there before anything points at it
    let probe = folder.join(".mochy-probe");
    fs::write(&probe, "")?;
    fs::remove_file(&probe)?;
    if folder != home {
        fs::create_dir_all(home)?;
        return fs::write(home.join(MOVED), name);
    }
    match fs::remove_file(home.join(MOVED)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

// true on a computer that never had mochy, so there's no library, no profile list and setup never finished
pub fn first_run() -> bool {
    never_used(&base_dir())
}

// a folder that can't be read counts as used, so nobody with a library is ever greeted as new
fn never_used(base: &Path) -> bool {
    let known = ["Library.json", "profiles/registry.json", SET_UP];
    !known.iter().any(|name| base.join(name).try_exists().unwrap_or(true))
}

// remembers that setup is done, even for someone who closes the app before their library has anything in it
pub fn mark_set_up() -> std::io::Result<()> {
    let base = base_dir();
    fs::create_dir_all(&base)?;
    fs::write(base.join(SET_UP), "")
}

fn registry_path() -> PathBuf {
    base_dir().join("profiles").join("registry.json")
}

// where a profile's library, settings and link pairings live
pub fn data_dir(id: &str) -> PathBuf {
    if id == PRIMARY {
        base_dir()
    } else {
        base_dir().join("profiles").join(safe(id))
    }
}

fn safe(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect()
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

// the list, with the profile from before profiles existed as its first entry
pub fn load() -> Registry {
    let mut reg: Registry = fs::read_to_string(registry_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    if !reg.profiles.iter().any(|p| p.id == PRIMARY) {
        let name = whoami::realname().ok().and_then(|n| n.split_whitespace().next().map(str::to_string)).filter(|n| !n.is_empty()).unwrap_or_else(|| "You".into());
        reg.profiles.insert(0, Profile { id: PRIMARY.into(), name, created_at: now_ms(), tint: 0, passcode: None, failed_tries: 0, locked_until: 0 });
    }
    if !reg.profiles.iter().any(|p| p.id == reg.active) {
        reg.active = PRIMARY.into();
    }
    reg
}

pub fn save(reg: &Registry) -> Result<(), String> {
    let path = registry_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|_| "Couldn't save the profiles.".to_string())?;
    }
    let json = serde_json::to_string_pretty(reg).map_err(|_| "Couldn't save the profiles.".to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).and_then(|_| fs::rename(&tmp, &path)).map_err(|_| "Couldn't save the profiles.".to_string())
}

// the folder the library opens, the active profile's
pub fn active_data_dir() -> PathBuf {
    let dir = data_dir(&load().active);
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn create(name: &str) -> Result<Profile, String> {
    let mut reg = load();
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the profile a name first.".into());
    }
    if reg.profiles.len() >= 8 {
        return Err("That's as many profiles as one computer can hold.".into());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let tint = [0xff5c8a, 0x5cc8ff, 0xffb85c, 0x7cdb8a, 0xb28cff, 0xff8a5c][reg.profiles.len() % 6];
    let profile = Profile { id, name: name.chars().take(32).collect(), created_at: now_ms(), tint, passcode: None, failed_tries: 0, locked_until: 0 };
    reg.profiles.push(profile.clone());
    save(&reg)?;
    let _ = fs::create_dir_all(data_dir(&profile.id));
    Ok(profile)
}

pub fn rename(id: &str, name: &str) -> Result<(), String> {
    let mut reg = load();
    let p = reg.profiles.iter_mut().find(|p| p.id == id).ok_or("That profile is gone.")?;
    let name = name.trim();
    if name.is_empty() {
        return Err("A profile needs a name.".into());
    }
    p.name = name.chars().take(32).collect();
    save(&reg)
}

// deletes a profile and everything in its folder, but the open one and the first one can't go
pub fn delete(id: &str) -> Result<(), String> {
    let mut reg = load();
    if id == reg.active {
        return Err("Switch to another profile before deleting this one.".into());
    }
    if id == PRIMARY {
        return Err("The first profile stays, since it holds this computer's original library.".into());
    }
    reg.profiles.retain(|p| p.id != id);
    save(&reg)?;
    let _ = fs::remove_dir_all(data_dir(id));
    Ok(())
}

// the profile to open on the next start
pub fn set_active(id: &str) -> Result<(), String> {
    let mut reg = load();
    if !reg.profiles.iter().any(|p| p.id == id) {
        return Err("That profile is gone.".into());
    }
    reg.active = id.to_string();
    save(&reg)
}

// sets or clears a passcode, slow on purpose so it runs off the ui thread
pub fn set_passcode(id: &str, passcode: Option<&str>) -> Result<(), String> {
    let hashed = match passcode {
        Some(code) => {
            if code.len() != PASSCODE_LENGTH || !code.chars().all(|c| c.is_ascii_digit()) {
                return Err("A passcode is six digits.".into());
            }
            Some(hash(code))
        }
        None => None,
    };
    let mut reg = load();
    let p = reg.profiles.iter_mut().find(|p| p.id == id).ok_or("That profile is gone.")?;
    p.passcode = hashed;
    p.failed_tries = 0;
    p.locked_until = 0;
    save(&reg)
}

// checks a passcode, counting wrong tries so a guesser has to wait longer and longer
pub fn check(id: &str, passcode: &str) -> Check {
    let mut reg = load();
    let Some(p) = reg.profiles.iter_mut().find(|p| p.id == id) else { return Check::Wrong { tries_left: 0 } };
    let now = now_ms();
    if p.locked_until > now {
        return Check::Waiting { until_ms: p.locked_until };
    }
    let Some(stored) = p.passcode.clone() else { return Check::Right };
    if matches(passcode, &stored) {
        p.failed_tries = 0;
        p.locked_until = 0;
        let _ = save(&reg);
        return Check::Right;
    }
    p.failed_tries += 1;
    let result = if p.failed_tries < FREE_TRIES {
        Check::Wrong { tries_left: FREE_TRIES - p.failed_tries }
    } else {
        // every wrong try past the free ones doubles the wait
        let over = (p.failed_tries - FREE_TRIES).min(5);
        let wait = (FIRST_WAIT_MS << over).min(LONGEST_WAIT_MS);
        p.locked_until = now + wait;
        Check::Waiting { until_ms: p.locked_until }
    };
    let _ = save(&reg);
    result
}

fn hash(secret: &str) -> SaltedHash {
    use ring::rand::SecureRandom;
    let mut salt = [0u8; 16];
    let _ = ring::rand::SystemRandom::new().fill(&mut salt);
    let mut out = [0u8; 32];
    ring::pbkdf2::derive(ring::pbkdf2::PBKDF2_HMAC_SHA256, NonZeroU32::new(ROUNDS).unwrap_or(NonZeroU32::MIN), &salt, secret.as_bytes(), &mut out);
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    SaltedHash { salt: b64.encode(salt), hash: b64.encode(out), rounds: ROUNDS }
}

fn matches(secret: &str, stored: &SaltedHash) -> bool {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let (Ok(salt), Ok(want)) = (b64.decode(&stored.salt), b64.decode(&stored.hash)) else { return false };
    let Some(rounds) = NonZeroU32::new(stored.rounds) else { return false };
    ring::pbkdf2::verify(ring::pbkdf2::PBKDF2_HMAC_SHA256, rounds, &salt, secret.as_bytes(), &want).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_data_folder_is_followed_until_it_is_put_back() {
        let root = std::env::temp_dir().join(format!("mochy-data-folder-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (home, picked) = (root.join("home"), root.join("picked").join("Mochy"));
        assert_eq!(moved_to(&home), None);
        point_at(&home, &picked).unwrap();
        assert_eq!(moved_to(&home), Some(picked.clone()));
        assert_eq!(fs::read_dir(&picked).unwrap().count(), 0);
        point_at(&home, &home).unwrap();
        point_at(&home, &home).unwrap();
        assert_eq!(moved_to(&home), None);
        fs::write(home.join(MOVED), "not/a/full/path").unwrap();
        assert_eq!(moved_to(&home), None);
        // a file in the way means nothing can be saved there, so nothing may point at it
        fs::remove_file(home.join(MOVED)).unwrap();
        fs::write(root.join("file"), "").unwrap();
        assert!(point_at(&home, &root.join("file")).is_err());
        assert_eq!(moved_to(&home), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_an_untouched_folder_is_a_first_run() {
        let base = std::env::temp_dir().join(format!("mochy-first-run-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        assert!(never_used(&base));
        fs::create_dir_all(base.join("profiles")).unwrap();
        assert!(never_used(&base));
        for used in ["Library.json", "profiles/registry.json", SET_UP] {
            fs::write(base.join(used), "").unwrap();
            assert!(!never_used(&base), "{used}");
            fs::remove_file(base.join(used)).unwrap();
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn passcodes_are_hashed_and_checked() {
        let stored = hash("123456");
        assert_ne!(stored.hash, "123456");
        assert!(matches("123456", &stored));
        assert!(!matches("654321", &stored));
    }
}
