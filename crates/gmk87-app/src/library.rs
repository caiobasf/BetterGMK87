//! Local image library in `%APPDATA%\gmk87-claude\library`.

use std::io;
use std::path::{Path, PathBuf};

use crate::tr;

/// Extensions the app can open.
pub const EXTENSIONS: &[&str] = &["gif", "png", "jpg", "jpeg", "bmp"];

pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

pub struct Library {
    dir: PathBuf,
    entries: Vec<PathBuf>,
    pub error: Option<String>,
}

impl Library {
    pub fn open() -> Self {
        Self::at(
            std::env::var_os("APPDATA")
                .map(|d| PathBuf::from(d).join("gmk87-claude").join("library"))
                .unwrap_or_else(|| PathBuf::from("library")),
        )
    }

    pub fn at(dir: PathBuf) -> Self {
        let mut lib = Self {
            dir,
            entries: Vec::new(),
            error: None,
        };
        lib.refresh();
        lib
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn entries(&self) -> &[PathBuf] {
        &self.entries
    }

    pub fn contains(&self, path: &Path) -> bool {
        path.parent()
            .zip(std::fs::canonicalize(&self.dir).ok())
            .and_then(|(parent, dir)| Some(std::fs::canonicalize(parent).ok()? == dir))
            .unwrap_or(false)
    }

    pub fn refresh(&mut self) {
        self.error = None;
        let read = match std::fs::read_dir(&self.dir) {
            Ok(r) => r,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.entries.clear();
                return;
            }
            Err(e) => {
                self.error = Some(tr!("não deu para ler a biblioteca: {error}", error = e));
                return;
            }
        };
        let mut entries: Vec<PathBuf> = read
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && is_supported(p))
            .collect();
        entries.sort_by_key(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        });
        self.entries = entries;
    }

    /// Copies a file into the library without overwriting: `name (2).gif` if it already exists.
    pub fn add(&mut self, source: &Path) -> io::Result<PathBuf> {
        std::fs::create_dir_all(&self.dir)?;
        let stem = source
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "imagem".into());
        let ext = source
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let mut target = self.dir.join(format!("{stem}.{ext}"));
        let mut n = 2;
        while target.exists() {
            target = self.dir.join(format!("{stem} ({n}).{ext}"));
            n += 1;
        }
        std::fs::copy(source, &target)?;
        self.refresh();
        Ok(target)
    }

    /// Opens the folder in Explorer (creates it if it does not exist).
    pub fn open_folder(&self) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        std::process::Command::new("explorer")
            .arg(&self.dir)
            .spawn()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_never_overwrites_and_lists_only_images() {
        let base = std::env::temp_dir().join(format!("gmk87-lib-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src = base.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let gif = src.join("Bola.GIF");
        std::fs::write(&gif, b"x").unwrap();

        let mut lib = Library::at(base.join("library"));
        assert!(lib.entries().is_empty());
        let first = lib.add(&gif).unwrap();
        let second = lib.add(&gif).unwrap();
        assert_eq!(first.file_name().unwrap(), "Bola.gif");
        assert_eq!(second.file_name().unwrap(), "Bola (2).gif");
        std::fs::write(lib.dir().join("notas.txt"), b"x").unwrap();
        lib.refresh();
        assert_eq!(lib.entries().len(), 2);
        assert!(lib.contains(&first));
        assert!(!lib.contains(&gif));

        std::fs::remove_dir_all(&base).unwrap();
    }
}
