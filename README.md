# MiniBoard

A Windows program and QMK firmware that turn a cheap 3x3 macro pad into nine
programmable buttons, with layers, lighting and light shows.

<p align="center">
  <img src="images/miniboard.jpg" width="400"
       alt="The 3x3 macro pad running MiniBoard, its keys lit from blue in the top-left through green to orange in the bottom-right">
</p>

## Features

- Each button presses a key combination, types text, opens a program, file or
  web address, toggles a text note, or starts a light show. A button can do
  something else when held, or keep its keys down for push-to-talk and games.
- Layers, each with its own colour and actions. Any button can switch to the
  next or previous layer, go straight to one, or turn the pad into a number
  pad. Out of the box the top-left button does it: tap for the next layer,
  hold for numbers.
- An on-screen box shows the layer and what each button does when the layer
  changes. It can go in any corner of any screen, or stay off.
- A settings window edits everything; saved changes apply straight away. All
  settings can be exported to one file and imported on another PC.
- Brightness is adjustable, and the lights go out while the PC sleeps or is
  locked.
- The board draws its own light shows. New ones are built from stacked effects,
  previewed on screen, stored on the board and shared as `.mbshow` files.
- The settings window flashes the firmware, so no other flashing tool is needed.
- It checks for new versions once a day, and installs one only when you choose to.

## Hardware

MiniBoard is made for a 3x3 macro pad with an ATmega32A and nine RGB LEDs,
sold with ps2avrGB firmware. It shows up in Windows with the USB ID
`20A0:422D`. Other boards need their own QMK keyboard definition in
`firmware/keyboards/`.

