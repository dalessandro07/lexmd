//! Paquetes `.zip`: se descomprimen y cada documento de dentro se convierte
//! igual que si el usuario los hubiera soltado uno por uno.
//!
//! El zip se trata como lo que es —un contenedor—, no como un documento: los
//! `.md` salen por archivo, con el nombre del original.

use anyhow::{anyhow, Context, Result};
use std::path::{Component, Path, PathBuf};

/// Límites sanos para no llenar el disco con un zip malicioso.
const MAX_ENTRADA: u64 = 512 * 1024 * 1024;
const MAX_TOTAL: u64 = 4 * 1024 * 1024 * 1024;

/// ¿Es un `.zip` por su extensión?
pub fn es_zip(path: &Path) -> bool {
    path.extension()
        .map(|e| e.to_string_lossy().eq_ignore_ascii_case("zip"))
        .unwrap_or(false)
}

/// Descomprime `zip` dentro de `destino` y devuelve los archivos extraídos.
///
/// - Ignora carpetas, `__MACOSX/`, `.DS_Store` y los recursos `._*` de macOS.
/// - Descarta rutas que intenten salirse de `destino` (`..`, rutas absolutas).
pub fn extraer(zip: &Path, destino: &Path) -> Result<Vec<PathBuf>> {
    let archivo =
        std::fs::File::open(zip).with_context(|| format!("no se pudo abrir {}", zip.display()))?;
    let mut lector = zip::ZipArchive::new(archivo)
        .with_context(|| format!("no es un zip válido: {}", zip.display()))?;
    std::fs::create_dir_all(destino)
        .with_context(|| format!("no se pudo crear {}", destino.display()))?;

    let mut extraidos = Vec::new();
    let mut total: u64 = 0;

    for i in 0..lector.len() {
        let mut entrada = lector.by_index(i).context("entrada ilegible del zip")?;
        if entrada.is_dir() {
            continue;
        }
        let Some(rel) = entrada.enclosed_name().map(|p| p.to_path_buf()) else {
            continue; // ruta insegura: se ignora
        };
        if es_basura(&rel) {
            continue;
        }
        let tam = entrada.size();
        if tam > MAX_ENTRADA {
            continue;
        }
        total = total.saturating_add(tam);
        if total > MAX_TOTAL {
            return Err(anyhow!(
                "el zip descomprime más de {} GB; se canceló",
                MAX_TOTAL / 1024 / 1024 / 1024
            ));
        }
        let salida = destino.join(&rel);
        if let Some(padre) = salida.parent() {
            std::fs::create_dir_all(padre)?;
        }
        let mut out = std::fs::File::create(&salida)
            .with_context(|| format!("no se pudo escribir {}", salida.display()))?;
        std::io::copy(&mut entrada, &mut out)
            .with_context(|| format!("no se pudo extraer {}", rel.display()))?;
        extraidos.push(salida);
    }

    extraidos.sort();
    Ok(extraidos)
}

/// Carpetas y archivos que no son documentos.
fn es_basura(rel: &Path) -> bool {
    let mut partes: Vec<String> = Vec::new();
    for c in rel.components() {
        if let Component::Normal(s) = c {
            partes.push(s.to_string_lossy().to_string());
        }
    }
    if partes.is_empty() {
        return true;
    }
    for p in &partes {
        let bajo = p.to_lowercase();
        if bajo == "__macosx" {
            return true;
        }
        if bajo == ".ds_store" || bajo == "thumbs.db" || bajo.starts_with("._") {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_de_prueba(ruta: &Path, archivos: &[(&str, &[u8])]) {
        let f = std::fs::File::create(ruta).unwrap();
        let mut w = zip::ZipWriter::new(f);
        let opciones: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (nombre, datos) in archivos {
            w.start_file(*nombre, opciones).unwrap();
            w.write_all(datos).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn extrae_solo_los_documentos() {
        let dir = std::env::temp_dir().join(format!("lexmd-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip = dir.join("lote.zip");
        zip_de_prueba(
            &zip,
            &[
                ("demanda.pdf", b"%PDF-1.4\n"),
                ("anexos/contrato.docx", b"PK\x03\x04"),
                ("__MACOSX/._demanda.pdf", b"basura"),
                (".DS_Store", b"basura"),
                ("notas.txt", b"hola"),
            ],
        );

        let extraidos = extraer(&zip, &dir.join("out")).unwrap();
        let nombres: Vec<String> = extraidos
            .iter()
            .map(|p| {
                p.strip_prefix(dir.join("out"))
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(
            nombres,
            vec!["anexos/contrato.docx", "demanda.pdf", "notas.txt"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconoce_la_extension_zip() {
        assert!(es_zip(Path::new("/x/expediente.ZIP")));
        assert!(!es_zip(Path::new("/x/expediente.pdf")));
    }
}
