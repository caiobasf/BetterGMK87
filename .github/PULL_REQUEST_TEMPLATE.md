## What and why

<!-- What does this change, and why? Link the issue it closes, e.g. "Closes #12". -->

## How it was tested

<!-- Simulator (`--sim`), unit tests, or a real keyboard? If real hardware: model, firmware revision
     and connection (USB cable, 2.4G, Bluetooth). -->

## Checklist

- [ ] `cargo build`, `cargo test` and `cargo clippy --all-targets -- -D warnings` pass
- [ ] Protocol fixtures were not edited to make a test pass
- [ ] No manufacturer binaries, keyboard backups or pairing keys are included
- [ ] New or changed interface text is translated in all three columns of the i18n tables
- [ ] README and site (`site/`) updated if a visible feature changed
- [ ] Comments are minimal and everything is in English
- [ ] This change does not flash firmware or erase keyboard data without an explicit user action
