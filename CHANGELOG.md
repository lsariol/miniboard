# Changelog

## v0.1.0 (2026-12-05)

The first version: a Windows program and new firmware for a 3x3 macro pad.

### Added

- Each button can press a key combination, open a program, file or web address, toggle a text note, or start a light show, with a different action when it's held.
- The top-left button switches between layers, each with its own colour and actions, and a held press turns the pad into a number pad. Its digits are the keyboard's top-row number keys, so holding Shift or Ctrl on the keyboard makes combinations such as Shift+1.
- An on-screen box shows the layer and what each button does whenever the layer changes.
- A settings window edits layers, buttons and lighting; saved changes apply straight away.
- The board draws its own light shows: rainbow, raindrops, comet, fire, aurora, fireworks, tree and candy cane.
- Light shows can be built from up to three stacked effects, previewed on screen, tried on the board, stored in its memory and shared as `.mbshow` files.
- Lighting can be off, the layer's colour, one colour or a light show, for the whole board or per layer.
- The settings window's Firmware page puts MiniBoard's firmware on a stock board, and updates it when the program needs a newer version.
- An installer, MiniBoard-win-Setup.exe, installs MiniBoard for the current user without administrator rights and starts it with Windows; the tray menu's Start with Windows turns that off.
- Installed copies update themselves from GitHub Releases, waiting until no button has been pressed for 10 minutes and the settings window is closed.
