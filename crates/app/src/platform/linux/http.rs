// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! HTTPS GETs for update checks and downloads on Linux: `atheer_platform::linux::http` (ureq, the
//! distribution's certificates, the environment's proxy) with Atheer's User-Agent. Call from a
//! background thread.

use crate::platform::http::{HttpError, user_agent};

/// POSTs `body` to `url`: the status and the reply as text (Smart Assist's calls).
pub(crate) fn post_json(
    url: &str,
    headers: &[&str],
    body: &str,
    timeout_ms: i32,
) -> Result<(u16, String), HttpError> {
    atheer_platform::linux::http::post_json(&user_agent(), url, headers, body, timeout_ms)
}

/// POSTs `body` to `url` and hands the reply over as it arrives.
pub(crate) fn post_json_stream(
    url: &str,
    headers: &[&str],
    body: &str,
    timeout_ms: i32,
    on_chunk: &mut dyn FnMut(&str),
) -> Result<(u16, String), HttpError> {
    atheer_platform::linux::http::post_json_stream(
        &user_agent(),
        url,
        headers,
        body,
        timeout_ms,
        on_chunk,
    )
}

/// GETs `url` and returns the body as text.
pub(crate) fn get_text(url: &str, headers: &[&str]) -> Result<String, HttpError> {
    atheer_platform::linux::http::get_text(&user_agent(), url, headers)
}

/// [`get_text`] through the HTTP proxy `proxy` (`host:port`) when given.
pub(crate) fn get_text_via(
    url: &str,
    headers: &[&str],
    proxy: Option<&str>,
) -> Result<String, HttpError> {
    atheer_platform::linux::http::get_text_via(&user_agent(), url, headers, proxy)
}

/// GETs `url` into `file`, continuing after what the file already holds (a download stopped
/// earlier). `progress(done, total)` counts the whole file and returns `false` to stop
/// ([`HttpError::Stopped`]). Through the HTTP proxy `proxy` (`host:port`) when given.
pub(crate) fn get_resumed_via(
    url: &str,
    file: &mut std::fs::File,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    proxy: Option<&str>,
) -> Result<(), HttpError> {
    atheer_platform::linux::http::get_resumed_via(&user_agent(), url, file, progress, proxy)
}
