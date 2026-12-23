# Contributing to BetterGMK87

Thanks for wanting to help. BetterGMK87 is a small, academic, open-source project, and contributions
are welcome: bug reports, hardware findings, translations, docs, and code.

This keyboard is real hardware, and a bad write can leave it in a bad state. The rules below are
shorter than they look, and most of them exist to protect your keyboard and other people's.

## Ways to contribute

- **Report a bug.** Open an issue with the *Bug report* form. In the app, the **Help** page
  gathers the versions and the connection state (nothing personal) and opens the logs folder, so
  you can attach today's log.
- **Suggest a feature.** Open an issue with the *Feature request* form before writing a lot of code,
  so we can agree on the shape first.
- **Share hardware findings.** A new keyboard revision, a firmware version, a captured packet
  sequence. Use the *Hardware finding* form and include the evidence.
- **Translate.** The interface is English with Portuguese and Chinese translations. Fixes to wording
  and new languages are welcome.
- **Fix something.** Pull requests are welcome. Small and focused ones are reviewed fastest.

Questions that are not bugs or features belong in
[Discussions](../../discussions), when they are enabled, or in an issue labelled `question`.

## What not to send

- **Manufacturer binaries.** Do not attach or commit official firmware images, the official
  application, or anything extracted from them beyond what is needed to describe a finding.
- **Backups of your keyboard.** They contain pairing keys and device state. Never paste them in an
  issue.
- **Pull requests that flash firmware automatically.** Nothing in this repository flashes a keyboard
  on its own, and that stays true.
- **Trademarks and artwork you do not own.** Use original names, icons and images.

## Setting up

You need Windows 10 or 11 (64-bit), a stable Rust toolchain targeting `x86_64-pc-windows-msvc`, and
the Visual Studio Build Tools with the C++ workload and a Windows SDK (it provides `rc.exe`, which
embeds the icon and file metadata).

```
git clone https://github.com/caiobasf/BetterGMK87.git
cd BetterGMK87
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
```

**You do not need a keyboard.** Everything runs against a simulator:

```
cargo run -p gmk87-cli -- --sim info
cargo run -p gmk87-app -- --sim
```

Close a running `BetterGMK87.exe` before building: Windows locks an executable that is in use.

If you have installed the app's Claude Code hooks, your commands may open the installed app. Point your
test runs to a different pipe so they do not compete with it:

```
$env:GMK87_PIPE='gmk87-test'; cargo run -p gmk87-app -- --sim
```

The simulator keeps its own settings (`settings-sim.json`, `sent-sim`) apart from the real app's.

## Project layout

| Path | What lives there |
| --- | --- |
| `crates/gmk87-proto` | Protocol library, no GUI. Every conversation with the keyboard goes through the `Transport` trait, which has a simulated keyboard and a capture replayer. |
| `crates/gmk87-cli` | The `BetterGMK87-cli` command-line tool. |
| `crates/gmk87-app` | The egui desktop app. One worker thread is the only code that talks to the keyboard. |
| `firmware/` | The optional modified firmware: patches, build script, flasher and CPU simulator. |
| `installer/` | The installer script (Inno Setup) and the terms it shows, in English and Portuguese. |
| `site/` | The project web page (plain HTML, CSS and JS), published with GitHub Pages. |

## Rules for the protocol and the keyboard

These are not negotiable, and a pull request that breaks them will not be merged.

1. **Send only sequences that were captured from the official software.** Do not invent commands, do
   not "probe" unknown ones, and do not resend a command that did not get an acknowledgement.
2. **Every write is read, modify, write.** Bytes the app does not understand are preserved as they
   were.
3. **The tests in `crates/gmk87-proto/tests/` compare packets byte by byte with real captures** in
   `tests/fixtures/`. They must keep passing. Do not edit a fixture to make a test pass; if a
   fixture is wrong, explain why and show the new capture.
4. **Writing is refused on firmware revisions that nobody has verified.** Do not widen that limit
   without evidence from a real keyboard on that revision.
5. **Anything that erases data on the keyboard** (uploading images, for example) must stay behind an
   explicit user action and a clear warning.
