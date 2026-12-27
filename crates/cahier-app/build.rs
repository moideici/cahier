//! Icône et informations de version de `cahier.exe` (ressource Windows).

fn main() -> std::io::Result<()> {
    let icon = "../../design/logo/cahier.ico";
    println!("cargo:rerun-if-changed={icon}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            // L'identifiant 1 est celui que relit la fenêtre.
            .set_icon(icon)
            .set("ProductName", "Cahier")
            .set("FileDescription", "Cahier")
            .compile()?;
    }
    Ok(())
}
