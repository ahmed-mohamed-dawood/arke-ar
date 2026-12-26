// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Choosing the model, without asking the user which one.
//!
//! `GET /v1beta/models` says which models the key can see, but not their free-tier quota or their
//! requests per minute. So the selector is a chain: filter to the ones that can hold a
//! conversation, drop the ones that are for images, sound, embedding or a heavier tier, then
//! order by family (Flash, then Flash-Lite), stability (a stable name before a preview) and
//! version (newest first). The first that answers is used, and the one after it is the fallback
//! when it comes back with a 404, a `429 limit: 0` or a refusal of the tools.

use serde::{Deserialize, Serialize};

/// The parts of a model's entry this crate uses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    /// `models/gemini-2.5-flash` without the `models/` prefix.
    pub name: String,
    /// The methods the model supports, as the API names them (`generateContent`, ...).
    pub methods: Vec<String>,
}

impl ModelInfo {
    /// Whether it can hold a conversation at all.
    pub fn chats(&self) -> bool {
        self.methods
            .iter()
            .any(|method| method == "generateContent")
    }
}

/// Names that are not for a chat panel: pictures, sound, video, embedding, search, and the tiers
/// the spec puts aside (pro, ultra).
const NOT_FOR_CHAT: &[&str] = &[
    "embedding",
    "aqa",
    "imagen",
    "veo",
    "tts",
    "audio",
    "live",
    "robotics",
    "computer",
    "use",
    "pro",
    "ultra",
];

/// The models a listing names, in the listing's order.
pub fn parse_models(body: &str) -> Result<Vec<ModelInfo>, serde_json::Error> {
    #[derive(Deserialize)]
    struct Envelope {
        #[serde(default)]
        models: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        #[serde(default)]
        name: String,
        #[serde(default, rename = "supportedGenerationMethods")]
        methods: Vec<String>,
    }
    let envelope: Envelope = serde_json::from_str(body)?;
    Ok(envelope
        .models
        .into_iter()
        .filter(|entry| !entry.name.is_empty())
        .map(|entry| ModelInfo {
            name: entry.name.trim_start_matches("models/").to_owned(),
            methods: entry.methods,
        })
        .collect())
}

/// Whether a name is one the assistant could talk to.
pub fn chats(name: &str) -> bool {
    let lower = name.to_lowercase();
    let tokens: Vec<&str> = lower.split(['-', '_', '.']).collect();
    !tokens.iter().any(|token| NOT_FOR_CHAT.contains(token))
}

/// Where a name sits in the chain: lower is tried first.
fn rank(name: &str) -> (u8, u8, u32) {
    let lower = name.to_lowercase();
    let tokens: Vec<&str> = lower.split(['-', '_']).collect();
    let family = if tokens.contains(&"flash") && !tokens.contains(&"lite") {
        0
    } else if tokens.contains(&"lite") {
        1
    } else {
        2
    };
    let preview = tokens.iter().any(|token| {
        *token == "preview" || *token == "exp" || *token == "experimental" || *token == "latest"
    });
    let stable = u8::from(!preview);
    // The first number in the name, as tenths: 3 is 30, 2.5 is 25. Newest first.
    let version = tokens
        .iter()
        .find_map(|token| {
            let mut parts = token.split('.');
            let major: u32 = parts.next()?.parse().ok()?;
            let minor: u32 = parts
                .next()
                .and_then(|minor| minor.parse().ok())
                .unwrap_or(0);
            Some(major * 10 + minor.min(9))
        })
        .unwrap_or(0);
    (family, stable, version)
}

/// The chain for a listing: the names to try, best first.
pub fn order(models: &[ModelInfo]) -> Vec<String> {
    let mut candidates: Vec<&ModelInfo> = models
        .iter()
        .filter(|model| model.chats() && chats(&model.name))
        .collect();
    // A stable name before a preview of anything, then Flash before Flash-Lite, then the newest
    // version. A preview of next year's Flash comes after today's stable Flash-Lite on purpose:
    // the point of the chain is that the first two rungs work.
    candidates.sort_by(|a, b| {
        rank(&b.name)
            .1
            .cmp(&rank(&a.name).1)
            .then_with(|| rank(&a.name).0.cmp(&rank(&b.name).0))
            .then_with(|| rank(&b.name).2.cmp(&rank(&a.name).2))
            .then_with(|| a.name.cmp(&b.name))
    });
    let mut names: Vec<String> = candidates
        .into_iter()
        .map(|model| model.name.clone())
        .collect();
    names.dedup();
    names
}

