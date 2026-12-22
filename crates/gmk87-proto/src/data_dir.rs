//! Where the app and the command-line tool keep their files: `%APPDATA%\BetterGMK87`.

use std::path::{Path, PathBuf};

const NAME: &str = "BetterGMK87";
/// Folder name of version 0.1.0 and earlier.
const LEGACY: &str = "gmk87-claude";

/// The old folder stays in use until [`migrate`] can rename it. `None` without `APPDATA`.
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|base| resolve(Path::new(&base)))
}

fn resolve(base: &Path) -> PathBuf {
    let (new, old) = (base.join(NAME), base.join(LEGACY));
    if !new.exists() && old.exists() {
        old
    } else {
        new
    }
}

/// Renames the old folder. Call it before opening any file in there; an error (the old app still
/// has files open) changes nothing.
pub fn migrate() -> std::io::Result<bool> {
    match std::env::var_os("APPDATA") {
        Some(base) => migrate_in(Path::new(&base)),
        None => Ok(false),
    }
}

fn migrate_in(base: &Path) -> std::io::Result<bool> {
    let (new, old) = (base.join(NAME), base.join(LEGACY));
    if new.exists() || !old.exists() {
        return Ok(false);
    }
    std::fs::rename(old, new).map(|()| true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_folder_is_used_until_it_is_renamed() {
        let base = std::env::temp_dir().join(format!("gmk87-data-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        assert_eq!(resolve(&base), base.join(NAME));
        assert!(!migrate_in(&base).unwrap());

        std::fs::create_dir_all(base.join(LEGACY)).unwrap();
        std::fs::write(base.join(LEGACY).join("settings.json"), "{}").unwrap();
        assert_eq!(resolve(&base), base.join(LEGACY));
        assert!(migrate_in(&base).unwrap());
        assert_eq!(resolve(&base), base.join(NAME));
        assert!(base.join(NAME).join("settings.json").exists());

        // Both exist (the old app ran again): the new one is never overwritten.
        std::fs::create_dir_all(base.join(LEGACY)).unwrap();
        assert!(!migrate_in(&base).unwrap());
        assert_eq!(resolve(&base), base.join(NAME));
        std::fs::remove_dir_all(&base).unwrap();
    }
}
