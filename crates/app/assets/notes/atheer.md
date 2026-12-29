# What's new in Atheer

## 0.17.54 (2026-12-29)

- Basit's page asks before a change that cannot be undone: the Recycle Bin and a shell verb ask every time; a move asks when it is more than one file, another drive, outside the folder, or a place Windows lives in; and emptying a shelf of three or more.
- Settings search finds a row by its Arabic text.
- Under the hood: Basit's rules are a tool in the repo, the label list is one source with an "ask" class, the corpus goes through the program's own rules before training, no row is dropped without being counted in report.json (a label the list does not know stops the run), training is softmax only, and the measurement writes small classes, typos and franco apart. The model itself is not in this release.

## 0.17.53 (2026-12-29)

- Themes page: rewritten from scratch, and "Transparent" and "No glass" now actually take effect.
- Dock magnification: the icon under the pointer is the one that grows, and the strength is now a setting.
- About page: the photo and the text now sit where they belong in Arabic.
- Sidebar: its opacity now follows the middle column's.
- Dock: a window that returns no snapshot now shows the app's icon instead of a black square.

## 0.17.52 (2026-12-29)

- The copyright line on the About page now reads the same in Arabic and in English.

## 0.17.51 (2026-12-29)

- A Start menu page: your programs in columns, a ring that turns, and cards you pick from.
- The sentence box is on Basit's page, and paste and redo go where they belong.
- Undo no longer brings back an older copy instead of the newer one.
- The last tab opens the right tab, and a tampered update package is refused.
- And 19 fixes.

## 0.17.48 (2026-12-29)

### About
- The About page is built again: the picture, the hero and the signature sit where they belong at every window width.

### Under the hood
- Internal fixes with nothing new to look at: the keyboard lives in its own layer, dropping on the tag rows and the sidebar goes through the one drop policy, and Atheer's own environment variables are left alone.

## 0.17.47 (2026-12-29)

### Name
- The program is called Atheer everywhere: the windows, the executable, and the settings files.

### About
- The page goes to one column in a narrow window, and the picture sits inside the card at its own size instead of stretching and being cut.
- The author's picture no longer shows through the card under it.

### Report a problem
- "Report a problem" has a page of its own in Settings, with the text that will be sent.

### What's new
- "See all" on the "What changed" card opens the What's new page.

### Image viewer
- A new image viewer: zoom, and move between the pictures in the same folder.

### Files
- Tags on files and folders, a log of the operations that run, and a search for duplicate files.
- Files dropped on the dock.

### Assistant
- The assistant is gone from the program.

## 0.17.15 (2026-12-27)

### Assistant
- When the reply does not arrive in time, it tells you, and you can send the message again instead of waiting on a spinner.
- The "work offline" switch is there, and while it is on the assistant refuses and says so instead of hanging.
- The local path connects properly, and the Shelf can no longer turn into a delete.

### Settings
- The sync section shows up in Settings again.

### Interface
- The emoji are gone from the interface.

## 0.17.14 (2026-12-27)

### Basit
- A new command engine called Basit.

### What's new
- The What's new page now shows what changed in each version.

### Shelf
- A clear all button on the Shelf.

### Themes
- A link to the themes store from Settings.

### Sync
- Sync can be scheduled.

### Dock
- Sliders for the height, the gap and the opacity, and the dock changes under your hand.
- The dock's capsule and its icons sit inside the bar.

## 0.17.13 (2026-12-27)

### Identity
- Atheer's new icon, and an About page that says which version and build you are on.

### Tags
- A tag on any file or folder.
- One tag on several items at once.
- `tag:name` in the search box finds what carries it.

### Operation history
- Copies, moves, deletes and archives are recorded.
- Read them after they finish.

### Duplicate finder
- Walks a folder and lists the files that match byte for byte.
- With the space each set wastes.

### Dock
- Drop a file on the dock's bar and it goes on the shelf.
- The count shows on the shelf's icon in the bar.

## 0.17.11 (2026-12-26)

### New

- A switch for the dock's clock, and the clock stands at the end of the row whatever the order.
- The dock's numbers (height, the gap above the taskbar, the width, the glass's opacity) are sliders: hold the knob and drag, and the dock changes under your hand.

### Fixes

- The dock's icons had red and blue swapped; they now match the explorer's.
- The light glass is as transparent as the dark one instead of reading as a solid slab.
- The dock stays where it belongs: the window is no longer moved from inside an event handler, so frames are no longer dropped and the dock no longer keeps showing an older picture (which is why it looked shifted and the first icon looked cut).
- The taskbar no longer goes away and comes back twice at the start of a run.

## 0.17.10 (2026-12-26)

### New

- The dock's settings apply at once: no restart, and no waiting for the row to change on its own.

### Fixes

- The clock shows at the end of the dock's row.
- The dock's row and its icons.

## 0.17.9 (2026-12-26)

### New

- Right-to-left layout.

### Fixes

- The assistant no longer freezes.
- The dock and the theme.

## 0.17.8 (2026-12-26)

### New

- The dock now has its own tab in Settings, and its rows are saved and restored after a restart.
- Four dock glass options (Atheer theme / dark / light / none) with 60, 80 and 100% opacity, and the colors come from the theme itself.
- A clock at the end of the dock row: time on top, date below, updating every minute.
- Dock ordering: you set the order of the items yourself (apps, search, start, clock, network, volume, language, battery, CPU).

### Fixes

- The assistant locks input while it is thinking, clears the box after sending, and the "thinking" state is now visible.
- The dock no longer reserves space for an item that hasn't been built yet.

## 0.17.7 (2026-12-26)

### New

