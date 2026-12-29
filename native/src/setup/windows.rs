// the parts of installing only windows has, its list of installed apps, the start menu and its own folders

use super::install::{Places, APP_FOLDER};
use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::Child;
use windows::core::{Interface, GUID, HSTRING};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::WaitForInputIdle;
use windows::Win32::UI::Shell::{FOLDERID_Programs, FOLDERID_UserProgramFiles, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DONT_VERIFY};

// the entry settings lists mochy under, the same one the first installer kit by SeaTobias3434 used so its installs are recognised
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MochyDesktop.Unified";
const LINK: &str = "Mochy.lnk";
// how long the installed copy gets to put its window up
const OPENING_MS: u32 = 12_000;

// where mochy goes unless something else is picked, or where it already is
pub(super) fn usual_places() -> Places {
    let app = installed_at().or_else(|| Some(known_folder(&FOLDERID_UserProgramFiles)?.join(APP_FOLDER)));
    Places { app: app.unwrap_or_default(), data: mochy_core::profiles::base_dir() }
}

pub(super) fn installed_at() -> Option<PathBuf> {
    read_text(ENTRY, "InstallLocation").map(PathBuf::from).filter(|dir| dir.is_absolute())
}

// true when this very program is the installed one, not a download that's being run
pub(super) fn is_installed_copy() -> bool {
    let own = std::env::current_exe().ok().and_then(|exe| exe.parent()?.canonicalize().ok());
    own.is_some() && own == installed_at().and_then(|dir| dir.canonicalize().ok())
}

// puts mochy in the start menu and in settings, or in neither
pub(super) fn announce(program: &Path) -> io::Result<()> {
    let was_known = installed_at().is_some();
    let menu = known_folder(&FOLDERID_Programs).ok_or(io::ErrorKind::NotFound)?.join(LINK);
    let told = make_link(&menu, program).and_then(|()| write_entry(ENTRY, program));
    if told.is_err() && !was_known {
        forget();
    }
    Ok(told?)
}

// takes mochy out of settings and the start menu
pub(super) fn forget() {
    if let Some(menu) = known_folder(&FOLDERID_Programs) {
        let _ = std::fs::remove_file(menu.join(LINK));
    }
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(ENTRY)) };
}

// an update inside the app only swaps the program, so the version settings shows is put right on the next start
pub(super) fn refresh_version() {
    let current = env!("CARGO_PKG_VERSION");
    if !is_installed_copy() || read_text(ENTRY, "DisplayVersion").as_deref() == Some(current) {
        return;
    }
    if let Ok(entry) = Key::open(ENTRY) {
        let _ = entry.text("DisplayVersion", current);
    }
}

// waits until a program that was just started has its window up and listens
pub(super) fn wait_until_open(child: &Child) {
    unsafe { WaitForInputIdle(HANDLE(child.as_raw_handle()), OPENING_MS) };
}

fn known_folder(which: &GUID) -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(which, KF_FLAG_DONT_VERIFY, None).ok()?;
        let folder = path.to_hstring().to_os_string();
        CoTaskMemFree(Some(path.0 as *const _));
        Some(PathBuf::from(folder))
    }
}

fn make_link(link: &Path, program: &Path) -> windows::core::Result<()> {
    let words = |path: &Path| HSTRING::from(path.as_os_str());
    unsafe {
        let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let made = (|| {
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shell.SetPath(&words(program))?;
            shell.SetIconLocation(&words(program), 0)?;
            shell.SetWorkingDirectory(&words(program.parent().unwrap_or(program)))?;
            shell.cast::<IPersistFile>()?.Save(&words(link), true)
        })();
        if started.is_ok() {
            CoUninitialize();
        }
        made
    }
}

fn write_entry(path: &str, program: &Path) -> windows::core::Result<()> {
    let folder = program.parent().unwrap_or(program);
    let size = std::fs::metadata(program).map_or(0, |m| m.len() / 1024) as u32;
    let entry = Key::open(path)?;
    entry.text("DisplayName", "Mochy")?;
    entry.text("DisplayVersion", env!("CARGO_PKG_VERSION"))?;
    entry.text("Publisher", "Mochy")?;
    entry.text("DisplayIcon", &program.display().to_string())?;
    entry.text("InstallLocation", &folder.display().to_string())?;
    entry.text("UninstallString", &format!("\"{}\" {}", program.display(), super::REMOVE_FLAG))?;
    entry.text("URLInfoAbout", &format!("https://github.com/{}", mochy_core::updater::REPO))?;
    entry.number("EstimatedSize", size)?;
    entry.number("NoModify", 1)?;
    entry.number("NoRepair", 1)
}

fn read_text(path: &str, name: &str) -> Option<String> {
    let mut words = [0u16; 1024];
    let mut size = std::mem::size_of_val(&words) as u32;
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(words.as_mut_ptr().cast()), Some(&mut size)) };
    read.ok().ok()?;
    // the size counts bytes and the zero at the end
    let length = (size as usize / 2).saturating_sub(1);
    String::from_utf16(&words[..length]).ok().filter(|text| !text.is_empty())
}

// one of this user's registry keys, open for writing
struct Key(HKEY);

impl Key {
    // makes the key when it isn't there yet
    fn open(path: &str) -> windows::core::Result<Self> {
        let mut key = HKEY::default();
        unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None) }.ok()?;
        Ok(Self(key))
    }

    fn text(&self, name: &str, value: &str) -> windows::core::Result<()> {
        let bytes: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        self.set(name, REG_SZ, &bytes)
    }

    fn number(&self, name: &str, value: u32) -> windows::core::Result<()> {
        self.set(name, REG_DWORD, &value.to_le_bytes())
    }

    fn set(&self, name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) -> windows::core::Result<()> {
        unsafe { RegSetValueExW(self.0, &HSTRING::from(name), None, kind, Some(bytes)) }.ok()
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // a key of its own, so testing never touches a real install
    #[test]
    fn the_settings_entry_reads_back() {
        let path = format!(r"Software\MochyTest\{}", std::process::id());
        let program = Path::new(r"C:\Users\me\Apps\Mochy Desktop\Mochy.exe");
        write_entry(&path, program).unwrap();
        assert_eq!(read_text(&path, "InstallLocation").as_deref(), Some(r"C:\Users\me\Apps\Mochy Desktop"));
        assert_eq!(read_text(&path, "UninstallString").as_deref(), Some(r#""C:\Users\me\Apps\Mochy Desktop\Mochy.exe" --uninstall"#));
        assert_eq!(read_text(&path, "Missing"), None);
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&path)) }.ok().unwrap();
        assert_eq!(read_text(&path, "InstallLocation"), None);
    }

    #[test]
    fn a_link_is_made() {
        let link = std::env::temp_dir().join(format!("mochy-link-{}.lnk", std::process::id()));
        make_link(&link, &std::env::current_exe().unwrap()).unwrap();
        assert!(std::fs::metadata(&link).unwrap().len() > 0);
        let _ = std::fs::remove_file(&link);
    }

    #[test]
    fn windows_names_its_folders() {
        assert!(known_folder(&FOLDERID_Programs).unwrap().is_absolute());
        assert!(known_folder(&FOLDERID_UserProgramFiles).unwrap().is_absolute());
    }
}
