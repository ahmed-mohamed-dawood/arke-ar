# Several agents on Arke without them fighting

Four agents are working the same repository right now. This is the shape that lets them keep doing
that without stepping on each other, the rules that make it hold, and the tools worth installing
for it.

## What goes wrong today, mechanically

1. **One working tree, one `HEAD`, one index.** Twenty-odd branches exist on the remote
   (`ci/smart-assist`, `exp/sa-shots`, `exp/sa-shots2`, `exp/gdigrab`, `ci/combo`, `check/combo`,
   `feat/arabic-rtl`, ...) and there is one directory on disk. When one agent runs `git checkout`,
   every other agent's files change under it. `git add` by one agent sweeps up another's
   half-finished edits, and `.git/index.lock` makes git commands fail while another agent holds it.
2. **One `target/`.** Cargo locks it, so four builds queue behind each other. Worse, every edit by
   one agent invalidates the incremental state of the others, so four agents on one tree cost more
   than four builds in sequence, not less.
3. **Every push to `feat/atheer-ar` starts a 30-minute signed release.** `atheer-build.yml` runs on
   `push` to that branch with `concurrency: cancel-in-progress: false`, so pushes queue instead of
   replacing each other. Four agents pushing is a queue of four releases, each cold, because that
   job has no cache. The pipeline becomes the bottleneck the agents were meant to remove.
4. **The conflicts sit in a handful of files.** Over the last 300 commits: `crates/app/src/explorer/`
   508 touches, `crates/app/src/workspace/` 446, `crates/app/src/tests/` 425,
   `crates/app/locales/settings.yml` 27, `docs/features.md` 56, plus `settings.rs` (5,616 lines) and
   `tests.rs` (3,636 lines). Nobody needs to own the repository; someone has to own these.

## The shape: one worktree per lane

| Lane | Worktree | Branch | Owns | Must not touch |
| --- | --- | --- | --- | --- |
| ui | `..\arke-ui` | `agent/ui` | `crates/ui/**`, `crates/app/src/explorer/**`, `crates/app/src/workspace/**` | locales, `Cargo.lock`, workflows |
| assist | `..\arke-assist` | `agent/assist` | its own module directory, `crates/core/src/index*`, `crates/lang/**` | `crates/ui/**`, locales, `Cargo.lock` |
| build | `..\arke-build` | `agent/build` | `Cargo.toml`, `Cargo.lock`, `.github/workflows/**`, `tools/**`, `packaging/**`, `third_party/**` | app source |
| shots | `..\arke-shots` | `agent/shots` | `tools/window-shots.ps1`, `tools/uia-scan.ps1`, `.github/workflows/window-shots.yml` | app source |
| integration | `..\arke-integ` | `feat/atheer-ar` | nothing; it merges and pushes, nothing else | anything else |

Serialized, one owner at a time:

- **`crates/app/locales/**`** belongs to the i18n lane. Other lanes add a key with English and Arabic
  text in their own branch; the i18n owner brings it in with `cargo xtask i18n merge <lang> <file>`,
  which exists for exactly this. Nobody hand-edits another lane's language lines.
- **`Cargo.lock`** belongs to the build lane. A dependency change is a request to that lane, not a
  commit in the ui lane.
- **`docs/features.md`** is append-only per area: each lane adds under its own heading, so git
  merges sections instead of paragraphs.
- **`crates/app/src/tests/`** is partitioned by file: a lane adds its own file and never edits
  another lane's.

## Five rules

1. **One tree, one branch, one owner.** Never `git checkout` in a tree you do not own.
   `git worktree list` says who has what; `tools/agent-worktree.ps1 list` adds the state.
2. **Push to `agent/<lane>`, never to `feat/atheer-ar`.**
3. **Rebase before asking for a merge.** A lane that conflicts rebases itself, in its own tree.
4. **One push to `feat/atheer-ar` per batch, by the integrator, after the gate.** One release run
   instead of four.
5. **A file you do not own is a request, not an edit.** Send the owner the change, or ask for the
   file for one commit. Two agents never hold the same file.

## Build isolation

- Each worktree gets its own `target/` by default. Keep it that way; one shared `CARGO_TARGET_DIR` is
  what makes four builds thrash. The disk cost is real: budget ~10 GB per lane and prune with
  `tools/agent-worktree.ps1 remove <lane>` when a lane is done.
- Share **sccache**, not the target dir: one cache, four worktrees, so a fresh worktree is not a cold
  build. See `docs/build-speed.md`.