/// The model list and the one that answered, cached for a day so that opening the panel doesn't
/// spend a request on discovering the same thing again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCache {
    /// Seconds since the Unix epoch, when the list was fetched.
    pub fetched_at: u64,
    /// The models this key can see, as the list call returned them.
    pub models: Vec<ModelInfo>,
    /// The model that last answered: tried first next time.
    pub chosen: Option<String>,
}

/// How long a cached list is good for.
pub const CACHE_TTL_SECS: u64 = 24 * 60 * 60;

impl ModelCache {
    /// Whether the list is still young enough to use without asking again.
    pub fn is_fresh(&self, now: u64) -> bool {
        !self.models.is_empty() && now.saturating_sub(self.fetched_at) < CACHE_TTL_SECS
    }

    /// The chain to try, with the model that last answered moved to the front when it is still in
    /// the list.
    pub fn chain(&self) -> Vec<String> {
        let mut names = order(&self.models);
        if let Some(chosen) = &self.chosen
            && let Some(at) = names.iter().position(|name| name == chosen)
        {
            let chosen = names.remove(at);
            names.insert(0, chosen);
        }
        names
    }

    /// Records that `name` answered, so the next request starts there.
    pub fn remember(&mut self, name: &str) {
        self.chosen = Some(name.to_owned());
    }
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
mod tests {
    use super::*;

    fn listing() -> Vec<ModelInfo> {
        parse_models(
            r#"{"models":[
                {"name":"models/gemini-2.5-pro","supportedGenerationMethods":["generateContent"]},
                {"name":"models/gemini-2.5-flash","supportedGenerationMethods":["generateContent"]},
                {"name":"models/gemini-2.5-flash-lite","supportedGenerationMethods":["generateContent"]},
                {"name":"models/gemini-3-flash-preview","supportedGenerationMethods":["generateContent"]},
                {"name":"models/gemini-2.0-flash","supportedGenerationMethods":["generateContent"]},
                {"name":"text-embedding-004","supportedGenerationMethods":["embedContent"]},
                {"name":"models/imagen-3.0-generate-001","supportedGenerationMethods":["predict"]},
                {"name":"models/gemini-2.5-flash-tts","supportedGenerationMethods":["generateContent"]},
                {"name":"models/veo-3.0","supportedGenerationMethods":["predict"]}
            ]}"#,
        )
        .expect("a listing")
    }

    #[test]
    fn the_chain_is_flash_then_flash_lite_and_never_a_heavy_tier() {
        let chain = order(&listing());
        assert_eq!(chain.first().map(String::as_str), Some("gemini-2.5-flash"));
        assert_eq!(chain.get(1).map(String::as_str), Some("gemini-2.0-flash"));
        assert_eq!(
            chain.get(2).map(String::as_str),
            Some("gemini-2.5-flash-lite")
        );
        assert!(chain.iter().any(|name| name == "gemini-3-flash-preview"));
        assert!(!chain.iter().any(|name| name.contains("pro")));
        assert!(!chain.iter().any(|name| name.contains("tts")));
        assert!(!chain.iter().any(|name| name.contains("imagen")));
        assert!(!chain.iter().any(|name| name.contains("veo")));
        assert!(!chain.iter().any(|name| name.contains("embedding")));
    }

    #[test]
    fn a_stable_name_comes_before_a_preview_of_the_same_family() {
        let models = parse_models(
            r#"{"models":[
                {"name":"models/gemini-2.5-flash-preview-09-2025","supportedGenerationMethods":["generateContent"]},
                {"name":"models/gemini-2.5-flash","supportedGenerationMethods":["generateContent"]}
            ]}"#,
        )
        .unwrap();
        assert_eq!(order(&models)[0], "gemini-2.5-flash");
    }

    #[test]
    fn the_model_that_answered_goes_first_next_time() {
        let mut cache = ModelCache {
            fetched_at: 1,
            models: listing(),
            chosen: None,
        };
        assert_eq!(cache.chain()[0], "gemini-2.5-flash");
        cache.remember("gemini-2.5-flash-lite");
        assert_eq!(cache.chain()[0], "gemini-2.5-flash-lite");
    }

    #[test]
    fn a_list_is_good_for_a_day() {
        let cache = ModelCache {
            fetched_at: 1000,
            models: listing(),
            chosen: None,
        };
        assert!(cache.is_fresh(1000 + CACHE_TTL_SECS - 1));
        assert!(!cache.is_fresh(1000 + CACHE_TTL_SECS));
        assert!(!ModelCache::default().is_fresh(0));
    }

    #[test]
    fn a_reply_that_is_not_a_listing_is_an_error_not_a_panic() {
        assert!(parse_models("not json").is_err());
        assert_eq!(parse_models(r#"{"models":[]}"#).unwrap(), Vec::new());
    }
}
