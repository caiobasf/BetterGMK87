//! Firmware version history (the same as `firmware/VERSOES.txt`) and where to find the files.

use std::path::PathBuf;

/// A known firmware version.
pub struct Version {
    pub name: &'static str,
    /// Number the project firmware reports (v1b reports 1); `None` for factory versions.
    pub number: Option<u8>,
    pub crc: u32,
    /// File in `firmware/projeto` (empty for factory versions: they are not flashed from here).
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
        name: "Projeto v9",
        number: Some(9),
        crc: 0x9A0F_F193,
        file: "gmk87_projeto_v9_9A0FF193.bin",
        tested: false,
        summary: "Igual à v8, mais a bateria: o app mostra a porcentagem e se está carregando.",
    },
    Version {
        name: "Projeto v8",
        number: Some(8),
        crc: 0x2EE7_8D02,
        file: "gmk87_projeto_v8_2EE78D02.bin",
        tested: false,
        summary: "Atualização pelo app (A/B): grava no banco livre e volta para qualquer versão \
                  íntegra. Ajustes salvos no teclado, hora também pelo 2.4 GHz, estado dos bancos \
                  e macros editáveis.",
    },
    Version {
        name: "Projeto v7",
        number: Some(7),
        crc: 0x47C1_53FA,
        file: "gmk87_projeto_v7_47C153FA.bin",
        tested: false,
        summary: "LED lateral na hora, regravação do relógio e dos ícones do sistema e proteção \
                  contra desenho estragado.",
    },
    Version {
        name: "Projeto v6",
        number: Some(6),
        crc: 0x5E68_635B,
        file: "gmk87_projeto_v6_5E68635B.bin",
        tested: false,
        summary: "Luzes completas (cor por tecla e arco-íris) e vídeo na tela pelo cabo.",
    },
    Version {
        name: "Projeto v5",
        number: Some(5),
        crc: 0x05DA_387E,
        file: "gmk87_projeto_v5_05DA387E.bin",
        tested: true,
        summary: "Leitura da memória de imagens, para copiar os desenhos originais.",
    },
    Version {
        name: "Projeto v4",
        number: Some(4),
        crc: 0x1F14_9D6A,
        file: "gmk87_projeto_v4_1F149D6A.bin",
        tested: true,
        summary: "F1-F12 em multimídia sem Fn; luzes e tela lidas da config de fábrica.",
    },
    Version {
        name: "Projeto v3",
        number: Some(3),
        crc: 0x1FFD_DDED,
        file: "gmk87_projeto_v3_1FFDDDED.bin",
        tested: false,
        summary: "Envio de imagens e GIFs pelo 2.4 GHz e pelo cabo.",
    },
    Version {
        name: "Projeto v2",
        number: Some(2),
        crc: 0xD1D7_DE5F,
        file: "gmk87_projeto_v2_D1D7DE5F.bin",
        tested: true,
        summary: "Comandos de confirmar e de voltar; primeira troca de tela pelo 2.4 GHz.",
    },
    Version {
        name: "Projeto v1b",
        number: Some(1),
        crc: 0x350F_4A91,
        file: "gmk87_projeto_v1b_350F4A91.bin",
        tested: true,
        summary: "Corrige a tecla Fn e os atalhos.",
    },
    Version {
        name: "Projeto v1",
        number: Some(1),
        crc: 0x5DCC_7862,
        file: "gmk87_projeto_v1_5DCC7862.bin",
        tested: true,
        summary: "Volta automática ao de fábrica, leitura do chip e troca de tela. A tecla Fn não \
                  funciona.",
    },
    Version {
        name: "V0111 (fábrica)",
        number: None,
        crc: 0xB890_4DD7,
        file: "",
        tested: true,
        summary: "Atualização oficial da BOYI, base das versões do projeto. Não instalar direto: \
                  ao ligar, apaga o firmware guardado no outro banco.",
    },
    Version {
        name: "V0105 (fábrica)",
        number: None,
        crc: 0x7A1B_C5FC,
        file: "",
        tested: true,
        summary: "O que veio no teclado. Fica guardado no chip pelas versões do projeto até a v7 \
                  e nas cópias de segurança.",
    },
];

/// File of the version in `firmware/projeto`, locating the folder starting from the executable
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
        .map(|dir| dir.join("firmware").join("projeto").join(version.file))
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
            assert!(!name.starts_with("desconhecido"), "{} sem nome", v.name);
        }
    }

    #[test]
    fn project_files_carry_their_crc() {
        for v in HISTORY.iter().filter(|v| !v.factory()) {
            assert!(v.file.contains(&format!("{:08X}", v.crc)), "{}", v.name);
        }
    }
}
