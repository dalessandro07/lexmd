//! Opciones de conversión compartidas por la CLI y la interfaz gráfica.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Cuándo se usa OCR sobre la página.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OcrMode {
    /// OCR sólo en páginas sin capa de texto (escaneadas). Es el modo por defecto.
    Auto,
    /// Nunca usar OCR.
    Off,
    /// OCR en todas las páginas, aunque tengan texto.
    Force,
}

impl OcrMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            OcrMode::Auto => "auto",
            OcrMode::Off => "off",
            OcrMode::Force => "force",
        }
    }

    pub fn parse(s: &str) -> Option<OcrMode> {
        match s.trim().to_lowercase().as_str() {
            "auto" => Some(OcrMode::Auto),
            "off" | "no" | "nunca" => Some(OcrMode::Off),
            "force" | "forzar" | "siempre" | "on" => Some(OcrMode::Force),
            _ => None,
        }
    }
}

/// Opciones de una corrida.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Options {
    pub ocr: OcrMode,
    /// Idioma(s) de Tesseract, p. ej. "spa" o "spa+eng".
    pub lang: String,
    /// Hilos de conversión cuando se procesa una carpeta.
    pub jobs: usize,
    /// Activar verificación contextual con IA (requiere LEXMD_AI_URL / LEXMD_AI_KEY).
    pub ai: bool,
    /// Insertar un marcador `<!-- pág. N -->` entre páginas.
    pub page_markers: bool,
    /// Imprimir el detalle por archivo en la CLI.
    pub verbose: bool,
}

impl Default for Options {
    fn default() -> Self {
        let jobs = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2);
        Options {
            ocr: OcrMode::Auto,
            lang: "spa".to_string(),
            jobs,
            ai: false,
            page_markers: true,
            verbose: false,
        }
    }
}

/// Un PDF a procesar y el Markdown que le corresponde.
pub fn output_md_path(pdf: &std::path::Path, out_dir: &std::path::Path) -> PathBuf {
    let stem = pdf
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "documento".to_string());
    out_dir.join(format!("{stem}.md"))
}

/// Metadatos que acompañan a cada `.md` (útil para auditoría del lote).
pub fn output_meta_path(md: &std::path::Path) -> PathBuf {
    let name = md
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "documento.md".to_string());
    md.with_file_name(format!("{name}.lexmd.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsea_modos_de_ocr() {
        assert_eq!(OcrMode::parse("auto"), Some(OcrMode::Auto));
        assert_eq!(OcrMode::parse("Fuerza"), None);
        assert_eq!(OcrMode::parse("force"), Some(OcrMode::Force));
        assert_eq!(OcrMode::parse("off"), Some(OcrMode::Off));
    }

    #[test]
    fn rutas_de_salida() {
        let pdf = std::path::Path::new("/libros/Codigo Civil 2026.pdf");
        let out = std::path::Path::new("/tmp/salida");
        let md = output_md_path(pdf, out);
        assert_eq!(md, std::path::Path::new("/tmp/salida/Codigo Civil 2026.md"));
        assert_eq!(
            output_meta_path(&md),
            std::path::Path::new("/tmp/salida/Codigo Civil 2026.md.lexmd.json")
        );
    }
}
