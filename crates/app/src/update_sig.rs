// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Update signatures (#249): every file Atheer downloads to update itself, and the notes it shows
//! about an update, comes with a minisign signature (`<file>.minisig`) made by the release
//! workflow (`cargo xtask publish`). Atheer installs or shows it only when the signature is from one
//! of the keys built in here.
//!
//! A `.sha256` next to the file only proves the download wasn't cut short: whoever can change the
//! file can change it too. A signature holds wherever the file came from, which is what lets a
//! user send downloads through a route of their own (a mirror, a proxy) without trusting it.
//!
//! The signature's trusted comment, which the key signs too, names the file and the version
//! (`file:atheer-0.9.0.exe version:0.9.0`). Both are checked against what Atheer asked for, so a
//! signed older release (or another signed file) can't be passed off as the new version.

use minisign_verify::{PublicKey, Signature};

/// The public half of the key this build's releases are signed with, as `minisign -G -W` prints
/// it. The private half is the release workflow's `MINISIGN_SECRET_KEY` secret and is nowhere in
/// this repository.
const OWN_KEY: &str = "RWRonazYR3vovYYnF1NDfoHWhwNf0WedCb5R13Eox1VCIPfftocd+h5P";

/// The update keys (minisign public keys). While a key is being replaced, the old and the new one
/// are both here for a few releases: a user may be running a build signed with either.
const KEYS: [&str; 2] = [
    // Koimsurai's: the releases up to 0.15.0 are signed with it.
    "RWTaWSr3SFSSunIocrKdQcaM3w3q2qEHs+gw6rfwWnfmm41uuixOzGNm",
    // This build's: what its own releases are signed with.
    OWN_KEY,
];

/// Why a download wasn't accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum SigError {
    /// The signature isn't one of Atheer's keys over these bytes (or isn't a signature at all).
    #[error("bad signature")]
    Invalid,
    /// A valid signature, but for another file or version.
    #[error("signed for another file or version")]
    Mismatch,
}

/// Whether `signature` (a `.minisig` file's text) is Atheer's signature over `data` for the release
/// asset `asset` of `version`.
pub(crate) fn verify(
    data: &[u8],
    signature: &str,
    asset: &str,
    version: &str,
) -> Result<(), SigError> {
    verify_with(&KEYS, data, signature, asset, version)
}

