// opening a pack, with every byte checked against the hashes in its header before anything in it is used

use super::{clean_path, codec, hex, is_safe_id, sha256, Header, Index, API_VERSION, BUNDLED_DIR, HEADER_BYTES, MAX_BUNDLED, MAX_BUNDLED_ZIP, MAX_ENTRIES, MAX_ENTRY_BYTES, MAX_PAYLOAD_BYTES};
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

const CHANGED: &str = "This pack was changed or damaged after it was made. Download it again.";

#[derive(Clone, Debug)]
pub struct Verified {
    pub header: Header,
    pub index: Index,
    pub sha256: String,
    // every file in the pack by its path, already checked
    pub files: BTreeMap<String, Vec<u8>>,
}

// only the header and the table of contents, which is quick even for a big pack
pub fn inspect(bytes: &[u8]) -> Result<(Header, Index), String> {
    let header = codec::decode_header(bytes)?;
    let packed = bytes.get(HEADER_BYTES..HEADER_BYTES + header.index_len).ok_or(CHANGED)?;
    if sha256(packed) != header.index_sha {
        return Err(CHANGED.into());
    }
    let index = codec::decode_index(packed, header.flags)?;
    check_index(&index)?;
    Ok((header, index))
}

pub fn verify(bytes: &[u8]) -> Result<Verified, String> {
    let (header, index) = inspect(bytes)?;
    if header.api != API_VERSION {
        return Err("This pack was made for another version of Mochy.".into());
    }
    let payload = &bytes[HEADER_BYTES + header.index_len..];
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err("This pack is too big to open.".into());
    }
    if sha256(payload) != header.payload_sha {
        return Err(CHANGED.into());
    }
    let files = unzip(payload)?;
    if files.len() != index.files.len() {
        return Err(CHANGED.into());
    }
    for entry in &index.files {
        let data = files.get(&entry.path).ok_or(CHANGED)?;
        if data.len() as u64 != entry.size_bytes || !hex(&sha256(data)).eq_ignore_ascii_case(&entry.sha256) {
            return Err(CHANGED.into());
        }
    }
    Ok(Verified { header, index, sha256: hex(&sha256(bytes)), files })
}

// writes a checked pack's files into a folder
pub fn extract(pack: &Verified, folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut written = Vec::new();
    for (path, data) in &pack.files {
        let target = folder.join(path);
        let saved = target.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&target, data));
        saved.map_err(|_| format!("Couldn't write {}.", target.display()))?;
        written.push(target);
    }
    Ok(written)
}

fn unzip(payload: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(payload)).map_err(|_| CHANGED)?;
    if zip.len() > MAX_ENTRIES {
        return Err("This pack has too many files in it.".into());
    }
    let mut files = BTreeMap::new();
    let mut total = 0;
    for at in 0..zip.len() {
        let entry = zip.by_index(at).map_err(|_| CHANGED)?;
        if entry.is_dir() {
            continue;
        }
        let path = entry.name().ok().and_then(|name| clean_path(&name)).ok_or("This pack has a file with an unsafe path.")?;
        let mut data = Vec::new();
        entry.take(MAX_ENTRY_BYTES + 1).read_to_end(&mut data).map_err(|_| CHANGED)?;
        total += data.len();
        if data.len() as u64 > MAX_ENTRY_BYTES || total > MAX_PAYLOAD_BYTES * 2 {
            return Err("This pack is too big to open.".into());
        }
        files.insert(path, data);
    }
    Ok(files)
}

// what the phone asks of a table of contents too, so a pack that opens here opens there
pub(super) fn check_index(index: &Index) -> Result<(), String> {
    if !is_safe_id(&index.pack_id) {
        return Err(format!("The pack's id \"{}\" isn't allowed. Use small letters, numbers, dots and dashes.", index.pack_id));
    }
    if index.name.trim().is_empty() || index.version.trim().is_empty() {
        return Err("The pack needs a name and a version.".into());
    }
    if index.providers.is_empty() && index.capabilities == 0 {
        return Err("The pack doesn't say what it does.".into());
    }
    if let Some(bad) = index.providers.iter().find(|p| !is_safe_id(&p.id) || p.entry_class.trim().is_empty()) {
        return Err(format!("The provider \"{}\" isn't set up right.", bad.id));
    }
    if index.modules.len() > MAX_BUNDLED {
        return Err("The pack brings too many modules.".into());
    }
    index.modules.iter().try_for_each(|module| {
        if module.name.trim().is_empty() || module.name.len() > 200 {
            return Err("One of the pack's modules has no name.".to_string());
        }
        // exactly one place to get it from, so a pack can't name a store module and slip in another zip
        let zip = match (&module.zip_path, &module.store_post) {
            (Some(zip), None) => zip,
            (None, Some(_)) => return Ok(()),
            _ => return Err(format!("{} needs either a zip or a store post.", module.name)),
        };
        let safe = clean_path(zip).as_ref() == Some(zip) && zip.starts_with(BUNDLED_DIR) && zip.ends_with(".zip");
        let listed = index.files.iter().find(|file| file.path == *zip);
        match (safe, listed) {
            (true, Some(file)) if file.size_bytes <= MAX_BUNDLED_ZIP => Ok(()),
            _ => Err(format!("{} is missing from the pack.", module.name)),
        }
    })
}
