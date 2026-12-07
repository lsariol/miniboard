# Changelog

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
