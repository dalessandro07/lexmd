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
    // Metadatos en su propia carpeta (json/), separados de los .md
    assert!(
        rep.markdown.replace('\\', "/").contains("/md/"),
        "{}",
        rep.markdown
    );
    let meta = std::fs::read_to_string(out.join("json").join("codigo_civil.lexmd.json"))
        .expect("metadatos");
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
#[test]
fn descomprime_un_zip_y_convierte_su_contenido() {
    // Un zip con un PDF con texto y un CSV: el PDF va por el motor propio y el
    // CSV por MarkItDown; los .md salen con la estructura del zip.
    let base = dir_salida("zip");
    let zip_path = base.join("lote.zip");
    {
        let f = std::fs::File::create(&zip_path).unwrap();
        let mut w = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default();
        let pdf = std::fs::read(fixture("codigo_civil.pdf")).unwrap();
        w.start_file("expediente/demanda.pdf", o).unwrap();
        std::io::Write::write_all(&mut w, &pdf).unwrap();
        w.start_file("pagos.csv", o).unwrap();
        std::io::Write::write_all(&mut w, b"codigo,monto\n001,100\n").unwrap();
        w.start_file("__MACOSX/._basura", o).unwrap();
        std::io::Write::write_all(&mut w, b"x").unwrap();
        w.finish().unwrap();
    }

    let out = base.join("salida");
    let opts = Options {
        ocr: OcrMode::Off,
        ..Default::default()
    };
    let reports = pipeline::convert_input(&zip_path, &out, &opts, None).expect("zip");
    let mut nombres: Vec<String> = reports
        .iter()
        .map(|r| {
            std::path::Path::new(&r.markdown)
                .strip_prefix(out.join("md"))
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    nombres.sort();
    assert_eq!(nombres, vec!["expediente/demanda.md", "pagos.md"]);
    let csv_md = std::fs::read_to_string(out.join("md").join("pagos.md")).unwrap();
    assert!(csv_md.contains("monto"), "{csv_md}");
    let pdf_md =
        std::fs::read_to_string(out.join("md").join("expediente").join("demanda.md")).unwrap();
    assert!(pdf_md.contains("Artículo 1969"), "{pdf_md}");

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn convierte_un_documento_de_oficina_con_markitdown() {
    // Un .html y un .docx mínimo (paquete Office real) por MarkItDown.
    let base = dir_salida("oficina");
    let html = base.join("acta.html");
    std::fs::write(
        &html,
        "<html><body><h1>Acta de audiencia</h1><p>Se deja constancia.</p></body></html>",
    )
    .unwrap();

    let docx = base.join("escrito.docx");
    {
        let f = std::fs::File::create(&docx).unwrap();
        let mut w = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default();
        w.start_file("[Content_Types].xml", o).unwrap();
        std::io::Write::write_all(
            &mut w,
            br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
        )
        .unwrap();
        w.start_file("word/document.xml", o).unwrap();
        std::io::Write::write_all(
            &mut w,
            br#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>PRIMERO. Se presenta el escrito.</w:t></w:r></w:p></w:body></w:document>"#,
        )
        .unwrap();
        w.finish().unwrap();
    }

    let out = base.join("salida");
    let reports = pipeline::convert_input(&base, &out, &Options::default(), None).expect("lote");
    assert_eq!(
        reports.len(),
        2,
        "{:?}",
        reports.iter().map(|r| &r.pdf).collect::<Vec<_>>()
    );
    let acta = std::fs::read_to_string(out.join("md").join("acta.md")).unwrap();
    assert!(acta.contains("Acta de audiencia"), "{acta}");
    let escrito = std::fs::read_to_string(out.join("md").join("escrito.md")).unwrap();
    assert!(escrito.contains("PRIMERO"), "{escrito}");

    let _ = std::fs::remove_dir_all(&base);
}
#[test]
fn convierte_toda_la_carpeta_incluidas_las_subcarpetas() {
    // El caso que reportó un usuario: una carpeta de expedientes con un PDF en la
    // raíz y el resto dentro de subcarpetas. Antes sólo convertía el de la raíz.
    let base = dir_salida("carpeta");
    let out = base.join("salida");
    std::fs::create_dir_all(base.join("01687-2024/demanda")).unwrap();
    std::fs::create_dir_all(base.join("00002-2025/anexos")).unwrap();
    let pdf = std::fs::read(fixture("codigo_civil.pdf")).unwrap();
    std::fs::write(base.join("indice.pdf"), &pdf).unwrap();
    std::fs::write(base.join("01687-2024/demanda/escrito.pdf"), &pdf).unwrap();
    {
        let f = std::fs::File::create(base.join("00002-2025/anexos/contrato.docx")).unwrap();
        let mut w = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default();
        w.start_file("[Content_Types].xml", o).unwrap();
        std::io::Write::write_all(&mut w, br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#).unwrap();
        w.start_file("word/document.xml", o).unwrap();
        std::io::Write::write_all(&mut w, br#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>CLAUSULA PRIMERA</w:t></w:r></w:p></w:body></w:document>"#).unwrap();
        w.finish().unwrap();
    }

    let opts = Options {
        ocr: OcrMode::Off,
        ..Default::default()
    };
    let reports = pipeline::convert_input(&base, &out, &opts, None).expect("carpeta");
    let mut nombres: Vec<String> = reports
        .iter()
        .map(|r| {
            std::path::Path::new(&r.markdown)
                .strip_prefix(out.join("md"))
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    nombres.sort();
    assert_eq!(
        nombres,
        vec![
            "00002-2025/anexos/contrato.md",
            "01687-2024/demanda/escrito.md",
            "indice.md"
        ]
    );

    // Y una segunda pasada con la salida dentro de la carpeta no se convierte a sí misma.
    let otra = pipeline::convert_input(&base, &base.join("lexmd"), &opts, None).expect("2da");
    assert_eq!(
        otra.len(),
        3,
        "{:?}",
        otra.iter().map(|r| &r.pdf).collect::<Vec<_>>()
    );

    let _ = std::fs::remove_dir_all(&base);
}
