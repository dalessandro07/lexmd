//! Incrusta el icono y los datos del ejecutable en Windows.
//!
//! En Linux/macOS no hace nada: el icono de la ventana lo pone `eframe` en
//! tiempo de ejecución (`ViewportBuilder::with_icon`).

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if !std::path::Path::new("assets/icon.ico").exists() {
        println!("cargo:warning=no se encontró assets/icon.ico; el .exe saldrá sin icono");
        return;
    }

    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    res.set("ProductName", "lexmd");
    res.set(
        "FileDescription",
        "lexmd — conversor de PDF jurídico a Markdown",
    );
    res.set("CompanyName", "CEJBOT");
    res.set("LegalCopyright", "MIT");
    res.set("OriginalFilename", "lexmd.exe");
    if let Err(e) = res.compile() {
        // Un icono ausente no debe tumbar la compilación: se avisa y sigue.
        println!("cargo:warning=no se pudo incrustar el icono en el .exe: {e}");
    }
}
