//! lexmd — conversor de libros jurídicos en PDF a Markdown.
//!
//! La biblioteca expone el pipeline completo (extracción, OCR, reconstrucción y
//! verificación opcional con IA) para poder usarlo desde la CLI, la interfaz
//! gráfica o pruebas de integración.

pub mod ai;
pub mod config;
pub mod extract;
#[cfg(feature = "gui")]
pub mod gui;
pub mod markdown;
pub mod markitdown;
pub mod ocr;
pub mod ocr_setup;
pub mod paquete;
pub mod pipeline;
