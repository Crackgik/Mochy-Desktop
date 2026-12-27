// which stylesheets the window wears, mochy's own sheet first and then the look that's on

use super::settings_prefs;
use crate::ui::css::{parse, Sheet};
use crate::ui::Ui;
use mochy_core::library::AppSettings;
use mochy_core::modules::{built_in, Module};
use std::collections::BTreeMap;
use std::time::SystemTime;

// a stylesheet that's being written is looked at this often, so saving it shows right away
const LOOK_AGAIN: f32 = 0.7;

#[derive(Default)]
pub(crate) struct Looks {
    // what's loaded right now, so nothing is read or parsed again until something changed
    worn: Option<Worn>,
    checked_at: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct Worn {
    id: String,
    dir: Option<String>,
    settings: BTreeMap<String, String>,
    // when its stylesheet last changed on disk
    changed: Option<SystemTime>,
}

impl Looks {
    // makes the ui wear the look that's on, cheap when nothing changed since the last frame
    pub fn wear(&mut self, ui: &mut Ui, modules: &[Module], settings: &AppSettings, window: (f32, f32)) {
        ui.css.set_window(window);
        ui.css.set_flat(!settings_prefs::blur_enabled(settings));
        ui.css.still = !settings_prefs::animations_enabled(settings);
        let on = modules.iter().find(|module| module.enabled && module.stylesheet_name().is_some());
        let now = ui.time();
        let same = self.worn.as_ref().is_some_and(|worn| match on {
            Some(module) => worn.id == module.id && worn.dir == module.dir && worn.settings == values(module),
            None => worn.id == built_in::DEFAULT_LOOK,
        });
        if same && (now - self.checked_at).abs() < LOOK_AGAIN {
            return;
        }
        self.checked_at = now;
        let next = wanted(on);
        if self.worn.as_ref() != Some(&next) {
            ui.css.load(sheets(on), next.settings.clone());
            self.worn = Some(next);
        }
    }
}

fn wanted(on: Option<&Module>) -> Worn {
    let file = on.and_then(|module| module.theme_asset(module.stylesheet_name()?));
    Worn {
        id: on.map_or(built_in::DEFAULT_LOOK, |module| module.id.as_str()).to_string(),
        dir: on.and_then(|module| module.dir.clone()),
        settings: on.map(values).unwrap_or_default(),
        changed: file.and_then(|path| std::fs::metadata(path).ok()?.modified().ok()),
    }
}

fn sheets(on: Option<&Module>) -> Vec<Sheet> {
    let mut sheets = vec![parse(base())];
    if let Some(source) = on.filter(|module| module.id != built_in::DEFAULT_LOOK).and_then(Module::stylesheet) {
        sheets.push(parse(&source));
    }
    for complaint in sheets.iter().flat_map(|sheet| &sheet.complaints) {
        crate::diag::log(&format!("look: {complaint}"));
    }
    sheets
}

// the sheet every look builds on, which is mochy's own
pub(crate) fn base() -> &'static str {
    built_in::file(built_in::DEFAULT_LOOK, "look.css").unwrap_or_default()
}

pub(crate) fn values(module: &Module) -> BTreeMap<String, String> {
    module.settings.iter().map(|setting| (setting.key.clone(), module.value(setting))).collect()
}

#[cfg(test)]
mod tests {
    use crate::ui::css::check;
    use std::collections::BTreeMap;

    fn settings(manifest: &str) -> BTreeMap<String, String> {
        let manifest: serde_json::Value = serde_json::from_str(manifest).unwrap();
        let text = |value: &serde_json::Value| value.as_str().map_or_else(|| value.to_string(), str::to_string);
        manifest["settings"].as_array().into_iter().flatten().map(|setting| (text(&setting["key"]), text(&setting["default"]))).collect()
    }

    #[test]
    fn every_look_in_the_repo_is_written_without_mistakes() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules/looks");
        for look in ["mochy", "classic", "bento"] {
            let read = |name: &str| std::fs::read_to_string(folder.join(look).join(name)).unwrap();
            let complaints = check(&read("look.css"), &settings(&read("manifest.json")), super::base());
            assert!(complaints.is_empty(), "{look}: {complaints:#?}");
        }
    }
}
