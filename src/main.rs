//! lexmd — conversor de libros jurídicos en PDF a Markdown.
//!
//! Uso rápido:
//!   lexmd convert libro.pdf            -> ./lexmd/md/libro.md (+ ./lexmd/json/)
//!   lexmd convert ./libros -o ./salida -> un .md por documento
//!   lexmd convert lote.zip             -> descomprime y convierte lo que trae
//!   lexmd inspect libro.pdf            -> diagnóstico de páginas
//!   lexmd ocr                          -> estado del motor OCR (lo instala si falta)
//!   lexmd                              -> interfaz gráfica
//!
//! Variables de entorno:
//!   LEXMD_AI_URL / LEXMD_AI_KEY / LEXMD_AI_MODEL  para la verificación con IA.

use anyhow::{anyhow, Result};
use clap::{Parser, Subcommand};
use lexmd::config::{OcrMode, Options};
use lexmd::{ocr, pipeline};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Parser, Debug)]
#[command(
    name = "lexmd",
    version,
    about = "Conversor masivo de libros jurídicos PDF a Markdown (texto, OCR y reconstrucción)"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Convierte un PDF, un documento de Office, una carpeta o un .zip a Markdown
    Convert {
        /// Archivo (pdf, docx, xlsx, pptx, html, epub, zip…) o carpeta
        input: PathBuf,
        /// Carpeta de salida; dentro se crean md/ y json/ (por defecto: <carpeta del input>/lexmd)
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// auto | off | force
        #[arg(long, default_value = "auto")]
        ocr: String,
        /// Idioma de Tesseract: spa, spa+eng, ...
        #[arg(long, default_value = "spa")]
        lang: String,
        /// Archivos en paralelo (por defecto: núcleos disponibles)
        #[arg(short, long)]
        jobs: Option<usize>,
        /// Verificación contextual con IA (requiere LEXMD_AI_URL y LEXMD_AI_KEY)
        #[arg(long)]
        ai: bool,
        /// No insertar marcadores <!-- pág. N -->
        #[arg(long)]
        no_page_markers: bool,
        /// Mostrar el detalle de cada archivo
        #[arg(short, long)]
        verbose: bool,
    },
    /// Diagnóstico: páginas totales, con texto y cuántas pedirían OCR
    Inspect { input: PathBuf },
    /// Estado del motor OCR; lo instala (Tesseract + datos de idioma) si falta
    Ocr {
        /// Idioma requerido: spa, spa+eng…
        #[arg(long, default_value = "spa")]
        lang: String,
    },
    /// Muestra el texto crudo que extrae cada página (depuración de la reconstrucción)
    Dump {
        input: PathBuf,
        /// Número de página a mostrar (1-based); por defecto, todas
        #[arg(long)]
        page: Option<u32>,
    },
    /// Abre la interfaz gráfica
    Gui,
}

fn main() {
    let cli = Cli::parse();
    let code = match run(cli) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e:#}");
            1
        }
    };
    std::process::exit(code);
}

