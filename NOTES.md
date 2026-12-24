# Atheer phase 1 — builder notes

What this branch adds, what was verified, and where the next run starts. Written by the task agent
that built it, for whoever picks it up.

## Setting up (Linux sandbox, no root)

```sh
# 1. Toolchain the repo pins
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.100.0 --no-modify-path
export PATH=$HOME/.cargo/bin:$PATH
cd <repo> && rustup component add rustfmt clippy rust-src --toolchain 1.100.0
rustup target add x86_64-pc-windows-msvc --toolchain 1.100.0

# 2. A target dir shared with other runs, so dependencies are built once
export CARGO_TARGET_DIR=/tmp/arke-ar/target

# 3. What runs here
cargo test  -p arke-core --lib -- split:: folder_stats::     # the new core modules
cargo xtask i18n check                                       # must pass, and does
cargo check -p arke-core                                     # whole core crate
```

### What does NOT build here, and why

- `cargo check -p arke-app` (Linux): needs X11/Wayland/xkbcommon/fontconfig **development**
  packages. The box has no root and no apt, only the runtime `.so` files. Not possible.
- `cargo check -p arke-app --target x86_64-pc-windows-msvc`: no X11 needed, but rustc compiling
  the `windows` crate is killed by the OOM killer (`signal: 9`) — the box has 2 GB RAM and no
  swap, and `windows` needs more than that for one rustc process. `-C debuginfo=0` did not help.
  A 4 GB box (or swap) would make this the verification path; otherwise CI on Windows is.

So: **`crates/app` changes in this branch are not type-checked anywhere yet.** They follow the
neighbouring code exactly (each file's pattern is named below), and `rustfmt --edition 2024`
parses them, which catches syntax but not types. Expect a CI round of compile errors.

## What is on the branch

Base `c5960fa4` (`feat/atheer-ar`), branch `feat/atheer-p1`.

### #43 Split and join files — core done and tested, UI written but not compiled

- `crates/core/src/split.rs` (new). `split()` writes `<name>.00001…` parts plus one manifest
  `<name>.arke-split.json` (each part's size and SHA-256, and the whole file's). `join()` checks
  every part as it copies and the finished file again, never overwrites, deletes the partial file
  on damage or cancel, and a cancelled split removes the parts it wrote. `find_manifest()`,
  `read_manifest()`, `part_count()`, `parse_size()` (`"100 MB"`, `"1.5 GB"`, `"700m"`, `"1,5 gb"`).
  Progress (`Progress { done, total }`) and an `AtomicBool` cancel on both directions.
  Tests: 8, all passing.
- `crates/app/src/split_dialog.rs` (new). The size box: `TextInput` + `Dialog`, mirroring
  `archive_password.rs` line for line (same `field`/`label`/`error_line`/`DialogButtons` use).
  Emits `SplitDialogEvent::Start(bytes)` or `Closed`.
- `crates/app/src/explorer/split.rs` (new). `Explorer::split_file` / `join_parts` (the two
  commands), the background jobs (`spawn_thread` + `op_center::OpCenter::begin/finish` +
  `finish_first::deliver`, exactly as `explorer/menu/archive.rs` does), and
  `handle_split_done` / `handle_join_done`. Results land in the operation center's progress and
  a notice/error on the pane. Nothing runs on the drawing thread.
- Wiring: `explorer.rs` (`mod split`, two actions, two `AppEvent` variants, the dialog field),
  `explorer/view.rs` (`render_floating` draws the dialog, `root_actions` binds the commands),
  `explorer/events.rs` (two arms), `commands.rs` (two `command!` rows, no default keys),
  `lib.rs` + `workspace.rs` (`mod split_dialog`, `bind_keys`), `locales/operations.yml` +
  `locales/workspace.yml` (every string in `en` and `ar`).

**Not done for #43:** no context-menu rows yet (only the palette and the shortcuts settings reach
it), and the pane doesn't relist after a split — it relies on the folder watcher to show the new
parts. Both are small; the menu needs `MenuCommand` + label + dispatch in `explorer/menu.rs`.

### #10 Folder structure statistics — core tested, UI written but not compiled

