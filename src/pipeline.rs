//! Orquestación: de un PDF (o una carpeta de PDFs) a Markdown + metadatos.

use crate::config::{output_md_path, output_meta_path, OcrMode, Options};
use crate::extract;
use crate::markdown::{self, Page, Source};
use crate::ocr;
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Resultado de convertir un archivo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConvertReport {
    pub pdf: String,
    pub markdown: String,
    pub pages: usize,
    pub ocr_pages: usize,
    pub rotated_pages: usize,
    pub chars: usize,
    pub seconds: f64,
    pub ai_lines_fixed: usize,
    pub notes: Vec<String>,
}

/// Aviso que se emite mientras avanza el lote (para la GUI y la CLI).
pub type Progress<'a> = &'a (dyn Fn(usize, usize, &str) + Sync);

/// Lista los PDF de una carpeta (sin recorrer subcarpetas), en orden estable.
pub fn list_pdfs(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("no se pudo leer la carpeta {}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .map(|e| e.to_string_lossy().eq_ignore_ascii_case("pdf"))
                    .unwrap_or(false)
        })
        .collect();
    v.sort();
    Ok(v)
}

/// Convierte un PDF a Markdown. Devuelve el reporte con las cifras del archivo.
pub fn convert_file(pdf: &Path, out_dir: &Path, opts: &Options) -> Result<ConvertReport> {
    let t0 = Instant::now();
    let mut notes: Vec<String> = Vec::new();

    let texts = extract::extract_pages(pdf)?;
    let total_pages = texts.len();

    let mut doc: Option<lopdf::Document> = None;
    if opts.ocr != OcrMode::Off && total_pages > 0 {
        match lopdf::Document::load(pdf) {
            Ok(d) => doc = Some(d),
            Err(e) => notes.push(format!("no se pudo abrir el PDF para OCR: {e}")),
        }
    }

    let mut pages: Vec<Page> = Vec::with_capacity(total_pages);
    let mut ocr_pages = 0usize;
    let mut rotated_pages = 0usize;

    for (idx, text) in texts.iter().enumerate() {
        let number = (idx + 1) as u32;
        let quiere_ocr = match opts.ocr {
            OcrMode::Off => false,
            OcrMode::Auto => extract::needs_ocr(text),
            OcrMode::Force => true,
        };

        if !quiere_ocr {
            pages.push(Page {
                number,
                text: text.clone(),
                source: Source::Empty,
            });
            // Source::Text se asigna abajo si hay contenido.
            if let Some(last) = pages.last_mut() {
                last.source = if extract::alnum_count(text) > 0 {
                    Source::Text
                } else {
                    Source::Empty
                };
            }
            continue;
        }

        let ocr_result = match doc.as_ref() {
            Some(d) => ocr::ocr_page(d, number, &opts.lang),
            None => Err(anyhow!("sin acceso al PDF para OCR")),
        };

        match ocr_result {
            Ok(out) if extract::alnum_count(&out.text) > extract::alnum_count(text) => {
                ocr_pages += 1;
                if out.rotated > 0 {
                    rotated_pages += 1;
                }
                pages.push(Page {
                    number,
                    text: out.text,
                    source: Source::Ocr {
                        rotated: out.rotated,
                    },
                });
            }
            Ok(_) => {
                // El OCR no aportó más que la capa de texto: se conserva la original.
                pages.push(Page {
                    number,
                    text: text.clone(),
                    source: Source::Text,
                });
            }
            Err(e) => {
                let msg = format!("página {number}: {e}");
                if !notes.iter().any(|n| n.contains("OCR")) {
                    notes.push(format!("OCR no disponible o fallido ({msg})"));
                }
                pages.push(Page {
                    number,
                    text: text.clone(),
                    source: Source::Text,
                });
            }
        }
    }

    let title = pdf
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Documento".to_string());
    let mut markdown = markdown::build_markdown(&title, &pages, opts);
    let mut ai_lines_fixed = 0usize;

    #[cfg(feature = "ai")]
    if opts.ai {
        match crate::ai::config_from_env() {
            Some(cfg) => match crate::ai::verify_markdown(&markdown, &cfg) {
                Ok((nuevo, n)) => {
                    markdown = nuevo;
                    ai_lines_fixed = n;
                }
                Err(e) => notes.push(format!("verificación por IA falló: {e}")),
            },
            None => notes
                .push("verificación por IA pedida pero faltan LEXMD_AI_URL / LEXMD_AI_KEY".into()),
        }
    }
    #[cfg(not(feature = "ai"))]
    if opts.ai {
        notes.push("esta compilación no incluye la verificación por IA".into());
    }

    std::fs::create_dir_all(out_dir)
        .with_context(|| format!("no se pudo crear la carpeta {}", out_dir.display()))?;
    let md_path = output_md_path(pdf, out_dir);
    std::fs::write(&md_path, markdown.as_bytes())
        .with_context(|| format!("no se pudo escribir {}", md_path.display()))?;

    let report = ConvertReport {
        pdf: pdf.display().to_string(),
        markdown: md_path.display().to_string(),
        pages: total_pages,
        ocr_pages,
        rotated_pages,
        chars: markdown.chars().count(),
        seconds: (t0.elapsed().as_secs_f64() * 100.0).round() / 100.0,
        ai_lines_fixed,
        notes,
    };

    // Metadatos junto al Markdown, para auditar el lote sin abrir cada archivo.
    let meta_path = output_meta_path(&md_path);
    let meta = serde_json::to_string_pretty(&report).unwrap_or_default();
    let _ = std::fs::write(&meta_path, meta);

    Ok(report)
}

