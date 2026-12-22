//! Reconstrucción documental: de páginas sueltas a Markdown legible.
//!
//! Todo lo de este módulo son funciones puras (sin E/S) para poder probarlas
//! con `cargo test`. El objetivo no es "embellecer" el texto sino conservar el
//! contenido fiel y darle una estructura mínima: títulos, párrafos y marcas de
//! página para poder rastrear cualquier cita hasta el PDF original.

use crate::config::Options;

/// De dónde salió el texto de una página.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Capa de texto del propio PDF.
    Text,
    /// Reconocida con OCR. `rotated` indica los grados que hubo que girar.
    Ocr { rotated: u32 },
    /// Página vacía (ni texto ni imagen aprovechable).
    Empty,
}

impl Source {
    pub fn label(&self) -> String {
        match self {
            Source::Text => "texto".to_string(),
            Source::Ocr { rotated } if *rotated > 0 => format!("ocr (girada {rotated}°)"),
            Source::Ocr { .. } => "ocr".to_string(),
            Source::Empty => "vacía".to_string(),
        }
    }
}

/// Texto ya extraído de una página.
#[derive(Debug, Clone)]
pub struct Page {
    pub number: u32,
    pub text: String,
    pub source: Source,
}

/// Normaliza espacios dentro de una línea (Tesseract y muchos PDF dejan
/// dobles espacios y espacios duros).
pub fn normalize_line(line: &str) -> String {
    let cleaned: String = line
        .chars()
        .map(|c| match c {
            '\u{00a0}' | '\u{2007}' | '\u{202f}' => ' ',
            '\u{00ad}' => '-', // guion blando: se trata como guion normal
            c => c,
        })
        .collect();
    let mut out = String::with_capacity(cleaned.len());
    let mut prev_space = false;
    for ch in cleaned.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

/// ¿La línea es sólo un número de página?
pub fn is_page_number(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() || t.len() > 5 {
        return false;
    }
    t.chars().all(|c| c.is_ascii_digit())
}

/// Proporción de caracteres "de letra" sobre el total (sin espacios).
fn letter_ratio(line: &str) -> f32 {
    let total = line.chars().filter(|c| !c.is_whitespace()).count();
    if total == 0 {
        return 0.0;
    }
    let letters = line
        .chars()
        .filter(|c| c.is_alphabetic() && !c.is_whitespace())
        .count();
    letters as f32 / total as f32
}

/// Devuelve el nivel de encabezado (1-3) si la línea parece un título.
pub fn heading_level(line: &str) -> Option<u8> {
    let t = line.trim();
    if t.len() < 3 || t.len() > 120 {
        return None;
    }
    if t.ends_with('.') || t.ends_with(',') || t.ends_with(';') {
        return None;
    }
    let upper = t.to_uppercase();
    let first_word = upper
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| !c.is_alphabetic());

    // "CAPÍTULO II", "TÍTULO PRELIMINAR", "LIBRO PRIMERO", "PARTE GENERAL"
    const MAYORES: [&str; 7] = [
        "CAPITULO",
        "CAPÍTULO",
        "TITULO",
        "TÍTULO",
        "LIBRO",
        "PARTE",
        "LIBRO",
    ];
    if MAYORES
        .iter()
        .any(|k| first_word == k.trim_matches(|c: char| !c.is_alphabetic()) && t.len() <= 90)
    {
        return Some(2);
    }
    // "SECCIÓN CUARTA", "SECCION TERCERA"
    if first_word.starts_with("SECCI") && t.len() <= 90 {
        return Some(3);
    }
    // Ojo: "Artículo 42.- ..." NO es un encabezado, es el inicio del párrafo
    // del artículo. Se trata en `article_prefix`. Ver la nota del módulo.
    if article_prefix(t).is_some() {
        return None;
    }
    // Todo en mayúsculas y corto: título de sección o de materia.
    if t.len() <= 70 && upper == t && letter_ratio(t) > 0.6 && !is_page_number(t) {
        let words = t.split_whitespace().count();
        if words <= 8 {
            return Some(3);
        }
    }
    None
}

