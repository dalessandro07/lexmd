//! Verificación contextual opcional con IA (interfaz compatible con OpenAI).
//!
//! Está desactivada por defecto: sólo se usa si `--ia` (CLI) o la casilla en la
//! GUI están activas **y** existen las variables de entorno:
//!
//! ```text
//! LEXMD_AI_URL    https://api.openai.com/v1/chat/completions   (o cualquier compatible)
//! LEXMD_AI_KEY    <clave>
//! LEXMD_AI_MODEL  gpt-4o-mini                                  (opcional)
//! ```
//!
//! Qué hace: detecta las líneas que **parecen** dañadas por el OCR (texto
//! espaciado letra por letra, mezcla rara de símbolos, palabras partidas) y le
//! pide al modelo que las corrija sin reescribir nada más. Si el modelo no
//! responde, la conversión sigue y se anota en el reporte: nunca se pierde el
//! texto original por un fallo de la API.

use anyhow::{anyhow, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Configuración leída del entorno.
#[derive(Debug, Clone)]
pub struct AiConfig {
    pub url: String,
    pub key: String,
    pub model: String,
}

/// Lee la configuración del entorno. `None` si falta URL o clave.
pub fn config_from_env() -> Option<AiConfig> {
    let url = std::env::var("LEXMD_AI_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())?;
    let key = std::env::var("LEXMD_AI_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty())?;
    let model = std::env::var("LEXMD_AI_MODEL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "gpt-4o-mini".to_string());
    Some(AiConfig { url, key, model })
}

/// Línea sospechosa de haber sido mal reconocida.
pub fn looks_damaged(line: &str) -> bool {
    let t = line.trim();
    if t.len() < 12 {
        return false;
    }
    // Texto "letra por letra": L A   P E R S O N A
    let spaced = Regex::new(r"(?:\b\w\s){6,}").unwrap();
    if spaced.is_match(t) {
        return true;
    }
    let no_space: Vec<char> = t.chars().filter(|c| !c.is_whitespace()).collect();
    if no_space.is_empty() {
        return false;
    }
    let raros = no_space
        .iter()
        .filter(|c| !c.is_alphanumeric() && !",.;:()[]—-–«»\"'´%°/$&*+?".contains(**c))
        .count();
    let alnum = no_space.iter().filter(|c| c.is_alphanumeric()).count();
    if (raros as f32 / no_space.len() as f32) > 0.12 {
        return true;
    }
    // Palabras de una sola letra encadenadas (OCR roto) o alfabeto perdido.
    let sueltas = t
        .split_whitespace()
        .filter(|w| w.chars().count() == 1)
        .count();
    sueltas >= 5 && (alnum as f32 / no_space.len() as f32) > 0.5
}

#[derive(Debug, Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    temperature: f32,
    messages: Vec<Msg<'a>>,
}

#[derive(Debug, Serialize)]
struct Msg<'a> {
    role: &'a str,
    content: String,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    choices: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    message: ChoiceMessage,
}

#[derive(Debug, Deserialize)]
struct ChoiceMessage {
    content: String,
}

/// Correcciones devueltas por el modelo: índice de línea -> texto nuevo.
#[derive(Debug, Deserialize)]
struct Patch {
    linea: usize,
    texto: String,
}

#[derive(Debug, Deserialize)]
struct PatchList {
    correcciones: Vec<Patch>,
}

/// Corrige las líneas sospechosas del Markdown. Devuelve el texto nuevo y
/// cuántas líneas se tocaron.
#[cfg(feature = "ai")]
pub fn verify_markdown(markdown: &str, cfg: &AiConfig) -> Result<(String, usize)> {
    let lineas: Vec<&str> = markdown.lines().collect();
    let sospechosas: Vec<(usize, &str)> = lineas
        .iter()
        .enumerate()
        .filter(|(_, l)| looks_damaged(l))
        .map(|(i, l)| (i, *l))
        .take(120)
        .collect();
    if sospechosas.is_empty() {
        return Ok((markdown.to_string(), 0));
    }

    let mut listado = String::new();
    for (i, l) in &sospechosas {
        listado.push_str(&format!("{}: {}\n", i, l));
    }

    let system = "Eres un revisor de OCR de textos jurídicos en español. Recibes líneas numeradas que \
pueden tener errores de reconocimiento. Devuelve SOLO un JSON con la forma \
{\"correcciones\":[{\"linea\":N,\"texto\":\"...\"}]}. Corrige únicamente errores evidentes de OCR \
(letras cambiadas, palabras partidas, espacios sobrantes, acentos perdidos). No resumas, no reescribas, no \
cambies el contenido jurídico y no agregues líneas que no estén. Si una línea está bien, no la incluyas.";

    let req = ChatRequest {
        model: &cfg.model,
        temperature: 0.0,
        messages: vec![
            Msg {
                role: "system",
                content: system.to_string(),
            },
            Msg {
                role: "user",
                content: listado,
            },
        ],
    };

    let resp = ureq::post(&cfg.url)
        .set("Authorization", &format!("Bearer {}", cfg.key))
        .set("Content-Type", "application/json")
        .timeout(std::time::Duration::from_secs(90))
        .send_json(serde_json::to_value(&req)?);

    let resp = match resp {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) => {
            let body = r.into_string().unwrap_or_default();
            return Err(anyhow!(
                "la API de IA respondió {code}: {}",
                body.chars().take(300).collect::<String>()
            ));
        }
        Err(e) => return Err(anyhow!("no se pudo contactar la API de IA: {e}")),
    };

    let parsed: ChatResponse = resp
        .into_json()
        .map_err(|e| anyhow!("respuesta no JSON: {e}"))?;
    let contenido = parsed
        .choices
        .first()
        .ok_or_else(|| anyhow!("la API de IA no devolvió opciones"))?
        .message
        .content
        .clone();

    let json_txt = extraer_json(&contenido);
    let patches: PatchList = serde_json::from_str(&json_txt)
        .map_err(|e| anyhow!("JSON de correcciones inválido: {e}"))?;

    let mut cambios: HashMap<usize, String> = HashMap::new();
    for p in patches.correcciones {
        if p.linea < lineas.len()
            && !p.texto.trim().is_empty()
            && p.texto.trim() != lineas[p.linea].trim()
        {
            cambios.insert(p.linea, p.texto.trim().to_string());
        }
    }
    let tocadas = cambios.len();
    let nuevo: Vec<String> = lineas
        .iter()
        .enumerate()
        .map(|(i, l)| cambios.get(&i).cloned().unwrap_or_else(|| l.to_string()))
        .collect();
    let mut out = nuevo.join("\n");
    if markdown.ends_with('\n') {
        out.push('\n');
    }
    Ok((out, tocadas))
}

/// Toma el primer objeto JSON balanceado dentro de un texto (el modelo a veces
/// envuelve la respuesta en ```json ... ```).
pub fn extraer_json(texto: &str) -> String {
    let inicio = texto.find('{');
    let fin = texto.rfind('}');
    match (inicio, fin) {
        (Some(a), Some(b)) if b > a => texto[a..=b].to_string(),
        _ => texto.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_lineas_danadas() {
        assert!(looks_damaged("L A   P E R S O N A   J U R I D I C A"));
        assert!(looks_damaged("Art. 42 ###@@@ ### $$ %%% &&&&&&& 12345"));
        assert!(!looks_damaged(
            "Artículo 42.- Toda persona tiene capacidad para ejercer sus derechos civiles."
        ));
        assert!(!looks_damaged("corto"));
    }

    #[test]
    fn extrae_json_envuelto_en_markdown() {
        let t = "```json\n{\"correcciones\":[{\"linea\":2,\"texto\":\"hola\"}]}\n```";
        assert_eq!(
            extraer_json(t),
            "{\"correcciones\":[{\"linea\":2,\"texto\":\"hola\"}]}"
        );
    }
}
