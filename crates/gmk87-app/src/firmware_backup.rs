//! Keyboard backups, stored on the computer before any risky write: the whole flash (both
//! firmware banks, the config, the key mappings and the pairings), each firmware found in the
//! banks and the system graphics (background and clock).
//!
//! Each backup lives in a folder with a `manifesto.json` holding the CRC32 of each file; a
//! backup only counts as valid ("verified") if its files still match it. The factory firmware is
//! identified by CRC, not by name: each keyboard may have shipped with a different version.
//!
//! The flash holds the keyboard's pairing keys: the backup is for this computer only.

use std::path::{Path, PathBuf};

use gmk87_proto::chip::{bank_in, check_image, identify_firmware, Origin, BANKS, FLASH_LEN};
use gmk87_proto::project_upload::checksum;
use gmk87_proto::system_image::SYSTEM_LEN;
use serde::{Deserialize, Serialize};

pub const MANIFEST: &str = "manifesto.json";
const FLASH_FILE: &str = "flash_1mb.bin";
const SYSTEM_FILE: &str = "sistema_000000.bin";

/// Backups folder.
pub fn root() -> PathBuf {
    crate::claude::app_dir().join("firmware").join("copias")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankEntry {
    pub inicio: usize,
    pub arquivo: String,
    pub crc32: String,
    pub nome: String,
    pub fabrica: bool,
    pub ativo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub arquivo: String,
    pub bytes: usize,
    pub crc32: String,
}

/// The `manifesto.json` of a backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub feita_em: String,
    /// "lida do teclado" (read from the keyboard) or "importada de PASTA" (imported from FOLDER).
    pub origem: String,
    pub revisao_usb: Option<String>,
    pub bancos: Vec<BankEntry>,
    pub flash: Option<FileEntry>,
    pub sistema: Option<FileEntry>,
}

/// A backup found on disk, already verified.
#[derive(Debug, Clone)]
pub struct Backup {
    pub dir: PathBuf,
    pub manifest: Manifest,
    /// `Ok` if all files match the manifest.
    pub verified: Result<(), String>,
}

impl Backup {
    pub fn has_factory(&self) -> bool {
        self.verified.is_ok() && self.manifest.bancos.iter().any(|b| b.fabrica)
    }

    pub fn has_system(&self) -> bool {
        self.verified.is_ok() && self.manifest.sistema.is_some()
    }

    pub fn has_flash(&self) -> bool {
        self.verified.is_ok() && self.manifest.flash.is_some()
    }

    pub fn system(&self) -> Option<Vec<u8>> {
        std::fs::read(self.dir.join(&self.manifest.sistema.as_ref()?.arquivo)).ok()
    }
}

fn crc_text(data: &[u8]) -> String {
    format!("{:08X}", checksum(data))
}

/// What was read from the keyboard (or found in a folder), before becoming a backup.
#[derive(Default)]
pub struct Contents {
    pub flash: Option<Vec<u8>>,
    /// Standalone firmware images (besides those found in the flash).
    pub images: Vec<Vec<u8>>,
    pub system: Option<Vec<u8>>,
    pub revision: Option<u16>,
}

/// Saves a new backup and verifies it by reading it back. Returns the folder.
pub fn save(contents: &Contents, origin: &str) -> Result<PathBuf, String> {
    save_in(&root(), contents, origin)
}

