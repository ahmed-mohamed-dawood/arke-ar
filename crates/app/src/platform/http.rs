// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! HTTPS GETs for update checks and downloads, through the system's own HTTP stack so its
//! certificate store and proxy settings apply (Windows: WinHTTP, `platform/src/windows/http.rs`).
//! Call from a background thread.

pub(crate) use arke_platform::http::HttpError;

/// What Arke's requests call themselves (the User-Agent): `Arke/<version>`.
pub(super) fn user_agent() -> String {
    format!("Arke/{}", crate::build_info::VERSION)
}

// Where Arke isn't ported: every request fails.
#[cfg(not(windows))]
pub(crate) use super::port::http::{get_resumed_via, get_text, get_text_via, post_json};

/// GETs `url` and returns the body as text.
#[cfg(windows)]
pub(crate) fn get_text(url: &str, headers: &[&str]) -> Result<String, HttpError> {
    super::windows::http::get_text(&user_agent(), url, headers)
}

/// POSTs a JSON body and returns the status and the reply as text: Smart Assist's calls, whose
/// 404 and 429 the caller reads to pick the next model.
///
/// Windows' WinHTTP path has no POST yet, so it says so instead of failing like a network error.
#[cfg(windows)]
pub(crate) fn post_json(
    _url: &str,
    _headers: &[&str],
    _body: &str,
) -> Result<(u16, String), HttpError> {
    Err(HttpError::System(
        "Smart Assist needs an HTTPS POST, which the Windows HTTP path doesn't have yet".to_owned(),
    ))
}

/// [`get_text`] through the HTTP proxy `proxy` (`host:port`) when given.
#[cfg(windows)]
pub(crate) fn get_text_via(
    url: &str,
    headers: &[&str],
    proxy: Option<&str>,
) -> Result<String, HttpError> {
    super::windows::http::get_text_via(&user_agent(), url, headers, proxy)
}

/// GETs `url` into `file`, continuing after what the file already holds (a download stopped
/// earlier). `progress(done, total)` counts the whole file and returns `false` to stop
/// ([`HttpError::Stopped`]). Through the HTTP proxy `proxy` (`host:port`) when given.
#[cfg(windows)]
pub(crate) fn get_resumed_via(
    url: &str,
    file: &mut std::fs::File,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    proxy: Option<&str>,
) -> Result<(), HttpError> {
    super::windows::http::get_resumed_via(&user_agent(), url, file, progress, proxy)
}
