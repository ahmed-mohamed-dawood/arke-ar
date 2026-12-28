// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! `atheer.exe --elevated-check <drive> <file>`: the copy of the program that Windows started with
//! administrator rights, to read a drive's own health when the window that asked for it couldn't
//! (#42). It reads, writes what it found into `file` as JSON, and exits: no window, no log, no
//! settings — the copy the user is looking at is the one that shows the reading, and it reads the
//! file back (`read_answer`).
//!
//! The file is the only way the two copies talk: the raised one can't reach into the other's
//! memory, and the other can't be sure the raised one is even the same build. A reading that
//! can't be written, or a file that can't be read, leaves the drive page saying it couldn't be
//! asked rather than showing a healthy disk.

use std::path::{Path, PathBuf};

use atheer_platform::drive_health::{AtaSmart, Health, HealthError, HealthKind, NvmeHealth};

/// The argument that makes the program this helper instead of the window.
pub(crate) const ARG: &str = "--elevated-check";

/// Runs the helper when `args` name it: reads the drive, leaves the reading in the file, and
/// returns the code to exit with. `None` for every other start.
pub(crate) fn run(args: &[String]) -> Option<std::process::ExitCode> {
    if args.get(1).map(String::as_str) != Some(ARG) {
        return None;
    }
    let (Some(drive), Some(out)) = (args.get(2), args.get(3)) else {
        return Some(std::process::ExitCode::from(2));
    };
    let text = match crate::platform::sys::drive_health(Path::new(drive)) {
        Ok(health) => answer_json(&health),
        Err(err) => error_json(&err),
    };
    match std::fs::write(out, text) {
        Ok(()) => Some(std::process::ExitCode::SUCCESS),
        Err(_) => Some(std::process::ExitCode::from(3)),
    }
}

/// The reading in `path`, once the raised copy has written it: `None` while there is nothing
/// there yet, or nothing that reads back.
pub(crate) fn read_answer(path: &Path) -> Option<Result<Health, HealthError>> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    if let Some(error) = value.get("error").and_then(serde_json::Value::as_str) {
        return Some(Err(match error {
            "declined" => HealthError::Declined,
            "needs_elevation" => HealthError::NeedsElevation,
            "not_supported" => HealthError::NotSupported,
            other => HealthError::Failed(other.to_owned()),
        }));
    }
    Some(Ok(health_of(&value)?))
}

/// A place for one reading, named for the process that asked: two windows asking at once don't
/// write over each other, and nothing is left behind that a later run would read as an answer.
pub(crate) fn answer_path(root: &Path) -> PathBuf {
    let mut name = String::from("atheer-health-");
    name.push_str(&std::process::id().to_string());
    name.push('-');
    for ch in root.to_string_lossy().chars() {
        name.push(if ch.is_ascii_alphanumeric() { ch } else { '_' });
    }
    name.push_str(".json");
    std::env::temp_dir().join(name)
}

fn answer_json(health: &Health) -> String {
    let mut value = serde_json::Map::new();
    value.insert(
        "kind".into(),
        serde_json::Value::from(match health.kind {
            HealthKind::Ata => "ata",
            HealthKind::Nvme => "nvme",
        }),
    );
    if let Some(ata) = health.ata.as_ref() {
        value.insert("ata".into(), ata_json(ata));
    }
    if let Some(nvme) = health.nvme.as_ref() {
        value.insert("nvme".into(), nvme_json(nvme));
    }
    serde_json::Value::Object(value).to_string()
}

fn error_json(err: &HealthError) -> String {
    let kind = match err {
        HealthError::Declined => "declined",
        HealthError::NeedsElevation => "needs_elevation",
        HealthError::NotSupported => "not_supported",
        HealthError::Failed(why) => return serde_json::json!({ "error": why }).to_string(),
    };
    serde_json::json!({ "error": kind }).to_string()
}

fn number(value: Option<u64>) -> serde_json::Value {
    value.map_or(serde_json::Value::Null, serde_json::Value::from)
}

fn small(value: Option<u8>) -> serde_json::Value {
    value.map_or(serde_json::Value::Null, serde_json::Value::from)
}

fn ata_json(ata: &AtaSmart) -> serde_json::Value {
    serde_json::json!({
        "reallocated": number(ata.reallocated_sectors),
        "hours": number(ata.power_on_hours),
        "cycles": number(ata.power_cycles),
        "pending": number(ata.pending_sectors),
        "uncorrectable": number(ata.uncorrectable_sectors),
        "temperature": small(ata.temperature_c),
        "self_assessed": ata.self_assessed.map_or(serde_json::Value::Null, serde_json::Value::from),
    })
}

fn nvme_json(nvme: &NvmeHealth) -> serde_json::Value {
    serde_json::json!({
        "critical_warning": nvme.critical_warning,
        "temperature": small(nvme.temperature_c),
        "spare": small(nvme.available_spare),
        "used": small(nvme.percentage_used),
        "hours": number(nvme.power_on_hours),
        "cycles": number(nvme.power_cycles),
        "unsafe_shutdowns": number(nvme.unsafe_shutdowns),
        "media_errors": number(nvme.media_errors),
    })
}

fn health_of(value: &serde_json::Value) -> Option<Health> {
    let kind = match value.get("kind")?.as_str()? {
        "ata" => HealthKind::Ata,
        "nvme" => HealthKind::Nvme,
        _ => return None,
    };
    let ata = value.get("ata").map(|ata| AtaSmart {
        reallocated_sectors: ata.get("reallocated").and_then(serde_json::Value::as_u64),
        power_on_hours: ata.get("hours").and_then(serde_json::Value::as_u64),
        power_cycles: ata.get("cycles").and_then(serde_json::Value::as_u64),
        pending_sectors: ata.get("pending").and_then(serde_json::Value::as_u64),
        uncorrectable_sectors: ata.get("uncorrectable").and_then(serde_json::Value::as_u64),
        temperature_c: ata
            .get("temperature")
            .and_then(serde_json::Value::as_u64)
            .and_then(|t| u8::try_from(t).ok()),
        self_assessed: ata
            .get("self_assessed")
            .and_then(serde_json::Value::as_bool),
    });
    let nvme = value.get("nvme").map(|nvme| NvmeHealth {
        critical_warning: nvme
            .get("critical_warning")
            .and_then(serde_json::Value::as_u64)
            .and_then(|w| u8::try_from(w).ok())
            .unwrap_or(0),
        temperature_c: nvme
            .get("temperature")
            .and_then(serde_json::Value::as_u64)
            .and_then(|t| u8::try_from(t).ok()),
        available_spare: nvme
            .get("spare")
            .and_then(serde_json::Value::as_u64)
            .and_then(|s| u8::try_from(s).ok()),
        percentage_used: nvme
            .get("used")
            .and_then(serde_json::Value::as_u64)
            .and_then(|u| u8::try_from(u).ok()),
        power_on_hours: nvme.get("hours").and_then(serde_json::Value::as_u64),
        power_cycles: nvme.get("cycles").and_then(serde_json::Value::as_u64),
        unsafe_shutdowns: nvme
            .get("unsafe_shutdowns")
            .and_then(serde_json::Value::as_u64),
        media_errors: nvme.get("media_errors").and_then(serde_json::Value::as_u64),
    });
    Some(Health { kind, ata, nvme })
}
