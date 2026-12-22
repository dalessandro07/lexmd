//! Aplicación de escritorio de lexmd.
//!
//! Este binario es el que se abre con doble clic: en Windows se compila como
//! aplicación de ventanas (`windows_subsystem`), así que **no** aparece ninguna
//! ventana de consola. La línea de comandos vive en el binario `lexmd`.

#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    if let Err(e) = lexmd::gui::run() {
        // Sin consola, un error de arranque se perdería en el aire: se muestra
        // en un cuadro de diálogo del sistema.
        let mensaje = format!(
            "No se pudo iniciar la interfaz gráfica de lexmd:\n\n{e}\n\n\
             En Windows suele faltar una tarjeta gráfica compatible con OpenGL. \
             Mientras tanto puede usar la línea de comandos: lexmd-cli convert <archivo.pdf>"
        );
        let _ = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("lexmd")
            .set_description(mensaje)
            .show();
    }
}