fn run(cli: Cli) -> Result<()> {
    match cli.cmd {
        None => abrir_gui(),
        Some(Cmd::Gui) => abrir_gui(),
        Some(Cmd::Convert {
            input,
            out,
            ocr,
            lang,
            jobs,
            ai,
            no_page_markers,
            verbose,
        }) => {
            let modo = OcrMode::parse(&ocr).ok_or_else(|| {
                anyhow!("valor inválido para --ocr: {ocr} (usa auto, off o force)")
            })?;
            let opts = Options {
                ocr: modo,
                lang,
                jobs: jobs
                    .map(|j| j.max(1))
                    .unwrap_or_else(|| Options::default().jobs),
                ai,
                page_markers: !no_page_markers,
                verbose,
            };

            let out_dir = out.unwrap_or_else(|| default_out_dir(&input));
            let t0 = Instant::now();
            let reports = pipeline::convert_input(
                &input,
                &out_dir,
                &opts,
                Some(&|hecho, total, nombre| {
                    if verbose {
                        println!("[{hecho}/{total}] {nombre}");
                    }
                }),
            )?;
            let segs = t0.elapsed().as_secs_f64();
            let paginas: usize = reports.iter().map(|r| r.pages).sum();
            let con_ocr: usize = reports.iter().map(|r| r.ocr_pages).sum();
            let giradas: usize = reports.iter().map(|r| r.rotated_pages).sum();
            let chars: usize = reports.iter().map(|r| r.chars).sum();
            let ia: usize = reports.iter().map(|r| r.ai_lines_fixed).sum();

            println!();
            println!("Convertidos: {} archivo(s)", reports.len());
            println!("  Markdown: {}", lexmd::config::md_dir(&out_dir).display());
            println!(
                "  Metadatos: {}",
                lexmd::config::json_dir(&out_dir).display()
            );
            println!(
                "Páginas: {paginas} | por OCR: {con_ocr} | enderezadas: {giradas} | caracteres: {chars}"
            );
            if ia > 0 {
                println!("Líneas corregidas por IA: {ia}");
            }
            println!("Tiempo: {segs:.1} s");
            for r in &reports {
                if !r.notes.is_empty() {
                    println!("  aviso {}: {}", short_name(&r.pdf), r.notes.join("; "));
                }
                if verbose {
                    let motor = if r.pages == 0 {
                        "MarkItDown".to_string()
                    } else {
                        format!("{} pág, ocr {}", r.pages, r.ocr_pages)
                    };
                    println!(
                        "  {} | {motor} | {:.2} s -> {}",
                        short_name(&r.pdf),
                        r.seconds,
                        r.markdown
                    );
                }
            }
            Ok(())
        }
        Some(Cmd::Dump { input, page }) => {
            let textos = lexmd::extract::extract_pages(&input)?;
            for (i, t) in textos.iter().enumerate() {
                let n = (i + 1) as u32;
                if let Some(p) = page {
                    if p != n {
                        continue;
                    }
                }
                println!("=== página {n} ({} caracteres) ===", t.chars().count());
                for (j, l) in t.lines().enumerate() {
                    println!("{j:>3}| {l}");
                }
            }
            Ok(())
        }
        Some(Cmd::Ocr { lang }) => {
            for aviso in lexmd::ocr_setup::preparar(&lang) {
                println!("{aviso}");
            }
            let est = lexmd::ocr_setup::estado();
            match (&est.binario, &est.version) {
                (Some(b), v) => println!(
                    "tesseract: {} ({})",
                    b.display(),
                    v.clone().unwrap_or_else(|| "versión desconocida".into())
                ),
                (None, _) => println!("tesseract: NO disponible"),
            }
            println!(
                "idiomas: {} | datos propios: {}",
                if est.idiomas.is_empty() {
                    "(ninguno)".to_string()
                } else {
                    est.idiomas.join(", ")
                },
                est.tessdata_propio
                    .as_ref()
                    .map(|d| d.display().to_string())
                    .unwrap_or_default()
            );
            println!(
                "¿puede OCR en «{lang}»?: {}",
                if est.tiene_idioma(&lang) { "sí" } else { "no" }
            );
            Ok(())
        }
        Some(Cmd::Inspect { input }) => {
            let archivos: Vec<PathBuf> = if input.is_dir() {
                pipeline::list_soportados(&input)?
            } else {
                vec![input.clone()]
            };
            if archivos.is_empty() {
                return Err(anyhow!(
                    "no hay documentos admitidos en {}",
                    input.display()
                ));
            }
            for pdf in archivos {
                if !pdf
                    .extension()
                    .map(|e| e.to_string_lossy().eq_ignore_ascii_case("pdf"))
                    .unwrap_or(false)
                {
                    println!(
                        "{} | se convierte con MarkItDown",
                        short_name(&pdf.display().to_string())
                    );
                    continue;
                }
                let textos = lexmd::extract::extract_pages(&pdf)?;
                let con_texto = textos
                    .iter()
                    .filter(|t| !lexmd::extract::needs_ocr(t))
                    .count();
                let escaneadas = textos.len() - con_texto;
                let chars: usize = textos.iter().map(|t| lexmd::extract::alnum_count(t)).sum();
                println!(
                    "{} | {} pág | con texto: {} | para OCR: {} | caracteres: {}",
                    short_name(&pdf.display().to_string()),
                    textos.len(),
                    con_texto,
                    escaneadas,
                    chars
                );
            }
            let est = lexmd::ocr_setup::estado();
            println!(
                "tesseract: {}",
                match (&est.binario, &est.version) {
                    (Some(b), v) => format!(
                        "disponible ({}, {})",
                        b.display(),
                        v.clone().unwrap_or_default()
                    ),
                    _ => "no encontrado (se instala solo al convertir: `lexmd ocr`)".to_string(),
                }
            );
            let _ = ocr::tesseract_available();
            Ok(())
        }
    }
}

fn abrir_gui() -> Result<()> {
    #[cfg(feature = "gui")]
    {
        lexmd::gui::run().map_err(|e| anyhow!("la interfaz gráfica no pudo iniciarse: {e}"))
    }
    #[cfg(not(feature = "gui"))]
    {
        Err(anyhow!(
            "esta compilación no incluye la interfaz gráfica; use `lexmd convert <ruta>`"
        ))
    }
}

fn default_out_dir(input: &std::path::Path) -> PathBuf {
    // Los .md y los .json van en carpetas separadas dentro de la salida.
    let base = if input.is_file() {
        input.parent().unwrap_or_else(|| std::path::Path::new("."))
    } else {
        input
    };
    base.join("lexmd")
}

fn short_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}
