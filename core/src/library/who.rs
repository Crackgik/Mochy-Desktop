// whose library this is, the name and photo on the profile

use super::Library;
use crate::link::{avatar_mime_from_bytes, effective_profile_name, pref_get, pref_set};
use serde_json::Value;
use std::path::PathBuf;

impl Library {
    pub async fn has_owner(&self) -> bool {
        !effective_profile_name(&self.get_settings().await).is_empty()
    }

    // puts a name and a photo on the profile, and replace says whether they may take the place of ones that are already there
    pub async fn introduce(&self, name: Option<&str>, photo: Option<&[u8]>, replace: bool) -> Result<(), String> {
        let mut settings = self.get_settings().await;
        let name = name.map(str::trim).filter(|name| !name.is_empty() && (replace || effective_profile_name(&settings).is_empty()));
        if let Some(name) = name {
            settings.profile_name = name.to_string();
            pref_set(&mut settings, &["profile", "name"], Value::from(name));
        }
        let has_photo = pref_get(&settings.prefs, &["profile", "avatarPath"]).and_then(Value::as_str).is_some_and(|path| !path.is_empty() && PathBuf::from(path).exists());
        if let Some(photo) = photo.filter(|_| replace || !has_photo) {
            let path = self.keep_photo(photo).await?;
            pref_set(&mut settings, &["profile", "avatarPath"], Value::from(path.to_string_lossy().into_owned()));
            pref_set(&mut settings, &["profile", "avatarSynced"], Value::from(false));
        }
        self.update_settings(settings).await.map(|_| ())
    }

    // a copy next to the library, so the profile keeps its photo when the picked file is moved or deleted
    async fn keep_photo(&self, photo: &[u8]) -> Result<PathBuf, String> {
        let (_, kind) = avatar_mime_from_bytes(photo);
        let path = self.data_dir().join(format!("profile-photo-{}.{kind}", uuid::Uuid::new_v4().simple()));
        let saved = async {
            tokio::fs::create_dir_all(self.data_dir()).await?;
            tokio::fs::write(&path, photo).await
        };
        saved.await.map_err(|_| "Couldn't save that photo. Check that there's enough space on this computer.".to_string())?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_import_never_replaces_a_name_or_photo_someone_picked() {
        let dir = std::env::temp_dir().join(format!("mochy-who-{}", uuid::Uuid::new_v4()));
        let library = Library::open(dir.join("Library.json"));
        assert!(!library.has_owner().await);
        library.introduce(Some(" Sam "), Some(b"\x89PNG\r\n\x1a\nfirst"), false).await.unwrap();
        assert!(library.has_owner().await);
        library.introduce(Some("Phone"), Some(b"\x89PNG\r\n\x1a\nsecond"), false).await.unwrap();
        let settings = library.get_settings().await;
        assert_eq!(effective_profile_name(&settings), "Sam");
        let photo = pref_get(&settings.prefs, &["profile", "avatarPath"]).and_then(Value::as_str).unwrap().to_string();
        assert!(std::fs::read(&photo).unwrap().ends_with(b"first"));
        library.introduce(Some("Alex"), None, true).await.unwrap();
        assert_eq!(effective_profile_name(&library.get_settings().await), "Alex");
        let _ = std::fs::remove_dir_all(dir);
    }
}
