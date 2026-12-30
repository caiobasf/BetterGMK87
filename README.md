<h1 align="center">BetterGMK87</h1>

<p align="center">
  <img alt="BetterGMK87: you choose how you personalize it. A black and a white GMK87 over a rainbow stripe." src="assets/banner.webp" width="830">
</p>

<p align="center">
  <b>The lights, keys and screen of your Zuoya GMK87, your way.</b><br>
  A free, open-source Windows app that takes the place of the manufacturer's software.
</p>

<p align="center">
  <a href="https://github.com/caiobasf/BetterGMK87/releases/latest/download/BetterGMK87-setup.exe"><img alt="Download the installer for Windows" src="assets/download.svg" width="340"></a>
</p>

<p align="center">
  <a href="https://caiobasf.github.io/BetterGMK87/"><b>Website</b></a> ·
  <a href="https://github.com/caiobasf/BetterGMK87/releases/latest/download/BetterGMK87.exe">Portable version</a> ·
  <a href="https://github.com/caiobasf/BetterGMK87/releases">All versions</a> ·
  <a href="https://github.com/caiobasf/BetterGMK87/issues/new/choose">Report a problem</a>
</p>

<p align="center">
  <a href="https://github.com/caiobasf/BetterGMK87/releases/latest"><img alt="latest version" src="https://img.shields.io/github/v/release/caiobasf/BetterGMK87?label=version&color=009ddc"></a>
  <a href="https://github.com/caiobasf/BetterGMK87/releases"><img alt="downloads" src="https://img.shields.io/github/downloads/caiobasf/BetterGMK87/total?label=downloads&color=62bb47"></a>
  <a href="https://github.com/caiobasf/BetterGMK87/actions/workflows/ci.yml"><img alt="tests" src="https://img.shields.io/github/actions/workflow/status/caiobasf/BetterGMK87/ci.yml?branch=main&label=tests"></a>
  <a href="https://caiobasf.github.io/BetterGMK87/"><img alt="website" src="https://img.shields.io/website?url=https%3A%2F%2Fcaiobasf.github.io%2FBetterGMK87%2F&label=website"></a>
  <a href="https://github.com/caiobasf/BetterGMK87/commits/main"><img alt="last commit" src="https://img.shields.io/github/last-commit/caiobasf/BetterGMK87?label=last%20commit&color=963d97"></a>
</p>

<p align="center">
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable-f6821f?logo=rust">
  <img alt="languages" src="https://img.shields.io/badge/languages-EN%20%7C%20PT%20%7C%20中文-e03a3e">
  <a href="LICENSE"><img alt="license MIT" src="https://img.shields.io/badge/license-MIT-62bb47"></a>
  <a href="CONTRIBUTING.md"><img alt="contributions welcome" src="https://img.shields.io/badge/contributions-welcome-fdb827"></a>
</p>

## In short

- **Lights:** effects in layers, gradients with your colors, key by key, or following the computer's sound.
- **Keys:** remap any key and the knob, 16 text macros, and profiles.
- **Screen:** as many GIFs and photos as fit in 90 frames, clocks, the song playing on Spotify and the
  status of Claude Code. Switching takes about 0.1 s.
