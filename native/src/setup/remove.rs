// takes mochy off the computer again, the program, its start menu entry and its place in settings, and never the library

use super::install::{ARRIVING, PROGRAM};
use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, io, thread};

// the copy that started this one needs a moment to close before its file can go
const PATIENCE: Duration = Duration::from_secs(6);

// deletes only what mochy put there, so anything else someone kept in the folder stays, and the folder with it
fn clear_folder(dir: &Path, patience: Duration) -> io::Result<()> {
    remove_patiently(&dir.join(PROGRAM), patience)?;
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if is_leftover(&entry.file_name().to_string_lossy()) {
            let _ = fs::remove_file(entry.path());
        }
    }
    let _ = fs::remove_dir(dir);
    Ok(())
}

// the version before the last update, and a new one that never made it into place
fn is_leftover(name: &str) -> bool {
    name == "Mochy.old.exe" || name == ARRIVING || (name.starts_with("Mochy.") && name.ends_with(".new"))
}

fn remove_patiently(file: &Path, patience: Duration) -> io::Result<()> {
    let until = Instant::now() + patience;
    loop {
        match fs::remove_file(file) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) if Instant::now() >= until => return Err(e),
            Err(_) => thread::sleep(Duration::from_millis(150)),
        }
    }
}

// the program goes first, so if it can't be deleted mochy stays listed and this can be tried again
#[cfg(windows)]
pub(super) fn remove() -> Result<(), &'static str> {
    if let Some(dir) = super::windows::installed_at() {
        clear_folder(&dir, PATIENCE).map_err(|e| {
            crate::diag::log(&format!("couldn't remove mochy ({e})"));
            "Mochy couldn't be removed. Close it, also in the tray, and try again."
        })?;
    }
    super::windows::forget();
    Ok(())
}

// there's nothing registered to take away elsewhere, the page only shows up there in a snapshot
#[cfg(not(windows))]
pub(super) fn remove() -> Result<(), &'static str> {
    Err("Mochy couldn't be removed. Close it, also in the tray, and try again.")
}

// windows can't delete a program while it runs, so a copy in the temp folder takes over and this one closes
#[cfg(windows)]
pub(super) fn step_aside() -> io::Result<()> {
    let temp = std::env::temp_dir();
    let folder = temp.join(format!("mochy-remove-{}", std::process::id()));
    fs::create_dir_all(&folder)?;
    let copy = folder.join(PROGRAM);
    fs::copy(std::env::current_exe()?, &copy)?;
    // it starts in the temp folder, since a program holds on to the folder it was started in
    std::process::Command::new(copy).args([super::REMOVE_FLAG, super::STEPPED_ASIDE]).current_dir(temp).spawn().map(|_| ())
}

// the last thing the temporary copy does, a hidden prompt deletes it a few seconds after it closed
#[cfg(windows)]
pub(super) fn clean_up_after() {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let Some(folder) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) else { return };
    // the folder goes in through the environment, so no odd character in someone's name can break the command
    let script = format!("/D /C \"ping -n 4 127.0.0.1 >nul & del /f /q \"%mochy_leftover%\\{PROGRAM}\" & rmdir \"%mochy_leftover%\"\"");
    let _ = std::process::Command::new("cmd.exe").raw_arg(script).env("mochy_leftover", folder).current_dir(std::env::temp_dir()).creation_flags(NO_WINDOW).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mochys_own_files_go() {
        let dir = std::env::temp_dir().join(format!("mochy-removal-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Mochy")).unwrap();
        for name in [PROGRAM, "Mochy.old.exe", ARRIVING, "Mochy.1234.new", "Mochy notes.txt", "song.mp3"] {
            fs::write(dir.join(name), "x").unwrap();
        }
        clear_folder(&dir, Duration::ZERO).unwrap();
        let mut left: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["Mochy", "Mochy notes.txt", "song.mp3"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_folder_goes_too() {
        let dir = std::env::temp_dir().join(format!("mochy-removal-empty-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(PROGRAM), "x").unwrap();
        clear_folder(&dir, Duration::ZERO).unwrap();
        assert!(!dir.exists());
        // a second go finds nothing and is fine with that
        clear_folder(&dir, Duration::ZERO).unwrap();
    }
}
