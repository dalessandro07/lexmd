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

/// Nombre del archivo sin extensión, saneado para usarlo como nombre de salida.
pub fn stem_de(path: &std::path::Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "documento".to_string());
    stem.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-")
}

/// Carpeta donde van los `.md` (lo que el usuario necesita).
pub fn md_dir(out_dir: &std::path::Path) -> PathBuf {
    out_dir.join("md")
}

/// Carpeta donde van los metadatos `.json` del lote (auditoría, no se mezclan
/// con los Markdown).
pub fn json_dir(out_dir: &std::path::Path) -> PathBuf {
    out_dir.join("json")
}

/// Markdown que le corresponde a un documento.
pub fn output_md_path(doc: &std::path::Path, out_dir: &std::path::Path) -> PathBuf {
    md_dir(out_dir).join(format!("{}.md", stem_de(doc)))
}

/// Metadatos que acompañan a cada `.md`, en su propia carpeta.
pub fn output_meta_path(doc: &std::path::Path, out_dir: &std::path::Path) -> PathBuf {
    json_dir(out_dir).join(format!("{}.lexmd.json", stem_de(doc)))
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
    fn rutas_de_salida_separan_md_y_json() {
        let pdf = std::path::Path::new("/libros/Codigo Civil 2026.pdf");
        let out = std::path::Path::new("/tmp/salida");
        assert_eq!(
            output_md_path(pdf, out),
            std::path::Path::new("/tmp/salida/md/Codigo Civil 2026.md")
        );
        assert_eq!(
            output_meta_path(pdf, out),
            std::path::Path::new("/tmp/salida/json/Codigo Civil 2026.lexmd.json")
        );
    }

    #[test]
    fn sanea_el_nombre_de_salida() {
        let raro = std::path::Path::new("/libros/Recurso: 123/2026?.pdf");
        assert_eq!(stem_de(raro), "2026-");
        assert_eq!(
            stem_de(std::path::Path::new("/x/caso 02-2026.docx")),
            "caso 02-2026"
        );
    }
}