/// Convierte un archivo o todos los PDF de una carpeta.
pub fn convert_input(
    input: &Path,
    out_dir: &Path,
    opts: &Options,
    progress: Option<Progress<'_>>,
) -> Result<Vec<ConvertReport>> {
    let archivos: Vec<PathBuf> = if input.is_dir() {
        list_pdfs(input)?
    } else if input.is_file() {
        vec![input.to_path_buf()]
    } else {
        return Err(anyhow!("no existe la ruta {}", input.display()));
    };

    if archivos.is_empty() {
        return Err(anyhow!("no hay archivos PDF en {}", input.display()));
    }

    let total = archivos.len();
    if let Some(cb) = progress {
        cb(0, total, &format!("{} archivo(s) en cola", total));
    }

    let hilos = opts.jobs.max(1);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(hilos)
        .build()
        .context("no se pudo crear el pool de hilos")?;

    let hechos = std::sync::atomic::AtomicUsize::new(0);
    let resultados: Vec<Result<ConvertReport>> = pool.install(|| {
        use rayon::prelude::*;
        archivos
            .par_iter()
            .map(|pdf| {
                let r = convert_file(pdf, out_dir, opts);
                let n = hechos.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                if let Some(cb) = progress {
                    let nombre = pdf
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    cb(n, total, &nombre);
                }
                r
            })
            .collect()
    });

    let mut ok = Vec::new();
    let mut errores = Vec::new();
    for r in resultados {
        match r {
            Ok(rep) => ok.push(rep),
            Err(e) => errores.push(e.to_string()),
        }
    }
    if !errores.is_empty() {
        return Err(anyhow!(
            "{} de {} archivo(s) fallaron: {}",
            errores.len(),
            total,
            errores.join(" | ")
        ));
    }
    ok.sort_by(|a, b| a.pdf.cmp(&b.pdf));
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lista_pdfs_de_una_carpeta() {
        let dir = std::env::temp_dir().join(format!("lexmd-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("b.pdf"), b"%PDF-1.4\n").unwrap();
        std::fs::write(dir.join("a.PDF"), b"%PDF-1.4\n").unwrap();
        std::fs::write(dir.join("notas.txt"), b"hola").unwrap();
        let lista = list_pdfs(&dir).unwrap();
        let nombres: Vec<String> = lista
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(nombres, vec!["a.PDF".to_string(), "b.pdf".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
