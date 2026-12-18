//! Tabelas de tradução: (português, inglês, chinês simplificado), uma por grupo de páginas.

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
