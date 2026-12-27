// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The two programs that do what Arke can't do itself, and where their files come from.
//!
//! Both are downloaded once, from the address their author publishes them at, checked against the
//! SHA-256 below (the bytes are the ones this build was tested with, and a mirror that serves
//! anything else is refused), unpacked into Arke's own folder, and used from there. After that
//! nothing about converting touches the network.
//!
//! The addresses are the versioned ones, never "latest": the checksum belongs to that version, so
//! the download can't move out from under it. Moving to a newer version is a change here, with the
//! new checksum and the new sizes.
//!
//! Neither program is installed the way Windows installs one: FFmpeg's `ffmpeg.exe` is taken out of
//! its archive, and LibreOffice's MSI is laid out with `msiexec /a` (an administrative install),
//! which writes the program's files into a folder of ours without touching the registry, the Start
//! menu, or any copy of LibreOffice the user already has.

use std::io::Read as _;
use std::path::{Path, PathBuf};

/// The program that does a conversion Arke can't do itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Engine {
    Ffmpeg,
    LibreOffice,
}

/// What a download is, and what it leaves behind.
#[derive(Clone, Copy, Debug)]
pub struct Download {
    /// Where it is downloaded from: the author's own release of one version.
    pub url: &'static str,
    /// The SHA-256 of the bytes at `url`.
    pub sha256: &'static str,
    /// Bytes the download is.
    pub bytes: u64,
    /// Bytes it takes once unpacked, which is what the disk has to have room for.
    pub installed: u64,
    /// The name it is saved as while it downloads, under the engines folder.
    pub file: &'static str,
    /// The program's file, under the engine's folder: its presence is the installation.
    pub program: &'static str,
    /// What the program is licensed under, for the row in Settings.
    pub licence: &'static str,
    pub how: Install,
}

/// How the download becomes a program.
#[derive(Clone, Copy, Debug)]
pub enum Install {
    /// A zip holding the program at `member`; only that member is taken out.
    Zip { member: &'static str },
    /// An MSI, laid out into a folder without installing it.
    Msi,
}

impl Engine {
    /// Both, in the order Settings lists them.
    pub const ALL: [Self; 2] = [Self::Ffmpeg, Self::LibreOffice];

    /// Its name in the settings, the state and the folder it keeps its files in.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Ffmpeg => "ffmpeg",
            Self::LibreOffice => "libreoffice",
        }
    }

    /// What it is called in the interface (a proper name, the same in every language).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ffmpeg => "FFmpeg",
            Self::LibreOffice => "LibreOffice",
        }
    }

    pub const fn download(self) -> Download {
        match self {
            Self::Ffmpeg => FFMPEG,
            Self::LibreOffice => LIBREOFFICE,
        }
    }

    /// The folder it keeps its own files in, under the engines folder.
    pub fn folder(self, root: &Path) -> PathBuf {
        root.join(self.id())
    }

    /// The program's file: there when it is ready to use.
    pub fn program(self, root: &Path) -> PathBuf {
        self.folder(root).join(self.download().program)
    }

    /// Whether it can be used from `root` right now.
    pub fn installed(self, root: &Path) -> bool {
        self.program(root).is_file()
    }

    /// Room the download needs on the disk before it starts: what it downloads and what it
    /// unpacks, and the archive is deleted only once the unpacking worked.
    pub const fn room_needed(self) -> u64 {
        let download = self.download();
        download.bytes + download.installed
    }

    /// The engine of `id` (`ffmpeg`, `libreoffice`), for state read back from the settings.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|engine| engine.id() == id)
    }
}

/// FFmpeg 9.1 "essentials" for Windows x86-64, from gyan.dev, who builds FFmpeg for Windows. The
/// essentials build has the encoders converting needs: x264, x265, VP8/VP9, AV1 (libaom), MP3
/// (lame), Opus, Vorbis, FLAC, and the WebP and AVIF still encoders. Only `ffmpeg.exe` is taken
/// out of the archive; `ffplay.exe` and `ffprobe.exe` stay in it.
const FFMPEG: Download = Download {
    url: "https://www.gyan.dev/ffmpeg/builds/packages/ffmpeg-9.1-essentials_build.zip",
    sha256: "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd",
    bytes: 119_467_219,
    installed: 110_590_976,
    file: "ffmpeg-9.1-essentials_build.zip",
    program: "ffmpeg.exe",
    licence: "GPL-3.0-or-later",
    how: Install::Zip {
        member: "ffmpeg-9.1-essentials_build/bin/ffmpeg.exe",
    },
};

