// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! `rules`: the fold the assistant itself applies, one sentence to a line.
//!
//! The training corpus has to be spelled the way the app spells a sentence it is given, or the
//! model learns words the reader never sees. The folding is not re-implemented in the Python
//! tooling: every sentence is piped through here (`prep_intents.py --rules-bin`).
//!
//!     printf 'انقل الصور\n' | cargo run -q -p basit --bin rules
//!
//! One line in, one line out, in the same order. A line that folds to nothing comes out as an
//! empty line rather than being dropped, so the caller can count what it lost.

use std::io::{self, BufRead, Write};

fn main() -> io::Result<()> {
    let stdin = io::stdin();
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in stdin.lock().lines() {
        let line = line?;
        writeln!(out, "{}", basit::norm(&line))?;
    }
    out.flush()
}
