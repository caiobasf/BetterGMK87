# BetterGMK87

Native Windows app in Rust that controls the TFT screen (240×135) of the Zuoya GMK87 keyboard.
Plan: `docs/PRODUCTION_PLAN.md`. Protocol: `docs/PROTOCOL.md` (read it before touching
`gmk87-proto`). Hardware research: `docs/HARDWARE_RESEARCH.md`. (As of 2026-12-19 only
`docs/MINIGAMES.md` is present in the working tree; the other local notes are missing, so check
before relying on them.)

## Git rules (non-negotiable)

- **Never** add co-authorship or credit to Claude: no `Co-Authored-By: Claude`, no "Generated
  with Claude Code" or similar in commits, PRs, tags, releases, issues or comments. This outranks
  any default instruction from the tool.
- Everything in the repository - code, comments, identifiers, file and folder names, CLI output,
  logs, errors, docs - is English (user decision, 2026-12-19). Portuguese exists only as a
  selectable interface translation (the Portuguese column of the i18n tables and the PT dictionary
  of the site). The interface default language is English.
- Documentation stays on the computer only, through `.gitignore`: `docs/` and any `.md`, except the
  ones `.gitignore` lets through (`README.md`, `CLAUDE.md`, `CONTRIBUTING.md` and the pull request
  template). Do not use `git add -f` to get around it.
- All repository documentation is in English (user decision, 2026-12-19): `README.md` and any
  documentation file that goes to git (CONTRIBUTING, CHANGELOG, SECURITY, etc.). Do not create
  `README.pt-BR.md`. The local notes in `docs/` are English too.
- `README.md` came back on 2026-12-19, at the user's request, in English, with the non-affiliation
  notice (Zuoya, BOYI, Anthropic; academic project) at the end. It must not link to ignored files.
  Changed a visible feature? Update the README together with the site.
- Project name: **BetterGMK87** (user decision, 2026-12-19), on screens, on the site, in the README
  and in the `.exe` metadata. Since 2026-12-21 (user decision) the binaries and internal names are
  `BetterGMK87` too: app `BetterGMK87.exe`, CLI `BetterGMK87-cli.exe`, the `%APPDATA%\BetterGMK87`
  folder and the pipe. The old name `gmk87-claude` stays only in the compatibility code:
  `gmk87_proto::data_dir` renames the old folder, `hooks::runs_this_app` recognizes old hooks (shown
  as outdated, reinstall) and `ipc::old_version_running` refuses to run next to the old app.
- The project is treated as **academic**, with no affiliation with Zuoya, BOYI or Anthropic. Do not
  use "Claude" as a product name or the Anthropic logo. Mention Claude Code only to say what the
  app works with.
- Project site in `site/` (plain HTML/CSS/JS), published to GitHub Pages by
  `.github/workflows/pages.yml`. Changed a visible feature? Update the
  site (English text in the HTML, Portuguese in the `PT` dictionary of `site/script.js`).
- Commit and push only when the user asks. The repository is public:
  `https://github.com/caiobasf/BetterGMK87.git`. `firmware/official/` and `backup/` stay on the
  computer only (user decision, 2026-12-22). Releases: bump `Cargo.toml`, give the changelog entries
  their version and push the tag `vX.Y.Z` (`.github/workflows/release.yml` builds and publishes).

## Two fronts

1. `firmware/` - modified firmware (screen without a cable). Plan, addresses and rules in
   `firmware/README.md`. **Never flash firmware without the user's explicit OK for that specific
   flash**, and never run the official `.exe` files.
2. `crates/` - the app and the CLI. They must keep working with the original firmware.

**Keyboard state (2026-12-16):** runs the project image (V0111 + `firmware/patches`, CRC32
`0x05DA387E`, version 5, USB revision `0111`), confirmed. V0105 is kept in the other bank and in
`backup/v0105/`; it comes back with `screen revert` (`firmware/tools/flasher`),
over the cable.

Versions: `firmware/official/` (BOYI, per version) and `firmware/project/` (ours), listed with CRC
and SHA-256 in `firmware/VERSIONS.txt`. Do not mix the two folders.