- **Safe to try:** it works with the stock firmware, and has a simulated keyboard (`--sim`). Some
  features need the optional [modified firmware](#modified-firmware).

See it working on the [website](https://caiobasf.github.io/BetterGMK87/).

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
- [Updates and versions](#updates-and-versions)
- [Crash reports and privacy](#crash-reports-and-privacy)
- [Resource usage](#resource-usage)
- [Command-line tool](#command-line-tool)
- [Claude Code integration](#claude-code-integration)
- [Modified firmware](#modified-firmware)
- [Safety notes](#safety-notes)
- [Project layout](#project-layout)
- [Development](#development)
- [Contributing](#contributing)
- [License](#license)
- [Disclaimer](#disclaimer)

## Features

- **Screens without limits.** Use GIF, PNG, JPG or BMP files. The editor opens
  when you add one: position, zoom, borders, brightness, contrast, saturation, rotation and GIF section.
  The app fits everything into the keyboard's 90 frames of image memory.
- **Instant switching.** The keyboard only knows two slots. The app moves them around the stored frames,
  so any screen shows up in about 0.1 s without re-uploading anything.
- **Lighting.** Effects stack as layers (each with its own visibility, opacity, brightness and speed;
  the top layer wins). Live animated previews of the effects, a gradient wave with colors of your
  choice, a sound effect that follows your computer's audio output (continuous bars, frequency equalizer,
  volume bar, pulse or circle, with adjustable sensitivity), per-key colors and the side LED.
- **Keys and macros.** Remap any key and the knob, with and without Fn, on a keyboard drawn like the real
  one. Keep up to 16 text macros and save profiles, each with its own icon.
- **Clocks.** Eight designs written to the keyboard (they work without the cable and with the app closed;
  project firmware v7 or newer) and five live ones with seconds, processor and memory (over the cable,
  with the app open). Choose what they show: battery, date, connection, locks. The time syncs with the PC.
- **Rest.** One switch and one brightness for all the lights, which can also go off after some minutes
  without anyone using the computer.
- **Hotkeys and tray.** Global shortcuts for next screen, previous screen or a specific one, set in
  **Settings > General**. The app
  lives in the system tray.
- **Update notice.** Once a day the app asks GitHub for the latest release and, if yours is older,
  shows an optional notice in **Settings > General**. See [Updates and versions](#updates-and-versions).
- **Claude Code integration.** Hooks that show on the screen when Claude Code is working, waiting for you
  or idle, with twelve animated characters of Clawd to choose from, and a usage screen with context and rate-limit bars. A Spotify hook shows the song playing.
- **Extras.** A key tester that lists every key you pressed, a typing test with WPM and records, GMblocK
  (a falling-blocks minigame played on the keyboard and shown on its screen, over the USB cable),
  [DOOM](#doom), light and dark themes, and an interface in English,
  Portuguese and Chinese.
- **No keyboard needed to try it.** With no keyboard connected, **Try without a keyboard** opens a window
  with a simulated one (also in **Select device**, or by starting the app with `--sim`).

Some features need the project firmware (for example the minigame, the Spotify screen, the per-key
sound effect and wireless screen switching). The app tells you when one is not available.

## Software vs. firmware

|  | Software (`crates/`) | Modified firmware (`firmware/`) |
| --- | --- | --- |
| What it is | Desktop app `BetterGMK87.exe` and CLI `BetterGMK87-cli.exe` | Patches and tools to build an image from the official firmware |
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

Download one of these from the [releases page](https://github.com/caiobasf/BetterGMK87/releases/latest):

- `BetterGMK87-setup.exe`, the installer (from version 0.3.0 on), a single screen with the look of the app. It shows the
  [terms](installer/terms-en.txt), asks about [crash reports](#crash-reports-and-privacy), and adds the
  Start menu shortcut and an uninstaller, which ends with a goodbye screen. It installs for your user only, without administrator rights.
- `BetterGMK87.exe`, the portable version: just open it.

Or build it yourself:

```
git clone https://github.com/caiobasf/BetterGMK87.git
cd BetterGMK87
cargo build --release
```

Try it without a keyboard first:

```
target\release\BetterGMK87.exe --sim
```

The C runtime is linked statically, so the `.exe` runs without installing anything else.

Plug the keyboard in by cable, close the official software and start the app without `--sim`.

## Using the app

The app always opens maximized on the main monitor. It comes in black and in cream, with the stripes of the banner running behind the panels. The
tabs of each page are at the top of the window, and a red dot on *Settings* means there is an update
to install. The menu has these pages:

- **Lighting.** Pick effects, stack layers, edit colors and gradients.
- **Remapping.** Remap keys and the knob, with and without Fn.
- **Macros.** Add up to 16 text macros and reuse them on any key.
- **Profiles.** Save and switch complete keyboard setups, with a name and an icon.
- **Screen.** Screens and clocks. The menu button shows any screen that is on the keyboard. Add your images, arrange them and press *Save changes*.
- **Hooks.** A small store of integrations. Today: Claude Code and Spotify. One is in use at a time;
  adding another replaces it.
- **Extras.** Key tester, typing test and the minigames (GMblocK and DOOM).
- **Settings.** Three tabs: *General* is the app (version, notice of a newer release, theme, accent color,
  language, screen shortcuts, privacy), *Updates* is the keyboard (details, the latest firmware and its wizard, overall lights and
  rest, backups, factory settings) and *Changelog* (what changed in the app, with pictures,
  search and filters by channel and tag).
- **Help.** Answers to common questions, and a form that collects the information for a bug report.

Important: **sending images erases every image stored on the keyboard**, and the keyboard cannot read
them back. Keep your source files. Changing which screen is shown does not upload anything and is safe.

Settings, the image library and logs live in `%APPDATA%\BetterGMK87\` (the folder of version 0.1.0,
`gmk87-claude`, is renamed on the first start). Everything else the app does
is read, modify, then write: bytes it does not know about are kept as they were.

## Updates and versions

Releases are published on the repository's Releases page, numbered with
[semantic versioning](https://semver.org): `MAJOR.MINOR.PATCH`. While the first number is `0` the
project is in **beta** and anything may change between minor versions. Versions with a suffix
(`0.2.0-beta.1`, `1.0.0-rc.1`) are tests and are marked as pre-releases.

The app can tell you when a newer release exists:

- Once a day it asks GitHub for the latest release. Nothing about you or your keyboard is sent
  (only a request with the app name), and **nothing is downloaded or installed**: the notice in
  **Settings > General** has a *Download* button that opens the release page, and a *Dismiss* button.
- Pre-releases are ignored, so testers of a beta are not nagged about an older final version.
- It is the only network access the app makes. Turn it off in **Settings > General**.
- The keyboard firmware has its own version numbers (v1, v2, ...) and is checked separately.
- **Restore factory settings**, in **Settings > Updates**, erases the settings and brings back the firmware the
  keyboard came with, taken from your first backup. It needs the USB cable.

## Crash reports and privacy

The project has no server and collects nothing automatically. Crash reports are **off** until you agree,
in the installer or in **Settings > General > Privacy**:

- When the app crashes, it writes a text file on your computer with the app version, the system, the
  time, and the place and message of the error. The path of your user folder is left out.
- The next time it opens, the app shows you the whole text. You open it on GitHub, delete it or leave it
  for later. It is only published when you submit it there, from your own account, and it is public.
- The app does not ask for your name, e-mail or any other contact.

The full text is in [English](installer/terms-en.txt) and in [Portuguese](installer/terms-pt.txt).

## Resource usage

A customization tool should not weigh on your computer, so the app was measured while idle. These are
the numbers for the published v0.1.0 `.exe`, sampled every second for 2.5 minutes after a 20 second
warm-up, on Windows 11 with 12 logical processors:

| Situation | CPU (one core) | CPU (whole PC) | Memory | Network, disk |
| --- | --- | --- | --- | --- |
| In the tray, window hidden | 7% | 0.6% | 130 MB | none |
| In the tray, with a Claude Code event every 10 s | 7% | 0.6% | 119 MB | none, 0.06 KB/s written |
| Window open on the Lighting page, untouched | 21% | 1.7% | 121 MB | none |
| A copy in daily use, with a real keyboard | 6% | 0.5% | 95 MB | none, 0.04 KB/s written |

How to read it:

- "One core" is a percentage of a single CPU core; "whole PC" divides that by the 12 logical
  processors. Peaks over a one-second window stayed under 40% of one core.
- Memory is the average working set (never above 132 MB in these runs). About 60-100 MB of it is
  private to the app, and the rest is shared system libraries.
- The window costs more than the tray because the Lighting page redraws the keyboard preview about 30
  times per second. Close the window (it goes to the tray) and it drops back to the first row.
- The app opens no network connection while idle. The only network access is the optional update check
  (one request a day, see above).
- The first three rows used the built-in simulator, so they do not include the cost of polling a real
  keyboard over USB. The last row does.
- Not measured: the sound-reactive lighting effect, the minigame and the Spotify screen. They send
  frames to the keyboard continuously and use more CPU while they run.

To measure it yourself, run `tools\measure_usage.ps1 -Exe path\to\BetterGMK87.exe -Out results.json`.

## Command-line tool

`BetterGMK87-cli.exe` is a small tool for testing and scripting. Add `--sim` to any command to use the simulator.

```
BetterGMK87-cli list                      list the manufacturer's HID interfaces (opens none)
BetterGMK87-cli info                      read and show the keyboard state (read-only)
BetterGMK87-cli time                      set the keyboard clock from the PC
BetterGMK87-cli show 0|1|2                0 = clock, 1 = slot 0, 2 = slot 1
BetterGMK87-cli backup FOLDER             save config, keys and macros to a new folder (read-only)
BetterGMK87-cli upload --slot0 a.gif --slot1 b.png    send images (erases what is stored)
BetterGMK87-cli upload --preview FOLDER ...           save the converted frames without sending
```

The app binary also has a few commands used by the integrations: `event`, `hooks` and `statusline`.

## DOOM

**Extras > Minigames** runs DOOM on the keyboard screen. The game runs on the computer, its picture goes
to the keyboard over the USB cable (project firmware v6 or newer), and the keys come from the keyboard.
Without the cable it plays in the app's window. There is no sound, and the keyboard shows fewer details.

It needs two things that do not come with the app:

- **The engine**, `BetterGMK87-doom.exe`, next to the app. Build it with
  `cargo build --release --manifest-path doom/Cargo.toml` (it needs the Visual Studio C++ build tools).
  When the app runs from this repository it finds the engine where cargo leaves it.
- **The game's data**, a WAD file you pick in the app: from your copy of the game, from the free shareware
  version (`doom1.wad`) or from [Freedoom](https://freedoom.github.io).

## Claude Code integration

On the **Hooks** page, one click installs hooks into your `~/.claude/settings.json`. Only the
entries the app owns are touched, and a backup is made first. The hooks call
`BetterGMK87 event working|waiting|idle`, which sends the state to the running app over a local named
pipe (if the app is closed, nothing happens: the hooks never open it). The status screen is a separate hook: it installs the status line that feeds the usage numbers,
chaining any status line you already have. Only one hook is in use at a time, so adding one removes the
other.

Nothing is installed without you pressing the button, and you can remove it the same way.

Coming from version 0.1.0? The executable was called `gmk87-claude.exe`: open the hook's settings and
press *Reinstall* so the commands point to `BetterGMK87.exe`.

## Modified firmware

The firmware lives in `firmware/` and is optional and experimental.

What it adds over the stock firmware:

- screen switching and image upload over the 2.4 GHz receiver;
- battery level and settings saved on the keyboard;
- live video to the screen over the cable (used by the minigames and the Spotify screen);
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
crates/gmk87-cli     the BetterGMK87-cli command-line tool
crates/gmk87-app     the desktop app (egui): a single worker thread talks to the keyboard
doom/                the DOOM engine as a separate program (GPL-2.0, not part of the workspace)
firmware/            the modified firmware: patches, flasher, simulator, version list
installer/           the installer script (Inno Setup) and the terms it shows
assets/              icons and test images
site/                the project website, https://caiobasf.github.io/BetterGMK87/
```

## Development

```
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo run -p gmk87-cli -- --sim info
cargo run -p gmk87-app -- --sim
```

To build the installer, install [Inno Setup 6](https://jrsoftware.org/isinfo.php), run
`cargo build --release -p gmk87-app` and then `ISCC installer\BetterGMK87.iss`. The result is
`target\installer\BetterGMK87-setup.exe`.

Tests in `crates/gmk87-proto/tests/` compare the generated packets with real captures in
`tests/fixtures/`. They must keep passing, and the fixtures are not edited to make a test pass.

## Contributing

Contributions are welcome: bug reports, hardware findings, translations, docs and code. You do not
need a keyboard, because everything runs against the simulator.

Read [CONTRIBUTING.md](CONTRIBUTING.md) first. It covers how to set up, the protocol and safety rules
(only captured command sequences, read-modify-write, fixtures are never edited to make a test pass),
code style, translations and how to open a pull request. Use the issue forms to report a bug, suggest
a feature or share a hardware finding.

## License

The code in this repository is released under the [MIT license](LICENSE), except for `doom/`: it is
[doomgeneric](https://github.com/ozkl/doomgeneric), based on id Software's DOOM source code, under the
[GPL-2.0](doom/LICENSE). It is a separate program that the app starts. DOOM is a trademark of id Software,
which has no relation to this project.

That does not cover the images in `firmware/project/`: they are derived from the manufacturer's
firmware, whose rights belong to its owners. The original firmware is not included.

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
