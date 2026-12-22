//! Extracción de la capa de texto del PDF (sin OCR).
//!
//! Se usa `pdf-extract`, que internamente trabaja con `lopdf` y respeta las
//! tablas de mapeo (ToUnicode) de cada fuente. Devuelve una entrada por página,
//! que es lo que después permite decidir página por página si hace falta OCR.

use anyhow::{anyhow, Result};
use std::path::Path;

/// Nº mínimo de caracteres alfanuméricos para considerar que una página "tiene
/// texto". Por debajo de eso se asume página escaneada (imagen) y se manda a OCR.
pub const MIN_ALNUM_CHARS: usize = 40;

/// Texto de cada página del PDF, en orden.
pub fn extract_pages(path: &Path) -> Result<Vec<String>> {
    let pages = pdf_extract::extract_text_by_pages(path)
        .map_err(|e| anyhow!("no se pudo leer el texto de {}: {e}", path.display()))?;
    Ok(pages)
}

/// Cuenta caracteres alfanuméricos (lo que de verdad indica texto útil).
pub fn alnum_count(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

/// ¿La página necesita OCR? (capa de texto vacía o residual).
pub fn needs_ocr(page_text: &str) -> bool {
    alnum_count(page_text) < MIN_ALNUM_CHARS
}

/// Cuántas páginas del PDF según `lopdf` (para validar contra el extractor).
pub fn page_count(path: &Path) -> Result<usize> {
    let doc = lopdf::Document::load(path)
        .map_err(|e| anyhow!("no se pudo abrir {}: {e}", path.display()))?;
    Ok(doc.get_pages().len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decide_cuando_hace_falta_ocr() {
        assert!(needs_ocr(""));
        assert!(needs_ocr("  \n 7 \n"));
        assert!(needs_ocr("Página 12"));
        let pagina_real = "Artículo 42.- Toda persona tiene capacidad para ejercer sus derechos civiles conforme a ley.";
        assert!(!needs_ocr(pagina_real));
        assert_eq!(alnum_count("Artículo 42.-"), 10);
    }
}