fn save_in(root: &Path, contents: &Contents, origin: &str) -> Result<PathBuf, String> {
    let now = chrono::Local::now();
    let mut dir = root.join(now.format("%Y-%m-%d_%H%M%S").to_string());
    for n in 2.. {
        if !dir.exists() {
            break;
        }
        dir = root.join(format!("{}_{n}", now.format("%Y-%m-%d_%H%M%S")));
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let write = |name: &str, data: &[u8]| -> Result<FileEntry, String> {
        std::fs::write(dir.join(name), data).map_err(|e| format!("{name}: {e}"))?;
        Ok(FileEntry {
            arquivo: name.into(),
            bytes: data.len(),
            crc32: crc_text(data),
        })
    };

    let mut bancos = Vec::new();
    let mut seen = Vec::new();
    let mut add_image = |img: &[u8], inicio: usize, ativo: bool| -> Result<(), String> {
        let crc = check_image(img).map_err(|e| e.to_string())?;
        if seen.contains(&crc) {
            return Ok(());
        }
        seen.push(crc);
        let (nome, origin) = identify_firmware(crc);
        let arquivo = format!("firmware_{crc:08X}.bin");
        write(&arquivo, img)?;
        bancos.push(BankEntry {
            inicio,
            arquivo,
            crc32: format!("{crc:08X}"),
            nome,
            // Unknown counts as factory: it is what must not be lost.
            fabrica: origin != Origin::Project,
            ativo,
        });
        Ok(())
    };
    if let Some(flash) = &contents.flash {
        for start in BANKS {
            if let Some(bank) = bank_in(flash, start) {
                add_image(&bank.image, start, bank.active)?;
            }
        }
    }
    for img in &contents.images {
        add_image(img, usize::MAX, false)?;
    }
    let flash = contents
        .flash
        .as_deref()
        .map(|f| write(FLASH_FILE, f))
        .transpose()?;
    let sistema = contents
        .system
        .as_deref()
        .map(|s| write(SYSTEM_FILE, s))
        .transpose()?;
    if flash.is_none() && sistema.is_none() && bancos.is_empty() {
        let _ = std::fs::remove_dir(&dir);
        return Err(crate::i18n::t("nada para guardar").into());
    }
    let manifest = Manifest {
        feita_em: now.format("%d/%m/%Y %H:%M").to_string(),
        origem: origin.into(),
        revisao_usb: contents.revision.map(|r| format!("{r:04X}")),
        bancos,
        flash,
        sistema,
    };
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(MANIFEST), json).map_err(|e| e.to_string())?;
    verify(&dir, &manifest)?;
    Ok(dir)
}

/// Checks a backup's files against the manifest.
pub fn verify(dir: &Path, m: &Manifest) -> Result<(), String> {
    let check = |name: &str, crc: &str, len: Option<usize>| -> Result<(), String> {
        let data = std::fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"))?;
        if len.is_some_and(|l| l != data.len()) || crc_text(&data) != crc {
            return Err(crate::tr!("{name} mudou depois da cópia", name = name));
        }
        Ok(())
    };
    for b in &m.bancos {
        // A firmware's CRC is the one inside the image, checked by the image itself.
        let img = std::fs::read(dir.join(&b.arquivo)).map_err(|e| format!("{}: {e}", b.arquivo))?;
        let crc = check_image(&img).map_err(|e| format!("{}: {e}", b.arquivo))?;
        if format!("{crc:08X}") != b.crc32 {
            return Err(crate::tr!("{name} mudou depois da cópia", name = b.arquivo));
        }
    }
    if let Some(f) = &m.flash {
        check(&f.arquivo, &f.crc32, Some(FLASH_LEN))?;
    }
    if let Some(s) = &m.sistema {
        check(&s.arquivo, &s.crc32, Some(SYSTEM_LEN))?;
    }
    Ok(())
}

/// All backups, newest first.
pub fn list() -> Vec<Backup> {
    list_in(&root())
}

fn list_in(root: &Path) -> Vec<Backup> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<Backup> = entries
        .flatten()
        .filter_map(|e| {
            let dir = e.path();
            let text = std::fs::read_to_string(dir.join(MANIFEST)).ok()?;
            let manifest: Manifest = serde_json::from_str(&text).ok()?;
            let verified = verify(&dir, &manifest);
            Some(Backup {
                dir,
                manifest,
                verified,
            })
        })
        .collect();
    out.sort_by(|a, b| b.dir.cmp(&a.dir));
    out
}

