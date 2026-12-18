//! Icon and metadata for the .exe (Windows).

fn main() {
    let icon = "../../assets/icon/gmk87-claude.ico";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon(icon)
        .set("ProductName", "GMK87 Claude Screen")
        .set("FileDescription", DESCRIPTION)
        .set("OriginalFilename", ORIGINAL_FILENAME)
        .set(
            "LegalCopyright",
            "Projeto pessoal, sem afiliação com a Zuoya ou a Anthropic",
        );
    if let Err(e) = res.compile() {
        panic!("falha ao embutir ícone e metadados no .exe: {e}");
    }
}

const DESCRIPTION: &str = "GMK87 Claude Screen (linha de comando)";
const ORIGINAL_FILENAME: &str = "gmk87.exe";
