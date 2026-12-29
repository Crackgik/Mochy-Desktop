// copies mochy into a folder of its own and tells windows about it, putting everything back if any part of that fails

use mochy_core::profiles;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

// the folders mochy makes inside whatever place was picked
pub(super) const APP_FOLDER: &str = "Mochy Desktop";
pub(super) const DATA_FOLDER: &str = "Mochy";
pub(super) const PROGRAM: &str = "Mochy.exe";
// the new program's name until it's whole
pub(super) const ARRIVING: &str = "Mochy.next";

const CHUNK: usize = 256 * 1024;

#[derive(Clone, Default)]
pub(super) struct Places {
    pub app: PathBuf,
    pub data: PathBuf,
}

// what went wrong in words the user can act on, and which of the two folders it was about
#[derive(Debug, PartialEq)]
pub(super) struct Trouble {
    pub about_data: bool,
    pub message: &'static str,
}

// the picked folder with mochy's own inside it, unless mochy's own is what was picked
pub(super) fn inside(picked: &Path, own: &str) -> PathBuf {
    if picked.file_name().is_some_and(|name| name.eq_ignore_ascii_case(own)) {
        return picked.to_path_buf();
    }
    picked.join(own)
}

// does the whole job and hands back where the installed program is, saying how far along it is on the way
pub(super) fn install(places: &Places, progress: &dyn Fn(f32)) -> Result<PathBuf, Trouble> {
    let mut undo = Undo::default();
    let app_trouble = |e| explain(&e, false);
    let from = std::env::current_exe().map_err(app_trouble)?;
    let program = place_program(&from, &places.app, progress, &mut undo).map_err(app_trouble)?;
    if profiles::first_run() {
        let before = profiles::base_dir();
        profiles::keep_data_in(&places.data).map_err(|e| explain(&e, true))?;
        undo.add(move || drop(profiles::keep_data_in(&before)));
    }
    #[cfg(windows)]
    super::windows::announce(&program).map_err(app_trouble)?;
    undo.keep();
    Ok(program)
}

fn explain(error: &io::Error, about_data: bool) -> Trouble {
    crate::diag::log(&format!("couldn't install ({error})"));
    let message = match error.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => "Windows doesn't let Mochy use that folder. Pick another one.",
        io::ErrorKind::StorageFull => "There isn't enough room there. Pick another folder or free up some space.",
        _ => "Couldn't install Mochy there. Pick another folder and try again.",
    };
    Trouble { about_data, message }
}

// the new program only takes the old one's name once it's whole, and the old one stays beside it until the next start
fn place_program(from: &Path, dir: &Path, progress: &dyn Fn(f32), undo: &mut Undo) -> io::Result<PathBuf> {
    let target = dir.join(PROGRAM);
    if is_same_file(from, &target) {
        return Ok(target);
    }
    make_folder(dir, undo)?;
    let next = dir.join(ARRIVING);
    undo.add({
        let next = next.clone();
        move || drop(fs::remove_file(next))
    });
    copy(from, &next, progress)?;
    if target.try_exists()? {
        let old = target.with_extension("old.exe");
        fs::rename(&target, &old)?;
        let target = target.clone();
        undo.add(move || drop(fs::rename(old, target)));
    }
    fs::rename(&next, &target)?;
    undo.add({
        let target = target.clone();
        move || drop(fs::remove_file(target))
    });
    Ok(target)
}

fn is_same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

// makes the folder and any missing ones above it, and only those are taken away again
fn make_folder(dir: &Path, undo: &mut Undo) -> io::Result<()> {
    let missing: Vec<PathBuf> = dir.ancestors().take_while(|d| !d.exists()).map(Path::to_path_buf).collect();
    fs::create_dir_all(dir)?;
    undo.add(move || missing.iter().for_each(|d| drop(fs::remove_dir(d))));
    Ok(())
}

