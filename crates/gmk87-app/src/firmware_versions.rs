//! Firmware version history (the same as `firmware/VERSIONS.txt`) and where to find the files.

use std::path::PathBuf;

/// A known firmware version.
pub struct Version {
    pub name: &'static str,
    /// Number the project firmware reports (v1b reports 1); `None` for factory versions.
    pub number: Option<u8>,
    pub crc: u32,
    /// File in `firmware/project` (empty for factory versions: they are not flashed from here).
    pub file: &'static str,
    /// Has already run on a real keyboard.
    pub tested: bool,
    pub summary: &'static str,
}

impl Version {
    pub const fn factory(&self) -> bool {
        self.number.is_none()
    }
}

/// Newest to oldest.
pub const HISTORY: [Version; 12] = [
    Version {
        name: "Project v9",
        number: Some(9),
        crc: 0x9A0F_F193,
        file: "gmk87_project_v9_9A0FF193.bin",
        tested: false,
        summary: "Same as v8, plus the battery: the app shows the percentage and whether it is charging.",
    },
    Version {
        name: "Project v8",
        number: Some(8),
        crc: 0x2EE7_8D02,
        file: "gmk87_project_v8_2EE78D02.bin",
        tested: false,
        summary: "Update from the app (A/B): flashes to the free bank and can go back to any intact version. Settings saved on the keyboard, time also over 2.4 GHz, bank status and editable macros.",
    },
    Version {
        name: "Project v7",
        number: Some(7),
        crc: 0x47C1_53FA,
        file: "gmk87_project_v7_47C153FA.bin",
        tested: false,
        summary: "Side LED applied instantly, rewriting of the clock and system icons, and protection against a corrupted drawing.",
    },
    Version {
        name: "Project v6",
        number: Some(6),
        crc: 0x5E68_635B,
        file: "gmk87_project_v6_5E68635B.bin",
        tested: false,
        summary: "Full lighting (per-key color and rainbow) and video on the screen over the cable.",
    },
    Version {
        name: "Project v5",
        number: Some(5),
        crc: 0x05DA_387E,
        file: "gmk87_project_v5_05DA387E.bin",
        tested: true,
        summary: "Reading of the image memory, to copy the original drawings.",
    },
    Version {
        name: "Project v4",
        number: Some(4),
        crc: 0x1F14_9D6A,
        file: "gmk87_project_v4_1F149D6A.bin",
        tested: true,
        summary: "F1-F12 as media keys without Fn; lights and screen read from the factory config.",
    },
    Version {
        name: "Project v3",
        number: Some(3),
        crc: 0x1FFD_DDED,
        file: "gmk87_project_v3_1FFDDDED.bin",
        tested: false,
        summary: "Sending images and GIFs over 2.4 GHz and over the cable.",
    },
    Version {
        name: "Project v2",
        number: Some(2),
        crc: 0xD1D7_DE5F,
        file: "gmk87_project_v2_D1D7DE5F.bin",
        tested: true,
        summary: "Confirm and go-back commands; first screen switching over 2.4 GHz.",
    },
    Version {
        name: "Project v1b",
        number: Some(1),
        crc: 0x350F_4A91,
        file: "gmk87_project_v1b_350F4A91.bin",
        tested: true,
        summary: "Fixes the Fn key and the shortcuts.",
    },
    Version {
        name: "Project v1",
        number: Some(1),
        crc: 0x5DCC_7862,
        file: "gmk87_project_v1_5DCC7862.bin",
        tested: true,
        summary: "Automatic return to the factory firmware, chip reading and screen switching. The Fn key does not work.",
    },
    Version {
        name: "V0111 (factory)",
        number: None,
        crc: 0xB890_4DD7,
        file: "",
        tested: true,
        summary: "Official BOYI update, the base of the project versions. Do not install it directly: when it starts, it erases the firmware kept in the other bank.",
    },
    Version {
        name: "V0105 (factory)",
        number: None,
        crc: 0x7A1B_C5FC,
        file: "",
        tested: true,
        summary: "What came on the keyboard. It is kept on the chip by the project versions up to v7 and in the backups.",
    },
];

/// File of the version in `firmware/project`, locating the folder starting from the executable
/// (the app runs from `target\release` inside the project) and from the current folder.
pub fn locate(version: &Version) -> Option<PathBuf> {
    if version.file.is_empty() {
        return None;
    }
    let exe = std::env::current_exe().ok();
    let cwd = std::env::current_dir().ok();
    [exe, cwd]
        .into_iter()
        .flatten()
        .flat_map(|start| start.ancestors().map(PathBuf::from).collect::<Vec<_>>())
        .map(|dir| dir.join("firmware").join("project").join(version.file))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::HISTORY;
    use gmk87_proto::chip::identify_firmware;

    #[test]
    fn every_version_is_known_by_the_protocol_crate() {
        for v in &HISTORY {
            let (name, _) = identify_firmware(v.crc);
            assert!(!name.starts_with("unknown"), "{} has no name", v.name);
        }
    }

    #[test]
    fn project_files_carry_their_crc() {
        for v in HISTORY.iter().filter(|v| !v.factory()) {
            assert!(v.file.contains(&format!("{:08X}", v.crc)), "{}", v.name);
        }
    }
}