/// [`verify`] with `keys` for Atheer's (tests sign with a key of their own).
pub(crate) fn verify_with(
    keys: &[&str],
    data: &[u8],
    signature: &str,
    asset: &str,
    version: &str,
) -> Result<(), SigError> {
    let Ok(signature) = Signature::decode(signature) else {
        return Err(SigError::Invalid);
    };
    let signed = keys
        .iter()
        .filter_map(|key| PublicKey::from_base64(key).ok())
        .any(|key| key.verify(data, &signature, false).is_ok());
    if !signed {
        return Err(SigError::Invalid);
    }
    let field = |name: &str| {
        signature
            .trusted_comment()
            .split_whitespace()
            .find_map(|part| part.strip_prefix(name))
    };
    let same_file = field("file:").is_some_and(|f| f.eq_ignore_ascii_case(asset));
    let same_version = field("version:") == Some(version);
    if same_file && same_version {
        Ok(())
    } else {
        Err(SigError::Mismatch)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A throwaway key pair; tests sign with it as the release workflow does with the real one.
    pub(crate) struct TestKey {
        pk: minisign::PublicKey,
        sk: minisign::SecretKey,
    }

    impl TestKey {
        pub(crate) fn new() -> Self {
            let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
            Self {
                pk: pair.pk,
                sk: pair.sk,
            }
        }

        pub(crate) fn public(&self) -> String {
            self.pk.to_base64()
        }

        /// The `.minisig` text for `data` published as `asset` of `version`.
        pub(crate) fn sign(&self, data: &[u8], asset: &str, version: &str) -> String {
            minisign::sign(
                None,
                &self.sk,
                data,
                Some(&format!("file:{asset} version:{version}")),
                None,
            )
            .unwrap()
            .to_string()
        }
    }

    #[test]
    fn a_signed_download_passes() {
        let key = TestKey::new();
        let sig = key.sign(b"new atheer", "atheer-0.9.0.exe", "0.9.0");
        let public = key.public();
        assert_eq!(
            verify_with(&[&public], b"new atheer", &sig, "atheer-0.9.0.exe", "0.9.0"),
            Ok(())
        );
    }

    /// A changed byte, another key, or something that isn't a signature: refused.
    #[test]
    fn anything_else_is_refused() {
        let key = TestKey::new();
        let other = TestKey::new();
        let sig = key.sign(b"new atheer", "atheer-0.9.0.exe", "0.9.0");
        let public = key.public();
        // A changed byte in what was downloaded.
        assert_eq!(
            verify_with(
                &[&public],
                b"new atheer!",
                &sig,
                "atheer-0.9.0.exe",
                "0.9.0"
            ),
            Err(SigError::Invalid)
        );
        let forged = other.sign(b"new atheer", "atheer-0.9.0.exe", "0.9.0");
        assert_eq!(
            verify_with(
                &[&public],
                b"new atheer",
                &forged,
                "atheer-0.9.0.exe",
                "0.9.0"
            ),
            Err(SigError::Invalid)
        );
        assert_eq!(
            verify_with(
                &[&public],
                b"new atheer",
                "<html>404</html>",
                "atheer-0.9.0.exe",
                "0.9.0"
            ),
            Err(SigError::Invalid)
        );
    }

    /// A genuine older release (or another genuine file) handed out as the new version.
    #[test]
    fn a_signature_for_another_version_or_file_is_refused() {
        let key = TestKey::new();
        let public = key.public();
        let old = key.sign(b"old atheer", "atheer-0.8.1.exe", "0.8.1");
        assert_eq!(
            verify_with(&[&public], b"old atheer", &old, "atheer-0.9.0.exe", "0.9.0"),
            Err(SigError::Mismatch)
        );
        let setup = key.sign(b"setup", "atheer-0.9.0-setup.exe", "0.9.0");
        assert_eq!(
            verify_with(&[&public], b"setup", &setup, "atheer-0.9.0.exe", "0.9.0"),
            Err(SigError::Mismatch)
        );
        // "0.9.0" must not match a comment that says 0.9.0-rc.1.
        let rc = key.sign(b"rc", "atheer-0.9.0.exe", "0.9.0-rc.1");
        assert_eq!(
            verify_with(&[&public], b"rc", &rc, "atheer-0.9.0.exe", "0.9.0"),
            Err(SigError::Mismatch)
        );
    }

    #[test]
    fn the_built_in_key_is_a_key() {
        // Both are real keys: Koimsurai's, which the releases up to 0.15.0 are signed with, and
        // this build's own. An empty slot would match nothing and is never wanted.
        assert_eq!(KEYS.len(), 2);
        assert!(KEYS.iter().all(|k| !k.is_empty()));
        assert!(KEYS.iter().all(|k| PublicKey::from_base64(k).is_ok()));
    }

    /// A published release, downloaded whole (`gh release download`) into
    /// `ATHEER_TEST_RELEASE_DIR`, of `ATHEER_TEST_RELEASE_VERSION`: every file with a `.minisig`
    /// passes what an update checks, with the key built into Atheer.
    #[test]
    #[ignore = "needs a downloaded release"]
    fn live_release_is_signed() {
        let dir = std::path::PathBuf::from(
            std::env::var_os("ATHEER_TEST_RELEASE_DIR").expect("ATHEER_TEST_RELEASE_DIR"),
        );
        let version =
            std::env::var("ATHEER_TEST_RELEASE_VERSION").expect("ATHEER_TEST_RELEASE_VERSION");
        let mut checked = Vec::new();
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(asset) = name.strip_suffix(".minisig") else {
                continue;
            };
            let data = std::fs::read(dir.join(asset)).unwrap();
            let signature = std::fs::read_to_string(entry.path()).unwrap();
            assert_eq!(
                verify(&data, &signature, asset, &version),
                Ok(()),
                "{asset}"
            );
            checked.push(asset.to_owned());
        }
        assert!(!checked.is_empty(), "no .minisig in {}", dir.display());
        // Every exe an update could install is signed.
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry
                .path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                assert!(checked.contains(&name), "{name} has no signature");
            }
        }
    }
}
