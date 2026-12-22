//! Orquestación: de un PDF, un documento de Office o un `.zip` a Markdown.
//!
//! Los PDF pasan por el motor propio (capa de texto + OCR + reconstrucción
//! documental). Word, Excel, PowerPoint, HTML, EPUB, correo `.msg`, CSV, XML o
//! JSON pasan por MarkItDown (`crate::markitdown`). Un `.zip` se descomprime y
//! se convierte archivo por archivo.
//!
//! En disco queda:
//! ```text
//! <salida>/md/…    los .md que el usuario necesita
//! <salida>/json/…  los metadatos del lote (auditoría)
//! ```

use crate::config::{
    json_dir, md_dir, output_md_path, output_meta_path, stem_de, OcrMode, Options,
};
use crate::extract;
use crate::markdown::{self, Page, Source};
use crate::{markitdown, ocr, ocr_setup, paquete};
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

/// Extensiones de entrada admitidas.
fn soportado(path: &Path) -> bool {
    es_pdf(path) || markitdown::soportado(path)
}

fn es_pdf(path: &Path) -> bool {
    path.extension()
        .map(|e| e.to_string_lossy().eq_ignore_ascii_case("pdf"))
        .unwrap_or(false)
}

/// Lista los documentos soportados de una carpeta, **incluidas sus subcarpetas**.
///
/// Una carpeta de expedientes casi nunca es plana: el PDF de cada caso vive en su
/// propia subcarpeta. Si no se recorre, la conversión procesa sólo el archivo
/// suelto de arriba y el resto desaparece sin aviso.
pub fn list_soportados(dir: &Path) -> Result<Vec<PathBuf>> {
    if !dir.exists() {
        return Err(anyhow!("no existe la carpeta {}", dir.display()));
    }
    std::fs::read_dir(dir)
        .with_context(|| format!("no se pudo leer la carpeta {}", dir.display()))?;
    let mut v = Vec::new();
    let mut pendientes = vec![dir.to_path_buf()];
    while let Some(d) = pendientes.pop() {
        let Ok(entradas) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entradas.flatten() {
            let p = e.path();
            if p.is_dir() {
                pendientes.push(p);
            } else if soportado(&p) {
                v.push(p);
            }
        }
    }
    v.sort();
    Ok(v)
}

/// Subcarpeta relativa de un archivo dentro de la raíz (vacía si está en la raíz).
fn relativa_de(archivo: &Path, raiz: &Path) -> PathBuf {
    archivo
        .strip_prefix(raiz)
        .ok()
        .and_then(|r| r.parent())
        .map(|r| r.to_path_buf())
        .unwrap_or_default()
}

