# What Mova changes on your system

Nothing unless you ask. This page lists what each choice changes and how it is undone.

## Files and shortcuts

- Settings live in `%APPDATA%\Mova`; the search index, the log and downloaded updates in
  `%LOCALAPPDATA%\Mova`, and so do the names and icons of the items other programs had in the last
  context menus, without names of files. Nothing is kept of those while "Remember folders you visit" is
  off.
- "Start when I sign in to Windows" is a shortcut in your Startup folder, and "Show Mova in the Start
  menu" one in your Start menu folder.
- Passwords for SFTP, WebDAV and FTP locations go to Windows Credential Manager, and only when you tick
  "Remember".

## The installer

The installer, if you use it, adds the uninstall entry Windows lists in Settings › Apps, for your
account, or for all users when you install it there. Only an all-users install asks for administrator
approval; it also writes the COM class described below.

## The search service

Settings › Search › Live updates installs a small Windows service, with administrator approval. It
reads only the file system's change journal and master file table, never file contents, and never
reports names inside other users' profile folders. Windows keeps it under
`HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Services\MovaIndex`. You can remove it from the same
place.

## Open folders in Mova

The optional "Open folders in Mova" setting makes Mova the folder handler for your Windows account.

**For your account**, under `HKEY_CURRENT_USER\Software\Classes`: the `open` and `explore` verbs of
`Folder`, so every folder the shell opens ("Show in folder" of browsers and editors included) starts
Mova instead of File Explorer, and its `opennewwindow` verb, so File Explorer's "Open in new window"
opens a new Mova window. For the places Win+E opens (Quick access, Home and This PC) that verb is
set to Windows' own value under their `CLSID`, so Win+E stays as it was. Whatever Mova can't show, such as Control Panel, is handed straight to
File Explorer. Only with "Win+E and the File Explorer icon open Mova too", the Win+E handler as well.

**For programs running as administrator**, such as Task Manager's "Open file location": they don't
read per-user registrations, so turning the setting on also asks once for administrator approval to
register Mova's folder-open COM class under `HKEY_LOCAL_MACHINE\Software\Classes` (`CLSID` and `AppID`
`{8F3B6C21-4E7A-4D2B-9C5E-A1D04F7E3340}`, with "run as the signed-in user", so Mova never runs as
administrator). Declined, only those programs keep using File Explorer.

**Undoing it.** Whatever was there before is saved to `%APPDATA%\Mova\folder-handler-backup.json` and
put back exactly when you turn the setting off or run `arke --restore-explorer`. Turning it off or
removing Mova asks to remove the COM class again.

**A copy you didn't install** (an exe run from where you downloaded or copied it, not the
installer's, winget's or Scoop's) puts the same values back each time it quits, without turning the
setting off: while it isn't running, folders open in File Explorer, so moving or deleting the exe
never leaves folders that don't open. The next time it starts, it registers again. An update that
restarts it keeps the registration. While Mova runs, renaming its exe or moving it to another folder
of the same drive is followed: the registration names the new place at once. Programs running as
administrator need the approval again for that place ("Fix" under the setting).

**A portable copy** (with a `data` folder or a `portable` file next to it) never registers anything,
and shows the setting off. When it starts and finds folders registered to an Mova exe that is gone,
or to itself (registered before it was made portable), it puts back what was there before, as
`arke --restore-explorer` does, and turns that copy's setting off; another program's values and
another copy of Mova that is still there are left alone.

