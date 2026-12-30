# Changelog

## v1.0.0 (unreleased)

The first full release. The board needs its firmware updated once: open Settings, Firmware, and click the button there.

### Added

- Buttons can type text.
- "Open a program" can pass arguments to the program.
- A button can keep its keys down for as long as it's held, for push-to-talk and games.
- A brightness setting for everything the board shows.
- The board's lights go out while the PC sleeps or is locked. The Lighting page can keep them on while it's locked.
- The layer box can appear in any corner, on the main screen, the screen the mouse is on or a chosen one, or be turned off.
- A General page in the settings window holds the timing and layer box settings, and opens the settings file and the log.
- All settings can be exported to one file, and imported from it.
- Uninstalling can also delete MiniBoard's settings and log.
- The licenses of the software MiniBoard includes are installed with it.
- Many more keys work in combinations: punctuation, Caps Lock, Scroll Lock, Menu, Stop and the number pad's operators.

### Changed

- A new installer: one window, with the folder, Start menu, desktop shortcut and start at sign-in under Options. It installs for the current user only.
- The log is in `%LocalAppData%\MiniBoard`. The settings stay in `%AppData%\MiniBoard`.
- New installs start with three general layers: media keys, editing shortcuts and light shows.
- Starting MiniBoard while it's already running opens the settings window.
- The Firmware page no longer opens by itself. A message says when the board needs new firmware, and the tray menu then offers it.
- The tray menu is shorter: the settings file and the log are opened from the General page.
- The board is found within a second of being plugged in, and looked for less often while it's missing.
- Buttons that switch layer keep the layer's colour when pressed, instead of flashing white.
- The settings window opens faster and uses about half the memory, with only DirectX 12.
- USB retries are logged as one total a day.

### Fixed

- MiniBoard starts on PCs that don't have Microsoft's Visual C++ runtime.
- A text note's button only ever closes the window or Notepad tab MiniBoard opened the note in, never another window with a similar title.
- Pressing keys while recording a combination works for Ctrl+C, Ctrl+V, Ctrl+X, the Windows key and others the window kept to itself.
- Renaming a light show no longer breaks, or takes over, the buttons that use it and other shows.
- A slow program, or Windows asking for permission, no longer freezes the buttons.
- Programs start in their own folder, as they do from Explorer.
- The first press after the board connects is no longer missed.
- The comet light show's tail has the right colours along its whole length.
- The settings window's pages scroll when they're taller than the window.
- A settings file that can't be read is kept as `config-unreadable.toml` when new settings are saved over it.
- A hold time outside the allowed range is reported instead of silently changed.
- A damaged firmware file with unexpected characters gives an error instead of a crash.
- Only a real flashing-mode board is flashed, and never by two windows at once.
- An error stays on screen when the board connects, and news such as an available update no longer looks like one.
- The layer box highlights every button that leads to another layer, as the board does.
- When MiniBoard can't start, it says why.
- Settings in the tray menu opens when MiniBoard was started from a terminal or a script.
- The library that reads update information is a version without known vulnerabilities.

## v0.2.0 (2026-12-07)

A setup wizard that can install for all users, and updates that install only when asked.

### Added

- A setup wizard, MiniBoard-win-Setup.exe, installs MiniBoard for the current user without administrator rights, or for all users in Program Files. It asks where to install and whether to add MiniBoard to the Start menu and start it with Windows; the tray menu's Start with Windows changes that later.
- A portable zip runs MiniBoard from any folder without installing.
- "Check for updates" in the tray menu checks for a new version straight away.
- The tray menu shows whether MiniBoard is up to date, and offers "Install update" when a new version is out.
- The settings window shows a banner with "Install and restart" when a new version is out.

### Changed

- MiniBoard checks GitHub Releases for a new version at most once a day, starting 10 minutes after it starts, and remembers the result across restarts.
- New versions are downloaded and installed only when asked, from the tray menu or the settings window, instead of automatically.
- The on-screen notice of a new version waits until the keyboard and mouse have been still for a few minutes.
- `miniboard quit` waits until MiniBoard and its settings window have closed.

## v0.1.0 (2026-12-07)

The first version: a Windows program and new firmware for a 3x3 macro pad.

### Added

- Each button can press a key combination, open a program, file or web address, toggle a text note, or start a light show, with a different action when it's held.
- Layers, each with its own colour and actions. Any button can switch to the next or previous layer, go straight to a layer, or turn the pad into a number pad; out of the box the top-left button does it, tapped for the next layer and held for numbers.
- Number mode types the keyboard's top-row number keys, so holding Shift or Ctrl on the keyboard makes combinations such as Shift+1. Holding the button that started it goes back.
- An on-screen box shows the layer and what each button does whenever the layer changes.
- A settings window edits layers, buttons and lighting; saved changes apply straight away.
- The board draws its own light shows: rainbow, raindrops, comet, fire, aurora, fireworks, tree and candy cane.
- Light shows can be built from up to three stacked effects, previewed on screen, tried on the board, stored in its memory and shared as `.mbshow` files.
- Lighting can be off, the layer's colour, one colour or a light show, for the whole board or per layer.
- The settings window's Firmware page puts MiniBoard's firmware on a stock board, and updates it when the program needs a newer version.
- An installer, MiniBoard-win-Setup.exe, installs MiniBoard for the current user without administrator rights and starts it with Windows; the tray menu's Start with Windows turns that off.
- Installed copies update themselves from GitHub Releases, waiting until no button has been pressed for 10 minutes and the settings window is closed.
