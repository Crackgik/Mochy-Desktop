// the phone's .mochypck format, one checked file that carries modules, read and written the same way on both sides

mod codec;
mod read;
mod spec;
#[cfg(test)]
mod tests;
mod write;

pub use read::{extract, inspect, verify, Verified};
pub use spec::{compile, starter, Compiled};
pub use write::write;

use serde::Serialize;

pub const EXTENSION: &str = "mochypck";
pub const MAGIC: &[u8; 4] = b"MPCK";
// the phone's module api this app speaks, and packs made for another one are turned away
pub const API_VERSION: u32 = 4;

const FORMAT_VERSION: u16 = 1;
const HEADER_BYTES: usize = 80;
const OLDEST_INDEX: u16 = 1;
const NEWEST_INDEX: u16 = 2;

const SIGNED: u16 = 1;
const HAS_NATIVE_LIBS: u16 = 1 << 1;
const HAS_ASSETS: u16 = 1 << 2;
const ZLIB_INDEX: u16 = 1 << 3;

// the same caps the phone has, so a broken or hostile file can't fill the memory
const MAX_INDEX_BYTES: usize = 2 * 1024 * 1024;
const MAX_PAYLOAD_BYTES: usize = 128 * 1024 * 1024;
const MAX_ENTRY_BYTES: u64 = 96 * 1024 * 1024;
const MAX_ENTRIES: usize = 2048;
const MAX_BUNDLED: usize = 32;
const MAX_BUNDLED_ZIP: u64 = 40 * 1024 * 1024;
const BUNDLED_DIR: &str = "modules/";

const CAPABILITIES: [&str; 20] = [
    "audio", "catalog", "search", "home", "artist", "album", "playlist", "radio", "video", "lyrics", "metadata", "cover", "canvas",
    "artist_image", "artist_video", "account_sync", "look", "audio_fx", "integration", "crossmix",
];

// the bit a capability has in a pack, none for a word nobody knows
pub fn capability(name: &str) -> Option<u64> {
    CAPABILITIES.iter().position(|known| *known == name).map(|bit| 1 << bit)
}

pub fn capability_names(mask: u64) -> Vec<&'static str> {
    CAPABILITIES.iter().enumerate().filter(|(bit, _)| mask & (1 << bit) != 0).map(|(_, name)| *name).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub flags: u16,
    pub api: u32,
    pub index_len: usize,
    pub payload_sha: [u8; 32],
    pub index_sha: [u8; 32],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub options: Vec<Answer>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Answer {
    pub id: String,
    pub label: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub default_value: String,
    pub hint: String,
    pub description: String,
    pub options: Vec<Answer>,
}

// a piece of android code in the pack, listed so the app can say what it can't run here
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub capabilities: u64,
    pub entry_class: String,
    pub default_priority: i32,
    pub requires_account: bool,
    pub is_last_resort: bool,
    pub enabled_by_default: bool,
    pub icon_path: Option<String>,
    pub banner_path: Option<String>,
    pub project_name: Option<String>,
    pub project_url: Option<String>,
    pub website_url: Option<String>,
    pub choices: Vec<Choice>,
    pub fields: Vec<Field>,
}

// a whole module the pack brings along, either as a zip inside it or as a post in the phone's store
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bundled {
    pub name: String,
    pub zip_path: Option<String>,
    pub store_post: Option<String>,
    pub store_item: Option<String>,
    pub module_id: Option<String>,
    pub selected_by_default: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    pub pack_id: String,
    pub name: String,
    pub version: String,
    pub version_code: i32,
    pub description: String,
    pub author: String,
    pub source_url: Option<String>,
    pub min_app_version: Option<String>,
    pub built_at_epoch_ms: i64,
    pub capabilities: u64,
    pub code_path: String,
    pub code_sha256: String,
    pub native_abis: Vec<String>,
    pub icon_path: Option<String>,
    pub banner_path: Option<String>,
    pub signer_sha256: Option<String>,
    pub providers: Vec<Provider>,
    pub files: Vec<FileEntry>,
    pub modules: Vec<Bundled>,
}

pub fn is_pack(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    digest.as_ref().try_into().expect("sha-256 is always 32 bytes")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// a path inside the pack in its plain form, none when it tries to climb out
fn clean_path(raw: &str) -> Option<String> {
    let path = raw.replace('\\', "/");
    let path = path.trim_start_matches('/');
    let fine = !path.is_empty() && !path.contains('\0') && path.split('/').all(|part| !part.is_empty() && part != "." && part != "..");
    fine.then(|| path.to_string())
}

fn is_safe_id(id: &str) -> bool {
    let first = id.bytes().next().is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    first && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'))
}