/// Detecta el arranque de un artículo y devuelve la longitud del prefijo
/// ("Artículo 42.-", "ARTÍCULO 12°", "Art. 7").
pub fn article_prefix(line: &str) -> Option<usize> {
    let t = line.trim_start();
    let upper = t.to_uppercase();
    let heads = ["ARTÍCULO", "ARTICULO", "ART."];
    for h in heads {
        if !upper.starts_with(h) {
            continue;
        }
        let mut it = t.char_indices().skip(h.chars().count()).peekable();
        // Saltar el espacio entre la palabra y el número ("Artículo 42").
        while let Some(&(_, c)) = it.peek() {
            if c.is_whitespace() {
                it.next();
            } else {
                break;
            }
        }
        // Consumir dígitos y la puntuación que cierra el número ("42.-", "12°").
        let mut fin: Option<usize> = None;
        for (i, c) in it {
            if c.is_ascii_digit() || matches!(c, '°' | 'º' | '-' | '–' | '.' | ')') {
                fin = Some(i + c.len_utf8());
            } else {
                break;
            }
        }
        if let Some(f) = fin {
            // Un prefijo hecho sólo de puntos ("Art. .") no es un artículo.
            if t[..f].chars().any(|c| c.is_ascii_digit()) {
                return Some(f);
            }
        }
    }
    None
}

/// ¿Hay que unir la línea anterior con la siguiente sin espacio?
/// (palabra cortada con guion al final de línea).
pub fn joins_without_space(prev: &str, next: &str) -> bool {
    let p = prev.trim_end();
    if !p.ends_with('-') || p.len() < 3 {
        return false;
    }
    // Un guion entre espacios ("- ") es una lista, no una partición de palabra.
    if p.ends_with(" -") {
        return false;
    }
    let first = next.trim_start().chars().next();
    match first {
        Some(c) => c.is_lowercase(),
        None => false,
    }
}

/// ¿La línea cierra una unidad de sentido (sirve para cortar párrafo)?
pub fn ends_sentence(line: &str) -> bool {
    let t = line.trim_end();
    matches!(
        t.chars().last(),
        Some('.') | Some(':') | Some(';') | Some('?') | Some('!')
    )
}

/// ¿La línea abre un ítem enumerado o una viñeta?
pub fn starts_item(line: &str) -> bool {
    let t = line.trim_start();
    let mut chars = t.chars().peekable();
    let mut digits = 0;
    while let Some(c) = chars.peek() {
        if c.is_ascii_digit() {
            digits += 1;
            chars.next();
        } else {
            break;
        }
    }
    if digits > 0 {
        let rest: String = chars.take(3).collect();
        if rest.starts_with('.') || rest.starts_with(')') || rest.starts_with('-') {
            return true;
        }
    }
    let heads = ["- ", "* ", "• ", "a) ", "b) ", "c) ", "i. ", "ii. "];
    let bajo = t.to_lowercase();
    heads
        .iter()
        .any(|h| bajo.starts_with(h) || t.starts_with(&h.to_uppercase()))
}

/// Escapa lo mínimo para que Markdown no reinterpretе el texto.
pub fn escape_markdown(line: &str) -> String {
    let t = line.trim_start();
    if t.starts_with('#') {
        // una línea que ya empieza con # en el original es texto, no título
        return format!("\\{}", t);
    }
    if t.starts_with('>') {
        return format!("\\{}", t);
    }
    line.to_string()
}

/// Convierte las páginas en un documento Markdown.
pub fn build_markdown(title: &str, pages: &[Page], opts: &Options) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {title}\n\n"));

    for page in pages {
        // Un comentario HTML necesita su propia línea en blanco para no quedar
        // pegado al párrafo anterior (si no, el Markdown lo absorbe).
        if !out.ends_with("\n\n") {
            out.truncate(out.trim_end().len());
            out.push_str("\n\n");
        }
        if opts.page_markers {
            out.push_str(&format!("<!-- pág. {} -->\n\n", page.number));
        }
        let body = page_to_markdown(&page.text);
        if body.trim().is_empty() {
            continue;
        }
        out.push_str(&body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }

    // Compactar: nunca más de una línea en blanco seguida.
    let mut compact = String::with_capacity(out.len());
    let mut blanks = 0;
    for line in out.lines() {
        if line.trim().is_empty() {
            blanks += 1;
            if blanks > 1 {
                continue;
            }
        } else {
            blanks = 0;
        }
        compact.push_str(line.trim_end());
        compact.push('\n');
    }
    compact.trim_end().to_string() + "\n"
}

