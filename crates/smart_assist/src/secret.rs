// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The user's Gemini key, and the only place it exists.
//!
//! The spec is exact about this: the key goes into Windows' own encrypted vault — the Credential
//! Manager, with the blob wrapped in DPAPI — and there is not one byte of it in the program's
//! folder, in a JSON file, in a log line or in an error message. So the key is a type that cannot
//! be printed by accident ([`ApiKey`]), a store that is asked for it once per use
//! ([`KeyStore`]), and nothing else in the crate ever holds it for longer than one request.

use std::fmt;

use crate::settings::Lang;

/// A key the user pasted, trimmed and checked. Its `Debug` and `Display` print dots: a `{:?}` on
/// a struct that happens to hold one is not a leak.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

/// The longest thing that can still be one key. Only there to catch a paste of a whole document;
/// the shape of a Gemini key is Google's to change (they already went from `AIza…` to `AQ.Ab8RN6…`
/// with a dot in it), so nothing here guesses at it.
const MAX_LEN: usize = 400;

impl ApiKey {
    /// Checks what the user pasted: one non-empty string with no spaces or line breaks in it. The
    /// real test of a key is the call that uses it ("Test the connection"), never a pattern here.
    /// The message says what is wrong without repeating what was pasted.
    pub fn new(raw: impl AsRef<str>) -> Result<Self, KeyError> {
        // A copy from a web page often brings a zero-width or right-to-left mark with it. Those
        // are not part of any key, and one of them in an HTTP header makes Windows refuse the
        // whole request, so they go before anything is checked.
        let cleaned: String = raw
            .as_ref()
            .chars()
            .filter(|ch| !is_invisible(*ch))
            .collect();
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            return Err(KeyError::Empty);
        }
        if trimmed.chars().any(char::is_whitespace) {
            return Err(KeyError::Whitespace);
        }
        if trimmed.len() > MAX_LEN {
            return Err(KeyError::TooLong { len: trimmed.len() });
        }
        // What is left has to be printable ASCII: a key is never a letter from another alphabet,
        // and anything else cannot go in a header at all.
        if !trimmed.chars().all(|ch| ch.is_ascii_graphic()) {
            return Err(KeyError::NotAscii);
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// The key itself, for the one request that needs it. Named so that every use is visible when
    /// reading the code.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// What the settings page shows in the box: dots, and how long the key is so the user can tell
    /// two of them apart.
    pub fn masked(&self) -> String {
        format!("{} ({})", "•".repeat(12), self.0.len())
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(••••••••)")
    }
}

impl fmt::Display for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("••••••••")
    }
}

/// Why a pasted string isn't a key. The variants carry no part of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyError {
    /// Nothing was pasted.
    Empty,
    /// A space or a line break in the middle: two things were pasted, or the key wrapped.
    Whitespace,
    /// Longer than any key: something bigger than a key was pasted.
    TooLong {
        /// How many characters were pasted.
        len: usize,
    },
    /// A character no key has: a letter from another alphabet, or something a copy brought along.
    NotAscii,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the key box is empty; paste the key first"),
            Self::Whitespace => f.write_str(
                "the key has a space or a line break in it; paste it as one continuous string",
            ),
            Self::TooLong { len } => write!(
                f,
                "what was pasted is {len} characters, longer than any key ({MAX_LEN} at most); paste only the key"
            ),
            Self::NotAscii => f.write_str(
                "the key has a character a key never has (a letter from another alphabet?); paste it again from the Google page",
            ),
        }
    }
}

impl KeyError {
    /// The sentence the user reads, in the language the app is showing.
    pub fn text(&self, lang: Lang) -> String {
        if lang == Lang::En {
            return self.to_string();
        }
        match self {
            Self::Empty => "خانة المفتاح فاضية؛ الصق المفتاح الأول".to_owned(),
            Self::Whitespace => {
                "المفتاح فيه مسافة أو سطر جديد؛ الصقه كسلسلة واحدة متصلة".to_owned()
            }
            Self::TooLong { len } => format!(
                "اللي لصقته {len} حرف، أطول من أي مفتاح ({MAX_LEN} بالكتير)؛ الصق المفتاح بس"
            ),
            Self::NotAscii => {
                "المفتاح فيه حرف مبيجيش في المفاتيح (حرف من أبجدية تانية؟)؛ الصقه تاني من صفحة جوجل"
                    .to_owned()
            }
        }
    }
}

