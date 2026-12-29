//! Compiles the engine (`engine/`, from https://github.com/ozkl/doomgeneric, commit e257a09,
//! unchanged) and `src/host.c`, which takes the place of its window.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=engine");
    println!("cargo:rerun-if-changed=src/host.c");
    let mut files: Vec<PathBuf> = std::fs::read_dir("engine")
        .expect("engine folder")
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "c"))
        .collect();
    files.sort();
    cc::Build::new()
        .files(files)
        .file("src/host.c")
        .include("engine")
        // One byte per pixel, at the game's own size.
        .define("CMAP256", None)
        .define("DOOMGENERIC_RESX", "320")
        .define("DOOMGENERIC_RESY", "200")
        .define("_CRT_SECURE_NO_WARNINGS", None)
        .define("_CRT_NONSTDC_NO_DEPRECATE", None)
        .warnings(false)
        .compile("doom");
    println!("cargo:rustc-link-lib=user32");
}
