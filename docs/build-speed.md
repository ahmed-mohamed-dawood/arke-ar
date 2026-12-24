# Build and test speed

What is already in the repository, where the time actually goes, what this branch changes, and
what was looked at and turned down. Every number here is either measured on this repository's own
GitHub Actions runs or comes from the source named next to it.

## Where the time goes today

Measured from the Actions API, not estimated:

| Run | Job | Step | Seconds |
| --- | --- | --- | --- |
| atheer-build `51643084469` (2026-12-24, success) | Windows x64 signed update | whole run | 1821 |
| | | Generate third-party license text | 323 |
| | | Build Atheer x64 (`cargo build --release`) | 1459 |
| ci `51567551793` | test | whole job | 942 |
| | | `cargo nextest run` (build + run) | 851 |

So one release run is about 30 minutes, and 24 of them are one cold `cargo build --release`.
The release job restores nothing between runs (no `rust-cache`, no `sccache`), so every run pays
for the whole dependency graph again. The CI test job does use both, and its 851 s is mostly test
execution, not compilation.

## What this branch changes

1. `.cargo/config.toml`: `linker = "rust-lld"` for `x86_64-pc-windows-msvc`. CI already links with
   it (`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER` in `ci.yml`, `release.yml`, `uia-scan.yml`,
   `window-shots.yml`), so this is the same linker for local builds and nothing new to install.
2. `Cargo.toml`: `split-debuginfo = "unpacked"` in `[profile.dev]`. On MSVC the linker merges every
   object's debug info into one `.pdb`, and that merge is a large part of a dev link. `[profile.dbg]`
   pins `packed` back on, so a build handed to a debugger keeps its symbols.
3. `.github/workflows/atheer-build.yml`: `sccache` on the release job, and the generated
   `THIRD_PARTY_LICENSES.md` restored from the Actions cache keyed on the manifests.
4. `tools/dev-setup.ps1`: Defender exclusions and sccache in the user environment, with `-Undo`.
5. `tools/bench-build.ps1`: a before/after measurement, including `link.exe` against `rust-lld` on
   the same edit.

`docs/build-speed-quickstart.md` is the thirty-minute version of items 1, 2 and 4.

Nothing here touches the release profile, the version, the signing or the published artifacts.

## What the levers are worth, with sources

- **rust-lld instead of link.exe.** One workspace on Windows 11 measured the summed linker time of a
  cold `cargo test --no-run` drop from 2030 s to 166 s, and the cold build from 30.6 min to 21.2 min
  after switching to rust-lld plus merging test binaries
  (<https://space3d.dev/docs/build-speed/>, numbers dated 2026-12-07). A single-file incremental
  build on a 40-dependency workspace went from 18.4 s to 2.1 s with rust-lld, `split-debuginfo =
  "unpacked"` and Defender exclusions together
  (<https://www.oldlane17.com/posts/speed-up-rust-builds-on-windows-with-msvc-lld-and-defender-exclusions/>,
  2026-11-20). Neither project is this one; treat them as the shape of the win, and measure here.
- **Windows Defender.** Microsoft's own figure for Dev Drive is "up to 30% file system improvement
  in build times for file I/O scenarios"
  (<https://blogs.windows.com/windowsdeveloper/2023/06/01/dev-drive-performance-security-and-control-for-developers/>).
  Excluding the target dir and the compiler processes gets most of that without a new volume.
  `tools/dev-setup.ps1` does it.
- **sccache.** Apache-2.0, 8.2k stars, last push 2026-12-24. `ci.yml` already carries the comment
  that sccache keeps what `rust-cache` cannot (rust-cache drops path dependencies before saving).
  Its documentation lists the caveat that matters here: crates built with rustc's incremental
  compilation are not cached by default, and `CARGO_INCREMENTAL=1` makes sccache refuse
  (<https://github.com/mozilla/sccache/blob/main/docs/Rust.md>). Release builds are not
  incremental, which is why the release job is the right place for it. `SCCACHE_ALLOW_INCREMENTAL=cache`
  turns it on for dev builds too, at the cost of a slower first rebuild after an edit.
- **cargo-about caching.** A project that hit the same step at about 6 minutes caches the generated
  file on the `Cargo.lock` hash and skips the whole step
  (<https://github.com/Glass-HQ/Glass/commit/d84680d42d5da51f41425b4e5f0e8b027033bc2e>).
  Here the step is 323 s of every release run.
- **nextest.** Already used here (`CONTRIBUTING.md`, `.config/nextest.toml`, `ci.yml`). For reference,
  its own benchmarks put it between 1.37x and 3.38x faster than `cargo test` across nine projects,
  excluding build time (<https://nexte.st/docs/benchmarks/>). No change needed.

## How to measure on this machine

```powershell
powershell -ExecutionPolicy Bypass -File tools\bench-build.ps1
```

It times a no-op build, a one-file edit rebuild, `cargo check --workspace --all-targets` and
`cargo nextest run -p arke-core`, writes `build-bench.txt`, and prints the table. Run it once on
`feat/atheer-ar` and once on this branch, same machine, nothing else running.

For the release build itself:

```powershell
cargo build --locked --release --package arke-app --bin atheer --timings
```

`target/cargo-timings/cargo-timing-*.html` shows which crates and which phase (codegen, LTO, link)
take the time, which is the number that decides whether the release job is worth more work.

## Turned down, and why

| Thing | Why not |
| --- | --- |
| Cranelift backend | Still a nightly-only, pre-release component: its `rust-toolchain.toml` asks for `nightly-2026-12-03` and its only release is the `dev` pre-release tag. The workspace pins stable 1.100.0 and ships daily; not a fit. |
| mold | Linux only. Relevant if the Linux beta ever builds in CI, not to the Windows release. |
| wild | Linux and WebAssembly only (<https://github.com/wild-linker/wild>), same reason. |
| Thin LTO for release | Faster to build, but one project reverted it after the artifact grew 8% (<https://github.com/rvben/rumdl/commit/7605780a4c45aecf83d1d12e399edc1fd7dccc58>). `[profile.release]` here is a deliberate fat-LTO, one-codegen-unit choice, and `release-fast` already exists for iteration. |
| cargo-watch | Archived in January 2025 (`watchexec/cargo-watch`). |
| cargo-wizard | The repository is gone (404). |
| cargo-hakari | Solves feature unification across a large workspace's graph. This workspace has one root `Cargo.toml` and a small graph; nothing to gain. |
| just | `[alias]` in `.cargo/config.toml` and `cargo xtask` already are the task runner. A second one is another file to keep in step. |
| taplo | Formats and lints TOML. Not on the critical path of a build or a test run. |
| typos, cargo-deny, cargo-shear, cargo-llvm-cov | Already in `ci.yml`. |
| Merging test binaries | Already the layout: there are no files under `crates/*/tests/`, so each crate is one test binary. |
| gpui-kit (formerly gpui-component) | A framework, not a drop-in: it pins its own `gpui-pre` and expects an application built on `gpui-base`. Adopting it would mean replacing `crates/ui`. Worth reading for patterns, not for a merge. |

## Next, if the numbers hold

- Shard the `test` job with `cargo nextest run --partition count:N/M` (851 s today). Snippet and
  caveats in `docs/build-speed-test-sharding.md`.
- `bacon` for the local loop (`cargo install --locked bacon`, AGPL-3.0, 3.5k stars, last push
  2026-12-22): it runs `cargo check`, `clippy` or `nextest` in a background pane so an edit does not
  turn into a full-suite run.