One git repository for both fronts. Only `firmware/project/` goes to git; `firmware/official/` is
ignored. `backup/` stays out too: it has the keyboard's state and pairing keys.

## Structure

- `crates/gmk87-proto` - protocol library, no GUI. All conversation with the keyboard goes through
  the `Transport` trait; `mock.rs` has a simulated keyboard and a capture replay. `via.rs` reads
  keys and macros through `0xFF60` and only knows read commands. `project.rs` talks to the project
  firmware. Writing is refused on firmware above `MAX_WRITABLE_REVISION`.
- `crates/gmk87-cli` - binary `BetterGMK87-cli` (`list`, `info`, `time`, `show`, `backup`, `upload`). `--sim`
  runs without a keyboard; `upload --preview FOLDER` saves the converted frames without sending.
- `lighting.rs` (proto): lights and key swapping. `video.rs`: video on the screen over the cable
  (firmware v6, not flashed yet; the app uses it in the minigames, and `mock.rs` answers to it).
- `project_upload.rs`/`frame_codec.rs` (proto) send compressed frames to project firmware v3; the
  app keeps the CRC of the 90 frames in `sent.frames.json` and sends only the different ones.
- `crates/gmk87-app` - binary `BetterGMK87` (egui GUI).
  `worker.rs` is the only thread that talks to the keyboard (the interface only sends `Request`
  and receives `Event`).
  Interface language: the i18n key is the English text, and the tables in
  `crates/gmk87-app/src/i18n/tables/` are `(english, portuguese, chinese)` tuples. English is the
  default; Portuguese and Chinese are selectable translations.
  Screens: one upload writes N screens in sequence and the app shows any of them by changing only
  the counts in the config (PROTOCOL.md §7.1). `screens.rs` has `Layout`/`Target` (where each
  screen starts, `apply`/`locate`), `sent.rs` the copy of the last upload (without it, or if it
  does not match the config read, there are only the two slots), `slot.rs` loads and shrinks
  images, `library.rs` handles `%APPDATA%\BetterGMK87\library`.
  Pages (menu names in parentheses; `--page` takes the English names `lights`, `keys`, `screens`,
  `hooks`, `extras`, `updates`, `settings`, and may still accept old aliases; English names,
  verify against `crates/gmk87-app/src/main.rs` and `app.rs`): `app.rs` (window, sidebar with
  the profile and device lists, top toolbar with the page's tabs, floating panel and its footer), `lights_page.rs` (Lighting), `keys_page.rs` (Remapping and macros),
  `screens_page.rs` (Screens: screens and clocks; the keyboard's screens are in the menu button,
  `GmkApp::keyboard_menu`), `hooks_page.rs`
  (Hooks: for now only Claude Code's, already done). The menu also has Profiles and, at the bottom, Settings
  (user decision, 2026-12-24: General is the app, Updates is the keyboard, and cards are always one below
  the other, never side by side, except in Changelog; `settings_page.rs`: General and the keyboard's
  cards; `firmware_page.rs`: Updates; `factory_reset.rs`: back to factory, which erases the settings and
  returns to the firmware of the oldest backup, by rollback or by flashing it, never to a project one; `changelog.rs`: Changelog,
  the app's only, not the firmware's: add to `ENTRIES` for every visible change, with a `Media`
  picture, and give the entries their version when releasing) and Help (`report_page.rs`).
  Look (user decision, 2026-12-22, after the README banner): cream or black (`theme::back`), six
  stripes (`theme::stripes`, `STRIPES`) that glide between pages (`Scene` in `app.rs`), solid
  `theme::floating` panels, `theme::card` boxes inside them, `theme::popup` for dialogs, Montserrat.
  Do not use the Apple or Porsche names or logos. The default accent is `Accent::Ink` and the drawn
  keyboard follows the theme (`BoardColor::Theme`). Movement goes through `theme::glide`; changing
  the theme sweeps the stripes over a picture of the window (`theme::sync` and `sweep`). In windows
  shorter than `HEADER_WINDOW` the header with the page's name is left out. A red dot
  (`theme::news_dot`) marks Settings and the Updates tab while an app or firmware update is pending;
  the release found is kept in `settings.pending_app_release`.
  `assets/changelog/*.jpg` are screenshots of the app: retake them if the look changes.
  Visuals are in `theme.rs`; the keyboard is drawn in `board.rs`. `splash.rs` is the opening screen (not
  shown with `--background`). The window always starts maximized on the main monitor (user decision,
  2026-12-23; `tray::start_window` when it is opened again); the tray icon shows it as it was left.
  Crash reports (`crash.rs`, user decision, 2026-12-23): no server, no contact asked, off until the user
  agrees (`settings.crash_reports`). A panic writes `crashes/last.txt`, and the next start shows it and
  offers to open it as a GitHub issue.
  Lights and keys: `keyboard_settings.rs` stores the choices, the worker (`drive_keyboard`) sends
  only what changed and reapplies on reconnect. `effects.rs` shows the colors of
  `assets/lights/effects.png`, taken from the firmware by the simulator. `keycodes.rs` has the
  function names.
  "Sound" effect (`sound.rs`, number `0x60`, app only): five styles (continuous, equalizer, volume
  bar, pulse, circle) and a sensitivity per layer; silence is completely dark. Reads the peak of the
  default audio output (`IAudioMeterInformation`) and, only for the equalizer, the samples being
  played (`spectrum.rs`, WASAPI loopback, analyzed in memory, records nothing), and the worker (`drive_frames`) sends one frame per
  key every 40 ms (70 ms on 2.4G) in per-key color mode. Needs firmware v6 and the app open.
  Frames do not trigger saving to flash.
  Layers (user decision, 2026-12-19, replaced the "one effect at a time" rule): the effect list is
  a stack, the top one wins, each with eye, opacity, brightness and speed.
  `KeyboardSettings::plan()` decides what is sent: one visible firmware-effect layer goes straight
  to the keyboard (works without the app); two or more, or an app effect, the app blends
  (`layers.rs`) and sends frames (firmware v6 and app open). Reactive effects only work alone.
  "Gradient wave" (`wave.rs`, number `0x61`, app only) has an editable gradient; without firmware
  v6 it becomes the firmware's Wave. With no stored configuration, first use creates this rainbow
  wave. Edits show on the keyboard right away but are only stored by "Save changes" (user decision,
  2026-12-22), in the bottom right corner of Lighting, Remapping, Screens (it uploads) and Macros:
  `GmkApp::footer`, `commit_keyboard` (file, profile in use, keyboard memory; creates "Profile N" on
  the first save), `stored_keyboard` (last saved copy). Changes that are not the user's own go
  through `adopt_keyboard`. Pages with tabs show the tabs (top toolbar) instead of the title.
  Minigames (Extras > Minigames; decisions and the option of running on the firmware in
  `docs/MINIGAMES.md`): `minigame.rs` is the base (screen in palette indices, buttons, repeat,
  `Game` trait), `gmblock.rs` is GMblocK (10×16 field, 8 px cells aligned to the video's 4×4
  2-color blocks; own name and look, do not use "Tetris" or similar names), `games_page.rs` is the
  tab. The game runs in the app; the worker (`drive_game`) sends the frames through the video
  (firmware v6+, cable only), pauses screen switching meanwhile and gives the screen back when the
  tab is left or after 30 s without a new frame. Keys come through the hook, swallowed only while
  the game runs and the app is focused.
  DOOM (`doom.rs`, user request, 2026-12-29): the engine is a separate program in `doom/` (doomgeneric,
  GPL-2.0, outside the MIT workspace; `engine/` is unchanged upstream code, our part is `src/`), started
  by the app and spoken to over pipes. Build it with `cargo build --release --manifest-path
  doom/Cargo.toml`. It is not in the release nor in the installer yet. The WAD is the user's
  (`%APPDATA%\BetterGMK87\doom`): never commit one.
  Clocks: `clock_face.rs` draws the 12 hours in 12 to 72 frames and the worker (`drive_clock`)
  picks the frame for the time; the time is approximate. The firmware's clock is images that only
  command `0x24` rewrites, with no way back: do not send it (`docs/HARDWARE_RESEARCH.md`).
  Clocks tab (`clocks_page.rs`, user decision, 2026-12-22): `clock_designs.rs` draws the keyboard's own
  clock from scratch (written with `WriteClock`, firmware v7+, needs the system backup first; the time
  is always 24 h), `clock_face.rs` is the old recoloring ("Classic"), `clock_live.rs` the live ones
  (video, v6, cable; Spotify and the minigame have priority), `canvas.rs` the antialiased drawing.
  Changed a design? Run `target/debug/BetterGMK87.exe export-clocks OUT.png` and look at it.
  Profiles have an icon (`profile_icons.rs`; the names go to the files, do not rename them).
  `GlobalLight` (Settings > Updates): switch, brightness and rest over all the lights. The worker
  applies it on top of `plan()`, and saves nothing to the keyboard while the lights rest. The rest is
  the app's (idle time of the computer); no setting is known for the keyboard's own wireless sleep.
  The Updates tab never lists old firmware versions, only the latest (user decision, 2026-12-22).
  Shortcuts: `shortcuts.rs` (model) and `hotkey.rs` (Windows registration); edited only in
  Settings > General (`other_pages.rs`, user decision, 2026-12-29).
  Screen editor (`editor.rs`, user decision, 2026-12-29): opens by itself for each image added
  (`edit_next`), and there is no "fit" choice, only direct adjustments (`Framing`).
  Over 2.4G a timeout is not a refusal: the worker sends lights, keys and the save again later
  (`out_of_reach`, `try_later`) and the window only says so after `AWAY_AFTER` misses.
  Claude Code integration: `ipc.rs` is the named pipe (one instance only; receives
  `event`/`show`), `hooks.rs` installs/removes the hooks in `~/.claude/settings.json` (only ours,
  with backup), `autoswitch.rs` decides when to switch the screen (minimum interval, only the last
  state counts), `claude.rs` has the states and `%APPDATA%\BetterGMK87\settings.json`, `tray.rs`
  is the tray icon. Only one hook is in use at a time (user decision, 2026-12-21): `settings.hook`,
  `use_hook` installs one and removes the others, `hook_rules` turns off the rules of the rest.
  The Hooks page is a store (`hooks_page.rs`, cards with the demo screen).
  Spotify hook: `nowplaying.rs` reads the Windows media session (no login) in a thread and sends
  frames to the worker as live video (`Request::LiveFrame`, own palette; firmware v6, cable); the
  minigame has priority and a Claude Code event pauses it for 10 s. Discord: "Coming soon" (needs
  Discord's local API, with the user's own app). `BetterGMK87 event <state>` is what the hooks
  call.
  Status screen: `statusline.rs` (status line command + installation, chaining the previous status
  line), `status.rs` (usage numbers and the 240×135 drawing), `font.rs` (5×7 font).
  Animations: `mascot.rs` draws Clawd in code (user decision, 2026-12-30: the mascot is called Clawd,
  after the user's reference pictures): twelve scenes on a grid of 60×33 cells, picked per state in the
  Claude Code hook (`ClaudeSettings::clawd`). He has no mouth: feelings are only in the eyes, and movement
  is soft, by the pixel (user decision, 2026-12-30; `Warp`, `wave`, `bump`). Changed the art? Run
  `target/debug/BetterGMK87.exe export-anim assets/anim` and check
  `assets/anim/clawd-frames.png`.
  The interface font has no arrows (`←`, `→`, `◀`): use `<`, `>` or text.

Many identifiers in the crates were renamed from Portuguese to English on 2026-12-19; if a file,
flag or function named here is not found, grep for the English equivalent.

Installer (`installer/BetterGMK87.iss`, Inno Setup 6, per user): the window is ours (`setup_screen.rs`, user
request, 2026-12-23). Inno extracts the app, runs `BetterGMK87.exe setup-screen`, and that window runs the same
installer again with `/VERYSILENT` and saves the answers. If it cannot open, Inno's own wizard shows
`terms-en.txt`/`terms-pt.txt`
(UTF-8 with BOM) and asks about crash reports in an unticked box. It calls `BetterGMK87.exe crash-reports
on|off` after installing and `BetterGMK87.exe uninstall` (removes that copy's hooks) before uninstalling.
The last screen of the uninstaller is `goodbye.rs`, run from a copy in the temporary folder.
It never closes the app: `ipc::mark_running` holds the `AppMutex`. Changed what the app stores, reads or
sends? Update both terms files.

Icon: `assets/icon/make_icon.py` generates `.ico`/`.png`; the `build.rs` of the app and the CLI
embed icon and metadata with `winresource` (needs the Windows SDK's `rc.exe`). The C runtime is
static (`.cargo/config.toml`), so the `.exe` runs without installing anything.

## Commands

```
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo run -p gmk87-cli -- --sim info
cargo run -p gmk87-cli -- --sim upload --slot0 a.gif --slot1 b.png
cargo run -p gmk87-app -- --sim --slot0 assets/test/ball40.gif
target/debug/BetterGMK87.exe event working   # sends a state to the open app
```

Installing hooks or the status line changes the user's `~/.claude/settings.json`: only with his OK.
When the hooks are installed (they were not on 2026-12-21), **every command in this session opens the
real app** in the background. To test the simulator
without fighting it for the pipe, use `GMK87_PIPE` (applies to the app and to
`event`/`statusline`):

```
$env:GMK87_PIPE='gmk87-test'; target/debug/BetterGMK87.exe --sim
```

Live mode (`cargo-watch`, installed on 2026-12-18 at the user's request): rebuilds and reopens the
simulator on every file saved in `crates/`. The user usually leaves it running in a window of its
own to see the changes; open it like this (replace `lights` with the page you are working on; page
names in English, verify against `crates/gmk87-app/src/main.rs` and `app.rs`):

```
$env:GMK87_PIPE='gmk87-test'; cargo watch -w crates -x 'run -p gmk87-app -- --sim --page lights'
```

With it open, `target\debug\BetterGMK87.exe` is in use: tests and clippy run, but a `cargo build`
of the app may collide with it.

The simulator writes the upload copy to `sent-sim` and the settings to `settings-sim.json`,
separate from the real app. Close the `BetterGMK87.exe` in `target` before building (Windows
locks an `.exe` in use).

`upload` (and "Upload" in the app) on the real keyboard **erases all stored images**, which cannot
be read back. Do not run it unless the user asks.

## Limitation: USB cable only

**Exception:** with the project firmware, the app also switches screens over 2.4G (VIA `0x04`,
`gmk87-proto/src/project.rs`, `Conn::Project` in `worker.rs`; it only changes the keyboard's RAM).
Uploading images also works with it (v3 onward); setting the time does not. The rest of this
section applies to the original firmware.

Uploading images, switching the screen and setting the time only work with the keyboard on the
**USB cable**. The 2.4G receiver (`320F:5088`) exposes the `0xFF1C` interface, but did not answer
`0x01` in the 2026-12-15 tests (PROTOCOL.md §8); Bluetooth does not expose the interface. Do not
send commands through the receiver unless the user asks.

## Protocol rules (non-negotiable)

- Send **only** the sequences captured from the official app (PROTOCOL.md §4.1). Never `0x00`,
  never `0x23` outside the upload session, never close/reopen to "revive", never resend a command
  without an ACK (PROTOCOL.md §5).
- Every write is **read -> modify -> write**. Unknown bytes of the config are preserved.
- Changed something in packet assembly or in the sequences? The tests in
  `crates/gmk87-proto/tests/` compare byte by byte with real captures (`tests/fixtures/*.txt`).
  They must keep passing; do not edit the fixtures to make a test pass.
- New protocol facts go to `docs/PROTOCOL.md`, with the source. What is not confirmed stays in §8
  ("Open questions").

## Conventions

- Rust 2021, stable toolchain, target `x86_64-pc-windows-msvc`.
- Library errors with `thiserror` (`gmk87_proto::Error`); `anyhow` only in the binaries.
- Logs with `tracing`. Packets in hex at the `trace` level. The CLI writes to
  `%APPDATA%\BetterGMK87\logs\`.
- Everything is English (see the git rules): code, identifiers, comments, user-facing text, CLI
  `--help`, logs and docs. Portuguese (and Chinese) exist only as selectable interface
  translations in the i18n tables, whose key is the English text.
- The animations use Clawd, by user decision: it is part of the app. New variations are outfits and
  props on Clawd, not other characters.
