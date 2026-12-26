// packs made here have to open again, and real ones from the phone have to open too

use super::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("mochy-pack-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn look_folder() -> PathBuf {
    let path = folder("look");
    let manifest = r#"{"id":"tiny","name":"Tiny","version":"1.2","author":"Someone","look":{"style":"look.css"},"icon":"icon.png"}"#;
    std::fs::write(path.join("manifest.json"), manifest).unwrap();
    std::fs::write(path.join("look.css"), "app { --text: #fff }").unwrap();
    std::fs::write(path.join("icon.png"), b"picture").unwrap();
    std::fs::write(path.join(".DS_Store"), b"junk").unwrap();
    path
}

#[test]
fn a_folder_becomes_a_pack_that_opens_again() {
    let made = compile(&look_folder()).unwrap();
    let pack = verify(&made.bytes).unwrap();
    assert_eq!((pack.index.pack_id.as_str(), pack.index.version.as_str()), ("tiny", "1.2"));
    assert_eq!(capability_names(pack.index.capabilities), ["look"]);
    assert_eq!(pack.index.icon_path.as_deref(), Some("assets/icon.png"));
    assert_eq!(pack.index.modules[0].zip_path.as_deref(), Some("modules/tiny.zip"));
    let inside: Vec<String> = crate::link::cloud::zip_entries(&pack.files["modules/tiny.zip"]).unwrap().into_iter().map(|(name, _)| name).collect();
    assert_eq!(inside, ["icon.png", "look.css", "manifest.json"]);
}

#[test]
fn building_twice_gives_the_same_bytes() {
    let source = look_folder();
    assert_eq!(compile(&source).unwrap().bytes, compile(&source).unwrap().bytes);
}

#[test]
fn a_changed_byte_is_noticed_wherever_it_is() {
    let bytes = compile(&look_folder()).unwrap().bytes;
    for at in [20, 60, HEADER_BYTES + 5, bytes.len() / 2, bytes.len() - 3] {
        let mut broken = bytes.clone();
        broken[at] ^= 0xff;
        assert!(verify(&broken).is_err(), "byte {at}");
    }
    assert!(verify(&bytes[..bytes.len() - 1]).is_err());
    assert!(verify(b"MPCK").is_err() && verify(b"").is_err());
}

#[test]
fn everything_in_the_index_survives_the_trip() {
    let answers = vec![Answer { id: "a".into(), label: "A".into(), description: "first".into() }];
    let index = Index {
        pack_id: "all.fields".into(),
        name: "음악".into(),
        version: "3".into(),
        version_code: 7,
        source_url: Some("https://example.org".into()),
        built_at_epoch_ms: 1_700_000_000_000,
        native_abis: vec!["arm64-v8a".into()],
        providers: vec![Provider {
            id: "one".into(),
            entry_class: "some.Class".into(),
            capabilities: capability("lyrics").unwrap(),
            default_priority: -4,
            is_last_resort: true,
            website_url: Some(String::new()),
            choices: vec![Choice { id: "c".into(), label: "C".into(), options: answers.clone() }],
            fields: vec![Field { id: "f".into(), kind: "Text".into(), options: answers, ..Field::default() }],
            ..Provider::default()
        }],
        modules: vec![Bundled { name: "From the store".into(), store_post: Some("123".into()), ..Bundled::default() }],
        ..Index::default()
    };
    let packed = codec::encode_index(&index);
    assert_eq!(codec::decode_index(&packed, ZLIB_INDEX).unwrap(), index);
}

#[test]
fn unsafe_paths_and_odd_modules_stay_out() {
    let base = Index { pack_id: "p".into(), name: "P".into(), version: "1".into(), capabilities: 1, ..Index::default() };
    let climbing = BTreeMap::from([("../escape".to_string(), Vec::new())]);
    assert!(write(base.clone(), climbing).is_err());
    let missing = Bundled { name: "Gone".into(), zip_path: Some("modules/gone.zip".into()), ..Bundled::default() };
    assert!(write(Index { modules: vec![missing.clone()], ..base.clone() }, BTreeMap::new()).is_err());
    let both = Bundled { store_post: Some("1".into()), ..missing };
    assert!(write(Index { modules: vec![both], ..base }, BTreeMap::new()).is_err());
}

#[test]
#[ignore = "reads the phone's own packs from the folder in MOCHY_PACK_SAMPLES"]
fn the_phones_packs_open() {
    let samples = std::env::var_os("MOCHY_PACK_SAMPLES").expect("a folder with .mochypck files");
    for path in std::fs::read_dir(samples).unwrap().flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|ext| ext == EXTENSION)) {
        let pack = verify(&std::fs::read(&path).unwrap()).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        println!("{} {} {:?} {} files", pack.index.name, pack.index.version, capability_names(pack.index.capabilities), pack.files.len());
        assert_eq!(codec::decode_index(&codec::encode_index(&pack.index), ZLIB_INDEX).unwrap(), pack.index);
    }
}