/// Gathers whatever is useful in a folder (for example the project's `backup\v0105` and
/// `backup\desenhos-originais`): the flash, whole firmware images and the system graphics.
pub fn scan_folder(dir: &Path) -> Result<Contents, String> {
    let mut c = Contents::default();
    let list = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in list.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("bin") {
            continue;
        }
        let Ok(data) = std::fs::read(&path) else {
            continue;
        };
        match data.len() {
            FLASH_LEN => c.flash = Some(data),
            SYSTEM_LEN => {
                if gmk87_proto::system_image::SystemImage::parse(data.clone()).is_ok() {
                    c.system = Some(data);
                }
            }
            _ if check_image(&data).is_ok() => c.images.push(data),
            _ => {}
        }
    }
    if c.flash.is_none() && c.system.is_none() && c.images.is_empty() {
        return Err(crate::tr!(
            "nenhum arquivo de cópia em {dir} (flash de 1 MB, firmware ou desenhos)",
            dir = dir.display()
        ));
    }
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(len: usize, fill: u8) -> Vec<u8> {
        let mut v = vec![fill; len];
        v[0x18..0x1C].copy_from_slice(&(len as u32).to_le_bytes());
        v[0x20..0x24].copy_from_slice(b"KNLT");
        let crc = checksum(&v[..len - 4]);
        v[len - 4..].copy_from_slice(&crc.to_le_bytes());
        v
    }

    #[test]
    fn saved_copy_is_verified_and_tampering_is_caught() {
        let root = std::env::temp_dir().join(format!("gmk87-copias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut flash = vec![0xFF; FLASH_LEN];
        let factory = image(0x1_0004, 0x33);
        flash[..factory.len()].copy_from_slice(&factory);
        flash[0x20] = 0; // stored factory bank, deactivated
        let contents = Contents {
            flash: Some(flash),
            images: vec![factory.clone()], // repeated: not duplicated
            system: None,
            revision: Some(0x0111),
        };
        let dir = save_in(&root, &contents, "teste").unwrap();
        let list = list_in(&root);
        assert_eq!(list.len(), 1);
        let b = &list[0];
        assert!(b.verified.is_ok() && b.has_factory() && b.has_flash() && !b.has_system());
        assert_eq!(b.manifest.bancos.len(), 1);
        assert!(!b.manifest.bancos[0].ativo);
        let bank = &b.manifest.bancos[0];
        assert_eq!(std::fs::read(b.dir.join(&bank.arquivo)).unwrap(), factory);
        // A single flipped byte in the flash invalidates the backup.
        let path = dir.join(FLASH_FILE);
        let mut data = std::fs::read(&path).unwrap();
        data[0x9_0000] ^= 1;
        std::fs::write(&path, data).unwrap();
        assert!(list_in(&root)[0].verified.is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// With the project's real backups (kept out of git), the import finds what matters.
    #[test]
    fn real_backup_folders_are_recognized() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../backup");
        if let Ok(c) = scan_folder(&base.join("v0105")) {
            let flash = c.flash.expect("flash_1mb.bin");
            let banks: Vec<_> = BANKS.iter().filter_map(|&b| bank_in(&flash, b)).collect();
            assert!(banks.iter().any(|b| b.crc == 0x7A1B_C5FC), "V0105 na flash");
            assert!(c
                .images
                .iter()
                .any(|i| check_image(i).ok() == Some(0x7A1B_C5FC)));
        }
        if let Ok(c) = scan_folder(&base.join("desenhos-originais")) {
            assert!(c.system.is_some());
        }
    }

    #[test]
    fn factory_flag_follows_the_crc_not_the_name() {
        // V0105 is factory; an unknown CRC is treated as such too.
        assert_eq!(identify_firmware(0x7A1B_C5FC).1, Origin::Factory);
        assert_eq!(identify_firmware(0x1234_5678).1, Origin::Unknown);
        assert_eq!(identify_firmware(0x47C1_53FA).1, Origin::Project);
    }
}