- `crates/core/src/folder_stats.rs` (new). One walk answers all four questions: subfolder count,
  deepest nesting, size distribution over `SIZE_BOUNDS`, and file types ranked by count then
  bytes. Skips links/junctions, marks `partial` when a subfolder is unreadable, cancel + progress
  callback, uses `Fs::read_dir` so `FakeFs` works. Tests: 4, all passing.
- **No app side yet.** Next run: a `folder_stats` command + a panel/dialog that runs the walk on a
  thread with the operation center's progress, then shows the numbers. The shape to copy is
  `explorer/split.rs` (job) + `split_dialog.rs` (dialog) — same pattern, no input field needed.

### #16 Quick navigation list — written, not compiled

The Ctrl+T box already listed open tabs, known places (drives, Desktop, Downloads, cloud, phones)
and recent folders. Added: `Source::Favorite` rows (`Icon::Pin`, tag `palette.favorite`), every
folder favorite from `settings.pinned` (file favorites skipped: no folder to open), and the
empty-box row cap raised 8 → 24 so everything is listed before typing. Files: `palette.rs`,
`workspace/palette_overlay.rs`, `locales/workspace.yml`.

### #11 File-type associations explorer — written, not compiled

- `crates/platform/src/windows/assoc.rs`: `program(extension)` asks Windows itself
  (`AssocQueryStringW`, `ASSOCSTR_FRIENDLYAPPNAME` / `ASSOCSTR_APPID`, `ASSOCSTR_EXECUTABLE`) for
  the name and path of what opens a type. The module is `pub` now so the app can read it.
- `crates/app/src/shell.rs`: `Association { extension, app, exe }` and
  `Shell::associations(&[String]) -> Vec<Association>` with a default of "nothing", so fakes and
  unported systems compile. `SystemShell` implements it over `assoc::program`.
- `crates/app/src/file_assoc_dialog.rs` (new): the box — one row per type, its program (or "No
  program"), and "Change…". The hint line says why the change goes through Windows' own box.
- `crates/app/src/explorer/assoc.rs` (new): `Explorer::file_associations` reads the types from the
  listing (no disk on the UI thread), asks the shell for their programs on a thread
  (`AppEvent::Associations`), and "Change…" hands a sample file of that type to the system's
  "Open with" dialog through the existing `Explorer::choose_app` (a program cannot set the
  default silently: Windows keeps the choice hashed).
- Wiring: `explorer.rs` (mod, action, event, field), `explorer/view.rs`, `explorer/events.rs`,
  `commands.rs` (`file_associations`), `lib.rs` + `workspace.rs`, `locales/operations.yml` (en+ar).

**Not done for #11:** the list doesn't refresh by itself after Windows' box closes (reopen it), and
there is no context-menu row.

## Conventions worth knowing before touching this

- User-facing text is `rust-i18n`: `t!("key")`, `tn!("key", count)` for plurals (keys are
  `key_one` / `key_other`), texts in `crates/app/locales/*.yml` with `en` and `ar` at least.
  `cargo xtask i18n check` checks variables, line breaks and access keys; it does not require
  every language to have every key.
- Never do file work on the UI thread: `arke_core::fs::debug_assert_not_ui_thread` is called by
  the new core entry points, as `dirsize` and `verify` do.
- Long jobs: `OpCenter::begin(cx, "op.<verb>", Some((name, 1)))` → `(job, Arc<OpProgress>)`;
  the thread reports through `ops.set_work(Work { done, total, in_bytes })` and honours
  `ops.cancel` and `ops.wait_if_paused()`; the result comes back as an `AppEvent` and ends with
  `OpCenter::finish(cx, job, "op.<verb>", &result)`.
- The copy/move path (`explorer/ops.rs`, `explorer/copying.rs`) is untouched by this branch.

## Next steps, in order

1. Get `crates/app` compiled (CI on Windows, or a bigger sandbox: 2 GB is not enough for the
   `windows` crate) and fix what falls out. Nothing else should be built on top until that is green.
2. Context-menu rows for split / join / folder statistics / file types, and a relist after a split.
3. Refresh the file-types list after Windows' "Open with" box closes.
