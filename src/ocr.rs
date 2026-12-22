//! OCR de páginas escaneadas y corrección de páginas giradas.
//!
//! Estrategia (sin dependencias nativas de renderizado):
//! 1. Del PDF se toma la imagen más grande incrustada en la página (es lo que
//!    trae un libro escaneado). Se decodifica con `image` (JPEG/PNG) o se arma
//!    a partir de los píxeles crudos cuando el flujo es FlateDecode.
//! 2. Se consulta a Tesseract el giro de la página (`--psm 0`, OSD) y, si hace
//!    falta, se rota la imagen antes de reconocer el texto.
//! 3. Se reconoce el texto con `tesseract <img> stdout -l <idioma> --psm 3`.
//!
//! Tesseract es una dependencia externa: si no está instalado, el programa lo
//! dice y continúa sin OCR (no falla la conversión).

use anyhow::{anyhow, Context, Result};
use image::DynamicImage;
use lopdf::{Document, ObjectId};
use regex::Regex;
use std::path::Path;
use std::process::Command;

/// Resultado del OCR de una página.
#[derive(Debug, Clone)]
pub struct OcrOutcome {
    pub text: String,
    /// Grados que se giró la imagen para enderezarla (0 si estaba bien).
    pub rotated: u32,
}

/// ¿Está Tesseract disponible en este equipo?
pub fn tesseract_available() -> bool {
    crate::ocr_setup::estado().disponible()
}

/// Ejecutable de Tesseract y argumentos comunes (datos de idioma de la app).
fn motor(lang: &str) -> Result<(std::path::PathBuf, Vec<String>)> {
    let bin = crate::ocr_setup::binario().ok_or_else(|| {
        anyhow!(
            "no se encontró el ejecutable `tesseract`; la app intenta instalarlo al convertir (o use --ocr off)"
        )
    })?;
    let extra = crate::ocr_setup::args_tessdata(lang);
    Ok((bin, extra))
}

/// Reconoce el texto de la página `page_no` (1-based) del documento.
pub fn ocr_page(doc: &Document, page_no: u32, lang: &str) -> Result<OcrOutcome> {
    let (bin, extra) = motor(lang)?;
    let page_id: ObjectId = *doc
        .get_pages()
        .get(&page_no)
        .ok_or_else(|| anyhow!("la página {page_no} no existe en el PDF"))?;

    let images = doc
        .get_page_images(page_id)
        .map_err(|e| anyhow!("no se pudieron leer las imágenes de la página {page_no}: {e}"))?;
    if images.is_empty() {
        return Ok(OcrOutcome {
            text: String::new(),
            rotated: 0,
        });
    }

    // La imagen más grande suele ser el escaneo completo de la página.
    let biggest = images
        .iter()
        .max_by_key(|i| i.width.saturating_mul(i.height))
        .expect("images no está vacío");
    if biggest.width < 80 || biggest.height < 80 {
        // Sellos, logos o viñetas: no valen la pena para OCR.
        return Ok(OcrOutcome {
            text: String::new(),
            rotated: 0,
        });
    }

    let img = decode_image(doc, biggest)
        .with_context(|| format!("imagen no soportada en la página {page_no}"))?;

    let tmp_dir = std::env::temp_dir();
    let stamp = format!("lexmd-{}-{}", std::process::id(), page_no);
    let raw_png = tmp_dir.join(format!("{stamp}-raw.png"));
    img.save(&raw_png)
        .context("no se pudo escribir la imagen temporal")?;

    // 1) ¿Está girada la página?
    let rotated = detect_rotation_con(&raw_png, &bin, &extra).unwrap_or(0);
    let rotada_png = if rotated != 0 {
        let fixed = rotate_image(&img, rotated);
        let path = tmp_dir.join(format!("{stamp}-rot.png"));
        fixed
            .save(&path)
            .context("no se pudo escribir la imagen rotada")?;
        path
    } else {
        raw_png.clone()
    };

    // 2) OCR
    let text = run_tesseract(&rotada_png, lang, &bin, &extra)?;

    let _ = std::fs::remove_file(&raw_png);
    if rotada_png != raw_png {
        let _ = std::fs::remove_file(&rotada_png);
    }
    Ok(OcrOutcome { text, rotated })
}

/// Ejecuta Tesseract sobre una imagen y devuelve el texto.
fn run_tesseract(img: &Path, lang: &str, bin: &Path, extra: &[String]) -> Result<String> {
    let out = Command::new(bin)
        .args(extra)
        .arg(img)
        .arg("stdout")
        .arg("-l")
        .arg(lang)
        .arg("--psm")
        .arg("3")
        .output()
        .context("no se pudo ejecutar tesseract")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("tesseract falló: {}", err.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).replace('\u{000c}', "\n"))
}

/// Consulta el detector de orientación de Tesseract (OSD).
/// Devuelve los grados que hay que girar (0/90/180/270) o `None` si no aplica.
pub fn detect_rotation(img: &Path) -> Option<u32> {
    let (bin, extra) = motor("osd").ok()?;
    detect_rotation_con(img, &bin, &extra)
}

fn detect_rotation_con(img: &Path, bin: &Path, extra: &[String]) -> Option<u32> {
    let out = Command::new(bin)
        .args(extra)
        .arg(img)
        .arg("stdout")
        .arg("--psm")
        .arg("0")
        .arg("-l")
        .arg("osd")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let re = Regex::new(r"Rotate:\s*(\d+)").ok()?;
    let caps = re.captures(&stdout)?;
    let deg: u32 = caps.get(1)?.as_str().parse().ok()?;
    match deg % 360 {
        0 => Some(0),
        90 => Some(90),
        180 => Some(180),
        270 => Some(270),
        _ => None,
    }
}

