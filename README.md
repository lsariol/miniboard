# MiniBoard

A Windows program and QMK firmware that turn a cheap 3x3 macro pad into nine
programmable buttons, with layers, lighting and light shows.

## Features

- Each button presses a key combination, opens a program, file or web address,
  toggles a text note, or starts a light show. Held buttons can do something
  else.
- The top-left button switches layers, each with its own colour and actions.
  Holding it turns the pad into a number pad.
- An on-screen box shows the layer and what each button does when the layer
  changes.
- A settings window edits everything; saved changes apply straight away.
- The board draws its own light shows. New ones are built from stacked effects,
  previewed on screen, stored on the board and shared as `.mbshow` files.
- The settings window flashes the firmware, so no other flashing tool is needed.

## Hardware

MiniBoard is made for a 3x3 macro pad with an ATmega32A and nine RGB LEDs,
sold with ps2avrGB firmware. It shows up in Windows with the USB ID
`20A0:422D`. Other boards need their own QMK keyboard definition in
`firmware/keyboards/`.

Flashing replaces the firmware the board came with, and that firmware can't be
put back. A flash that fails can always be tried again.

## Requirements

- Windows 10 or 11
- [Rust](https://rustup.rs/) (stable, with the MSVC toolchain)
- Visual Studio Build Tools with the "Desktop development with C++" workload,
  which includes the Windows SDK
- [Docker](https://www.docker.com/), only to rebuild the firmware

## Getting started

Build and install the program, in PowerShell from the repository's folder:

```powershell
.\install.ps1
```

It installs `miniboard.exe` to `%LOCALAPPDATA%\Programs\MiniBoard` and starts
it; its icon appears in the notification area. Run the script again after any
change: it stops the running copy first. To start MiniBoard when you sign in,
put a shortcut to it in your Startup folder (`shell:startup`).

To put the firmware on a new board:

1. Unplug the board, then plug it back in while holding the top-left button.
   It starts in flashing mode.
2. Right-click the MiniBoard icon, choose **Settings**, and open the
   **Firmware** page.
3. Click **Flash**. The board restarts as "MiniBoard" when it's done.

Later firmware updates need no button: the Firmware page restarts the board
into flashing mode by itself, and MiniBoard opens the page when the program
needs a newer firmware.

### Commands

| Command | What it does |
|---|---|
| `miniboard` | Starts in the background (the same as `miniboard run`) |
| `miniboard settings` | Opens the settings window |
| `miniboard settings firmware` | Opens the settings window on the Firmware page |
| `miniboard quit` | Stops the running copy |
| `miniboard bootloader` | Restarts the board into flashing mode |
| `miniboard help` | Lists the commands |

## Configuration

Settings are kept in `%AppData%\MiniBoard\config.toml`, and the log in
`%AppData%\MiniBoard\miniboard.log`. The settings window edits the file; it
can also be edited by hand, and saving it applies the changes right away. The
top of the file explains every setting. Saving from the settings window
rewrites the file, so comments added by hand are not kept.

A button's action looks like this:

```toml
br = { label = "Screenshot", keys = "F13", hold = { label = "Region", keys = "F16" } }
```

F13 to F24 are keys no keyboard has, so they make good hotkeys for other apps.

## Development

```powershell
cargo fmt --check
cargo clippy --all-targets
cargo test
```

`cargo test -- --ignored` also runs a test against a board that's plugged in:
it writes a light show to the board's last slot, reads it back and clears it.

### Firmware

The firmware is a QMK keymap in `firmware/keyboards/miniboard/keymaps/raw/`.
To rebuild it:

```powershell
.\firmware\build.ps1
```

The first run fetches QMK at a fixed commit into `firmware\qmk_firmware`. Every
run applies `firmware\qmk-raw-hid.patch`, which makes Raw HID messages one
8-byte USB packet, and builds in QMK's Docker image. A build takes several
minutes. The result, `firmware\build\miniboard_raw.hex`, is built into
`miniboard.exe` the next time the program is built.

The light show player, `lightshow.c`, is compiled into both the firmware and
the program, so previews on screen match the board frame for frame.

## License

MiniBoard is released under the MIT license; see [LICENSE](LICENSE). The
firmware is built with [QMK](https://github.com/qmk/qmk_firmware), which is
licensed under the GNU GPL version 2 or later, so the built firmware
(`firmware/build/miniboard_raw.hex`) and `firmware/qmk-raw-hid.patch`, a change
to QMK, are covered by that license.
