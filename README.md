<p align="center"><img src="crates/app/assets/brand/atheer.svg" width="96" alt="Atheer logo"></p>

<h1 align="center">Atheer</h1>

<p align="center"><b>A file explorer for Windows that never freezes.</b><br>
GPU-rendered, written in Rust, one small exe.</p>

<p align="center">
  <a href="https://github.com/Koimsurai/Atheer/releases"><img src="https://img.shields.io/github/v/release/Koimsurai/Atheer?label=version&color=c2410c" alt="Latest release"></a>
  <a href="https://github.com/Koimsurai/Atheer/stargazers"><img src="https://img.shields.io/github/stars/Koimsurai/Atheer?style=flat&label=stars&color=c2410c" alt="GitHub stars"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-c2410c" alt="Windows 10 and 11">
  <a href="#linux-preview"><img src="https://img.shields.io/badge/Linux-beta-c2410c" alt="Linux beta"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-c2410c" alt="AGPL-3.0"></a>
</p>

<p align="center">
  <a href="https://trendshift.io/repositories/358399"><picture><source media="(prefers-color-scheme: dark)" srcset="https://trendshift.io/api/badge/trendshift/repositories/358399/daily?language=Rust&theme=dark"><img src="https://trendshift.io/api/badge/trendshift/repositories/358399/daily?language=Rust" width="250" height="55" alt="Trendshift: #1 Rust repository of the day"></picture></a>
  <a href="https://upstar.dev/r/Koimsurai/Atheer"><picture><source media="(prefers-color-scheme: dark)" srcset="https://upstar.dev/badge/Koimsurai/Atheer/award/windows-dark.svg"><img src="https://upstar.dev/badge/Koimsurai/Atheer/award/windows.svg" width="250" height="55" alt="Upstar, Windows: #1 riser of the week"></picture></a>
</p>

<p align="center"><b>English</b> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a> · <a href="README.ja.md">日本語</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <a href="README.pt-BR.md">Português (Brasil)</a> · <a href="README.ru.md">Русский</a> · <a href="README.fr.md">Français</a> · <a href="README.ko.md">한국어</a></p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/hero-dark.webp">
  <img src=".github/assets/hero.webp" alt="Atheer showing a folder with the preview pane and its context menu">
</picture>

<div align="center">

### Download

