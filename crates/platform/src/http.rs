// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What an HTTPS GET of the system's HTTP stack fails with (Windows: WinHTTP,
//! `windows/http.rs`).

/// Why an HTTPS GET failed. Display is the text shown in Settings > About.
#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    /// The URL is not `https://`.
    #[error("only https is supported: {url}")]
    NotHttps {
        /// The rejected URL.
        url: String,
    },
    /// The URL has no usable host or port.
    #[error("not a valid URL: {url}")]
    BadUrl {
        /// The rejected URL.
        url: String,
    },
    /// The system's HTTP stack failed (no network, TLS, proxy, timeout, ...): its text.
    #[error("{0}")]
    System(String),
    /// The server answered with a status other than 200.
    #[error("HTTP {0}")]
    Status(u32),
    /// The body could not be written to the destination.
    #[error("{0}")]
    Write(#[source] std::io::Error),
    /// The body is not UTF-8 text.
    #[error("{0}")]
    NotText(#[from] std::string::FromUtf8Error),
    /// The caller stopped the download.
    #[error("stopped")]
    Stopped,
}

impl HttpError {
    /// The WinHTTP or Win32 code behind a [`HttpError::System`], when its text named one:
    /// [`atheer_remote::http::error_text`] leaves it as `(12002)` after the system's own sentence,
    /// or as `0x80072EE2` when the system had no sentence for it. `None` for every other kind of
    /// failure, and for a system failure whose text carried no code.
    #[must_use]
    pub fn code(&self) -> Option<u32> {
        let Self::System(text) = self else {
            return None;
        };
        if let Some((_, tail)) = text.rsplit_once('(')
            && let Some(digits) = tail.trim().strip_suffix(')')
            && let Ok(code) = digits.parse::<u32>()
        {
            return Some(code);
        }
        let hex = text.trim().strip_prefix("0x")?;
        let hr = u32::from_str_radix(hex, 16).ok()?;
        // HRESULT_FROM_WIN32: facility 7, the Win32 code in the low word.
        Some(if (hr >> 16) & 0x1fff == 7 {
            hr & 0xffff
        } else {
            hr
        })
    }
}

/// A WinHTTP call failed (no network, TLS, proxy, timeout, ...): its text, which the system
/// message table doesn't have for WinHTTP's own codes.
#[cfg(windows)]
impl From<windows::core::Error> for HttpError {
    fn from(error: windows::core::Error) -> Self {
        Self::System(atheer_remote::http::error_text(&error))
    }
}

#[cfg(test)]
mod tests {
    use super::HttpError;

    /// A system failure carries the code that says what it was; nothing else has one.
    #[test]
    fn a_system_failure_names_its_code() {
        assert_eq!(
            HttpError::System("The operation timed out (12002)".to_owned()).code(),
            Some(12002)
        );
        assert_eq!(
            HttpError::System("0x80072EE2".to_owned()).code(),
            Some(12002)
        );
        assert_eq!(HttpError::System("no network".to_owned()).code(), None);
        assert_eq!(HttpError::Status(404).code(), None);
        assert_eq!(HttpError::Stopped.code(), None);
    }
}
