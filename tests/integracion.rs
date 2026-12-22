//! Pruebas de integración: convierten PDFs reales del repositorio.
//!
//! `codigo_civil.pdf` trae capa de texto (3 páginas).
//! `escaneado.pdf` son dos imágenes, la segunda girada 90° (necesita OCR).

use lexmd::config::{OcrMode, Options};
use lexmd::pipeline;
use std::path::PathBuf;

fn fixture(nombre: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(nombre)
}

fn dir_salida(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lexmd-it-{}-{tag}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    d
}

#[test]
fn convierte_un_pdf_con_texto() {
    let out = dir_salida("texto");
    let opts = Options {
        ocr: OcrMode::Off,
        page_markers: true,
        ..Default::default()
    };

    let rep =
        pipeline::convert_file(&fixture("codigo_civil.pdf"), &out, &opts).expect("conversión");
    assert_eq!(rep.pages, 3);
    assert_eq!(rep.ocr_pages, 0);

    let md = std::fs::read_to_string(&rep.markdown).expect("markdown escrito");
    assert!(md.starts_with("# codigo_civil"), "{md}");
    assert!(md.contains("<!-- pág. 1 -->"), "{md}");
    assert!(md.contains("Artículo 42"), "{md}");
    assert!(md.contains("Artículo 1969"), "{md}");
    // El artículo 43 viene cortado con guion en el PDF: debe quedar unido.
    assert!(md.contains("manera"), "{md}");
    assert!(!md.contains("mane-"), "{md}");
    // Metadatos junto al markdown
    let meta = std::fs::read_to_string(format!("{}.lexmd.json", rep.markdown)).expect("metadatos");
    assert!(meta.contains("\"pages\": 3"), "{meta}");

    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn convierte_un_pdf_escaneado_con_ocr() {
    // Si Tesseract no está instalado, la conversión debe terminar igual (con
    // aviso) en vez de fallar: eso también es parte del contrato.
    let out = dir_salida("escaneado");
    let opts = Options {
        ocr: OcrMode::Auto,
        lang: "spa".to_string(),
        ..Default::default()
    };

    let rep = pipeline::convert_file(&fixture("escaneado.pdf"), &out, &opts).expect("conversión");
    assert_eq!(rep.pages, 2);

    let md = std::fs::read_to_string(&rep.markdown).expect("markdown escrito");
    assert!(md.contains("<!-- pág. 1 -->"), "{md}");

    if lexmd::ocr::tesseract_available() {
        // Con Tesseract: las dos páginas son imágenes, así que pasan por OCR.
        assert_eq!(rep.ocr_pages, 2, "notas: {:?}", rep.notes);
        // La segunda página está girada 90°: debe enderezarse.
        assert_eq!(rep.rotated_pages, 1, "notas: {:?}", rep.notes);
        let minusculas = md.to_lowercase();
        assert!(
            minusculas.contains("artículo 1969") || minusculas.contains("articulo 1969"),
            "{md}"
        );
    } else {
        assert!(
            rep.notes.iter().any(|n| n.contains("OCR")),
            "{:?}",
            rep.notes
        );
    }

    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn convierte_una_carpeta_en_paralelo() {
    let out = dir_salida("carpeta");
    let opts = Options {
        ocr: OcrMode::Off, // rápido: no depende de Tesseract
        jobs: 2,
        ..Default::default()
    };

    let reports = pipeline::convert_input(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures"),
        &out,
        &opts,
        None,
    )
    .expect("lote");
    assert_eq!(
        reports.len(),
        2,
        "{:?}",
        reports.iter().map(|r| &r.pdf).collect::<Vec<_>>()
    );
    for r in &reports {
        assert!(std::path::Path::new(&r.markdown).exists(), "{}", r.markdown);
    }
    let _ = std::fs::remove_dir_all(&out);
}