/// Añade a la cola un archivo (o el contenido de un `.zip`), con su subcarpeta.
fn encolar(
    entrada: &Path,
    out_dir: &Path,
    rel: &Path,
    out: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<()> {
    if paquete::es_zip(entrada) {
        let destino = out_dir.join("extraido").join(stem_de(entrada));
        let _ = std::fs::remove_dir_all(&destino);
        paquete::extraer(entrada, &destino)?;
        for p in list_soportados(&destino)? {
            out.push((p.clone(), rel.join(relativa_de(&p, &destino))));
        }
        return Ok(());
    }
    if soportado(entrada) {
        out.push((entrada.to_path_buf(), rel.to_path_buf()));
    }
    Ok(())
}

/// Recorre una carpeta y sus subcarpetas, saltándose la carpeta de salida.
fn recorrer(
    dir: &Path,
    raiz: &Path,
    out_dir: &Path,
    out_canon: Option<&Path>,
    out: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<()> {
    for entrada in std::fs::read_dir(dir)
        .with_context(|| format!("no se pudo leer la carpeta {}", dir.display()))?
        .flatten()
    {
        let p = entrada.path();
        let es_salida = p.starts_with(out_dir)
            || out_canon
                .and_then(|c| std::fs::canonicalize(&p).ok().map(|pc| pc == c))
                .unwrap_or(false);
        if es_salida {
            continue;
        }
        if p.is_dir() {
            recorrer(&p, raiz, out_dir, out_canon, out)?;
        } else {
            let rel = relativa_de(&p, raiz);
            encolar(&p, out_dir, &rel, out)?;
        }
    }
    Ok(())
}

/// Convierte un PDF a Markdown (capa de texto + OCR cuando hace falta).
pub fn convert_file(pdf: &Path, out_dir: &Path, opts: &Options) -> Result<ConvertReport> {
    convert_pdf_en(pdf, out_dir, opts, Path::new(""))
}

fn convert_pdf_en(pdf: &Path, out_dir: &Path, opts: &Options, rel: &Path) -> Result<ConvertReport> {
    let t0 = Instant::now();
    let mut notes: Vec<String> = Vec::new();

    let texts = extract::extract_pages(pdf)?;
    let total_pages = texts.len();

    // Antes de prometer OCR: ¿hay motor? Si falta, la app lo instala (Tesseract
    // + datos de idioma). Si aun así no se puede, se convierte sin OCR.
    let hay_ocr = if opts.ocr != OcrMode::Off && total_pages > 0 {
        notes.extend(ocr_setup::preparar(&opts.lang));
        let est = ocr_setup::estado();
        if !est.disponible() {
            notes.push("se convierte sin OCR: no hay motor OCR en este equipo".to_string());
            false
        } else if !est.tiene_idioma(&opts.lang) {
            notes.push(format!(
                "se convierte sin OCR: faltan datos del idioma «{}»",
                opts.lang
            ));
            false
        } else {
            true
        }
    } else {
        false
    };

    let mut doc: Option<lopdf::Document> = None;
    if hay_ocr {
        match lopdf::Document::load(pdf) {
            Ok(d) => doc = Some(d),
            Err(e) => notes.push(format!("no se pudo abrir el PDF para OCR: {e}")),
        }
    }

    let mut pages: Vec<Page> = Vec::with_capacity(total_pages);
    let mut ocr_pages = 0usize;
    let mut rotated_pages = 0usize;
    let mut paginas_sin_texto = 0usize;
    let mut aviso_ocr = false;

    for (idx, text) in texts.iter().enumerate() {
        let number = (idx + 1) as u32;
        let quiere_ocr = hay_ocr
            && match opts.ocr {
                OcrMode::Off => false,
                OcrMode::Auto => extract::needs_ocr(text),
                OcrMode::Force => true,
            };

        if !quiere_ocr {
            let vacia = extract::alnum_count(text) == 0;
            if vacia {
                paginas_sin_texto += 1;
            }
            pages.push(Page {
                number,
                text: text.clone(),
                source: if vacia { Source::Empty } else { Source::Text },
            });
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
                if extract::alnum_count(text) == 0 {
                    paginas_sin_texto += 1;
                }
                pages.push(Page {
                    number,
                    text: text.clone(),
                    source: Source::Text,
                });
            }
            Err(e) => {
                if !aviso_ocr {
                    notes.push(format!(
                        "OCR no disponible o fallido (página {number}: {e})"
                    ));
                    aviso_ocr = true;
                }
                if extract::alnum_count(text) == 0 {
                    paginas_sin_texto += 1;
                }
                pages.push(Page {
                    number,
                    text: text.clone(),
                    source: Source::Text,
                });
            }
        }
    }

    if paginas_sin_texto > 0 {
        notes.push(format!(
            "{paginas_sin_texto} página(s) sin texto reconocible (imágenes sin OCR)"
        ));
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

    escribir_salidas(
        pdf,
        out_dir,
        rel,
        &markdown,
        ConvertReport {
            pdf: pdf.display().to_string(),
            markdown: String::new(),
            pages: total_pages,
            ocr_pages,
            rotated_pages,
            chars: markdown.chars().count(),
            seconds: (t0.elapsed().as_secs_f64() * 100.0).round() / 100.0,
            ai_lines_fixed,
            notes,
        },
    )
}

/// Convierte un documento que no es PDF con MarkItDown.
fn convert_otro(path: &Path, out_dir: &Path, rel: &Path) -> Result<ConvertReport> {
    let t0 = Instant::now();
    let cuerpo = markitdown::convertir(path)?;
    let titulo = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Documento".to_string());
    let mut markdown = String::new();
    if !cuerpo.trim_start().starts_with("# ") {
        markdown.push_str(&format!("# {titulo}\n\n"));
    }
    markdown.push_str(&cuerpo);
    let report = ConvertReport {
        pdf: path.display().to_string(),
        markdown: String::new(),
        pages: 0,
        ocr_pages: 0,
        rotated_pages: 0,
        chars: markdown.chars().count(),
        seconds: (t0.elapsed().as_secs_f64() * 100.0).round() / 100.0,
        ai_lines_fixed: 0,
        // Se marca el motor en los metadatos: `pages = 0` ya distingue estos
        // documentos de un PDF (que siempre tiene al menos una página).
        notes: Vec::new(),
    };
    escribir_salidas(path, out_dir, rel, &markdown, report)
}

/// Escribe el `.md` y su `.json` en sus carpetas y completa el reporte.
fn escribir_salidas(
    origen: &Path,
    out_dir: &Path,
    rel: &Path,
    markdown: &str,
    mut report: ConvertReport,
) -> Result<ConvertReport> {
    let md_path = if rel.as_os_str().is_empty() {
        output_md_path(origen, out_dir)
    } else {
        md_dir(out_dir)
            .join(rel)
            .join(format!("{}.md", stem_de(origen)))
    };
    if let Some(padre) = md_path.parent() {
        std::fs::create_dir_all(padre)
            .with_context(|| format!("no se pudo crear {}", padre.display()))?;
    }
    std::fs::write(&md_path, markdown.as_bytes())
        .with_context(|| format!("no se pudo escribir {}", md_path.display()))?;

    let meta_path = if rel.as_os_str().is_empty() {
        output_meta_path(origen, out_dir)
    } else {
        json_dir(out_dir)
            .join(rel)
            .join(format!("{}.lexmd.json", stem_de(origen)))
    };
    if let Some(padre) = meta_path.parent() {
        let _ = std::fs::create_dir_all(padre);
    }
    report.markdown = md_path.display().to_string();
    let meta = serde_json::to_string_pretty(&report).unwrap_or_default();
    let _ = std::fs::write(&meta_path, meta);
    Ok(report)
}

/// Convierte un archivo, una carpeta o un `.zip`.
pub fn convert_input(
    input: &Path,
    out_dir: &Path,
    opts: &Options,
    progress: Option<Progress<'_>>,
) -> Result<Vec<ConvertReport>> {
    if !input.exists() {
        return Err(anyhow!("no existe la ruta {}", input.display()));
    }

    // (archivo, subcarpeta relativa dentro de <salida>/md)
    let mut trabajos: Vec<(PathBuf, PathBuf)> = Vec::new();

    if input.is_dir() {
        let out_canon = std::fs::canonicalize(out_dir).ok();
        recorrer(input, input, out_dir, out_canon.as_deref(), &mut trabajos)?;
    } else {
        encolar(input, out_dir, Path::new(""), &mut trabajos)?;
        if paquete::es_zip(input) && trabajos.is_empty() {
            return Err(anyhow!(
                "el zip {} no trae documentos admitidos (pdf, docx, xlsx, pptx, html, epub…)",
                input.display()
            ));
        }
    }

    if trabajos.is_empty() {
        return Err(anyhow!(
            "no hay documentos admitidos en {} ni en sus subcarpetas (pdf, docx, xlsx, pptx, html, epub o un .zip)",
            input.display()
        ));
    }

    let total = trabajos.len();
    if let Some(cb) = progress {
        cb(0, total, &format!("{total} archivo(s) en cola"));
    }

    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(opts.jobs.max(1))
        .build()
        .context("no se pudo crear el pool de hilos")?;

    let hechos = std::sync::atomic::AtomicUsize::new(0);
    let resultados: Vec<ConvertReport> = pool.install(|| {
        use rayon::prelude::*;
        trabajos
            .par_iter()
            .map(|(archivo, rel)| {
                let r = convertir_uno(archivo, out_dir, opts, rel);
                let n = hechos.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                if let Some(cb) = progress {
                    let nombre = archivo
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    cb(n, total, &nombre);
                }
                r
            })
            .collect()
    });

    let mut reports = resultados;
    reports.sort_by(|a, b| a.pdf.cmp(&b.pdf));
    if reports.iter().all(|r| r.chars == 0) {
        let detalle: Vec<String> = reports
            .iter()
            .flat_map(|r| r.notes.clone())
            .take(3)
            .collect();
        return Err(anyhow!(
            "no se pudo convertir ningún archivo: {}",
            detalle.join(" | ")
        ));
    }
    Ok(reports)
}

/// Convierte un archivo; si falla, devuelve un reporte con el motivo en `notes`
/// para que un archivo dañado no tumbe el lote entero.
fn convertir_uno(archivo: &Path, out_dir: &Path, opts: &Options, rel: &Path) -> ConvertReport {
    let res = if es_pdf(archivo) {
        convert_pdf_en(archivo, out_dir, opts, rel)
    } else {
        convert_otro(archivo, out_dir, rel)
    };
    match res {
        Ok(r) => r,
        Err(e) => ConvertReport {
            pdf: archivo.display().to_string(),
            markdown: String::new(),
            pages: 0,
            ocr_pages: 0,
            rotated_pages: 0,
            chars: 0,
            seconds: 0.0,
            ai_lines_fixed: 0,
            notes: vec![format!("no se pudo convertir: {e:#}")],
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lista_los_documentos_de_una_carpeta() {
        let dir = std::env::temp_dir().join(format!("lexmd-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("b.pdf"), b"%PDF-1.4\n").unwrap();
        std::fs::write(dir.join("a.PDF"), b"%PDF-1.4\n").unwrap();
        std::fs::write(dir.join("contrato.docx"), b"PK\x03\x04").unwrap();
        std::fs::write(dir.join("notas.txt"), b"hola").unwrap();
        let nombres: Vec<String> = list_soportados(&dir)
            .unwrap()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(
            nombres,
            vec![
                "a.PDF".to_string(),
                "b.pdf".to_string(),
                "contrato.docx".to_string(),
                "notas.txt".to_string()
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn md_y_json_van_en_carpetas_separadas() {
        let base = std::env::temp_dir().join(format!("lexmd-sal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let doc = base.join("caso.docx");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(&doc, b"<html><body><h1>Hola</h1><p>texto</p></body></html>").unwrap();
        let r = convertir_uno(&doc, &base.join("out"), &Options::default(), Path::new(""));
        let md = base.join("out").join("md").join("caso.md");
        assert_eq!(r.markdown, md.display().to_string());
        assert!(base
            .join("out")
            .join("json")
            .join("caso.lexmd.json")
            .is_file());
        // El .json no queda entre los .md, y el .md trae el contenido convertido.
        assert!(!base.join("out").join("md").join("caso.lexmd.json").exists());
        let contenido = std::fs::read_to_string(&md).unwrap();
        assert!(contenido.contains("Hola"), "{contenido}");
        assert_eq!(r.chars, contenido.chars().count());
        let _ = std::fs::remove_dir_all(&base);
    }
}
