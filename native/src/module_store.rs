// adding, changing, sorting and removing modules, everything the module manager asks the disk for

use mochy_core::modules::{self, built_in, own_copy, pack, Module};
use std::path::Path;

// puts freshly opened modules on their shelves and says how to tell the listener
pub fn add(dir: &Path, list: &mut Vec<Module>, fresh: Vec<Module>) -> Result<String, String> {
    if let Some(Err(error)) = fresh.iter().map(check_shaders).find(Result::is_err) {
        fresh.iter().for_each(modules::remove_files);
        return Err(error);
    }
    let names: Vec<String> = fresh.iter().map(|module| module.name.clone()).collect();
    for module in fresh {
        modules::replace(dir, list, module)?;
    }
    Ok(match names.as_slice() {
        [one] => format!("Added {one}."),
        many => format!("Added {} modules.", many.len()),
    })
}

// saves a module that was switched on or off or whose options changed
pub fn change(dir: &Path, list: &mut Vec<Module>, module: Module) -> Result<(), String> {
    if let Some(needs) = module.missing().filter(|_| module.enabled) {
        return Err(needs.into());
    }
    let mut next = list.clone();
    if module.enabled && module.is_look() {
        next.iter_mut().filter(|other| other.is_look()).for_each(|other| other.enabled = false);
    }
    if let Some(slot) = next.iter_mut().find(|known| known.id == module.id) {
        *slot = module;
    }
    modules::settle(&mut next);
    modules::save(dir, &next)?;
    *list = next;
    Ok(())
}

// a copy of one of the app's looks to change freely, put on right away, and its id so its page can open
pub fn copy_look(dir: &Path, list: &mut Vec<Module>, id: &str) -> Result<String, String> {
    let look = list.iter().find(|module| module.id == id).ok_or("That look isn't here anymore.")?;
    let copy = own_copy::of_look(dir, look, list)?;
    let id = copy.id.clone();
    modules::replace(dir, list, copy)?;
    Ok(id)
}

// a module's folder packed into one file to pass on, none when the picker was closed
pub async fn share(module: &Module) -> Option<Result<String, String>> {
    let folder = std::path::PathBuf::from(module.dir.as_deref()?);
    let packed = match pack::compile(&folder) {
        Ok(packed) => packed,
        Err(problem) => return Some(Err(problem)),
    };
    let name = module.name.to_lowercase().replace(|c: char| !c.is_alphanumeric(), "-");
    let file = crate::system::save_file("Save this module", &format!("{name}.mochypck"), "Modules", &["mochypck"]).await?;
    let saved = std::fs::write(&file, packed.bytes).map(|_| format!("Saved {}.", module.name));
    Some(saved.map_err(|_| "Couldn't save the module there. Try another folder.".into()))
}

pub fn remove(dir: &Path, list: &mut Vec<Module>, id: &str) -> Result<(), String> {
    if built_in::is_built_in(id) {
        return Err("That one comes with Mochy, so it can only be switched off.".into());
    }
    let (gone, mut next): (Vec<Module>, Vec<Module>) = list.iter().cloned().partition(|module| module.id == id);
    modules::settle(&mut next);
    modules::save(dir, &next)?;
    gone.iter().for_each(modules::remove_files);
    *list = next;
    Ok(())
}

// the order the listener dragged them into, which is also the order sources are asked for a song in
pub fn sort(dir: &Path, list: &mut Vec<Module>, ids: &[String]) -> Result<(), String> {
    let mut next = list.clone();
    next.sort_by_key(|module| ids.iter().position(|id| *id == module.id).unwrap_or(usize::MAX));
    modules::save(dir, &next)?;
    *list = next;
    Ok(())
}

// a look with a broken effect never makes it onto the shelf, so it can't leave the player blank later
pub fn check_shaders(module: &Module) -> Result<(), String> {
    let validate = |shader: &Path| {
        let result = std::fs::read_to_string(shader).map_err(|e| e.to_string()).and_then(|source| crate::gfx::agsl_check(&source));
        result.map_err(|error| {
            crate::diag::log(&format!("Module shader {} ({}): {error}", module.name, shader.display()));
            format!("Couldn't load theme effect {}.", shader.file_name().unwrap_or_default().to_string_lossy())
        })
    };
    if module.theme.is_none() {
        return module.shader.as_deref().map_or(Ok(()), |path| validate(Path::new(path)));
    }
    module.theme_shaders().into_iter().try_for_each(|relative| {
        let path = module.theme_asset(relative).ok_or_else(|| format!("Theme effect is missing: {relative}"))?;
        validate(&path)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mochy-store-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn on(list: &[Module]) -> Vec<&str> {
        list.iter().filter(|module| module.enabled && module.is_look()).map(|module| module.id.as_str()).collect()
    }

    #[test]
    fn one_look_is_always_on() {
        let dir = folder("looks");
        let mut list = modules::load(&dir);
        assert_eq!(on(&list), [built_in::DEFAULT_LOOK]);
        let mut classic = list.iter().find(|module| module.id == "look.classic").unwrap().clone();
        classic.enabled = true;
        change(&dir, &mut list, classic.clone()).unwrap();
        assert_eq!(on(&list), ["look.classic"]);
        classic.enabled = false;
        change(&dir, &mut list, classic).unwrap();
        assert_eq!(on(&list), [built_in::DEFAULT_LOOK]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_source_waits_for_its_password_and_the_apps_own_stay() {
        let dir = folder("sources");
        let mut list = modules::load(&dir);
        let mut server = list.iter().find(|module| module.id == "source.navidrome").unwrap().clone();
        server.enabled = true;
        assert!(change(&dir, &mut list, server).is_err());
        assert!(remove(&dir, &mut list, "look.mochy").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
