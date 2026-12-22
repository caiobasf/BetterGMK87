//! Embeds the icon and metadata in the .exe.

fn main() {
    let icon = "../../assets/icon/BetterGMK87.ico";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon(icon)
        .set("ProductName", "BetterGMK87")
        .set("FileDescription", DESCRIPTION)
        .set("OriginalFilename", ORIGINAL_FILENAME)
        .set(
            "LegalCopyright",
            "Independent academic project, not affiliated with Zuoya, BOYI or Anthropic",
        );
    if let Err(e) = res.compile() {
        panic!("failed to embed icon and metadata in the .exe: {e}");
    }
}

const DESCRIPTION: &str = "BetterGMK87 (command line)";
const ORIGINAL_FILENAME: &str = "BetterGMK87-cli.exe";