// written by hand instead of with the system's copy, which would also bring along the mark that says it came from the internet
fn copy(from: &Path, to: &Path, progress: &dyn Fn(f32)) -> io::Result<()> {
    let (mut source, mut out) = (File::open(from)?, File::create(to)?);
    let whole = source.metadata()?.len().max(1);
    let (mut chunk, mut done) = (vec![0u8; CHUNK], 0u64);
    loop {
        let n = source.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        out.write_all(&chunk[..n])?;
        done += n as u64;
        progress(done as f32 / whole as f32);
    }
    out.sync_all()?;
    drop(out);
    if !same_contents(from, to)? {
        return Err(io::Error::other("the copy came out different"));
    }
    Ok(())
}

fn same_contents(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    let mut left = a.metadata()?.len();
    if left != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut from_a, mut from_b) = (vec![0u8; CHUNK], vec![0u8; CHUNK]);
    while left > 0 {
        let n = left.min(CHUNK as u64) as usize;
        a.read_exact(&mut from_a[..n])?;
        b.read_exact(&mut from_b[..n])?;
        if from_a[..n] != from_b[..n] {
            return Ok(false);
        }
        left -= n as u64;
    }
    Ok(true)
}

// what to put back if installing stops halfway, the newest first
#[derive(Default)]
struct Undo(Vec<Box<dyn FnOnce()>>);

impl Undo {
    fn add(&mut self, step: impl FnOnce() + 'static) {
        self.0.push(Box::new(step));
    }

    // it all worked, so nothing gets put back
    fn keep(mut self) {
        self.0.clear();
    }
}

impl Drop for Undo {
    fn drop(&mut self) {
        while let Some(step) = self.0.pop() {
            step();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mochy-install-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_picked_folder_gets_mochys_own_inside_it() {
        assert_eq!(inside(Path::new("/games"), APP_FOLDER), Path::new("/games/Mochy Desktop"));
        assert_eq!(inside(Path::new("/games/mochy desktop"), APP_FOLDER), Path::new("/games/mochy desktop"));
        assert_eq!(inside(Path::new("/"), DATA_FOLDER), Path::new("/Mochy"));
    }

    #[test]
    fn a_new_program_lands_whole() {
        let root = scratch("new");
        let (from, dir) = (root.join("Mochy-setup.exe"), root.join("a").join(APP_FOLDER));
        let program: Vec<u8> = (0..CHUNK * 2 + 77).map(|i| i as u8).collect();
        fs::write(&from, &program).unwrap();
        let (seen, mut undo) = (Cell::new(0.0f32), Undo::default());
        let target = place_program(&from, &dir, &|p| seen.set(p.max(seen.get())), &mut undo).unwrap();
        undo.keep();
        assert_eq!(seen.get(), 1.0);
        assert_eq!(fs::read(&target).unwrap(), program);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        // running setup again from the installed copy has nothing to copy
        place_program(&target, &dir, &|_| panic!("copied onto itself"), &mut Undo::default()).unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_install_leaves_nothing_behind() {
        let root = scratch("undo");
        let from = root.join("new.exe");
        fs::write(&from, "new").unwrap();
        let mut undo = Undo::default();
        place_program(&from, &root.join("a").join("b"), &|_| {}, &mut undo).unwrap();
        drop(undo);
        assert!(!root.join("a").exists());
        assert!(from.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_upgrade_brings_the_old_program_back() {
        let root = scratch("upgrade");
        let (from, dir) = (root.join("new.exe"), root.join(APP_FOLDER));
        fs::create_dir_all(&dir).unwrap();
        fs::write(&from, "new").unwrap();
        fs::write(dir.join(PROGRAM), "old").unwrap();
        fs::write(dir.join("notes.txt"), "mine").unwrap();
        let mut undo = Undo::default();
        place_program(&from, &dir, &|_| {}, &mut undo).unwrap();
        assert_eq!(fs::read_to_string(dir.join(PROGRAM)).unwrap(), "new");
        drop(undo);
        assert_eq!(fs::read_to_string(dir.join(PROGRAM)).unwrap(), "old");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        let _ = fs::remove_dir_all(&root);
    }
}