It was sold on Amazon by hokistudio as the
[9 Keys 24 Macro Programmable Setting Keypad](https://www.amazon.com/dp/B082HDH49C),
an RGB-backlit mechanical keypad with USB-C and Outemu Red switches, marketed
for osu! and single-handed gaming. The same board turns up under other names
and brands, so check its USB ID as below.

Inside, it has an ATmega32A, a 12 MHz crystal, a USB-C port, and a small
8-pin chip that drives the LEDs:

<p align="center">
  <img src="images/miniboard-pcb.webp" width="360"
       alt="The back of the board's circuit board: an ATmega32A chip, a 12.000 MHz crystal, a USB-C port and an 8-pin LED driver chip">
</p>

To check a board, plug it in, open Device Manager, and find it under
**Keyboards** or **Human Interface Devices**. In its **Properties**, the
**Details** tab's **Hardware Ids** start with `USB\VID_20A0&PID_422D`. Boards
that look the same but show another ID use a different chip, and this firmware
won't run on them.

Flashing replaces the firmware the board came with, and that firmware can't be
put back. A flash that fails can always be tried again.

## Requirements

- Windows 10 or 11, 64-bit

## Getting started

Download `MiniBoard-win-Setup.exe` from the newest
[release](https://github.com/lsariol/miniboard/releases/latest), run it and
choose **Install**, then **Launch**. MiniBoard's icon appears in the
notification area.

It installs for your user account, in `%LOCALAPPDATA%\Programs\MiniBoard`, and
needs no administrator rights or other software. It adds MiniBoard to the Start
menu and starts it when you sign in; **Options** changes both, the folder, and
whether there's a desktop shortcut.

The release also has `MiniBoard-win-Portable.zip`, which runs from any folder
without installing and updates the same way.

The installer isn't code-signed yet, so Windows may say "Windows protected your
PC". Choose **More info**, then **Run anyway**.

To put the firmware on a new board:

1. Unplug the board, then plug it back in while holding the top-left button.
   It starts in flashing mode.
2. Right-click the MiniBoard icon, choose **Settings**, and open the
   **Firmware** page.
3. Click **Flash**. The board restarts as "MiniBoard" when it's done.

Later firmware updates need no button: the Firmware page restarts the board
into flashing mode by itself. When the program needs a newer firmware,
MiniBoard says so on screen, and **Update the board's firmware** appears in the
icon's menu.

### Using it

Right-click the MiniBoard icon and choose **Settings** to change what the
buttons do; starting MiniBoard again while it's running opens the settings too.
Clicking the icon shows what each button does on the current layer.

Windows doesn't let an ordinary program press keys in one that runs as
administrator, so the buttons do nothing in those windows.

### Updates

MiniBoard asks GitHub for a new release at most once a day, starting 10 minutes
after it starts; restarting doesn't make it check again sooner. **Check for
updates** in the tray icon's menu checks straight away. The menu also shows
**Up to date**, or **Install update** with the new version's number. When a new
version is found, MiniBoard says so on screen once, after the keyboard and
mouse have been still for a few minutes, and the settings window shows a
banner.

Nothing is downloaded or installed until you choose **Install update** in the
tray menu, or **Install and restart** in the banner. MiniBoard and its settings
window close, the update downloads and installs, and MiniBoard starts again on
the new version. When it last checked is kept in
`%LocalAppData%\MiniBoard\updates.toml`. `miniboard help` shows the version too.

### Start with Windows and uninstalling

**Start with Windows** in the tray icon's menu turns starting at sign-in on or
off, whatever was chosen when installing. Running the installer again repairs
or updates MiniBoard in the same folder.

To uninstall MiniBoard, open Windows' **Settings**, **Apps**, **Installed
apps**. Your settings are kept unless you tick **Delete all files and data**.

### Commands

| Command | What it does |
|---|---|
| `miniboard` | Starts in the background (the same as `miniboard run`) |
| `miniboard settings` | Opens the settings window |
| `miniboard settings firmware` | Opens the settings window on the Firmware page |
| `miniboard quit` | Stops MiniBoard and closes its settings window |
| `miniboard bootloader` | Restarts the board into flashing mode |
| `miniboard help` | Lists the commands |

## Configuration

Settings are kept in `%AppData%\MiniBoard\config.toml`, and the log in
`%LocalAppData%\MiniBoard\miniboard.log`. The settings window edits the file; it
can also be edited by hand, and saving it applies the changes right away. The
top of the file explains every setting. Saving from the settings window
rewrites the file, so comments added by hand are not kept.

The **General** page exports all settings, light shows included, to one
`.mbsettings` file, and imports them again.

A button's action looks like this:

```toml
br = { label = "Screenshot", keys = "F13", hold = { label = "Region", keys = "F16" } }
```

F13 to F24 are keys no keyboard has, so they make good hotkeys for other apps.

The other actions:

```toml
tm = { label = "Talk", keys = "F14", keep_down = true }
tr = { label = "Email", text = "me@example.com" }
ml = { label = "Report", run = 'C:\Tools\report.exe', args = "--today" }
mm = { label = "Quick note", note = '%USERPROFILE%\notes.txt' }
mr = { label = "Rainbow", effect = "rainbow" }
```

- `keep_down` holds the keys until the button is let go. It needs a button
  without a hold action.
- `text` is typed wherever the cursor is. The settings file isn't encrypted, so
  don't put passwords in it.
- `note` opens a text file, and saves and closes it when pressed again. Only the
  window or Notepad tab MiniBoard opened the note in is ever closed.

Switching layers and number mode are actions too, so they can go on any button:

```toml
tl = { label = "Next layer", layer = "next", hold = { label = "123", numbers = true } }
bm = { label = "Games", layer = "Games" }
```

`layer` takes `"next"`, `"previous"` or a layer's name. In number mode the
buttons type 1 to 9, and holding the button that started it goes back. With
more than one layer, every layer needs a button that switches layer, so you
can't get stuck on one.

## Development

Building MiniBoard needs:

- [Rust](https://rustup.rs/), with the MSVC toolchain; `rust-toolchain.toml`
  picks the version
- Visual Studio Build Tools with the "Desktop development with C++" workload,
  which includes the Windows SDK
- [Docker](https://www.docker.com/), only to rebuild the firmware

To build and install it from source, in PowerShell from the repository's
folder:

```powershell
.\install.ps1
```

It puts `miniboard.exe` in `.dev\install` and starts it, stopping a running
copy first. A copy built this way doesn't update itself or start with Windows
unless **Start with Windows** is turned on in its menu.

The checks:

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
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

### Releases

`.\package.ps1` builds the installer, the portable zip and the update files into
`.dev\releases`. It needs vpk, [Velopack](https://velopack.io/)'s packaging
tool: install the .NET 8 SDK, then run
`dotnet tool install -g vpk --version 1.3.39-g8d2844f`.

It downloads two more tools into `.dev\tools`, at fixed versions and checked
against their hashes: [Inlay](https://github.com/lsariol/inlay), which makes the
installer from `inlay.toml`, and
[cargo-about](https://github.com/EmbarkStudios/cargo-about), which collects the
licenses of the packages MiniBoard is built with.

`installer\try-installer.ps1` installs, starts and uninstalls a packaged
MiniBoard, and checks that nothing stays behind. It deletes MiniBoard's
settings, so it refuses to run on a PC that has MiniBoard; the release workflow
runs it on GitHub's machine.

To publish a version, set it in `Cargo.toml`, add its section to
`CHANGELOG.md`, commit, then tag and push the tag:

```powershell
git tag v1.0.0
git push origin v1.0.0
```

The release workflow checks that the tag matches `Cargo.toml`, runs the checks,
builds on GitHub's Windows machines, tries the installer and publishes the
GitHub Release, with the CHANGELOG section as its notes. Installed copies find it within a day, or
straight away with **Check for updates**. A tag such as `v1.1.0-rc.1` makes a
pre-release, which installed copies ignore.

To try an update before publishing it, point an installed copy at a folder of
packages with `MINIBOARD_UPDATES_FROM`; it then looks for updates there instead
of on GitHub. In PowerShell, from the repository's folder:

```powershell
# Package and install the older version (quit a running copy first).
.\package.ps1 -Version 1.0.0 -Out C:\Temp\updates
C:\Temp\updates\MiniBoard-win-Setup.exe
# Package the newer one into the same folder.
.\package.ps1 -Version 1.0.1 -Out C:\Temp\updates
# Start the installed copy with the setting; quit it from the tray first.
$env:MINIBOARD_UPDATES_FROM = "C:\Temp\updates"
& "$env:LOCALAPPDATA\Programs\MiniBoard\MiniBoard.exe"
```

Choose **Check for updates** in its tray menu, and the menu then offers
**Install update 1.0.1**.

## License

MiniBoard is released under the MIT license; see [LICENSE](LICENSE). The
firmware is built with [QMK](https://github.com/qmk/qmk_firmware), which is
licensed under the GNU GPL version 2 or later, so the built firmware
(`firmware/build/miniboard_raw.hex`) and `firmware/qmk-raw-hid.patch`, a change
to QMK, are covered by that license; see [firmware/LICENSE](firmware/LICENSE).
The licenses of the other software MiniBoard includes are installed next to it,
in `third-party-licenses.html` and `installer-licenses.txt`.
