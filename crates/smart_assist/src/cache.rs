// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The two small files next to the settings: what the user chose, and which models the key could
//! see a day ago.
//!
//! Neither ever holds the key. Both are written to a temporary name and renamed, so a crash in the
//! middle leaves the old file rather than half of a new one.

use std::io;
use std::path::{Path, PathBuf};

use crate::models::ModelCache;
use crate::settings::Settings;
use crate::{CHAT_FILE, MODEL_CACHE_FILE};

/// Where the settings page's choices live.
pub fn settings_path(dir: &Path) -> PathBuf {
    dir.join("sa_settings.json")
}

/// Where the model list is cached.
pub fn cache_path(dir: &Path) -> PathBuf {
    dir.join(MODEL_CACHE_FILE)
}

/// Where the chat is kept, when the user chose to keep it.
pub fn chat_path(dir: &Path) -> PathBuf {
    dir.join(CHAT_FILE)
}

/// The kept chat, or an empty one.
pub fn load_chat(dir: &Path) -> crate::chat::Conversation {
    std::fs::read_to_string(chat_path(dir)).map_or_else(
        |_| crate::chat::Conversation::default(),
        |text| crate::chat::Conversation::load(&text),
    )
}

/// Writes the kept chat, cut to what the spec allows, next to the settings.
pub fn save_chat(dir: &Path, chat: &crate::chat::Conversation) -> io::Result<()> {
    write_atomic(&chat_path(dir), &chat.save())
}

/// The settings, or the defaults when there is no file or it can't be read. A broken file is not
/// worth stopping the feature for: every default is the cautious one.
pub fn load_settings(dir: &Path) -> Settings {
    match std::fs::read_to_string(settings_path(dir)) {
        Ok(text) => serde_json::from_str::<Settings>(&text).unwrap_or_default(),
        Err(_) => Settings::default(),
    }
}

/// Writes the settings, replacing the file in one move so a crash can't leave half of one.
pub fn save_settings(dir: &Path, settings: &Settings) -> io::Result<()> {
    let text = serde_json::to_string_pretty(settings).unwrap_or_else(|_| "{}".into());
    write_atomic(&settings_path(dir), &text)
}

/// The cached list, or an empty one.
pub fn load_cache(dir: &Path) -> ModelCache {
    std::fs::read_to_string(cache_path(dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Writes the model list and when it was fetched.
pub fn save_cache(dir: &Path, cache: &ModelCache) -> io::Result<()> {
    let text = serde_json::to_string(cache).unwrap_or_else(|_| "{}".into());
    write_atomic(&cache_path(dir), &text)
}

fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
mod tests {
    use super::*;
    use crate::models::ModelInfo;

    fn a_folder() -> PathBuf {
        let folder = std::env::temp_dir().join(format!(
            "smart-assist-test-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
        ));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn the_settings_come_back_as_they_went_in() {
        let dir = a_folder();
        assert_eq!(load_settings(&dir), Settings::default());
        let settings = Settings {
            rpm: 4,
            ..Settings::default()
        };
        save_settings(&dir, &settings).unwrap();
        assert_eq!(load_settings(&dir), settings);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_broken_settings_file_falls_back_to_the_defaults() {
        let dir = a_folder();
        std::fs::write(settings_path(&dir), "{{{{").unwrap();
        assert_eq!(load_settings(&dir), Settings::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_kept_chat_round_trips_and_stays_inside_its_size() {
        let dir = a_folder();
        let mut chat = crate::chat::Conversation::new();
        chat.push_user("hello");
        save_chat(&dir, &chat).unwrap();
        let back = load_chat(&dir);
        assert_eq!(back.messages.len(), 1);
        assert!(
            std::fs::read_to_string(chat_path(&dir)).unwrap().len() <= crate::settings::KEPT_BYTES
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_cache_round_trips_and_holds_no_key() {
        let dir = a_folder();
        let cache = ModelCache {
            fetched_at: 42,
            models: vec![ModelInfo {
                name: "gemini-2.5-flash".into(),
                methods: vec!["generateContent".into()],
            }],
            chosen: Some("gemini-2.5-flash".into()),
        };
        save_cache(&dir, &cache).unwrap();
        assert_eq!(load_cache(&dir), cache);
        let written = std::fs::read_to_string(cache_path(&dir)).unwrap();
        assert!(!written.to_lowercase().contains("apikey"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
