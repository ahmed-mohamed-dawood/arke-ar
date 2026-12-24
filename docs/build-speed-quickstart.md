# Quickstart: feel the speed on the next build

Three changes, about thirty minutes of setup, and a measurement that says whether it worked on this
machine. Everything below is local to Windows; nothing here changes the release build or the
published artifacts.

## 1. The linker (already in this branch, no setup)

`.cargo/config.toml` sets `linker = "rust-lld"` for `x86_64-pc-windows-msvc`, the linker the CI
workflows already use. `rust-lld` ships inside the toolchain, so there is nothing to install.

Check it is the one linking:

```powershell
cargo build -v -p arke-app --bin atheer 2>&1 | Select-String 'rust-lld' | Select-Object -First 3
```

`Cargo.toml` also sets `split-debuginfo = "unpacked"` for the dev profile: the linker no longer
merges every object's debug info into one `.pdb`. A dev build therefore does not carry its symbols
to another machine; build with `--profile dbg` when a debugger needs them.

## 2. Defender exclusions and sccache (one script)

```powershell
# Run as Administrator: the exclusions need it. sccache is set in the user environment.
powershell -ExecutionPolicy Bypass -File tools\dev-setup.ps1
```

What it does, printing each step as it goes:

- excludes `target/`, `%USERPROFILE%\.cargo`, `%LOCALAPPDATA%\sccache` and the repository's `.git`
  from real-time scanning, plus `rustc.exe`, `cargo.exe`, `rust-lld.exe`, `link.exe`, `sccache.exe`;
- sets `RUSTC_WRAPPER=sccache`, `SCCACHE_DIR=%LOCALAPPDATA%\sccache` and
  `SCCACHE_ALLOW_INCREMENTAL=cache` for the user, if `sccache` is on PATH (if it is not, it prints
  the two install commands and sets nothing);
- reports whether `target/` sits on a Dev Drive.

Undo everything it did:

```powershell
powershell -ExecutionPolicy Bypass -File tools\dev-setup.ps1 -Undo
```

Open a new terminal afterwards, so the variables apply.

## 3. Measure it

```powershell
# before applying step 2, on the same tree
powershell -ExecutionPolicy Bypass -File tools\bench-build.ps1 -Label before

# after step 2, in a fresh terminal
powershell -ExecutionPolicy Bypass -File tools\bench-build.ps1 -Label after

powershell -ExecutionPolicy Bypass -File tools\bench-build.ps1 -Compare before after
```

Each run times `cargo check --workspace --all-targets`, the same check after an edit in `crates/ui`,
one edit-and-rebuild with `link.exe` and one with `rust-lld` (same edit, same cache state), and
`cargo nextest run -p arke-core`. The result lands in `build-bench-<label>.txt`.

The `link.exe` against `rust-lld` rows are the comparison to read first: they isolate the link, which
is the part Defender does not touch.

## What to expect, honestly

- **The link.** The bigger the binary and the more crates that have to be relinked, the more it
  matters. One Windows workspace measured its summed linker time on a cold test build drop from
  2030 s to 166 s (<https://space3d.dev/docs/build-speed/>); a single-file rebuild on a
  40-dependency project went from 18.4 s to 2.1 s with the linker, unpacked debug info and Defender
  exclusions together
  (<https://www.oldlane17.com/posts/speed-up-rust-builds-on-windows-with-msvc-lld-and-defender-exclusions/>).
- **Defender.** Microsoft's figure for Dev Drive is "up to 30% file system improvement in build times
  for file I/O scenarios"
  (<https://blogs.windows.com/windowsdeveloper/2023/06/01/dev-drive-performance-security-and-control-for-developers/>).
  Excluding the directories gets most of that without a new volume.
- **sccache, locally.** A plain edit-and-rebuild is already covered by Cargo's incremental cache, and
  sccache does not make that faster. It pays when the work is not incremental: a branch switch that
  changes the lock file, a fresh worktree, a `cargo clean`, or a `--release` build. That is why the
  script also sets `SCCACHE_ALLOW_INCREMENTAL=cache` (see
  <https://github.com/mozilla/sccache/blob/main/docs/Rust.md>).

If the numbers do not move on this machine, the honest conclusion is that the link was not the
bottleneck here; `cargo build --timings` will say where the time actually goes.
