// what the compiler takes in, a module's own folder or a pack.json that names several of them

use super::{capability, clean_path, is_safe_id, write, Bundled, Index};
use crate::modules::Module;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

// a module folder is small, so anything bigger is a wrong folder picked by mistake
const MAX_FOLDER_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Spec {
    pack_id: String,
    name: String,
    version: String,
    version_code: Option<i32>,
    description: String,
    author: String,
    source_url: Option<String>,
    min_app_version: Option<String>,
    icon: Option<String>,
    banner: Option<String>,
    capabilities: Vec<String>,
    // folders with a manifest.json in them, counted from the spec's own folder
    modules: Vec<String>,
}

pub struct Compiled {
    pub bytes: Vec<u8>,
    pub index: Index,
    // the modules as the app would open them, so whoever compiles can look for more than the format asks
    pub modules: Vec<Module>,
}

// source is a module folder, a folder with a pack.json, or the pack.json itself
pub fn compile(source: &Path) -> Result<Compiled, String> {
    let (home, spec_file) = if source.is_file() {
        (source.parent().unwrap_or(Path::new(".")).to_path_buf(), Some(source.to_path_buf()))
    } else {
        (source.to_path_buf(), Some(source.join("pack.json")).filter(|path| path.is_file()))
    };
    let spec = match &spec_file {
        Some(path) => parse_spec(path)?,
        None => spec_for(&home)?,
    };
    let folders: Vec<PathBuf> = spec.modules.iter().map(|folder| home.join(folder)).collect();
    let mut files = BTreeMap::new();
    let mut index = Index {
        pack_id: spec.pack_id.clone(),
        name: spec.name.clone(),
        version: spec.version.clone(),
        version_code: spec.version_code.unwrap_or(1),
        description: spec.description.clone(),
        author: spec.author.clone(),
        source_url: spec.source_url.clone(),
        min_app_version: spec.min_app_version.clone(),
        icon_path: asset(&home, "icon", spec.icon.as_deref(), &mut files)?,
        banner_path: asset(&home, "banner", spec.banner.as_deref(), &mut files)?,
        ..Index::default()
    };
    for name in &spec.capabilities {
        index.capabilities |= capability(name).ok_or_else(|| format!("Nobody knows the capability \"{name}\"."))?;
    }
    let mut modules = Vec::new();
    for folder in &folders {
        let (bundled, mask, zip, module) = bundle(folder)?;
        index.capabilities |= mask;
        files.insert(bundled.zip_path.clone().expect("bundled folders are always zips"), zip);
        index.modules.push(bundled);
        modules.push(module);
    }
    let bytes = write(index, files)?;
    // read back through the same checks an install goes through, so a bad pack never leaves the compiler
    let index = super::verify(&bytes)?.index;
    Ok(Compiled { bytes, index, modules })
}

// the pack.json to start from, as the init command writes it
pub fn starter(id: &str, name: &str) -> Result<String, String> {
    if !is_safe_id(id) {
        return Err("Pick an id with only small letters, numbers, dots and dashes.".into());
    }
    let spec = serde_json::json!({
        "packId": id, "name": name, "version": "1.0", "versionCode": 1,
        "description": "", "author": "", "modules": ["my-module"],
    });
    serde_json::to_string_pretty(&spec).map_err(|_| "Couldn't write the pack.json.".into())
}

fn parse_spec(path: &Path) -> Result<Spec, String> {
    let json = std::fs::read(path).map_err(|_| format!("Couldn't read {}.", path.display()))?;
    serde_json::from_slice(&json).map_err(|error| format!("{} isn't right yet: {error}", path.display()))
}

// a module folder on its own becomes a pack with just that module in it
fn spec_for(folder: &Path) -> Result<Spec, String> {
    let manifest = manifest(folder)?;
    let word = |key: &str| manifest[key].as_str().unwrap_or_default().trim().to_string();
    let picture = |key: &str| Some(word(key)).filter(|path| !path.is_empty() && folder.join(path).is_file());
    Ok(Spec {
        pack_id: word("id").to_lowercase(),
        name: word("name"),
        version: Some(word("version")).filter(|v| !v.is_empty()).unwrap_or_else(|| "1.0".into()),
        description: word("description"),
        author: word("author"),
        icon: picture("icon"),
        banner: picture("banner"),
        modules: vec![".".into()],
        ..Spec::default()
    })
}

fn manifest(folder: &Path) -> Result<Value, String> {
    let path = folder.join("manifest.json");
    let json = std::fs::read(&path).map_err(|_| format!("There's no manifest.json in {}.", folder.display()))?;
    serde_json::from_slice(&json).map_err(|error| format!("{} isn't right yet: {error}", path.display()))
}

fn bundle(folder: &Path) -> Result<(Bundled, u64, Vec<u8>, Module), String> {
    let manifest = manifest(folder)?;
    // the app's own parser decides whether this would install, so mistakes show up now and not on someone's computer
    let mut module = crate::modules::parse_manifest(&manifest, &crate::modules::manifest_base(&manifest).unwrap_or_default(), Some(folder), None)?;
    module.dir = Some(folder.to_string_lossy().into_owned());
    let id = manifest["id"].as_str().unwrap_or_default().trim();
    let mut files = BTreeMap::new();
    let mut total = 0;
    collect(folder, folder, &mut files, &mut total)?;
    let bundled = Bundled {
        name: module.name.clone(),
        zip_path: Some(format!("{}{}.zip", super::BUNDLED_DIR, crate::modules::sanitize_id(id))),
        module_id: Some(id.to_string()),
        selected_by_default: true,
        ..Bundled::default()
    };
    let words = module.resources.iter().map(|word| if word == "stream" { "audio" } else { word.as_str() });
    let mut mask = words.filter_map(capability).fold(0, |mask, bit| mask | bit);
    if module.theme.is_some() {
        mask |= capability("look").expect("look is one of the capabilities");
    }
    Ok((bundled, mask, super::write::zipped(&files)?, module))
}

fn collect(root: &Path, folder: &Path, files: &mut BTreeMap<String, Vec<u8>>, total: &mut u64) -> Result<(), String> {
    let entries = std::fs::read_dir(folder).map_err(|_| format!("Couldn't open {}.", folder.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let hidden = entry.file_name().to_string_lossy().starts_with('.');
        let packed = path.extension().is_some_and(|ext| ext == super::EXTENSION);
        if hidden || packed {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            collect(root, &path, files, total)?;
        } else if kind.is_file() {
            let data = std::fs::read(&path).map_err(|_| format!("Couldn't read {}.", path.display()))?;
            *total += data.len() as u64;
            if *total > MAX_FOLDER_BYTES || files.len() >= super::MAX_ENTRIES {
                return Err(format!("{} is too big for a module.", root.display()));
            }
            let inside = path.strip_prefix(root).ok().and_then(|p| clean_path(&p.to_string_lossy())).ok_or("A file has a name a pack can't hold.")?;
            files.insert(inside, data);
        }
    }
    Ok(())
}

fn asset(home: &Path, name: &str, picture: Option<&str>, files: &mut BTreeMap<String, Vec<u8>>) -> Result<Option<String>, String> {
    let Some(picture) = picture else { return Ok(None) };
    let from = home.join(picture);
    let data = std::fs::read(&from).map_err(|_| format!("Couldn't read the {name} at {}.", from.display()))?;
    let kind = from.extension().map_or("png".into(), |ext| ext.to_string_lossy().to_lowercase());
    let path = format!("assets/{name}.{kind}");
    files.insert(path.clone(), data);
    Ok(Some(path))
}
