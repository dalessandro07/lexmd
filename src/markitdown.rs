//! Formatos que no son PDF: Word, Excel, PowerPoint, HTML, EPUB, correo `.msg`,
//! CSV, XML, JSON y texto.
//!
//! Se convierten con [`markitdown_core`], el port en Rust de Microsoft
//! MarkItDown: el mismo Markdown que produce la herramienta de Microsoft, sin
//! Python. Los PDF siguen por el motor propio (`extract` + `markdown` +
//! `ocr`), que entiende la estructura de los documentos jurídicos (títulos,
//! «Artículo N»), corrige páginas giradas y hace OCR.

use anyhow::{anyhow, Context, Result};
use markitdown_core::{convert, Options as MdOptions, StreamInfo};
use std::path::Path;

/// Extensiones que resuelve MarkItDown dentro de lexmd.
/// `.md` no está en la lista a propósito: ya es Markdown y reconvertirlo sólo
/// duplica los archivos que la propia app deja en `<salida>/md/`.
pub const EXTENSIONES: &[&str] = &[
    "docx", "xlsx", "xls", "pptx", "html", "htm", "epub", "msg", "csv", "tsv", "ipynb", "xml",
    "json", "txt", "rst", "log",
];

/// ¿Se puede convertir con el motor MarkItDown?
pub fn soportado(path: &Path) -> bool {
    if es_metadato_lexmd(path) {
        return false;
    }
    extension(path)
        .map(|e| EXTENSIONES.contains(&e.as_str()))
        .unwrap_or(false)
}

/// `*.lexmd.json`: los metadatos que escribe la app, no un documento de entrada.
pub fn es_metadato_lexmd(path: &Path) -> bool {
    let nombre = path
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    nombre.ends_with(".lexmd.json")
}

/// Extensión en minúsculas, sin el punto.
pub fn extension(path: &Path) -> Option<String> {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .filter(|e| !e.is_empty())
}

/// Convierte un documento a Markdown suelto (sin título ni marcadores).
pub fn convertir(path: &Path) -> Result<String> {
    let datos =
        std::fs::read(path).with_context(|| format!("no se pudo leer {}", path.display()))?;
    convertir_bytes(&datos, &path.to_string_lossy())
}

/// Igual que [`convertir`], pero desde memoria (miembros de un `.zip`).
pub fn convertir_bytes(datos: &[u8], nombre: &str) -> Result<String> {
    let info = StreamInfo::from_path(nombre);
    let opts = MdOptions::default();
    let md = convert(datos, &info, &opts).map_err(|e| anyhow!("markitdown: {e}"))?;
    Ok(limpiar(&md))
}

/// Normaliza el resultado: sin líneas en blanco repetidas ni espacios finales.
fn limpiar(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut vacias = 0usize;
    for linea in md.lines() {
        let l = linea.trim_end();
        if l.is_empty() {
            vacias += 1;
            if vacias > 1 {
                continue;
            }
        } else {
            vacias = 0;
        }
        out.push_str(l);
        out.push('\n');
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconoce_las_extensiones_que_convierte() {
        assert!(soportado(Path::new("/x/contrato.docx")));
        assert!(soportado(Path::new("/x/hoja.XLSX")));
        assert!(soportado(Path::new("/x/acta.html")));
        assert!(!soportado(Path::new("/x/demanda.pdf")));
        assert!(!soportado(Path::new("/x/foto.png")));
        assert!(!soportado(Path::new("/x/sin_extension")));
    }

    #[test]
    fn convierte_html_a_markdown() {
        let html = br#"<html><body><h1>Titulo</h1><p>Hola <b>mundo</b>.</p>
            <ul><li>uno</li><li>dos</li></ul></body></html>"#;
        let md = convertir_bytes(html, "acta.html").expect("markdown");
        assert!(md.contains("Titulo"), "{md}");
        assert!(md.contains("mundo"), "{md}");
        assert!(md.contains("uno"), "{md}");
    }

    #[test]
    fn convierte_csv_a_tabla_markdown() {
        let csv = b"codigo,cliente,monto\n001,ACME,100\n002,Beta,250\n";
        let md = convertir_bytes(csv, "pagos.csv").expect("markdown");
        assert!(md.contains('|'), "{md}");
        assert!(md.contains("ACME"), "{md}");
    }

    #[test]
    fn colapsa_lineas_en_blanco_repetidas() {
        let md = limpiar("uno\n\n\n\ndos\n");
        assert_eq!(md, "uno\n\ndos\n");
    }
}