/// LibreOffice 25.8.7 for Windows x86-64 (the "still" release), from The Document Foundation. The
/// MSI is laid out with `msiexec /a`, so no administrator is needed and nothing is registered.
const LIBREOFFICE: Download = Download {
    url: "https://download.documentfoundation.org/libreoffice/stable/25.8.7/win/x86_64/LibreOffice_25.8.7_Win_x86-64.msi",
    sha256: "ecdb65e76f5e91dc198b8c8dce5b5d6e1eb12fea6023553e52b591afd10b619d",
    bytes: 366_170_112,
    installed: 786_432_000,
    file: "LibreOffice_25.8.7_Win_x86-64.msi",
    program: "program/soffice.exe",
    licence: "MPL-2.0",
    how: Install::Msi,
};

/// The SHA-256 of a file, in the lower-case hex the checksums above are written in. Reads the file
/// through: background threads only.
pub fn sha256_of(path: &Path) -> std::io::Result<String> {
    use sha2::Digest as _;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

/// Takes `member` out of the zip at `archive` and writes it to `dest`, making its folder. Any other
/// member is skipped without being decompressed.
pub fn take_from_zip(archive: &Path, member: &str, dest: &Path) -> std::io::Result<u64> {
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    let mut entry = zip
        .by_name(member)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::NotFound, member.to_owned()))?;
    if let Some(folder) = dest.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Written beside the name it is to have and renamed at the end: a half-written program is
    // never mistaken for a whole one.
    let mut part = dest.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let mut out = std::fs::File::create(&part)?;
    let written = std::io::copy(&mut entry, &mut out)?;
    out.sync_all()?;
    drop(out);
    std::fs::rename(&part, dest)?;
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_engine_has_its_own_name_and_folder() {
        assert_eq!(Engine::Ffmpeg.id(), "ffmpeg");
        assert_eq!(Engine::LibreOffice.id(), "libreoffice");
        assert_eq!(Engine::from_id("ffmpeg"), Some(Engine::Ffmpeg));
        assert_eq!(Engine::from_id("pandoc"), None);
        let root = Path::new("/engines");
        assert_eq!(
            Engine::Ffmpeg.program(root),
            Path::new("/engines/ffmpeg/ffmpeg.exe")
        );
        assert_eq!(
            Engine::LibreOffice.program(root),
            Path::new("/engines/libreoffice/program/soffice.exe")
        );
    }

    #[test]
    fn a_checksum_is_the_lower_case_hex_of_the_bytes() {
        let dir = std::env::temp_dir().join("arke-convert-checksum");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("abc.txt");
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(
            sha256_of(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn one_member_comes_out_of_a_zip_and_the_rest_stay_in_it() {
        let dir = std::env::temp_dir().join("arke-convert-zip");
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("a.zip");
        {
            let mut writer = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
            let stored = zip::write::SimpleFileOptions::default();
            use std::io::Write as _;
            writer.start_file("a/one.exe", stored).unwrap();
            writer.write_all(b"the program").unwrap();
            writer.start_file("a/two.exe", stored).unwrap();
            writer.write_all(b"not this one").unwrap();
            writer.finish().unwrap();
        }
        let out = dir.join("here/one.exe");
        let written = take_from_zip(&archive, "a/one.exe", &out).unwrap();
        assert_eq!(written, 11);
        assert_eq!(std::fs::read(&out).unwrap(), b"the program");
        assert!(!out.with_extension("exe.part").exists());
        assert!(take_from_zip(&archive, "a/missing.exe", &out).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn room_is_what_is_downloaded_and_unpacked() {
        let ffmpeg = Engine::Ffmpeg.download();
        assert_eq!(
            Engine::Ffmpeg.room_needed(),
            ffmpeg.bytes + ffmpeg.installed
        );
        assert!(ffmpeg.sha256.len() == 64, "a full SHA-256");
        assert!(Engine::LibreOffice.download().sha256.len() == 64);
    }
}
