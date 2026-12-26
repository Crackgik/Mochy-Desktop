// putting a pack together, the same input always gives the same bytes

use super::{clean_path, codec, hex, read, sha256, FileEntry, Header, Index, API_VERSION, HAS_ASSETS, HAS_NATIVE_LIBS, SIGNED, ZLIB_INDEX};
use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;

pub fn write(mut index: Index, files: BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    let mut entries = BTreeMap::new();
    for (path, data) in files {
        let clean = clean_path(&path).ok_or_else(|| format!("{path} isn't a safe path."))?;
        entries.insert(clean, data);
    }
    index.capabilities |= index.providers.iter().fold(0, |mask, provider| mask | provider.capabilities);
    if let Some(code) = entries.get(&index.code_path) {
        index.code_sha256 = hex(&sha256(code));
    }
    index.files = table(&entries);
    // a copy people can read, since the real table is binary
    let mirror = serde_json::to_vec_pretty(&index).map_err(|_| "Couldn't write the pack's manifest.")?;
    entries.entry("manifest.json".into()).or_insert(mirror);
    index.files = table(&entries);
    read::check_index(&index)?;

    let payload = zipped(&entries)?;
    let packed = codec::encode_index(&index);
    let mut flags = ZLIB_INDEX;
    for (on, flag) in [
        (index.signer_sha256.is_some(), SIGNED),
        (!index.native_abis.is_empty(), HAS_NATIVE_LIBS),
        (entries.keys().any(|path| path.starts_with("assets/")), HAS_ASSETS),
    ] {
        flags |= if on { flag } else { 0 };
    }
    let header = Header { flags, api: API_VERSION, index_len: packed.len(), payload_sha: sha256(&payload), index_sha: sha256(&packed) };
    Ok([codec::encode_header(&header), packed, payload].concat())
}

fn table(entries: &BTreeMap<String, Vec<u8>>) -> Vec<FileEntry> {
    entries.iter().map(|(path, data)| FileEntry { path: path.clone(), size_bytes: data.len() as u64, sha256: hex(&sha256(data)) }).collect()
}

// files in order and without their dates, so building twice gives the same pack
pub(super) fn zipped(entries: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    let failed = |_| "Couldn't pack the files.".to_string();
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
    for (path, data) in entries {
        zip.start_file(path.as_str(), options).map_err(failed)?;
        zip.write_all(data).map_err(|_| "Couldn't pack the files.")?;
    }
    Ok(zip.finish().map_err(failed)?.into_inner())
}
