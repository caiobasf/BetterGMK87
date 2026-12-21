# BetterGMK87

An independent, open-source Windows app for the **Zuoya GMK87** keyboard: RGB lighting, key remapping,
macros and a 240×135 TFT screen that does a lot more than show two GIFs. It is one portable `.exe`
(written in Rust) that replaces the manufacturer's software.

This repository holds two separate things. Please read [Software vs. firmware](#software-vs-firmware)
before flashing anything.

- **The software** (`crates/`): the desktop app and a command-line tool. Safe to try, works with the
  stock firmware, and has a built-in keyboard simulator.
- **The modified firmware** (`firmware/`): optional and experimental. It adds features the stock
  firmware cannot offer, and flashing it can brick the keyboard.

> This project is for academic and educational purposes. It is not affiliated with, endorsed by or
> sponsored by Zuoya, BOYI or Anthropic. See [Disclaimer](#disclaimer).

## Contents

- [Features](#features)
- [Software vs. firmware](#software-vs-firmware)
- [Requirements](#requirements)
- [Getting started](#getting-started)
- [Using the app](#using-the-app)
- [Command-line tool](#command-line-tool)
- [Claude Code integration](#claude-code-integration)
- [Modified firmware](#modified-firmware)
- [Safety notes](#safety-notes)
- [Project layout](#project-layout)
- [Development](#development)
- [Disclaimer](#disclaimer)

## Features

- **Screens without limits.** Use GIF, PNG, JPG or BMP files. Crop, zoom, rotate, trim GIFs and fit
  everything into the keyboard's 90 frames of image memory.
- **Instant switching.** The keyboard only knows two slots. The app moves them around the stored frames,
  so any screen shows up in about 0.1 s without re-uploading anything.
- **Lighting.** Effects stack as layers (each with its own visibility, opacity, brightness and speed;
  the top layer wins). Live animated previews of the effects, a gradient wave with colors of your
  choice, a sound effect that follows your computer's audio output, per-key colors and the side LED.
- **Keys and macros.** Remap any key and the knob, with and without Fn, on a keyboard drawn like the real
  one. Write the 16 text macros and save profiles.
- **Clocks.** Restyle the keyboard's clock with new palettes and digit styles, and sync its time with the PC.
- **Hotkeys and tray.** Global shortcuts for next screen, previous screen or a specific one. The app
  lives in the system tray.
- **Claude Code integration.** Hooks that show on the screen when Claude Code is working, waiting for you
  or idle, and a usage screen with context and rate-limit bars. A Spotify hook shows the song playing.
- **Extras.** A key tester, a typing test with WPM and records, GMblocK (a falling-blocks minigame
  played on the keyboard and shown on its screen), light and dark themes, and an interface in English,
  Portuguese and Chinese.
- **No keyboard needed to try it.** `--sim` runs everything against a simulated keyboard.

Some features need the project firmware (for example the minigame, the Spotify screen, the per-key
sound effect and wireless screen switching). The app tells you when one is not available.

## Software vs. firmware

|  | Software (`crates/`) | Modified firmware (`firmware/`) |
| --- | --- | --- |
| What it is | Desktop app `gmk87-claude.exe` and CLI `gmk87.exe` | Patches and tools to build an image from the official firmware |
| Runs on | Your Windows PC | The keyboard's own chip |
| Needs the other one? | No, it works with the stock firmware | Works with or without the app |
| Risk | Low (see [Safety notes](#safety-notes)) | **High: a bad flash can brick the keyboard** |
| Status | Beta | Experimental |
| Language | Rust | Rust patches plus a Python build script |

The app talks to the keyboard through the same USB HID commands the official app uses. The firmware
is a separate, optional project that changes what the keyboard itself can do.

The project does not include the manufacturer's firmware. The firmware builder takes an official image
that **you** provide and applies the project patches to it.

## Requirements

- Windows 10 or 11, 64-bit.
- A Zuoya GMK87 connected with the **USB cable**. With the stock firmware, only the cable works. With
  the project firmware, screen switching also works over the 2.4 GHz receiver.
- Close the official software first: both would talk to the same HID interface.
- To build from source: Rust (stable) and the Visual Studio Build Tools (C++ and a Windows SDK, which
  provides `rc.exe` for the icon and file metadata).

## Getting started

Download a build from the releases page when one is available, or build it yourself:

```
git clone <this repository>
cd BetterGMK87
cargo build --release
```

Try it without a keyboard first:

```
target\release\gmk87-claude.exe --sim
```

The C runtime is linked statically, so the `.exe` runs without installing anything else.

Plug the keyboard in by cable, close the official software and start the app without `--sim`.

## Using the app

The window has these pages:

- **Lighting.** Pick effects, stack layers, edit colors and gradients.
- **Remapping.** Remap keys and the knob, with and without Fn.
- **Macros.** Write the 16 text macros.
- **Profiles.** Save and switch complete keyboard setups.
- **Screen.** Screens, clocks and shortcuts. Add your images, arrange them and press *Send*.
- **Hooks.** A small store of integrations. Today: Claude Code and Spotify.
- **Extras.** Key tester, typing test and the GMblocK minigame.
- **Updates.** The firmware on the keyboard and the project firmware wizard.
- **Report a problem.** Collects the information to attach to a bug report.
- **Settings.** Language and theme.

Important: **sending images erases every image stored on the keyboard**, and the keyboard cannot read
them back. Keep your source files. Changing which screen is shown does not upload anything and is safe.

Settings, the image library and logs live in `%APPDATA%\gmk87-claude\`. Everything else the app does
is read, modify, then write: bytes it does not know about are kept as they were.

## Command-line tool

`gmk87.exe` is a small tool for testing and scripting. Add `--sim` to any command to use the simulator.

```
gmk87 list                      list the manufacturer's HID interfaces (opens none)
gmk87 info                      read and show the keyboard state (read-only)
gmk87 time                      set the keyboard clock from the PC
gmk87 show 0|1|2                0 = clock, 1 = slot 0, 2 = slot 1
gmk87 backup FOLDER             save config, keys and macros to a new folder (read-only)
gmk87 upload --slot0 a.gif --slot1 b.png    send images (erases what is stored)
gmk87 upload --preview FOLDER ...           save the converted frames without sending
```

The app binary also has a few commands used by the integrations: `event`, `hooks` and `statusline`.

## Claude Code integration

On the **Hooks** page, one click installs hooks into your `~/.claude/settings.json`. Only the
entries the app owns are touched, and a backup is made first. The hooks call
`gmk87-claude event working|waiting|idle`, which sends the state to the running app over a local named
pipe. A separate switch installs the status line that feeds the usage screen, chaining any status line
you already have.

Nothing is installed without you pressing the button, and you can remove it the same way.

## Modified firmware

The firmware lives in `firmware/` and is optional and experimental.

What it adds over the stock firmware:

- screen switching and image upload over the 2.4 GHz receiver;
- battery level and settings saved on the keyboard;
- live video to the screen over the cable (used by the minigame and the Spotify screen);
- per-key light frames (used by the sound effect and layered lighting);
- updates with automatic rollback, so a bad image restores the previous firmware.

How it is organized:

- `firmware/patches/`: the patches and `build_image.py`, which builds an image from the official one.
- `firmware/tools/`: the flasher, a CPU simulator that runs the patched image before it touches
  hardware, and analysis helpers.
- `firmware/VERSIONS.txt`: the version list with CRC32 and SHA-256.

Ground rules:

- Always check the CRC32 and SHA-256 of any image before using it.
- Run an image in the simulator first.
- Keep the factory firmware backup. Never flash without being sure you can go back.
- Nothing in this repository flashes anything on its own; every flash is a deliberate action by you.

The header of `firmware/patches/build_image.py` explains how to build an image, and `firmware/VERSIONS.txt` lists every version with its CRC32 and SHA-256.

## Safety notes

- The app only sends command sequences that were captured from the official software, and its tests
  compare the packets byte by byte with real captures.
- It never writes unknown values blindly: every configuration write is read, modify, write.
- Writing is refused on firmware revisions the project has not verified.
- Uploading images is destructive (see above). Flashing firmware is riskier still.
- Use at your own risk. See the license and the disclaimer.

## Project layout

```
crates/gmk87-proto   keyboard protocol library, no GUI (everything goes through a Transport trait,
                     with a simulated keyboard and a capture replayer for tests)
crates/gmk87-cli     the gmk87 command-line tool
crates/gmk87-app     the desktop app (egui): a single worker thread talks to the keyboard
firmware/            the modified firmware: patches, flasher, simulator, version list
assets/              icons and test images
site/                the project web page (GitHub Pages)
```

## Development

```
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo run -p gmk87-cli -- --sim info
cargo run -p gmk87-app -- --sim
```

Tests in `crates/gmk87-proto/tests/` compare the generated packets with real captures in
`tests/fixtures/`. They must keep passing, and the fixtures are not edited to make a test pass.

Contribution guidelines, the versioning scheme and the license will be added to the repository before
its first release.

## Disclaimer

BetterGMK87 is an independent project made **for academic and educational purposes**. It is not
affiliated with, authorized by, endorsed by or in any way officially connected to Zuoya, BOYI (the
keyboard's manufacturer) or Anthropic, or to any of their subsidiaries and affiliates.

GMK87 and Zuoya are names and marks of their owners. Claude, Claude Code and Anthropic are trademarks
of Anthropic, PBC. Spotify is a trademark of Spotify AB, and Windows of Microsoft. Product and company
names are used only to say what this software works with, and they remain the property of their
respective owners.

The software is provided "as is", without warranty of any kind. Using it, and especially flashing
modified firmware, is at your own risk: the authors are not responsible for damage to your keyboard,
your data or anything else.