Mova also keeps watching for new File Explorer windows for the cases the registration can't reach,
such as `explorer.exe /select,...`. It hides such a window, opens its folder in Mova and closes the
window, or shows it again if Mova can't open the folder; when a program running as administrator
asked for it, the window is hidden the moment it appears. Clicking the taskbar's File Explorer icon
can make Windows show one of its own windows that is otherwise always hidden, named
`MS_WebcheckMonitor`; Mova hides that one again. The log names each window Mova acts on and its
process. On PCs where Windows sends Win+E straight to File Explorer without
asking the registration (a change Windows has been rolling out since late 2026), Mova takes Win+E with
a keyboard hook while it runs in the background: it only reacts to E while a Windows key is held and
never records what you type. When File Explorer opens at Home or This PC anyway, the log gets one line
saying how long ago a key and a Windows key reached the hook, and whether Shift, Ctrl or Alt was held
with a Win+E; when the program in front ran as administrator (Windows passes none of its keys to
the hook then), also that program's file name. When a program running as administrator asks File
Explorer for a window, which Mova can't take from it, the log names that program. Where no hook runs, the line says instead what Mova
read to decide that Windows doesn't send Win+E straight to File Explorer. Each Win+E Mova takes gets
a line too: how long the hook took, and whether another program's keyboard hook kept the key or sent
it again. The same Windows change sends the taskbar's File Explorer icon straight to File Explorer,
which Mova does not work around: Settings › Integration says so under the setting, and the way to
have the icon open Mova is to unpin File Explorer from the taskbar and pin Mova instead.

## Folders you have no permission to open

A folder whose permissions refuse your account says so, with **Get access permanently…**, as File
Explorer's "Click Continue to permanently get access to this folder" does. After administrator
approval it adds your account to the folder's permissions with Full control, passed on to its
subfolders and files: the same change File Explorer makes. It stays after Mova is removed; take it
back in the folder's Properties › Security. Folders Windows keeps to itself (System Volume
Information, WindowsApps, what TrustedInstaller owns, and folders that are both hidden and system) get
no button.

**On Linux**, the setting makes Mova the app that opens folders (`inode/directory`) in your
`mimeapps.list` under `~/.config` (the desktop's own, such as `kde-mimeapps.list`, where it has
one), and lets Mova answer for the desktop's file manager on the session bus
(`org.freedesktop.FileManager1`), which browsers' "Show in folder" and the desktops' own tools call.
With no Mova running, the bus starts one for the call, through an activation file under
`~/.local/share/dbus-1/services`. Turning the setting off puts back what was there before. Nothing
outside your home folder changes.

GNOME's Home folder key (Super+E) opens whatever app opens folders, so it opens Mova with the
setting on. KDE Plasma's Meta+E is a shortcut of Dolphin itself and keeps opening it. To have it
open Mova: System Settings › Keyboard › Shortcuts, find Dolphin and remove Meta+E from it, then
Add New › Application, choose Mova, and give it Meta+E.

## Network access

Mova goes online only to check GitHub for a new version (about once an hour, can be turned off in
Settings › About and updates), to download one, and to reach the network shares, SFTP, WebDAV and
FTP locations you open yourself.

If GitHub is slow or blocked where you are, Settings › About and updates › Download route sends update
checks and downloads through a mirror (an `https://` address put in front of GitHub's) or an HTTP
proxy (`host:port`) you choose. Mova ships none of its own and uses one only if you type it in.
Whoever runs it sees your IP address and which Mova version you check for or download; nothing else
goes through it. When it fails, Mova asks GitHub directly and says so under the setting. Mova installs
only downloads signed with its own key, so a mirror or proxy can't slip in a changed or older version.

## Removing Mova

Settings › About and updates › **Remove Mova from this PC**. It turns off "Open folders in Mova" and
puts the previous folder handler back, removes the search service if you installed it (Windows asks
for administrator approval for that part), the shortcuts, saved SFTP, WebDAV and FTP passwords, the jump
list, `%LOCALAPPDATA%\Mova`, `%APPDATA%\Mova` (unless you tick "Keep my settings") and finally the exe
itself, then shows what it removed.

From a terminal or a script: `arke --uninstall`, with `--keep-settings`, `--quiet` (no dialogs, only
the administrator prompt) or `--dry-run` (only lists what it would remove). Installed with Scoop?
`arke --uninstall` leaves the exe to it; remove it with `scoop uninstall arke`.

Removing an installed Mova by hand instead? Turn "Open folders in Mova" off (or run
`arke --restore-explorer`) **before** deleting the exe, so folders keep opening in File Explorer:
Windows starts the exe from where it was registered and doesn't fall back to File Explorer when it is
gone. Already deleted it and folders don't open? Run `arke --restore-explorer` with any copy of Mova,
a portable one too.