/// Gira la imagen en sentido horario los grados indicados.
pub fn rotate_image(img: &DynamicImage, degrees: u32) -> DynamicImage {
    match degrees % 360 {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img.clone(),
    }
}

/// Convierte la imagen incrustada del PDF en un `DynamicImage`.
fn decode_image(doc: &Document, info: &lopdf::xobject::PdfImage<'_>) -> Result<DynamicImage> {
    let filters: Vec<String> = info.filters.clone().unwrap_or_default();
    let es_jpeg = filters.iter().any(|f| f == "DCTDecode");

    if es_jpeg {
        return image::load_from_memory(info.content).map_err(|e| anyhow!("JPEG inválido: {e}"));
    }

    // Otros casos: stream comprimido (FlateDecode) con píxeles crudos.
    let stream = doc
        .get_object(info.id)
        .map_err(|e| anyhow!("objeto de imagen ilegible: {e}"))?
        .as_stream()
        .map_err(|e| anyhow!("el objeto no es un stream: {e}"))?;
    let data = stream
        .decompressed_content()
        .map_err(|e| anyhow!("no se pudo descomprimir la imagen: {e}"))?;

    let w = info.width as u32;
    let h = info.height as u32;
    let cs = info
        .color_space
        .clone()
        .unwrap_or_else(|| "DeviceGray".to_string());
    let bpc = info.bits_per_component.unwrap_or(8);

    match (cs.as_str(), bpc) {
        ("DeviceGray", 8) if data.len() >= (w * h) as usize => Ok(DynamicImage::ImageLuma8(
            image::GrayImage::from_raw(w, h, data[..(w * h) as usize].to_vec())
                .ok_or_else(|| anyhow!("datos grises con tamaño inesperado"))?,
        )),
        ("DeviceRGB", 8) if data.len() >= (w * h * 3) as usize => Ok(DynamicImage::ImageRgb8(
            image::RgbImage::from_raw(w, h, data[..(w * h * 3) as usize].to_vec())
                .ok_or_else(|| anyhow!("datos RGB con tamaño inesperado"))?,
        )),
        ("DeviceCMYK", 8) if data.len() >= (w * h * 4) as usize => {
            // CMYK -> RGB (aproximación estándar sin perfiles de color).
            let mut rgb = Vec::with_capacity((w * h * 3) as usize);
            for px in data.chunks_exact(4).take((w * h) as usize) {
                let (c, m, y, k) = (
                    px[0] as f32 / 255.0,
                    px[1] as f32 / 255.0,
                    px[2] as f32 / 255.0,
                    px[3] as f32 / 255.0,
                );
                let r = (1.0 - (c * (1.0 - k) + k)) * 255.0;
                let g = (1.0 - (m * (1.0 - k) + k)) * 255.0;
                let b = (1.0 - (y * (1.0 - k) + k)) * 255.0;
                rgb.push(r.round() as u8);
                rgb.push(g.round() as u8);
                rgb.push(b.round() as u8);
            }
            Ok(DynamicImage::ImageRgb8(
                image::RgbImage::from_raw(w, h, rgb)
                    .ok_or_else(|| anyhow!("datos CMYK con tamaño inesperado"))?,
            ))
        }
        ("DeviceGray", 1) => {
            // Bitonal: 1 bit por píxel, empaquetado en bytes.
            let row_bytes = (w as usize).div_ceil(8);
            let mut gray = Vec::with_capacity((w * h) as usize);
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let idx = y * row_bytes + x / 8;
                    let byte = data.get(idx).copied().unwrap_or(0);
                    let bit = (byte >> (7 - (x % 8))) & 1;
                    gray.push(if bit == 1 { 255 } else { 0 });
                }
            }
            Ok(DynamicImage::ImageLuma8(
                image::GrayImage::from_raw(w, h, gray)
                    .ok_or_else(|| anyhow!("datos bitonales con tamaño inesperado"))?,
            ))
        }
        _ => Err(anyhow!(
            "espacio de color {cs} con {bpc} bits por componente no soportado"
        )),
    }
}

/// Descarta temporales que hayan quedado de corridas interrumpidas.
pub fn cleanup_temp(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("lexmd-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;

    #[test]
    fn rota_en_sentido_horario() {
        // Imagen de 2x1: píxel izquierdo blanco, derecho negro.
        let mut img = image::GrayImage::new(2, 1);
        img.put_pixel(0, 0, image::Luma([255u8]));
        img.put_pixel(1, 0, image::Luma([0u8]));
        let d = DynamicImage::ImageLuma8(img);
        let r = rotate_image(&d, 90);
        assert_eq!(r.dimensions(), (1, 2));
        let r180 = rotate_image(&d, 180);
        assert_eq!(r180.dimensions(), (2, 1));
    }

    #[test]
    fn parsea_la_rotacion_de_osd() {
        // La regex es la misma que usa detect_rotation.
        let re = Regex::new(r"Rotate:\s*(\d+)").unwrap();
        let salida = "Orientation in degrees: 0\nRotate: 180\nOrientation confidence: 9.31\n";
        let deg: u32 = re
            .captures(salida)
            .unwrap()
            .get(1)
            .unwrap()
            .as_str()
            .parse()
            .unwrap();
        assert_eq!(deg, 180);
    }
}