- The dock has a setting: the taskbar follows it immediately, with no restart.

### Fixes

- The assistant retries a failed call, writes the error in plain Arabic instead of the provider name and code, and offers a "Try again" button.
- A call stops at 60 seconds instead of hanging.

## 0.17.6 (2026-12-25)

### New

- **A floating dock above the taskbar (first phase)**: two rows of icons over the bar. It runs with `--dock` on the command line, not from a setting.
- The dock's settings rows on the tabs and windows page: the custom taskbar, and hiding the taskbar while it runs.
- **The taskbar goes out of the way** while the dock runs, and comes back when it stops.
- A program's name in the dock comes from its own path, whichever separator it is written with.
- The dock's screenshots are part of CI now, comparing pixels to prove the dock does not cover the taskbar.

### Fixes

- The appbar struct is zeroed, and the taskbar window is found the way windows-rs returns it.
- The appbar message is a value, not a statement.

## 0.17.5 (2026-12-25)

### New

- The disk check asks Windows for the rights **itself** instead of telling the user to go get them.

### Fixes

- The assistant's headings are lines, not one block.
- The assistant page's buttons no longer borrow their own page.
- The multi-selection is counted and shown.
- The panel asks for consent itself, and remembers the answer.
- When the model-list call fails, the list falls back to the official names.
- The safety gate: a refusal is an answer, `t!` is imported, and the listing comes from its own pane.

## 0.17.4 (2026-12-25)

### Fixes

- The consent buttons on the assistant page stay in reach, and answering no longer re-enters the page.

## 0.17.3 (2026-12-25)

### Fixes

- The assistant's key takes any one string, not a shape we guessed.

## 0.17.2 (2026-12-25)

### Fixes

- The test-connection button now says the result on the page itself (whether it worked, and why not) instead of staying silent.
- **The assistant's key is saved for real**: Windows Credential Manager, sealed with DPAPI for this user, with a Save button and a confirmation. Before this it only lived in memory.
- **Deleting the key really deletes it** from Windows Credential Manager, clears the box, and says what happened.
- The assistant is a **side panel inside the tab**, on the same edge the preview pane takes, and the list stays where it was. A second press on the lightning button puts it away.

## 0.17.1 (2026-12-25)

### New

- Smart Assist: a chat inside Atheer that reads the folder you are in, answers, and proposes steps you see and tick before anything runs.
- The assistant's key lives in the Windows vault and does not leave it: not into a log, a settings file or an error message.
- A safety gate before anything leaves the machine: the ignore list, the `..` refusal, the scope check and the `C:\Windows` refusal all run in Rust first.
- Four permission modes: Chat Only, Read-Only, Safe Actions (the default) and Quick Apply.
- A failed operation explains itself: the assistant says why, and what to do next.
- A pattern for the selection, and one rename out of it.

## 0.17.0 (2026-12-25)

### New

- Empty folders: Atheer finds the folders below one that hold nothing, and the ones that will be empty once what is inside them goes, with a preview before anything is deleted.
- Dead shortcuts and unfinished downloads: one scan in a folder lists both, so what was left behind can be cleared.
- A folder's structure on request: how many folders and files sit below it, counted when asked.
- A drive's own health, on its Properties page: the reading the drive itself gives (SMART for a SATA disk, the health log for an NVMe one), with a Check button.
- Folder size limits: set the most bytes a folder may hold, and Properties says when it is over.
- Smart folders: a saved search kept in the settings, shown in the sidebar as its own section.
- The quarantine bin: a delete for good goes to a bin on the drive first, and the bin empties itself after the days the setting keeps.
- Split and join: cut a file into parts, and put the parts back with a check.
- The preview turns a picture and saves the turned copy, reads a text file in the encoding you pick, wraps on demand, and draws a sound file's waveform.
- A drive's name is the one File Explorer shows, the places are read again when the language changes, and the taskbar name follows the UI's language.


## 0.16.9 (2026-12-25)

### New

- Twelve icon colours, plus an automatic one that follows Windows' dark mode.
- The mark inside Atheer follows Atheer's own theme; the window and taskbar icon follows Windows.

## 0.16.8 (2026-12-25)

### Fixed
- The two buttons on About are the same quiet pair: the same size, the same thin frame, neither one pulling the eye.
- The About card breathes: room between the name, the description, the version and the buttons.
- The release notes are written for every version again: the page had been showing 0.16.2's notes under a newer version's title.

## 0.16.7 (2026-12-25)

### New
- The preview pane folds away to the window's edge with one button on it, and the strip left at the edge brings it back.
- A back arrow in a settings page's title returns to the page you came from.

### Fixed
- The link in About's footer reads like the copyright lines beside it, and the block sits in from the card's edge.
- "Check for updates" on About runs the check.
- The GitHub button on About shows the GitHub mark.

## 0.16.6 (2026-12-25)

### New
- The app ships with IBM Plex Sans Arabic and uses it for the interface.

### Fixed
- The second copyright line, for the changes, shows under the original project's.
- A change of Windows settings no longer puts the system font back under the Arabic interface.
- The two buttons on About take the row in equal halves.
- Two unused images that carried another product's mark are gone.
- The notices on About are back in the licence's own words.

## 0.16.5 (2026-12-24)

### New
- A new About and updates page: one card for the program, and rows for the source code and the licences.

### Fixed
- The About rows show their text, and the star button's label fits.
- The footer sits under the page's rows.

## 0.16.2 (2026-12-24)

### New
- A new icon for the app.
- A new About and updates page: one card for the program, and clear rows for the source code and the licenses.
- A second copyright line, for the changes, under the original project's.

### Fixed
- The automatic update.