- Cap parallelism per lane: `CARGO_BUILD_JOBS = cores / lanes` (8 on a 32-thread machine with four
  lanes), or four builds fight for the same cores and all finish late.
- The shots lane builds in its own tree. It must never build inside the ui or assist tree, which is
  what puts a `target/` lock in the middle of someone's edit-and-test loop.

## Gates that catch a conflict before it costs an hour

- **Conflict radar, no tree touched.** `git merge-tree --write-tree agent/ui feat/atheer-ar` (git
  2.38+) exits non-zero and prints the conflicting paths if that merge would conflict. A second to
  run, and it needs no working copy.
- **`tools/merge-gate.ps1 -Lane ui`** rebases the lane onto `feat/atheer-ar`, runs the radar, then
  `cargo fmt --all -- --check`, `typos`, `cargo clippy` and `cargo nextest run` for the crates the
  lane touched: two to four minutes instead of the twenty a CI round costs.
- CI stays the full gate. The local one exists so a lane never hands over work that fails CI.

## Tools, ranked for a repository this size

| # | Tool | Numbers | What it gives Arke | Verdict |
| --- | --- | --- | --- | --- |
| 1 | [worktrunk](https://github.com/max-sixty/worktrunk) | 13,117 stars, Apache-2.0 (README: MIT OR Apache-2.0), created 2025-10-17, active | `wt switch -c agent/ui` creates the worktree and starts the agent in it; `wt merge` rebases, runs the `pre-merge` hooks (this gate) and cleans up; project hooks live in a committed `.config/wt.toml`, so every lane gets the same setup. Windows config at `%APPDATA%\worktrunk\config.toml`. | Install it. Its copy-on-write build cache is APFS/btrfs/XFS only, so on NTFS you keep per-worktree `target/` plus sccache, which is what this plan does anyway. |
| 2 | [GitButler](https://github.com/gitbutlerapp/gitbutler) | 22,021 stars, source-available (custom license), active | Parallel branches in one folder without worktrees, plus stacked PRs. | For the human, not for the agents: "parallel branches in one folder" is the collision mode this plan removes. |
| 3 | [jj](https://github.com/jj-vcs/jj) | 32,767 stars, Apache-2.0, active | `jj workspace add` gives each agent a workspace, with conflicts that stay in the tree instead of stopping a rebase. | The best long-term answer for parallel work, and switching VCS is a project decision. Try it on a throwaway clone for an hour; do not make it tomorrow's dependency. |
| 4 | [git-spice](https://github.com/abhinav/git-spice) | 792 stars, GPL-3.0, active | Stacked branches with automatic restacking and PR submission. | Pays only when one lane depends on another's commits. Independent lanes do not need a stack. |
| 5 | [vibe-kanban](https://github.com/BloopAI/vibe-kanban) / [claude-squad](https://github.com/smtg-ai/claude-squad) | 29,076 stars Apache-2.0 / 9,014 stars AGPL-3.0 | A kanban or tmux UI over worktrees and agent sessions. | The team's orchestration is already a chat and a todo. A second board is a new place to look, not less work. |

Turned down: **Crystal** (last release February 2026, tells users to migrate, will not be updated),
**Conductor** (proprietary desktop app; nothing to inspect or pin), **Graphite** (proprietary SaaS;
`git-spice` covers the free case), **Sapling** (open source, but a whole VCS and toolchain where jj is
lighter).

## Tomorrow morning, in order

```powershell
# 1. See who is where
git worktree list
powershell -File tools\agent-worktree.ps1 list

# 2. Give every lane its own tree (once, from the main checkout)
powershell -File tools\agent-worktree.ps1 new ui
powershell -File tools\agent-worktree.ps1 new assist
powershell -File tools\agent-worktree.ps1 new build
powershell -File tools\agent-worktree.ps1 new shots
powershell -File tools\agent-worktree.ps1 new integ -Branch feat/atheer-ar

# 3. Each agent moves into its own tree and stays there

# 4. Before a lane hands over work
powershell -File tools\merge-gate.ps1 -Lane ui

# 5. The integrator merges one lane at a time and pushes once per batch
powershell -File tools\merge-gate.ps1 -Lane ui -Merge
```

With worktrunk installed, `wt switch -c agent/ui` and `wt merge` replace steps 2 and 5, and the gate
becomes the `pre-merge` hook in `.config/wt.toml`.
