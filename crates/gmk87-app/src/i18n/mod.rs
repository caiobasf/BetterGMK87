//! Idiomas do app: português (o texto escrito no código), inglês e chinês simplificado.
//!
//! Cada texto da interface passa por [`t`] (texto fixo) ou por [`tr!`](crate::tr) (com valores no
//! meio, como `"{n} teclas trocadas"`). A chave é o próprio texto em português; as traduções
//! ficam nas tabelas deste diretório, uma por grupo de páginas. Sem tradução, aparece o
//! português (nunca um texto vazio). O teste `every_marked_text_is_translated` confere que todo
//! texto marcado no código está nas tabelas.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

mod tables;

/// Idioma da interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    Pt,
    En,
    Zh,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::Pt, Self::En, Self::Zh];

    /// Nome do idioma nele mesmo (como aparece no menu).
    pub const fn native(self) -> &'static str {
        match self {
            Self::Pt => "Português",
            Self::En => "English",
            Self::Zh => "中文",
        }
    }

    /// Sigla curta.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Pt => "PT",
            Self::En => "EN",
            Self::Zh => "中",
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Language {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Language::En,
        2 => Language::Zh,
        _ => Language::Pt,
    }
}

/// Aplica o idioma escolhido (chamar a cada quadro; barato). Em chinês, liga as letras chinesas.
pub fn sync(ctx: &eframe::egui::Context, language: Language) {
    let code = match language {
        Language::Pt => 0,
        Language::En => 1,
        Language::Zh => 2,
    };
    CURRENT.store(code, Ordering::Relaxed);
    if language == Language::Zh {
        crate::theme::load_cjk(ctx);
    }
}

/// Português → (inglês, chinês).
fn map() -> &'static HashMap<&'static str, (&'static str, &'static str)> {
    static MAP: OnceLock<HashMap<&'static str, (&'static str, &'static str)>> = OnceLock::new();
    MAP.get_or_init(|| {
        tables::ALL
            .iter()
            .flat_map(|t| t.iter())
            .map(|&(pt, en, zh)| (pt, (en, zh)))
            .collect()
    })
}

/// O texto no idioma atual.
pub fn t(pt: &'static str) -> &'static str {
    match current() {
        Language::Pt => pt,
        Language::En => map().get(pt).map_or(pt, |e| e.0),
        Language::Zh => map().get(pt).map_or(pt, |e| e.1),
    }
}

/// Um texto que só existe em tempo de execução (o nome de uma operação, um texto guardado). Não
/// é visto pelo teste das tabelas: quem usa precisa pôr a tradução à mão.
pub fn t_dyn(pt: &str) -> String {
    let found = map().get(pt);
    match (current(), found) {
        (Language::En, Some(e)) => e.0.to_string(),
        (Language::Zh, Some(e)) => e.1.to_string(),
        _ => pt.to_string(),
    }
}

/// Texto com valores no meio: `tr!("{n} teclas", n = 3)`. A tradução mantém os mesmos `{nome}`.
#[macro_export]
macro_rules! tr {
    ($text:literal) => {
        $crate::i18n::t($text)
    };
    ($text:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        let mut out = $crate::i18n::t($text).to_string();
        $(
            out = out.replace(concat!("{", stringify!($name), "}"), &($value).to_string());
        )+
        out
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Textos marcados com `t("…")` ou `tr!("…"` nos arquivos do app.
    fn marked() -> Vec<(String, String)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut out = Vec::new();
        let mut files = vec![];
        for entry in std::fs::read_dir(&dir).unwrap() {
            files.push(entry.unwrap().path());
        }
        for path in files
            .into_iter()
            .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        {
            let src = std::fs::read_to_string(&path).unwrap();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            for start in ["t(", "tr!("] {
                let mut rest = src.as_str();
                while let Some(i) = rest.find(start) {
                    // Só a função `t`, não algo que termina em t (`set(`, `print(`).
                    let before = rest[..i].chars().last();
                    rest = &rest[i + start.len()..];
                    if start == "t(" && before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    // O texto pode vir na linha de baixo (o rustfmt quebra chamadas longas).
                    let trimmed = rest.trim_start();
                    let Some(literal) = trimmed.strip_prefix('"') else {
                        continue;
                    };
                    rest = literal;
                    let Some(end) = find_end(rest) else { continue };
                    out.push((name.clone(), unescape(&rest[..end])));
                    rest = &rest[end..];
                }
            }
        }
        out
    }

    /// Fim do literal (as aspas sem barra antes).
    fn find_end(s: &str) -> Option<usize> {
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b'"' => return Some(i),
                _ => i += 1,
            }
        }
        None
    }

    /// O mesmo texto que o compilador vê: junta as quebras com `\` e desfaz os escapes.
    fn unescape(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('\n') | Some('\r') => {
                    while chars.peek().is_some_and(|c| c.is_whitespace()) {
                        chars.next();
                    }
                }
                Some('n') => out.push('\n'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => {}
            }
        }
        out
    }

    #[test]
    fn every_marked_text_is_translated() {
        let missing: Vec<_> = marked()
            .into_iter()
            .filter(|(_, pt)| !map().contains_key(pt.as_str()))
            .collect();
        assert!(
            missing.is_empty(),
            "{} texto(s) sem tradução:\n{}",
            missing.len(),
            missing
                .iter()
                .map(|(f, t)| format!("  {f}: {t:?}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    #[test]
    fn tables_have_no_duplicates_or_blanks() {
        let mut seen = std::collections::HashSet::new();
        for &(pt, en, zh) in tables::ALL.iter().flat_map(|t| t.iter()) {
            assert!(seen.insert(pt), "repetido: {pt:?}");
            assert!(
                !en.trim().is_empty() && !zh.trim().is_empty(),
                "vazio: {pt:?}"
            );
        }
    }

    #[test]
    fn placeholders_survive_translation() {
        let names = |s: &str| {
            let mut v: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(n, _)| n.to_string()))
                .collect();
            v.sort();
            v
        };
        for &(pt, en, zh) in tables::ALL.iter().flat_map(|t| t.iter()) {
            assert_eq!(names(pt), names(en), "inglês: {pt:?}");
            assert_eq!(names(pt), names(zh), "chinês: {pt:?}");
        }
    }

    #[test]
    fn falls_back_to_portuguese() {
        CURRENT.store(1, Ordering::Relaxed);
        assert_eq!(
            t("texto que não existe nas tabelas"),
            "texto que não existe nas tabelas"
        );
        CURRENT.store(0, Ordering::Relaxed);
    }
}