/// Reconstruye el Markdown de una sola página.
pub fn page_to_markdown(raw: &str) -> String {
    let mut out = String::new();
    let mut paragraph = String::new();
    // Texto exacto que se añadió al párrafo en la última línea procesada.
    // Guardarlo permite deshacer esa adición al unir una palabra cortada.
    let mut last_added = String::new();
    let mut prev_line: Option<String> = None;
    // La capa de texto de un PDF separa cada línea visual con una línea en
    // blanco, así que una línea en blanco NO significa fin de párrafo: se
    // decide al ver la línea siguiente (por puntuación y mayúscula).
    let mut pendiente_corte = false;

    // Un bloque de texto termina con línea en blanco; también se corta al
    // cambiar de encabezado o al aparecer una enumeración.
    let flush = |paragraph: &mut String, out: &mut String| {
        let p = paragraph.trim();
        if !p.is_empty() {
            out.push_str(&escape_markdown(p));
            out.push_str("\n\n");
        }
        paragraph.clear();
    };

    for raw_line in raw.lines() {
        let line = normalize_line(raw_line);

        if line.is_empty() || is_page_number(&line) {
            // El número de página impreso en el original no aporta al texto.
            // La línea en blanco sólo marca un corte posible: `prev_line` se
            // conserva para poder unir una palabra cortada con guion.
            if !paragraph.is_empty() {
                pendiente_corte = true;
            }
            continue;
        }

        if pendiente_corte {
            let sigue = match &prev_line {
                Some(prev) => !ends_sentence(prev) || joins_without_space(prev, &line),
                None => false,
            };
            if !sigue {
                flush(&mut paragraph, &mut out);
                prev_line = None;
                last_added.clear();
            }
            pendiente_corte = false;
        }

        if let Some(level) = heading_level(&line) {
            flush(&mut paragraph, &mut out);
            out.push_str(&format!("{} {}\n\n", "#".repeat(level as usize), line));
            prev_line = None;
            last_added.clear();
            continue;
        }

        // "Artículo 42.- ..." abre párrafo (no encabezado) y se marca en negrita
        // sólo el número para poder buscar por artículo sin ensuciar el texto.
        if let Some(cut) = article_prefix(&line) {
            flush(&mut paragraph, &mut out);
            last_added = format!("**{}**", line[..cut].trim_end());
            paragraph.push_str(&last_added);
            let rest = line[cut..].trim_start();
            if !rest.is_empty() {
                paragraph.push(' ');
                paragraph.push_str(rest);
                last_added.push(' ');
                last_added.push_str(rest);
            }
            prev_line = Some(line);
            continue;
        }

        if starts_item(&line) && !paragraph.is_empty() {
            flush(&mut paragraph, &mut out);
            last_added.clear();
        }

        match prev_line.clone() {
            Some(prev) if joins_without_space(&prev, &line) => {
                // Unir "revo-" + "lución" -> "revolución": se quita el fragmento
                // anterior y se reemplaza por su versión sin guion final.
                let cut = paragraph.len().saturating_sub(last_added.len());
                paragraph.truncate(cut);
                // El espacio que separa esto de la palabra anterior ya estaba
                // en el fragmento que acabamos de quitar: hay que reponerlo.
                let prefijo: String = last_added.chars().take_while(|c| *c == ' ').collect();
                let merged = format!(
                    "{}{}{}",
                    prefijo,
                    prev.trim_end().trim_end_matches('-'),
                    line
                );
                paragraph.push_str(&merged);
                last_added = merged;
            }
            Some(_) => {
                paragraph.push(' ');
                paragraph.push_str(&line);
                last_added = format!(" {}", line);
            }
            None => {
                paragraph.push_str(&line);
                last_added = line.clone();
            }
        }
        prev_line = Some(line);
    }
    flush(&mut paragraph, &mut out);
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_espacios_y_guion_blando() {
        assert_eq!(
            normalize_line("  Hola   mundo\u{00a0} cruel "),
            "Hola mundo cruel"
        );
        assert_eq!(normalize_line("revo\u{00ad}"), "revo-");
    }

    #[test]
    fn reconoce_numeros_de_pagina() {
        assert!(is_page_number(" 123 "));
        assert!(!is_page_number("Artículo 12"));
        assert!(!is_page_number("123456"));
    }

    #[test]
    fn detecta_encabezados() {
        assert_eq!(heading_level("CAPÍTULO II"), Some(2));
        assert_eq!(heading_level("SECCIÓN CUARTA"), Some(3));
        assert_eq!(heading_level("RESPONSABILIDAD CIVIL"), Some(3));
        assert_eq!(heading_level("el deudor responde por el daño"), None);
        assert_eq!(heading_level("CAPÍTULO II."), None);
        // Un artículo NO es encabezado: es el arranque de su párrafo.
        assert_eq!(heading_level("ARTÍCULO 79"), None);
    }

    #[test]
    fn reconoce_el_prefijo_de_articulo() {
        assert_eq!(
            article_prefix("Artículo 42.- Toda persona"),
            Some("Artículo 42.-".len())
        );
        assert_eq!(
            article_prefix("ARTÍCULO 12° Es nulo"),
            Some("ARTÍCULO 12°".len())
        );
        assert_eq!(article_prefix("Art. 7 El plazo"), Some("Art. 7".len()));
        assert_eq!(article_prefix("Artículo sin número"), None);
        assert_eq!(article_prefix("Las partes convienen"), None);
    }

    #[test]
    fn une_palabras_partidas() {
        assert!(joins_without_space("la obliga-", "ción solidaria"));
        assert!(!joins_without_space("la obliga-", "Solidaria"));
        assert!(!joins_without_space("items -", "siguientes"));
        assert!(!joins_without_space("texto sin guion", "otra línea"));
    }

    #[test]
    fn reconstruye_parrafos_y_titulos() {
        let raw = "CAPÍTULO II\nDE LA CAPACIDAD\nArtículo 42.- Toda persona tiene capacidad\npara ejercer sus derechos civiles.\n\nArtículo 43.- Es incapaz el que no puede\ndar testimonio de su voluntad.\n";
        let md = page_to_markdown(raw);
        assert!(md.contains("## CAPÍTULO II"), "{md}");
        assert!(
            md.contains(
                "**Artículo 42.-** Toda persona tiene capacidad para ejercer sus derechos civiles."
            ),
            "{md}"
        );
        assert!(md.contains("**Artículo 43.-**"), "{md}");
        // El artículo y su continuación quedan en el MISMO párrafo.
        assert!(!md.contains("\n\npara ejercer"), "{md}");
    }

    #[test]
    fn une_palabra_cortada_en_el_parrafo() {
        let md = page_to_markdown("La jurispruden-\ncia exige motivación.");
        assert!(md.contains("jurisprudencia exige"), "{md}");
        // El espacio con la palabra anterior no se debe perder al unir.
        let md2 = page_to_markdown("Es incapaz de la mane-\nra señalada en la ley.");
        assert!(md2.contains("de la manera señalada"), "{md2}");
    }

    #[test]
    fn ignorar_numeros_de_pagina() {
        let md = page_to_markdown("Texto del folio.\n\n23\n\nSigue el texto.");
        assert!(!md.contains("\n23\n"), "{md}");
        assert!(md.contains("Texto del folio."), "{md}");
    }

    #[test]
    fn arma_documento_con_marcadores() {
        let pages = vec![
            Page {
                number: 1,
                text: "Primera página.".into(),
                source: Source::Text,
            },
            Page {
                number: 2,
                text: "Segunda página.".into(),
                source: Source::Ocr { rotated: 90 },
            },
        ];
        let md = build_markdown("Código Civil", &pages, &Options::default());
        assert!(md.starts_with("# Código Civil\n"), "{md}");
        assert!(md.contains("<!-- pág. 1 -->"), "{md}");
        assert!(md.contains("<!-- pág. 2 -->"), "{md}");
        assert!(md.contains("Segunda página."), "{md}");
    }

    #[test]
    fn escapa_caracteres_de_markdown() {
        assert_eq!(escape_markdown("# no es título"), "\\# no es título");
        assert_eq!(escape_markdown("Artículo 42"), "Artículo 42");
    }
}
