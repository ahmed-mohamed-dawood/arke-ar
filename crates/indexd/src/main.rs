// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! `atheer-indexd`: standalone binary for the background service, for development. Release
//! builds run the service as `atheer.exe --indexd` (see `cli.rs`).

use std::process::ExitCode;

fn main() -> ExitCode {
    // `args_os`: `std::env::args` panics on an argument that isn't valid Unicode.
    atheer_indexd::cli::run(
        std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect(),
        None,
    )
}