impl std::error::Error for KeyError {}

/// What a store can fail with. Never the key, and never the encrypted blob.
#[derive(Clone, Debug)]
pub struct StoreError {
    /// What the store said. Never the key, and never the sealed blob.
    pub message: String,
    /// The same failure in Arabic, when the store knows it: the settings page shows this one.
    arabic: Option<String>,
}

impl StoreError {
    /// A store failure with its own sentence.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            arabic: None,
        }
    }

    /// A store failure said in both languages, so the page shows the user's own.
    pub fn both(arabic: impl Into<String>, english: impl Into<String>) -> Self {
        Self {
            message: english.into(),
            arabic: Some(arabic.into()),
        }
    }

    /// The sentence the user reads, in the language the app is showing.
    pub fn text(&self, lang: Lang) -> String {
        match (lang, &self.arabic) {
            (Lang::Ar, Some(arabic)) => arabic.clone(),
            _ => self.message.clone(),
        }
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for StoreError {}

/// Where the key is kept. One implementation is the Windows vault; the other is for tests and for
/// a build on a system without DPAPI, which keeps the key for the session and says so.
pub trait KeyStore: Send + Sync {
    /// The key, when one was saved. `Ok(None)` is "there is none", not a failure.
    fn load(&self) -> Result<Option<ApiKey>, StoreError>;
    /// Puts the key in the vault, replacing what was there.
    fn save(&self, key: &ApiKey) -> Result<(), StoreError>;
    /// Removes the key from the vault; nothing to remove is not a failure.
    fn delete(&self) -> Result<(), StoreError>;
    /// Whether the key survives a restart. The settings page tells the user when it doesn't.
    fn is_persistent(&self) -> bool;
}

/// A key kept in memory for the session: tests, and a build with no vault to put it in.
#[derive(Default)]
pub struct MemoryStore {
    key: parking_lot::Mutex<Option<ApiKey>>,
}

impl MemoryStore {
    /// The store for a system with no vault: the key lasts as long as the process does.
    pub fn new() -> Self {
        Self::default()
    }
}

impl KeyStore for MemoryStore {
    fn load(&self) -> Result<Option<ApiKey>, StoreError> {
        Ok(self.key.lock().clone())
    }

    fn save(&self, key: &ApiKey) -> Result<(), StoreError> {
        *self.key.lock() = Some(key.clone());
        Ok(())
    }

    fn delete(&self) -> Result<(), StoreError> {
        *self.key.lock() = None;
        Ok(())
    }

    fn is_persistent(&self) -> bool {
        false
    }
}

/// The store the app starts with.
pub fn default_store() -> Box<dyn KeyStore> {
    #[cfg(windows)]
    {
        Box::new(WindowsVault::new())
    }
    #[cfg(not(windows))]
    {
        Box::new(MemoryStore::new())
    }
}

#[cfg(windows)]
mod win {
    //! The Windows vault, through the API that owns it: the Credential Manager, with the key's
    //! bytes wrapped in DPAPI first so that the blob is useless to anything but this user on this
    //! machine.
    //!
    //! Declared by hand rather than through the `windows` crate: two functions from advapi32, two
    //! from crypt32 and one from kernel32 are the whole surface, and hand-written declarations
    //! keep this crate free of a dependency that would only be compiled on Windows anyway.

    use std::ffi::c_void;
    use std::ptr;

    pub(super) type Bool = i32;
    pub(super) type Dword = u32;
    pub(super) type Lpcwstr = *const u16;
    pub(super) type Lpwstr = *mut u16;

    pub(super) const CRED_TYPE_GENERIC: Dword = 1;
    pub(super) const CRED_PERSIST_LOCAL_MACHINE: Dword = 2;
    pub(super) const CRYPTPROTECT_UI_FORBIDDEN: Dword = 0x1;

    #[repr(C)]
    pub(super) struct FileTime {
        pub(super) low: Dword,
        pub(super) high: Dword,
    }

    #[repr(C)]
    pub(super) struct CredentialW {
        pub(super) flags: Dword,
        pub(super) kind: Dword,
        pub(super) target_name: Lpwstr,
        pub(super) comment: Lpwstr,
        pub(super) last_written: FileTime,
        pub(super) blob_size: Dword,
        pub(super) blob: *mut u8,
        pub(super) persist: Dword,
        pub(super) attribute_count: Dword,
        pub(super) attributes: *mut c_void,
        pub(super) target_alias: Lpwstr,
        pub(super) user_name: Lpwstr,
    }

    #[repr(C)]
    pub(super) struct DataBlob {
        pub(super) size: Dword,
        pub(super) data: *mut u8,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        pub(super) fn CredWriteW(credential: *const CredentialW, flags: Dword) -> Bool;
        pub(super) fn CredReadW(
            target: Lpcwstr,
            kind: Dword,
            flags: Dword,
            out: *mut *mut CredentialW,
        ) -> Bool;
        pub(super) fn CredDeleteW(target: Lpcwstr, kind: Dword, flags: Dword) -> Bool;
        pub(super) fn CredFree(buffer: *mut c_void);
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub(super) fn GetLastError() -> Dword;
    }

    /// "There is no credential by that name": what `CredDeleteW` says when there is nothing to
    /// delete, which is not a failure.
    pub(super) const ERROR_NOT_FOUND: Dword = 1168;

    #[link(name = "crypt32")]
    unsafe extern "system" {
        pub(super) fn CryptProtectData(
            data_in: *const DataBlob,
            description: Lpcwstr,
            entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: Dword,
            data_out: *mut DataBlob,
        ) -> Bool;
        pub(super) fn CryptUnprotectData(
            data_in: *const DataBlob,
            description: *mut Lpwstr,
            entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: Dword,
            data_out: *mut DataBlob,
        ) -> Bool;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub(super) fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    /// A Rust string as the wide, NUL-terminated one the API takes.
    pub(super) fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The bytes a blob holds, copied out, with the API's own allocation freed.
    pub(super) fn take_blob(blob: &DataBlob) -> Vec<u8> {
        if blob.data.is_null() || blob.size == 0 {
            return Vec::new();
        }
        // SAFETY: the API filled `data` with `size` readable bytes, and nothing frees them until
        // the `LocalFree` below.
        let bytes = unsafe { std::slice::from_raw_parts(blob.data, blob.size as usize) }.to_vec();
        // SAFETY: the buffer came from this API and is not used after this call.
        unsafe {
            LocalFree(blob.data.cast::<c_void>());
        }
        bytes
    }

    /// Wipes a buffer we no longer need, so the plain key isn't left in freed memory longer than
    /// it must be.
    pub(super) fn wipe(bytes: &mut [u8]) {
        for byte in bytes.iter_mut() {
            // SAFETY: `byte` is a live, aligned `u8` from the slice, and writing zero to it is
            // what wiping means; `write_volatile` keeps the optimiser from removing it.
            unsafe { ptr::write_volatile(byte, 0) };
        }
    }
}

/// The key as Windows keeps it: an entry in the user's own Credential Manager, sealed with DPAPI,
/// so only this user on this machine can read it back.
#[cfg(windows)]
pub struct WindowsVault {
    target: Vec<u16>,
    user: Vec<u16>,
}

#[cfg(windows)]
impl Default for WindowsVault {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
impl WindowsVault {
    /// The one entry Smart Assist owns. Its name is not a secret.
    const TARGET: &'static str = "Atheer/SmartAssist/gemini-api-key";

    /// The vault as it is used: the entry's name, wide, ready for the API.
    pub fn new() -> Self {
        Self {
            target: win::wide(Self::TARGET),
            user: win::wide("gemini"),
        }
    }

    /// DPAPI's turn: what goes into the vault is ciphertext bound to this Windows user.
    fn seal(plain: &[u8]) -> Result<Vec<u8>, StoreError> {
        let input = win::DataBlob {
            size: plain.len() as u32,
            data: plain.as_ptr().cast_mut(),
        };
        let mut output = win::DataBlob {
            size: 0,
            data: std::ptr::null_mut(),
        };
        // SAFETY: both blobs point at live memory for the call; the API allocates `output`.
        let ok = unsafe {
            win::CryptProtectData(
                &raw const input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                win::CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut output,
            )
        };
        if ok == 0 {
            return Err(StoreError::both(
                "ويندوز مش قادر يشفّر المفتاح.",
                "Windows could not encrypt the key (DPAPI)",
            ));
        }
        Ok(win::take_blob(&output))
    }

    /// And back: only this Windows user on this machine can turn it into a key again.
    fn open(sealed: &[u8]) -> Result<Vec<u8>, StoreError> {
        let input = win::DataBlob {
            size: sealed.len() as u32,
            data: sealed.as_ptr().cast_mut(),
        };
        let mut output = win::DataBlob {
            size: 0,
            data: std::ptr::null_mut(),
        };
        // SAFETY: as `seal`; the description out-parameter is left null on purpose.
        let ok = unsafe {
            win::CryptUnprotectData(
                &raw const input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                win::CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut output,
            )
        };
        if ok == 0 {
            return Err(StoreError::new(
                "Windows could not decrypt the saved key; paste it again",
            ));
        }
        Ok(win::take_blob(&output))
    }
}

#[cfg(windows)]
impl KeyStore for WindowsVault {
    fn load(&self) -> Result<Option<ApiKey>, StoreError> {
        let mut out: *mut win::CredentialW = std::ptr::null_mut();
        // SAFETY: the target is a live wide string; `out` is filled by the API and freed below.
        let ok = unsafe {
            win::CredReadW(
                self.target.as_ptr(),
                win::CRED_TYPE_GENERIC,
                0,
                &raw mut out,
            )
        };
        if ok == 0 || out.is_null() {
            // Not an error: nothing saved yet.
            return Ok(None);
        }
        // SAFETY: the API answered success and `out` is a non-null pointer it allocated.
        let credential = unsafe { &*out };
        // SAFETY: `blob` holds `blob_size` readable bytes for as long as the credential lives.
        let blob =
            unsafe { std::slice::from_raw_parts(credential.blob, credential.blob_size as usize) }
                .to_vec();
        // SAFETY: the credential came from `CredReadW` and is not used after this.
        unsafe { win::CredFree(out.cast::<std::ffi::c_void>()) };
        let mut plain = Self::open(&blob)?;
        let text = String::from_utf8(plain.clone()).ok();
        win::wipe(&mut plain);
        match text {
            Some(text) => ApiKey::new(text)
                .map(Some)
                .map_err(|err| StoreError::new(format!("the saved key can't be used: {err}"))),
            None => Err(StoreError::both(
                "المفتاح المحفوظ مش نص مقروء.",
                "the saved key isn't readable text",
            )),
        }
    }

    fn save(&self, key: &ApiKey) -> Result<(), StoreError> {
        let mut plain = key.expose().as_bytes().to_vec();
        let sealed = Self::seal(&plain);
        win::wipe(&mut plain);
        let sealed = sealed?;
        let credential = win::CredentialW {
            flags: 0,
            kind: win::CRED_TYPE_GENERIC,
            target_name: self.target.as_ptr().cast_mut(),
            comment: std::ptr::null_mut(),
            last_written: win::FileTime { low: 0, high: 0 },
            blob_size: sealed.len() as u32,
            blob: sealed.as_ptr().cast_mut(),
            persist: win::CRED_PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: std::ptr::null_mut(),
            target_alias: std::ptr::null_mut(),
            user_name: self.user.as_ptr().cast_mut(),
        };
        // SAFETY: every pointer inside `credential` is live for the length of the call.
        let ok = unsafe { win::CredWriteW(&raw const credential, 0) };
        if ok == 0 {
            return Err(StoreError::both(
                "ويندوز رفض يحفظ المفتاح.",
                "Windows refused to save the key in the Credential Manager",
            ));
        }
        Ok(())
    }

    fn delete(&self) -> Result<(), StoreError> {
        // SAFETY: the target is a live wide string.
        let deleted = unsafe { win::CredDeleteW(self.target.as_ptr(), win::CRED_TYPE_GENERIC, 0) };
        if deleted == 0 {
            // Nothing saved is not a failure: either way there is no key afterwards.
            // SAFETY: no arguments, no state.
            let why = unsafe { win::GetLastError() };
            if why != win::ERROR_NOT_FOUND {
                return Err(StoreError::both(
                    "ويندوز مش عارف يشيل المفتاح.",
                    "Windows wouldn't remove the key from the Credential Manager",
                ));
            }
        }
        // Read it back: a vault that says it deleted and still answers has not deleted.
        if self.load()?.is_some() {
            return Err(StoreError::both(
                "المفتاح لسه محفوظ بعد ما اتمسح.",
                "the key is still in the Credential Manager after deleting it",
            ));
        }
        Ok(())
    }

    fn is_persistent(&self) -> bool {
        true
    }
}

/// Zero-width and direction marks: what a copy from a page brings along, and what makes a header
/// invalid. They are never part of a key.
fn is_invisible(ch: char) -> bool {
    matches!(ch,
        '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
mod tests {
    use super::*;

    fn a_key() -> ApiKey {
        ApiKey::new("AIzaSyD-EXAMPLE-example_example_example").unwrap()
    }

    #[test]
    fn a_key_complaint_is_worded_in_the_language_the_app_shows() {
        let arabic = KeyError::NotAscii.text(Lang::Ar);
        assert!(
            arabic
                .chars()
                .any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)),
            "{arabic}"
        );
        assert_eq!(
            KeyError::NotAscii.text(Lang::En),
            KeyError::NotAscii.to_string()
        );
    }

    #[test]
    fn a_key_never_prints_itself() {
        let key = a_key();
        assert!(!format!("{key:?}").contains("AIza"));
        assert!(!format!("{key}").contains("AIza"));
        assert!(!format!("{:?}", Some(key.clone())).contains("AIza"));
        assert!(key.masked().contains('•'));
        assert!(!key.masked().contains("AIza"));
    }

    #[test]
    fn a_paste_that_is_not_a_key_is_refused_without_repeating_it() {
        assert_eq!(ApiKey::new("   ").unwrap_err(), KeyError::Empty);
        let with_space = "AIzaSyD something with spaces in it";
        let err = ApiKey::new(with_space).unwrap_err();
        assert_eq!(err, KeyError::Whitespace);
        assert!(!err.to_string().contains("AIza"));
        let too_long = "A".repeat(MAX_LEN + 1);
        assert_eq!(
            ApiKey::new(&too_long).unwrap_err(),
            KeyError::TooLong { len: MAX_LEN + 1 }
        );
    }

    /// A copy from a web page can bring a right-to-left mark along; it is not part of the key and
    /// in a header it makes Windows refuse the request outright.
    #[test]
    fn an_invisible_mark_is_taken_out_and_another_alphabet_is_refused() {
        let copied = "AQ.Ab8RN6Jk2mN0pQr\u{200f}";
        let key = ApiKey::new(copied).expect("a key with a mark in it");
        assert_eq!(key.expose(), "AQ.Ab8RN6Jk2mN0pQr");
        assert_eq!(
            ApiKey::new("مفتاح-جوجل-طويل-بزيادة"),
            Err(KeyError::NotAscii)
        );
    }

    /// The two shapes Google has handed out: the old `AIza…` and the new `AQ.Ab8RN6…`, dot and
    /// all. Nothing in the check guesses at either.
    #[test]
    fn both_key_shapes_google_hands_out_are_keys() {
        let old = "AIzaSyD-1234567890abcdefghijklmnopqrstu";
        assert_eq!(
            ApiKey::new(old).map(|key| key.expose().to_owned()),
            Ok(old.to_owned())
        );
        let new = "AQ.Ab8RN6Jk2mN0pQrStUvWxYz1234567890abcd";
        assert_eq!(
            ApiKey::new(new).map(|key| key.expose().to_owned()),
            Ok(new.to_owned())
        );
        // And a short one is not refused for its length: only the call can say if it works.
        assert!(ApiKey::new("AQ.Ab8RN6").is_ok());
    }

    #[test]
    fn a_key_comes_back_out_of_the_session_store() {
        let store = MemoryStore::new();
        assert!(store.load().unwrap().is_none());
        store.save(&a_key()).unwrap();
        assert_eq!(store.load().unwrap(), Some(a_key()));
        store.delete().unwrap();
        assert!(store.load().unwrap().is_none());
    }

    #[test]
    fn a_store_error_carries_no_key() {
        let err = StoreError::both(
            "ويندوز رفض يحفظ المفتاح.",
            "Windows refused to save the key in the Credential Manager",
        );
        assert!(!err.to_string().contains("AIza"));
    }
}
