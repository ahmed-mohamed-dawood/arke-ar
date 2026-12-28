# What Atheer won't do

Some requests come up again and again, and the answer to them is settled. Here is what Atheer won't do,
why, and what to use instead, so you don't have to open an issue and wait for the same reply. Issues
that ask for these are closed with a link to the [short list](../README.md#what-atheer-wont-do).

## Plugins or extensions that run inside Atheer

Atheer replaces a program you open hundreds of times a day. When code inside it misbehaves, freezes or
crashes, it's Atheer that feels broken, and you can't tell whose code it was. A plugin API would also
have to stay compatible for years, and with one maintainer it would hold back every change to Atheer's
own code. That's why even the context-menu extensions Windows itself loads run in a separate process,
never in Atheer. A sandbox doesn't change this: a plugin's commands, panels and settings still live in
Atheer's menus, sidebar and file operations.

**Instead:** other programs work with Atheer from the outside, through the [integration
API](integration.md) (read what Atheer shows, search the whole computer, open a folder, run a command),
the way launchers and scripts work with Everything. Planned additions: notifications when the folder
or selection changes, and custom commands that run a program of your choice on the selected files from
the context menu or toolbar. Around 1.0 there will also be a place that collects community tools built
on it.

## Putting code into other programs

Atheer doesn't inject code into other processes and doesn't override Windows' own components. So it
won't replace the Open and Save dialogs of other apps: those dialogs run inside each app, and Windows
has no supported way to swap them for another program. Every tool that does it registers its own DLL
in place of the system one, and security software treats that as hijacking.

If that ever changes for the dialogs, it will be an option that is off until you turn it on.
[Where it stands](https://github.com/ahmed-mohamed-dawood/atheer/discussions/1288) has the details and what you can
do today.

## Running as administrator on its own

Atheer doesn't elevate itself: it runs with normal rights, and even when something starts it as
administrator it starts again with normal rights. A program running as administrator, and every shell
extension it loads, can change anything on your PC, and a file manager is open all day. When an
operation needs administrator rights (pasting into Program Files, say), Atheer asks Windows (UAC) for
that operation only, and it runs outside Atheer.

## Special support for a single program

Atheer has no code written for one particular app, launcher or sync client. Every tool gets the same
integration API and the same Windows mechanisms, so one tool's update can't break Atheer and every tool
is treated the same.

## Windows' own context menu

There won't be an option to show Windows' native menu instead of Atheer's. Windows shows its menu only
once every program's extension has answered, which takes a moment with many of them installed and
longer with a slow one. Atheer's menu opens at once, and the extensions are read in a separate process,
so one that hangs or crashes doesn't take Atheer with it. The native menu would also look and work
unlike the rest of Atheer, and a tool that rearranges the menu inside File Explorer only, as Nilesoft
Shell does by default, wouldn't change it in Atheer either.

**Instead:** the items other programs add to Windows' menu are in Atheer's too, under "More options".

- To have them all in the first level, turn on "Show More options in the menu itself" in Settings ›
  Context menu, or hold Shift as you right-click.
- To have only a few there, use the pin next to them in "More options".
- Atheer's own items can be dragged into another order or turned off, also in Settings › Context menu.

Planned: putting every item where you want it, Cut, Copy, Rename and Delete and other programs' items
included. Submenus of your own are being considered together with custom commands
([#218](https://github.com/ahmed-mohamed-dawood/atheer/issues/218)). If something still doesn't fit after that, an
issue that names the item and where it should go helps most.

## Network access you didn't ask for

Atheer connects only to the places you add (network shares, SFTP, WebDAV, FTP) and to GitHub to check for
updates, which you can turn off (see [network access](system-changes.md#network-access)). Downloads
are checked against their signature. There's no telemetry, and anything that would send data to a
third-party service is off until you turn it on.

## A web browser

No embedded browser: no web pages in the address bar, and no HTML previews that run the page. A
browser engine would add a lot of size, memory and attack surface to every Atheer window.

## A setting for every preference

Settings are added when people's habits clearly split and there's no other way, not to turn every
detail into an option. How I weigh interface and design suggestions is in
[About UI and design suggestions](https://github.com/ahmed-mohamed-dawood/atheer/discussions/620).

## Anything that makes Atheer slower

Speed is the reason Atheer exists. A feature that costs time on every folder, every right-click or every
startup doesn't go in, even behind a setting. Work that can wait runs in the background.

## Pull requests (for now)

Atheer doesn't take pull requests yet (see [CONTRIBUTING](../CONTRIBUTING.md)); I plan to open them
around 1.0. Until then, an issue that describes the problem, or where in the code you found its cause,
helps more.
