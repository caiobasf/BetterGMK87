//! Translation tables: (English, Portuguese, Simplified Chinese), one per group of pages.

mod keyboard;
mod screens;
mod shell;
mod system;
mod worker;

pub const ALL: &[&[(&str, &str, &str)]] = &[
    shell::TABLE,
    keyboard::TABLE,
    screens::TABLE,
    system::TABLE,
    worker::TABLE,
];