| | x64 | ARM64 |
| --- | --- | --- |
| **Installer** | [atheer-setup.exe](https://github.com/Koimsurai/Atheer/releases/latest/download/atheer-setup.exe) | [atheer-arm64-setup.exe](https://github.com/Koimsurai/Atheer/releases/latest/download/atheer-arm64-setup.exe) |
| **Portable** | [atheer.exe](https://github.com/Koimsurai/Atheer/releases/latest/download/atheer.exe) | [atheer-arm64.exe](https://github.com/Koimsurai/Atheer/releases/latest/download/atheer-arm64.exe) |

Not sure which one? Most PCs are x64. Needs Windows 10 version 1809, Windows Server 2019 or later.

[All releases](https://github.com/Koimsurai/Atheer/releases) · [Scoop](#install) · [Linux preview](#linux-preview)

</div>

> [!IMPORTANT]
> Atheer is published only here on [GitHub Releases](https://github.com/Koimsurai/Atheer/releases) and through the [Scoop bucket](https://github.com/Koimsurai/scoop-bucket), with a mirror on [SourceForge](https://sourceforge.net/projects/arke/). Other download sites aren't run by me, and their files don't match the official releases; `arke-explorer.com` and `github.com/arke-file-explorer` [serve malware](https://github.com/Koimsurai/Atheer/issues/1034). Every release lists SHA-256 checksums to check against, and Atheer never asks for administrator rights when it first starts.

<table align="center">
  <tr>
    <td align="center" width="25%"><h3>22 s</h3>to copy 20,000 small files<br><sub>File Explorer: 3½ min</sub></td>
    <td align="center" width="25%"><h3>0.2 s</h3>a folder of 20,000 files to the Recycle Bin<br><sub>File Explorer: 22 s</sub></td>
    <td align="center" width="25%"><h3>3 s</h3>to find a file anywhere on C:<br><sub>File Explorer: nothing after 90 s</sub></td>
    <td align="center" width="25%"><h3>0</h3>telemetry, accounts<br>or ads<br><sub>free and open source</sub></td>
  </tr>
</table>

## Why Atheer

- **It stays responsive.** Listing, sorting, thumbnails, search and file operations all run off the UI
  thread. An offline network share or a folder with 100,000 files doesn't stop you from scrolling,
  typing or switching tabs.
- **It's quick with files too.** Copies run several files at once, and a whole folder goes to the
  Recycle Bin in one step, however many files it holds.
- **It finds anything, instantly.** Atheer keeps a file name index of your local drives, current the
  moment you open it.
- **It's built for many folders at once.** Tabs in a vertical sidebar, workspaces, and two panes that
  browse in sync or compare their contents.
- **It's safe with your system.** Nothing in Windows changes unless you ask for it ([what can change,
  and how it is undone](docs/system-changes.md)). Shell extensions from other programs run in a
  separate process, so a buggy one can't take Atheer down.

If Atheer is useful to you, a ⭐ on GitHub helps other people find it.

## Features

<table>
  <tr>
    <td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/layout-editor-dark.webp"><img src=".github/assets/layout-editor.webp" alt="Dragging the Delete button from the toolbar into the layout editor's bin"></picture><br><b>Layout editor</b><br>Drag the toolbar's buttons and the sidebar's sections right on the window, and hide what you don't use.</td>
    <td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/photos-dark.webp"><img src=".github/assets/photos.webp" alt="Scrolling through the Photos view, the months and years beside it"></picture><br><b>Photos view</b><br>Pictures at their own shapes, none cropped, with the months and years beside them.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/split-view-dark.webp"><img src=".github/assets/split-view.webp" alt="A tab split into two panes, details on the left and icons on the right"></picture><br><b>Split view</b><br>Two panes in a tab that browse in sync or compare their contents.</td>
    <td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/quick-look-dark.webp"><img src=".github/assets/quick-look.webp" alt="Quick Look showing a Markdown file"></picture><br><b>Quick Look</b><br>Space previews images, camera raw files, PDF, Office, Markdown, code, archives, videos and audio.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/context-menu-dark.webp"><img src=".github/assets/context-menu.webp" alt="Atheer's context menu"></picture><br><b>A fast context menu</b><br>Atheer's own, with the full Windows menu one click away.</td>
    <td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/themes-dark.webp"><img src=".github/assets/themes.webp" alt="Theme and accent color settings, light and dark"></picture><br><b>Your colors</b><br>Light, dark and dark gray themes, accent colors, and a background tint or image.</td>
  </tr>
</table>

- **Search**: as you type, in a folder or the whole computer, with filters for type, size and date, and
  inside files ([search syntax](docs/search.md)).
- **Views**: Details, List, icons, columns and Photos. Each folder remembers its view, sorting, grouping
  and columns.
- **Files**: jobs you can pause one by one, undo and redo, batch rename, and a shelf for collecting
  files.
- **Places**: network shares that fail fast when offline and take many small files at once, OneDrive
  status, phones, SFTP, WebDAV and FTP (experimental), and zip, 7z, tar and RAR archives.
- **Windows**: optionally opens folders instead of File Explorer, and scripts and launchers can talk to
  it ([integration](docs/integration.md)).
- **Keyboard and screen readers**: everything can be reached from the keyboard, every shortcut can be
  changed ([keyboard guide](docs/keyboard.md)), and it works with screen readers (checked with NVDA).

[All features](docs/features.md) · [Questions and known limitations](docs/faq.md) · [All documentation](docs/README.md) · [Changelog](CHANGELOG.md)

## Performance

<p align="center"><img src=".github/assets/responsive.gif" alt="Atheer on a folder of 100,000 files: scrolling, reversing the sort and opening search while it lists them, then reporting an offline server while browsing goes on (real time)"></p>

Side by side on the same PC and the same files, each timed from the key press (the timers show real
seconds):

<p align="center"><img src=".github/assets/copy-compare.gif" alt="Copying a folder of 20,011 files (154 MB) into another folder: Atheer in 22.2 s, File Explorer in 208.1 s (8× speed; the timers show real seconds)"><br><sub>Copying 20,011 files (154 MB) into another folder · 8× speed</sub></p>

<p align="center"><img src=".github/assets/delete-compare.gif" alt="Sending a folder of 20,011 files to the Recycle Bin: Atheer in 0.2 s, File Explorer in 22.0 s (2× speed; the timers show real seconds)"><br><sub>Sending that folder to the Recycle Bin · 2× speed</sub></p>

<p align="center"><img src=".github/assets/search-compare.gif" alt="Searching all of C: for mintty.exe, outside the folders Windows Search indexes: Atheer finds it in 3.4 s, File Explorer has no result after 90 s (6× speed; the timers show real seconds)"><br><sub>Finding one file anywhere on C: · 6× speed</sub></p>

| | Atheer 0.14 | For comparison |
| --- | --- | --- |
| Copy 20,011 files (154 MB) into another folder | 22.2 s | File Explorer: 208.1 s |
| Send a folder of 20,011 files to the Recycle Bin | 0.2 s | File Explorer: 22.0 s |
| Delete a folder of 20,011 files permanently (Shift+Delete) | 9.1 s | File Explorer: 35.3 s |
| Move 20,000 files into another folder on the same drive | 33.6 s | File Explorer: 82.1 s |
| Extract 10,019 files from a ZIP | 7.7 s | File Explorer: 120.2 s |
| Copy 2,050 small files to a network share‡ | 21.8 s | File Explorer: 85.5 s |
| Copy a 1 GB text log to a network share‡ | 15.8 s | File Explorer: 46.0 s |
| Find one file anywhere on C:\* | 3.4 s | File Explorer: no result after 90 s |
| Open a folder with 1,000,000 files† | 2.5 s, 319 MB | File Pilot 0.8.5: 3.1 s, 667 MB · File Explorer: 5.7 s |
| Index a ReFS drive (1.3 million items) from scratch | 10.2 s | Everything 1.4.1: 118 s |

All on one PC with company-managed antivirus, which slows every program down. With Microsoft Defender
alone the gaps are smaller: [numbers from another PC](docs/benchmarks.md#with-microsoft-defender-alone).<br>
\* Outside the folders Windows Search indexes; inside them, File Explorer is much faster.<br>
† Atheer's window took 2 to 4 s to appear at each start while the antivirus checked it. From the
window appearing to the full list: Atheer 0.3 s, File Pilot 2.7 s, File Explorer 5.3 s.<br>
‡ A Windows share on a laptop over Wi-Fi (about 20 MB/s). Atheer copies several files at once and asks
for SMB compression, which helps text most; already compressed files gain less.<br>
[How this was measured](docs/benchmarks.md)

## Install

Both downloads are the same Atheer, with the same features and updates:

- **Installer**: adds Atheer to the Start menu and to Settings › Apps, for your account without
  administrator approval, or for all users.
- **Portable**: a single exe that runs from any folder. Settings › About and updates › **Remove Atheer
  from this PC** removes it.

With [Scoop](https://scoop.sh), which then keeps it up to date:

```bash
scoop bucket add atheer https://github.com/Koimsurai/scoop-bucket
scoop install atheer/atheer
```

Atheer checks GitHub for a new version about once an hour and installs only files signed with its own
key. The exes aren't code-signed for Windows, so SmartScreen may ask for confirmation the first time.

### Linux preview

Atheer runs on Linux too, as a preview that comes with the release candidates for now: X11 and Wayland,
x86_64 and ARM64. This installs it in your home folder, without root:

```bash
curl -fsSL https://github.com/Koimsurai/Atheer/releases/latest/download/install.sh | sh
```

[Packages, distributions and what works so far](https://github.com/Koimsurai/Atheer/issues/65)

## FAQ

<details>
<summary><b>Does AGPL affect me if I just use it, at home or at work?</b></summary>

No. The license only adds obligations when you distribute a modified Atheer (or offer it over a
network); using it, including inside a company, carries none.

</details>

<details>
<summary><b>What does it change on my system, and how do I remove it?</b></summary>

Nothing unless you ask. The installer, the optional search service and the optional "Open folders in
Atheer" setting write to the registry, and each is undone when you remove it or turn it off.
[What Atheer changes on your system](docs/system-changes.md) lists every key and file. Settings › About
and updates › **Remove Atheer from this PC** removes it all.

</details>

<details>
<summary><b>Why does SmartScreen or my antivirus warn about it?</b></summary>

The exes aren't code-signed, and a new unsigned exe has no reputation with SmartScreen. Each release
comes with SHA-256 checksums and a VirusTotal scan, `gh attestation verify atheer-<version>.exe -R
Koimsurai/Atheer` confirms that an exe was built by this repository's release workflow, and you can
build it from source yourself.

Some antivirus software blocks each new version until you allow it. If it stops the new version after
an update, Atheer puts the version you had back and says so; allow `atheer.exe` and update again.

</details>

<details>
<summary><b>Will there be a Linux or macOS version?</b></summary>

Linux is in [preview](#linux-preview). macOS comes later: a first round of research shows Atheer can run
there, but there is no date yet ([where it stands](https://github.com/Koimsurai/Atheer/discussions/1314)).

</details>

## What Atheer won't do

These come up often and are settled; [the reasons and what to use instead](docs/what-atheer-wont-do.md).

- **Plugins that run inside Atheer.** Other programs work with it through the
  [integration API](docs/integration.md).
- **Put code into other programs by default.** Replacing their Open and Save dialogs would need it;
  [where that stands](https://github.com/Koimsurai/Atheer/discussions/1288).
- **Run as administrator on its own.** Only the operation that needs it asks.
- **Special support for a single program.**
- **Windows' own context menu** in place of Atheer's. Other programs' items are in Atheer's menu too, all in
  the first level if you like.
- **Network access you didn't ask for**, or telemetry.
- **A web browser** inside Atheer.
- **A setting for every preference**, or **anything that makes Atheer slower**.
- **Pull requests**, until around 1.0.

## Known issues in 0.18.0

The release line is red on three counts, and each one is a debt of its own rather than a
regression; all three are older than this release.

- **clippy.** `cargo clippy --workspace --all-targets -- -D warnings` reports 177 lints on the
  Linux port (smart_assist 76, platform 59, core 17, ui 12, basit 3, video 1). They are not
  behaviour changes: mostly functions long enough to be split and items declared after statements.
  The RC gate runs clippy with `--keep-going` and does not fail on it, so every release reports
  how far the count has come down.
- **The test suite.** 109 tests fail on the 0.18.0 line as it stands (measured on 68075009, the
  rc.4 commit): `atheer-app` 105, `atheer-core` 2, `atheer-platform` 1, `atheer-ui` 1. The stable
  release runs the suite, an RC runs the gate instead. The number in this line is the one the run
  reports, not an estimate. The names are in
  [docs/failing-tests-974d71a8.md](docs/failing-tests-974d71a8.md): 114 of them on that commit,
  101 that failed every attempt and 13 that failed one attempt and passed the next.
- **The size of the tree.** 1114 Rust files in the repo without `third_party`, 1308 with it
  (`git ls-files '*.rs' | wc -l`).
- **basit's public items.** The crate does not inherit the workspace lints yet: doing so turns on
  `missing_docs` over 205 undocumented public items.

## Feedback

**Settings › About and updates › Report a problem** fills in an issue with your versions, the main
settings and the latest log lines, with your account, computer, server and file names taken out. On
Windows it also says how Atheer is installed (folder names hidden) and its memory use, the antivirus
products Windows Security lists and whether they are on, the antivirus file system filters, and each
drive's type, file system, Dev Drive, BitLocker lock and free space (labels hidden). You see the exact
text before anything is sent. If Atheer won't start, the log is `%LOCALAPPDATA%\Atheer\atheer.log` (on
Linux, `~/.local/state/atheer/atheer.log`). Ideas and wording corrections are welcome as
[issues](https://github.com/Koimsurai/Atheer/issues) too.

## Supporting Atheer

Atheer is free and open source, with no paid version, and every feature is for everyone. If you'd like to
say thanks, you can on [Ko-fi](https://ko-fi.com/koimsurai) or, with WeChat Pay or Alipay, on
[爱发电 (Afdian)](https://afdian.com/a/koimsurai).
The money goes only to the AI tools Atheer is built with and to machines to test it on. It unlocks nothing,
and not supporting is completely fine.

## Building from source

You need Windows 10 or 11, the MSVC build tools and rustup.

```bash
cargo atheer                     # run
cargo nextest run --workspace  # tests
```

[CONTRIBUTING.md](CONTRIBUTING.md) has the conventions and the release process,
[docs/architecture.md](docs/architecture.md) how the code is laid out.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by
[SignPath Foundation](https://signpath.org/). Committers, reviewers and approvers:
[Koimsurai](https://github.com/Koimsurai). Only exes built by this repository's release workflow on
GitHub Actions from a tagged commit are signed, and each release is approved by hand before it is
signed.

## Privacy

Atheer doesn't collect or send any data about you or your files. It goes online only to check GitHub for
a new version (can be turned off), to download one, and to reach the network locations you open
yourself ([details](docs/system-changes.md#network-access)).

## Acknowledgements

Atheer is built on [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), the UI framework
of the Zed editor. The search syntax follows [Everything](https://www.voidtools.com/), the look owes a
lot to the [Files](https://files.community/) app, and the tab sidebar is a nod to the Arc browser.
Thanks to the [LINUX DO](https://linux.do) community.

Atheer was the app pick of [Windows Weekly 1013](https://twit.tv/shows/windows-weekly/episodes/1013) and has
been covered by [Thurrott](https://www.thurrott.com/windows/windows-11/344630/tip-get-this-free-rust-based-file-explorer-replacement),
[Neowin](https://www.neowin.net/news/all-new-windows-11-file-explorer-shows-insane-speed-feats-vs-official-microsoft-app/),
[Wccftech](https://wccftech.com/this-free-rust-based-windows-11-file-explorer-alternative-sends-20000-files-to-the-recycle-bin-in-just-0-2-seconds-over-200x-faster-than-microsofts-own/),
[Mado no Mori](https://forest.watch.impress.co.jp/docs/review/2163895.html) (Japanese),
[WinFuture](https://winfuture.de/news,163197.html) (German),
[IT-Connect](https://www.it-connect.fr/atheer-alternative-explorateur-fichiers-windows/) (French) and
[Ruan Yifeng's tech weekly #420](https://www.ruanyifeng.com/blog/2026/11/weekly-issue-420.html) (Chinese).
It is listed in [awesome-rust](https://github.com/rust-unofficial/awesome-rust),
[awesome-gpui](https://github.com/zed-industries/awesome-gpui) and on
[AlternativeTo](https://alternativeto.net/software/atheer/about/).

## The name

Atheer (AR-kee) is the twin sister of Iris, the Greek goddess of the rainbow and messenger of the gods.
I first wanted to call it Iris: fast, beautiful, and always carrying things from one place to another.
But everyone already knows Iris. Atheer had shimmering wings too, until she sided with the Titans and
Zeus took them away. Some say she is the second, fainter rainbow beside her sister's, so look for her
next time you see a double one. The name is also a nod to the Arc browser.

## Star history

<a href="https://www.star-history.com/#Koimsurai/Atheer&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=Koimsurai/Atheer&type=Date&theme=dark">
    <img src="https://api.star-history.com/svg?repos=Koimsurai/Atheer&type=Date" alt="Atheer's GitHub stars over time">
  </picture>
</a>

## License

[AGPL-3.0](LICENSE). Third-party notices are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), the
dependencies' license texts in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

You can fork and change Atheer. If you publish a modified version, keep the copyright notice, say that
it is modified, and give it its own name and logo: see [NOTICE](NOTICE) and
[TRADEMARK.md](TRADEMARK.md).

Copyright © 2026 Koimsurai ([NOTICE](NOTICE))
