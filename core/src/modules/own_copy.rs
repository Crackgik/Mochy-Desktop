// a copy of one of the app's own looks that's yours to change, with its stylesheet in a folder you can open

use super::{built_in, modules_dir, parse_manifest, Module};
use serde_json::Value;
use std::path::Path;

const FAILED: &str = "Couldn't make a copy of that look. Check that there's room on your disk.";

pub fn of_look(data_dir: &Path, look: &Module, known: &[Module]) -> Result<Module, String> {
    let files = built_in::files(&look.id);
    let manifest = files.iter().find(|(name, _)| *name == "manifest.json").map(|(_, text)| *text);
    let mut manifest: Value = manifest.filter(|_| look.is_look()).and_then(|text| serde_json::from_str(text).ok()).ok_or(FAILED)?;
    let tail = uuid::Uuid::new_v4().simple().to_string();
    let id = format!("my-{}-{}", manifest["id"].as_str().unwrap_or("look"), &tail[..8]);
    manifest["id"] = Value::from(id.as_str());
    manifest["name"] = Value::from(free_name(&look.name, known));
    manifest["version"] = Value::from("1.0");
    if let Some(fields) = manifest.as_object_mut() {
        fields.remove("author");
    }
    let folder = modules_dir(data_dir).join(&id);
    let copied = write(&folder, files, &manifest).and_then(|_| parse_manifest(&manifest, "", Some(&folder), Some("Your own copy")));
    if copied.is_err() {
        let _ = std::fs::remove_dir_all(&folder);
    }
    let mut module = copied?;
    module.dir = Some(folder.to_string_lossy().into_owned());
    module.values = look.values.clone();
    Ok(module)
}

fn write(folder: &Path, files: &[(&str, &str)], manifest: &Value) -> Result<(), String> {
    let manifest = serde_json::to_string_pretty(manifest).map_err(|_| FAILED)?;
    std::fs::create_dir_all(folder).map_err(|_| FAILED)?;
    for (name, text) in files {
        let text = if *name == "manifest.json" { manifest.as_str() } else { text };
        std::fs::write(folder.join(name), text).map_err(|_| FAILED)?;
    }
    Ok(())
}

// my mochy, then my mochy 2 and so on
fn free_name(look: &str, known: &[Module]) -> String {
    let taken = |name: &str| known.iter().any(|module| module.name == name);
    let first = format!("My {look}");
    if !taken(&first) {
        return first;
    }
    (2..).map(|n| format!("{first} {n}")).find(|name| !taken(name)).unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::{load, replace};

    #[test]
    fn a_copy_is_a_look_of_its_own_and_making_two_keeps_both() {
        let dir = std::env::temp_dir().join(format!("mochy-own-copy-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut modules = load(&dir);
        let look = modules.iter().find(|module| module.id == built_in::DEFAULT_LOOK).unwrap().clone();
        for _ in 0..2 {
            let copy = of_look(&dir, &look, &modules).unwrap();
            assert_eq!(copy.stylesheet(), look.stylesheet());
            replace(&dir, &mut modules, copy).unwrap();
        }
        let modules = load(&dir);
        let names: Vec<&str> = modules.iter().filter(|module| !module.is_built_in()).map(|module| module.name.as_str()).collect();
        assert_eq!(names, ["My Mochy", "My Mochy 2"]);
        assert!(modules.iter().any(|module| module.enabled && module.name == "My Mochy 2" && module.stylesheet().is_some()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_the_apps_own_looks_are_copied() {
        let dir = std::env::temp_dir();
        let modules = load(&dir.join("mochy-nothing-here"));
        let source = modules.iter().find(|module| module.id == built_in::YOUTUBE_MUSIC).unwrap();
        assert!(of_look(&dir, source, &modules).is_err());
    }
}