6. **Firmware changes** must be run in the CPU simulator before they touch hardware, and the pull
   request must say how it was tested. Every image has a CRC32 and SHA-256 in
   `firmware/VERSIONS.txt`. Maintainers decide when a firmware version is flashed; a pull request is
   never an instruction to flash.

New protocol facts need a source: a capture, a disassembly address, or a test on named hardware.
"It worked on mine" is useful, but say which model, firmware revision and connection you used.

## Code style

- Rust 2021, stable toolchain.
- Library errors use `thiserror`. `anyhow` is only for binaries.
- Logs use `tracing`. Packets in hex go at the `trace` level.
- Run `cargo clippy --all-targets -- -D warnings`. It must pass.
- **Comments are minimal.** Write one line, and only for what the code cannot say: a non-obvious
  reason, a hidden constraint, a hardware quirk. Do not narrate the next line, restate a name, or
  leave a history of the change. A short warning right where a mistake would happen is welcome
  ("can brick the keyboard"). Do not leave `TODO` or `FIXME`; open an issue instead.
- **Everything in the repository is English:** code, identifiers, comments, logs, CLI output, error
  messages, file names and docs. Portuguese and Chinese exist only as selectable interface
  translations.
- The interface font has no arrow glyphs. Use `<`, `>` or words instead of `←`, `→` or `◀`.

### Interface text and translations

User-facing strings go through the `tr!` macro, and the **English text is the key**. The translation
tables live in `crates/gmk87-app/src/i18n/tables/` as `(english, portuguese, chinese)` tuples. When you
add or change a visible string, update all three columns. If you do not speak one of the languages,
write the English text in that column's place and say so in the pull request; someone can fix it
later.

### Tests

- Add a test for new behavior, next to similar ones. The simulator and the capture replayer make it
  possible to test most keyboard logic without hardware.
- A test needs no comment unless its fixture or expected value is not obvious.

## Pull requests

1. Fork the repository and branch from `main`. Use a short, descriptive branch name.
2. Keep the change focused. Unrelated cleanups go in their own pull request.
3. Make sure `cargo build`, `cargo test` and `cargo clippy --all-targets -- -D warnings` pass.
4. If you changed a visible feature, update `README.md` and the site in `site/` (English text in the
   HTML, Portuguese in the `PT` dictionary of `site/script.js`).
5. Fill in the pull request template. Say how you tested it, and on what hardware if any.
6. Be patient and kind in review. Maintainers volunteer their time.

### Commit messages

Use the imperative mood and a short first line, for example `Add per-key color picker to Lighting`.
Explain *why* in the body when it is not obvious. Write them in English.

### Versions and releases

Versions follow [semantic versioning](https://semver.org): `MAJOR.MINOR.PATCH`. Pull requests do not
change the version; maintainers do that when they cut a release.

1. Bump `version` in the root `Cargo.toml` and commit it.
2. Tag the commit with the same number and a `v`: `git tag v0.2.0 && git push origin v0.2.0`.
3. The *Release* workflow checks that the tag matches `Cargo.toml`, runs the tests, builds the
   `.exe` files and the installer, and publishes the GitHub Release with checksums.

A tag with a suffix (`v0.2.0-beta.1`, `v1.0.0-rc.1`) is published as a **pre-release**. The app's
update notice ignores pre-releases and only announces final versions.

### Licensing of contributions

BetterGMK87 is released under the [MIT license](LICENSE). By submitting a contribution you agree that
it is licensed under the same terms, and that you have the right to submit it. This does not cover
the manufacturer's firmware images that may appear in the repository, which remain the property of
their owners.

## Security

If you find a problem that could harm a user (for example, a way to corrupt the keyboard, or a flaw in
how the app edits `~/.claude/settings.json`), please **do not** open a public issue. Use the
repository's *Security* tab to report it privately ("Report a vulnerability"), or contact the
maintainers if that is not available.

## Conduct

Be respectful. Assume good faith, criticize ideas and not people, and keep discussions on topic.
Harassment of any kind is not tolerated, and maintainers may remove comments, issues or contributors
that break this.
