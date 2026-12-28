// the pack compiler, so anyone can turn a module folder into a .mochypck from a terminal

use crate::shell::looks;
use mochy_core::modules::{pack, Module};
use std::path::{Path, PathBuf};

pub const FLAG: &str = "--pack";

const HELP: &str = "Make and check Mochy packs.

  mochy-native --pack init <folder>              start a new pack with an example look in it
  mochy-native --pack compile <folder> [file]    turn a module or pack folder into a .mochypck
  mochy-native --pack inspect <file>             show what a pack says is in it
  mochy-native --pack verify <file>              check that a pack is whole and unchanged
  mochy-native --pack extract <file> <folder>    unpack it into an empty folder";

const STARTER_MANIFEST: &str = r##"{
  "id": "ID",
  "name": "NAME",
  "version": "1.0",
  "author": "",
  "description": "",
  "look": { "style": "look.css" },
  "settings": [
    { "key": "tint", "label": "Accent colour", "type": "color", "default": "#f2d14b" }
  ]
}
"##;

const STARTER_LOOK: &str = "/* only write what should be different, everything else stays the way mochy has it */

app { --accent: var(--tint) }

card { transition: transform 0.25s ease }
card:hover { transform: translateY(-4px) }
";

// answers with the words to print, or what went wrong
pub fn run(args: &[String]) -> Result<String, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["init", folder] => init(Path::new(folder)),
        ["compile", folder] => compile(Path::new(folder), None),
        ["compile", folder, file] => compile(Path::new(folder), Some(Path::new(file))),
        ["inspect", file] => inspect(Path::new(file)),
        ["verify", file] => verify(Path::new(file)),
        ["extract", file, folder] => extract(Path::new(file), Path::new(folder)),
        [] | ["help"] => Ok(HELP.into()),
        _ => Err(HELP.into()),
    }
}

fn init(folder: &Path) -> Result<String, String> {
    expect_empty(folder)?;
    let name = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let id = name.to_lowercase().replace(' ', "-");
    let spec = pack::starter(&id, &name)?;
    let module = folder.join("my-module");
    std::fs::create_dir_all(&module).map_err(|_| format!("Couldn't make {}.", module.display()))?;
    save(&folder.join("pack.json"), spec.as_bytes())?;
    save(&module.join("manifest.json"), STARTER_MANIFEST.replace("ID", &id).replace("NAME", &name).as_bytes())?;
    save(&module.join("look.css"), STARTER_LOOK.as_bytes())?;
    Ok(format!("Your pack is in {}. Change my-module/look.css, then run --pack compile on the folder.", folder.display()))
}

fn compile(source: &Path, target: Option<&Path>) -> Result<String, String> {
    let made = pack::compile(source)?;
    let mut said = Vec::new();
    for module in &made.modules {
        crate::module_store::check_shaders(module)?;
        said.extend(style_mistakes(module)?);
    }
    let target = target.map_or_else(|| PathBuf::from(format!("{}.{}", made.index.pack_id, pack::EXTENSION)), Path::to_path_buf);
    save(&target, &made.bytes)?;
    said.push(format!("Made {} ({} KB).", target.display(), made.bytes.len().div_ceil(1024)));
    Ok(said.join("\n"))
}

// a mistake in a stylesheet only loses that one line, so it's told and the pack is still made
fn style_mistakes(module: &Module) -> Result<Vec<String>, String> {
    let Some(file) = module.stylesheet_name() else { return Ok(Vec::new()) };
    let source = module.stylesheet().ok_or_else(|| format!("{} has no {file}, and its manifest asks for it.", module.name))?;
    let mistakes = crate::ui::css::check(&source, &looks::values(module), looks::base());
    Ok(mistakes.into_iter().map(|mistake| format!("{} {file}, {mistake}", module.name)).collect())
}

fn inspect(file: &Path) -> Result<String, String> {
    let (_, index) = pack::inspect(&read(file)?)?;
    let mut said = vec![format!("{} {} ({})", index.name, index.version, index.pack_id)];
    said.extend(Some(index.author).filter(|author| !author.is_empty()).map(|author| format!("By {author}")));
    said.extend(Some(index.description).filter(|words| !words.is_empty()));
    said.push(format!("Can do: {}", pack::capability_names(index.capabilities).join(", ")));
    said.extend(index.modules.iter().map(|module| format!("Module: {}", module.name)));
    if !index.providers.is_empty() {
        said.push(format!("Android code: {} parts, which only run on the phone", index.providers.len()));
    }
    said.extend(index.files.iter().map(|entry| format!("  {:>9}  {}", entry.size_bytes, entry.path)));
    Ok(said.join("\n"))
}

fn verify(file: &Path) -> Result<String, String> {
    let pack = pack::verify(&read(file)?)?;
    Ok(format!("{} {} is whole.\nsha256 {}", pack.index.name, pack.index.version, pack.sha256))
}

fn extract(file: &Path, folder: &Path) -> Result<String, String> {
    let pack = pack::verify(&read(file)?)?;
    expect_empty(folder)?;
    let written = pack::extract(&pack, folder)?;
    Ok(format!("Unpacked {} files into {}.", written.len(), folder.display()))
}

// nothing of yours is ever written over
fn expect_empty(folder: &Path) -> Result<(), String> {
    let taken = folder.is_file() || std::fs::read_dir(folder).is_ok_and(|mut inside| inside.next().is_some());
    if taken { Err(format!("{} already has something in it. Pick an empty folder.", folder.display())) } else { Ok(()) }
}

fn read(file: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(file).map_err(|_| format!("Couldn't read {}.", file.display()))
}

fn save(file: &Path, data: &[u8]) -> Result<(), String> {
    std::fs::write(file, data).map_err(|_| format!("Couldn't write {}.", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(words: &[&str]) -> Result<String, String> {
        run(&words.iter().map(|word| word.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn a_new_pack_compiles_checks_and_opens_again() {
        let home = std::env::temp_dir().join(format!("mochy-pack-cli-{}", std::process::id()));
        let at = |name: &str| home.join(name).to_string_lossy().into_owned();
        std::fs::create_dir_all(&home).unwrap();
        say(&["init", &at("night-owl")]).unwrap();
        assert!(say(&["init", &at("night-owl")]).is_err());
        let made = say(&["compile", &at("night-owl"), &at("owl.mochypck")]).unwrap();
        assert_eq!(made.lines().count(), 1, "{made}");
        assert!(say(&["inspect", &at("owl.mochypck")]).unwrap().contains("Can do: look"));
        say(&["verify", &at("owl.mochypck")]).unwrap();
        say(&["extract", &at("owl.mochypck"), &at("out")]).unwrap();
        std::fs::write(home.join("night-owl/my-module/look.css"), "nothing-here { color: red }").unwrap();
        assert!(say(&["compile", &at("night-owl"), &at("owl.mochypck")]).unwrap().contains("nothing-here"));
        std::fs::remove_dir_all(&home).unwrap();
    }
}
