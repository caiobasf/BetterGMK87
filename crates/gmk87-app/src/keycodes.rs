//! Nomes das funções das teclas, nos códigos que o firmware usa (os do HID nos primeiros 256).

use crate::i18n::t;
use crate::tr;

/// Grupos oferecidos para trocar a função de uma tecla.
pub const GROUPS: [(&str, &[u16]); 6] = [
    (
        "Letras",
        &[
            0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11,
            0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D,
        ],
    ),
    (
        "Números e sinais",
        &[
            0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2F, 0x30,
            0x31, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x64, 0x87,
        ],
    ),
    (
        "Edição e navegação",
        &[
            0x29, 0x2A, 0x2B, 0x28, 0x2C, 0x49, 0x4C, 0x4A, 0x4D, 0x4B, 0x4E, 0x52, 0x51, 0x50,
            0x4F, 0x46, 0x47, 0x48, 0x39, 0x65,
        ],
    ),
    (
        "Modificadores",
        &[0xE0, 0xE1, 0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xE7],
    ),
    (
        "Função",
        &[
            0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45,
        ],
    ),
    (
        "Mídia",
        &[
            0xA8, 0xAA, 0xA9, 0xAE, 0xAC, 0xAB, 0xAD, 0xAF, 0xB2, 0xB1, 0xB5,
        ],
    ),
];

/// Funções de fábrica da camada normal, por posição (15 por linha).
pub const FACTORY: [u16; 120] = [
    0x29, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0xA8, 0x35,
    0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2A, 0x49, 0x2B, 0x14,
    0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30, 0x31, 0x4C, 0x39, 0x04, 0x16,
    0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, 0x32, 0x28, 0x4B, 0xE1, 0x64, 0x1D, 0x1B,
    0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0x87, 0xE5, 0x52, 0xE0, 0xE3, 0xE2, 0x00, 0x4A,
    0x4D, 0x4E, 0x4F, 0x2C, 0xE6, 0x5F10, 0x65, 0xE4, 0x50, 0x51, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x5F8D, 0xAA, 0xA9, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// Sem função.
pub const NONE: u16 = 0;

/// Nome curto, para a tecla desenhada.
/// Primeiro código de macro: `0x5F12` no VIA 9 e `0x7702` no 11 (lido no V0111, `0x2000C430`).
const MACRO_V9: u16 = 0x5F12;
const MACRO_V11: u16 = 0x7702;

/// Código da macro `i` (0–15) no protocolo VIA do teclado.
pub fn macro_code(protocol: u16, i: u8) -> u16 {
    if protocol >= 11 {
        MACRO_V11 + u16::from(i)
    } else {
        MACRO_V9 + u16::from(i)
    }
}

/// Qual macro o código toca, nos dois protocolos.
pub fn macro_index(code: u16) -> Option<u8> {
    [MACRO_V9, MACRO_V11]
        .into_iter()
        .find(|&base| (base..base + 16).contains(&code))
        .map(|base| (code - base) as u8)
}

pub fn short(code: u16) -> String {
    if let Some(i) = macro_index(code) {
        return format!("M{}", i + 1);
    }
    let s = match code {
        0 => "",
        0x04..=0x1D => return char::from(b'A' + (code - 4) as u8).to_string(),
        0x1E..=0x26 => return (code - 0x1D).to_string(),
        0x27 => "0",
        0x28 => "Enter",
        0x29 => "Esc",
        0x2A => "Backspace",
        0x2B => "Tab",
        0x2C => "",
        0x2D => "-",
        0x2E => "=",
        0x2F => "[",
        0x30 => "]",
        0x31 => "\\",
        0x33 => ";",
        0x34 => "'",
        0x35 => "`",
        0x36 => ",",
        0x37 => ".",
        0x38 => "/",
        0x39 => "Caps",
        0x3A..=0x45 => return format!("F{}", code - 0x39),
        0x46 => "PrtSc",
        0x47 => "ScrLk",
        0x48 => "Pause",
        0x49 => "Ins",
        0x4A => "Home",
        0x4B => "PgUp",
        0x4C => "Del",
        0x4D => "End",
        0x4E => "PgDn",
        0x4F => "→",
        0x50 => "←",
        0x51 => "↓",
        0x52 => "↑",
        0x64 => "ISO \\",
        0x65 => "Menu",
        0x87 => "/ ?",
        0xA8 => t("Mudo"),
        0xA9 => t("Vol +"),
        0xAA => t("Vol -"),
        0xAB => t("Próx"),
        0xAC => t("Ant"),
        0xAD => t("Parar"),
        0xAE => t("Play"),
        0xAF => t("Mídia"),
        0xB1 => t("E-mail"),
        0xB2 => t("Calc"),
        0xB5 => t("Web"),
        0xE0 | 0xE4 => "Ctrl",
        0xE1 | 0xE5 => "Shift",
        0xE2 => "Alt",
        0xE6 => "AltGr",
        0xE3 | 0xE7 => "Win",
        0x5F10 | 0x5101 | 0x5221 => "Fn",
        _ => "•••",
    };
    s.into()
}

/// Nome por extenso, para a lista.
pub fn long(code: u16) -> String {
    if let Some(i) = macro_index(code) {
        return tr!("Macro {n}", n = i + 1);
    }
    let s = match code {
        NONE => t("Sem função"),
        0x2C => t("Espaço"),
        0x4F => t("Seta para a direita"),
        0x50 => t("Seta para a esquerda"),
        0x51 => t("Seta para baixo"),
        0x52 => t("Seta para cima"),
        0xA9 => t("Aumentar volume"),
        0xAA => t("Diminuir volume"),
        0xAB => t("Próxima faixa"),
        0xAC => t("Faixa anterior"),
        0xAD => t("Parar"),
        0xAE => t("Tocar e pausar"),
        0xAF => t("Abrir o player"),
        0xB1 => t("Abrir o e-mail"),
        0xB2 => t("Calculadora"),
        0xB5 => t("Abrir o navegador"),
        0xE0 => t("Ctrl esquerdo"),
        0xE1 => t("Shift esquerdo"),
        0xE2 => t("Alt esquerdo"),
        0xE3 => t("Windows esquerdo"),
        0xE4 => t("Ctrl direito"),
        0xE5 => t("Shift direito"),
        0xE6 => t("Alt direito (AltGr)"),
        0xE7 => t("Windows direito"),
        0x46 => "Print Screen",
        0x47 => "Scroll Lock",
        0x39 => "Caps Lock",
        0x49 => "Insert",
        0x4C => "Delete",
        0x4B => "Page Up",
        0x4E => "Page Down",
        _ => {
            let s = short(code);
            return if s == "•••" {
                tr!("Função do teclado ({code})", code = format!("{code:04X}"))
            } else {
                s
            };
        }
    };
    s.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macro_codes_follow_the_protocol() {
        assert_eq!(macro_code(9, 0), 0x5F12);
        assert_eq!(macro_code(11, 15), 0x7711);
        assert_eq!(macro_index(0x5F21), Some(15));
        assert_eq!(macro_index(0x5F22), None);
        assert_eq!(short(0x7702), "M1");
        // O Fn do VIA 9 (0x5F10) não é macro.
        assert_eq!(macro_index(0x5F10), None);
    }

    #[test]
    fn every_offered_key_has_a_name() {
        for code in GROUPS.iter().flat_map(|(_, c)| c.iter()) {
            assert!(
                !long(*code).is_empty() && short(*code) != "•••",
                "{code:#x}"
            );
        }
    }
}
