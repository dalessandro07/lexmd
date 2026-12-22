//! Detección e instalación automática del motor OCR (Tesseract).
//!
//! El usuario no debería instalar nada a mano: la app busca Tesseract en el
//! sistema y, si falta, lo instala con el gestor de paquetes disponible
//! (`winget` en Windows, `apt`/`dnf`/`pacman`/`zypper` en Linux, `brew` en
//! macOS) y descarga los datos de idioma (`spa.traineddata`) a su propia
//! carpeta. Si la instalación no se puede completar (permisos, sin red), la
//! conversión sigue sin OCR: nunca se pierde el Markdown.

use anyhow::{anyhow, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

/// Datos de idioma que la app puede descargar por su cuenta.
const REPO_TESSDATA: &str = "https://github.com/tesseract-ocr/tessdata/raw/main";

/// Tamaño mínimo creíble de una descarga (un `.traineddata` pesa megas; una
/// página de error, unos cientos de bytes).
const MIN_DESCARGA: u64 = 100 * 1024;

/// Lo que se sabe del motor OCR instalado.
#[derive(Debug, Clone, Default)]
pub struct EstadoOcr {
    pub binario: Option<PathBuf>,
    pub version: Option<String>,
    /// Idiomas que ve Tesseract (`tesseract --list-langs`).
    pub idiomas: Vec<String>,
    /// Carpeta propia con datos de idioma descargados por la app.
    pub tessdata_propio: Option<PathBuf>,
}

impl EstadoOcr {
    pub fn disponible(&self) -> bool {
        self.binario.is_some()
    }

    /// ¿Se puede reconocer texto en `lang` (p. ej. "spa+eng") ahora mismo?
    pub fn tiene_idioma(&self, lang: &str) -> bool {
        let pedidos: Vec<String> = lang
            .split('+')
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if pedidos.is_empty() {
            return true;
        }
        let propio = self.tessdata_propio.clone();
        pedidos.iter().all(|p| {
            self.idiomas.iter().any(|i| i.eq_ignore_ascii_case(p))
                || propio
                    .as_ref()
                    .map(|d| d.join(format!("{p}.traineddata")).is_file())
                    .unwrap_or(false)
        })
    }
}

static CACHE: OnceLock<Mutex<Option<EstadoOcr>>> = OnceLock::new();

fn cache() -> &'static Mutex<Option<EstadoOcr>> {
    CACHE.get_or_init(|| Mutex::new(None))
}

/// Olvida la detección previa (después de instalar algo hay que volver a mirar).
pub fn invalidar_cache() {
    if let Ok(mut g) = cache().lock() {
        *g = None;
    }
}

/// Ruta del ejecutable de Tesseract, si está en el sistema.
pub fn binario() -> Option<PathBuf> {
    estado().binario
}

/// Estado del motor OCR (con caché por proceso).
pub fn estado() -> EstadoOcr {
    if let Ok(g) = cache().lock() {
        if let Some(e) = g.as_ref() {
            return e.clone();
        }
    }
    let detectado = detectar();
    if let Ok(mut g) = cache().lock() {
        *g = Some(detectado.clone());
    }
    detectado
}

fn detectar() -> EstadoOcr {
    let tessdata_propio = carpeta_tessdata();
    let binario = encontrar_binario();
    let mut estado = EstadoOcr {
        binario: binario.clone(),
        version: None,
        idiomas: Vec::new(),
        tessdata_propio: Some(tessdata_propio.clone()),
    };
    if let Some(bin) = binario {
        estado.version = salida(&bin, &["--version"])
            .map(|s| s.lines().next().unwrap_or_default().trim().to_string());
        estado.idiomas = idiomas_de(&bin, &tessdata_propio);
    }
    estado
}

/// Busca `tesseract` en el PATH y en las carpetas típicas de cada sistema.
fn encontrar_binario() -> Option<PathBuf> {
    let nombre = if cfg!(windows) {
        "tesseract.exe"
    } else {
        "tesseract"
    };
    let mut candidatos: Vec<PathBuf> = Vec::new();
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            candidatos.push(dir.join(nombre));
        }
    }
    #[cfg(windows)]
    {
        for base in [
            std::env::var_os("ProgramFiles").map(PathBuf::from),
            std::env::var_os("ProgramFiles(x86)").map(PathBuf::from),
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
        ]
        .into_iter()
        .flatten()
        {
            candidatos.push(base.join("Tesseract-OCR").join("tesseract.exe"));
            candidatos.push(
                base.join("Programs")
                    .join("Tesseract-OCR")
                    .join("tesseract.exe"),
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        candidatos.push(PathBuf::from("/opt/homebrew/bin/tesseract"));
        candidatos.push(PathBuf::from("/usr/local/bin/tesseract"));
        candidatos.push(PathBuf::from("/opt/local/bin/tesseract"));
    }
    candidatos.push(PathBuf::from("/usr/bin/tesseract"));
    candidatos.push(PathBuf::from("/usr/local/bin/tesseract"));
    candidatos.into_iter().find(|c| c.is_file()).or_else(|| {
        // Último recurso: que el shell lo resuelva.
        salida(Path::new(nombre), &["--version"]).map(|_| PathBuf::from(nombre))
    })
}

fn salida(bin: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new(bin).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let mut texto = String::from_utf8_lossy(&out.stdout).to_string();
    if texto.trim().is_empty() {
        texto = String::from_utf8_lossy(&out.stderr).to_string();
    }
    Some(texto)
}

fn idiomas_de(bin: &Path, tessdata_propio: &Path) -> Vec<String> {
    let mut idiomas: Vec<String> = Vec::new();
    let mut recolectar = |texto: String| {
        for linea in texto.lines() {
            let l = linea.trim();
            if l.is_empty() || l.starts_with("List of available") {
                continue;
            }
            idiomas.push(l.to_string());
        }
    };
    if let Some(t) = salida(bin, &["--list-langs"]) {
        recolectar(t);
    }
    if let Some(propio) = salida(
        bin,
        &[
            "--tessdata-dir",
            &tessdata_propio.to_string_lossy(),
            "--list-langs",
        ],
    ) {
        recolectar(propio);
    }
    idiomas.sort();
    idiomas.dedup();
    idiomas
}

/// Carpeta de la app para datos de idioma descargados.
pub fn carpeta_tessdata() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Library/Application Support"))
            .unwrap_or_else(std::env::temp_dir)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .unwrap_or_else(std::env::temp_dir)
    };
    base.join("lexmd").join("tessdata")
}

/// Prepara el OCR una sola vez por proceso y devuelve lo que tuvo que hacer
/// (para avisarlo en la consola y en la interfaz). No falla: si no se puede
/// instalar, devuelve el motivo como mensaje y la conversión sigue sin OCR.
pub fn preparar(lang: &str) -> Vec<String> {
    static PREPARADO: OnceLock<Vec<String>> = OnceLock::new();
    PREPARADO
        .get_or_init(|| {
            let mut avisos = Vec::new();
            let est = estado();
            if !est.disponible() {
                avisos.push("Tesseract no está instalado; instalándolo…".to_string());
                if let Err(e) = instalar_tesseract() {
                    avisos.push(format!(
                        "no se pudo instalar Tesseract automáticamente: {e}"
                    ));
                    return avisos;
                }
                invalidar_cache();
                if estado().disponible() {
                    avisos.push("Tesseract instalado.".to_string());
                }
            }
            if let Some(bin) = estado().binario {
                match asegurar_idiomas(&bin, lang) {
                    Ok(bajados) if !bajados.is_empty() => {
                        avisos.push(format!(
                            "datos de idioma OCR descargados: {}",
                            bajados.join(", ")
                        ));
                    }
                    Ok(_) => {}
                    Err(e) => avisos.push(format!("datos de idioma OCR: {e}")),
                }
            }
            invalidar_cache();
            avisos
        })
        .clone()
}

/// Argumentos extra para Tesseract.
///
/// `--tessdata-dir` **reemplaza** la carpeta de datos: si se pasa cuando la
/// carpeta propia sólo tiene parte de los idiomas, Tesseract falla. Por eso se
/// pasa únicamente cuando la carpeta de la app tiene todos los pedidos.
pub fn args_tessdata(lang: &str) -> Vec<String> {
    let dir = carpeta_tessdata();
    let pedidos = idiomas_pedidos(lang);
    let propio_completo = !pedidos.is_empty() && pedidos.iter().all(|p| tiene_idioma_en(&dir, p));
    if propio_completo {
        vec![
            "--tessdata-dir".to_string(),
            dir.to_string_lossy().to_string(),
        ]
    } else {
        Vec::new()
    }
}

fn idiomas_pedidos(lang: &str) -> Vec<String> {
    lang.split('+')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn tiene_idioma_en(dir: &Path, idioma: &str) -> bool {
    let f = dir.join(format!("{idioma}.traineddata"));
    std::fs::metadata(f).map(|m| m.len()).unwrap_or(0) > MIN_DESCARGA
}

/// Idiomas que ve Tesseract sin `--tessdata-dir` (los del sistema).
fn idiomas_sistema(bin: &Path) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if let Some(t) = salida(bin, &["--list-langs"]) {
        for linea in t.lines() {
            let l = linea.trim();
            if l.is_empty() || l.starts_with("List of available") {
                continue;
            }
            v.push(l.to_lowercase());
        }
    }
    v
}

/// Deja el OCR listo para `lang`: instala Tesseract si falta y descarga los
/// datos de idioma que no estén. Devuelve la ruta del ejecutable.
pub fn asegurar(lang: &str) -> Result<PathBuf> {
    let mut est = estado();
    if est.binario.is_none() {
        instalar_tesseract()?;
        invalidar_cache();
        est = estado();
    }
    let bin = est
        .binario
        .clone()
        .ok_or_else(|| anyhow!("no se pudo instalar Tesseract en este equipo"))?;
    asegurar_idiomas(&bin, lang)?;
    invalidar_cache();
    Ok(bin)
}

/// Descarga a la carpeta de la app los datos de idioma que el sistema no tenga.
///
/// Si el Tesseract instalado ya trae todos los idiomas pedidos no se descarga
/// nada. Si falta alguno, se bajan **todos** los pedidos (más `osd`) a la
/// carpeta propia: Tesseract necesita que el `--tessdata-dir` esté completo.
pub fn asegurar_idiomas(bin: &Path, lang: &str) -> Result<Vec<String>> {
    let dir = carpeta_tessdata();
    std::fs::create_dir_all(&dir).with_context(|| format!("no se pudo crear {}", dir.display()))?;
    let pedidos = idiomas_pedidos(lang);
    if pedidos.is_empty() {
        return Ok(Vec::new());
    }
    let sistema = idiomas_sistema(bin);
    if pedidos.iter().all(|p| sistema.contains(p)) {
        return Ok(Vec::new());
    }
    let mut bajados = Vec::new();
    let mut querer: Vec<String> = pedidos.clone();
    querer.push("osd".to_string());
    for idioma in querer {
        if tiene_idioma_en(&dir, &idioma) {
            continue;
        }
        let destino = dir.join(format!("{idioma}.traineddata"));
        let url = format!("{REPO_TESSDATA}/{idioma}.traineddata");
        descargar(&url, &destino)
            .with_context(|| format!("no se pudo descargar el idioma OCR «{idioma}»"))?;
        bajados.push(idioma);
    }
    Ok(bajados)
}

/// Instala Tesseract con el gestor de paquetes del sistema.
pub fn instalar_tesseract() -> Result<()> {
    #[cfg(windows)]
    {
        instalar_windows()
    }
    #[cfg(target_os = "macos")]
    {
        instalar_macos()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        instalar_linux()
    }
}

#[cfg(windows)]
fn instalar_windows() -> Result<()> {
    // 1) winget: lo trae Windows 10/11 y no hay que fijar ninguna URL.
    if Command::new("winget").arg("--version").output().is_ok() {
        let out = Command::new("winget")
            .args([
                "install",
                "--exact",
                "--id",
                "UB-Mannheim.TesseractOCR",
                "--silent",
                "--accept-package-agreements",
                "--accept-source-agreements",
                "--disable-interactivity",
            ])
            .output()
            .context("no se pudo ejecutar winget")?;
        if out.status.success() {
            return Ok(());
        }
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if !err.contains("already installed") {
            // Sigue con el instalador oficial como plan B.
            eprintln!("[lexmd] winget no pudo instalar Tesseract: {err}");
        }
    }
    // 2) Instalador oficial de UB Mannheim, el más reciente de su carpeta.
    let listado = salida(
        Path::new("curl"),
        &["-sL", "https://digi.bib.uni-mannheim.de/tesseract/"],
    )
    .ok_or_else(|| anyhow!("sin winget y sin curl: no se puede descargar Tesseract"))?;
    let re = regex::Regex::new(r"tesseract-ocr-w64-setup-[0-9][0-9.]*(?:\.[0-9]{8})?\.exe")
        .expect("regex válida");
    let nombre = re
        .find_iter(&listado)
        .map(|m| m.as_str().to_string())
        .max()
        .ok_or_else(|| anyhow!("no se encontró el instalador de Tesseract en el servidor"))?;
    let url = format!("https://digi.bib.uni-mannheim.de/tesseract/{nombre}");
    let destino = std::env::temp_dir().join(&nombre);
    descargar(&url, &destino)?;
    // `/S` es silencioso (NSIS); `-Verb RunAs` pide elevación si hace falta.
    let ps = format!(
        "Start-Process -FilePath '{}' -ArgumentList '/S' -Verb RunAs -Wait",
        destino.display()
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
        .output()
        .context("no se pudo ejecutar el instalador de Tesseract")?;
    let _ = std::fs::remove_file(&destino);
    if !out.status.success() {
        return Err(anyhow!(
            "el instalador de Tesseract falló (se necesita permiso de administrador): {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn instalar_macos() -> Result<()> {
    if Command::new("brew").arg("--version").output().is_err() {
        return Err(anyhow!(
            "se necesita Homebrew para instalar Tesseract: https://brew.sh"
        ));
    }
    let out = Command::new("brew")
        .args(["install", "tesseract", "tesseract-lang"])
        .output()
        .context("no se pudo ejecutar brew")?;
    if !out.status.success() {
        return Err(anyhow!(
            "brew no pudo instalar Tesseract: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn instalar_linux() -> Result<()> {
    // (gestor, subcomando, paquetes del binario, paquetes del idioma español)
    let gestores: [(&str, &str, &[&str], &[&str]); 5] = [
        (
            "apt-get",
            "install",
            &["tesseract-ocr"],
            &["tesseract-ocr-spa"],
        ),
        (
            "dnf",
            "install",
            &["tesseract"],
            &["tesseract-langpack-spa"],
        ),
        ("pacman", "-S", &["tesseract"], &["tesseract-data-spa"]),
        (
            "zypper",
            "install",
            &["tesseract-ocr"],
            &["tesseract-ocr-traineddata-spanish"],
        ),
        (
            "apk",
            "add",
            &["tesseract-ocr"],
            &["tesseract-ocr-data-spa"],
        ),
    ];
    let existe = |prog: &str| {
        Command::new("which")
            .arg(prog)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    let Some((gestor, sub, base, spa)) = gestores.into_iter().find(|(g, _, _, _)| existe(g)) else {
        return Err(anyhow!(
            "no se encontró un gestor de paquetes conocido para instalar Tesseract"
        ));
    };
    let mut orden: Vec<String> = vec![gestor.to_string(), sub.to_string()];
    if sub == "install" {
        orden.push("-y".to_string());
    }
    orden.extend(base.iter().map(|s| s.to_string()));
    orden.extend(spa.iter().map(|s| s.to_string()));
    // pkexec pide la contraseña en una ventana gráfica; si no está, sudo directo.
    let (programa, argumentos) = if existe("pkexec") {
        ("pkexec".to_string(), orden)
    } else {
        let mut a = vec!["-n".to_string()];
        a.extend(orden);
        ("sudo".to_string(), a)
    };
    let out = Command::new(&programa)
        .args(&argumentos)
        .output()
        .with_context(|| format!("no se pudo ejecutar {programa} {gestor}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "no se pudo instalar Tesseract con {gestor} (se necesita permiso de administrador): {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

/// Descarga `url` en `destino` con las herramientas del sistema (curl/powershell).
pub fn descargar(url: &str, destino: &Path) -> Result<()> {
    if let Some(padre) = destino.parent() {
        std::fs::create_dir_all(padre).ok();
    }
    let parcial = destino.with_extension("part");
    // `-f`: un 404 del servidor tiene que fallar, no guardarse como si fuera el archivo.
    let ok = Command::new("curl")
        .args(["-fsSL", "--retry", "2", "-o"])
        .arg(&parcial)
        .arg(url)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    #[cfg(windows)]
    let ok = ok
        || Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!(
                    "Invoke-WebRequest -Uri '{}' -OutFile '{}' -UseBasicParsing",
                    url,
                    parcial.display()
                ),
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
    if !ok {
        let _ = std::fs::remove_file(&parcial);
        return Err(anyhow!("no se pudo descargar {url}"));
    }
    let tam = std::fs::metadata(&parcial).map(|m| m.len()).unwrap_or(0);
    if tam < MIN_DESCARGA {
        let _ = std::fs::remove_file(&parcial);
        return Err(anyhow!("la descarga de {url} quedó vacía"));
    }
    std::fs::rename(&parcial, destino)
        .with_context(|| format!("no se pudo guardar {}", destino.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconoce_idiomas_del_lang_pedido() {
        let est = EstadoOcr {
            binario: Some(PathBuf::from("tesseract")),
            version: None,
            idiomas: vec!["eng".into(), "osd".into(), "spa".into()],
            tessdata_propio: None,
        };
        assert!(est.disponible());
        assert!(est.tiene_idioma("spa"));
        assert!(est.tiene_idioma("spa+eng"));
        assert!(!est.tiene_idioma("spa+deu"));
        assert!(est.tiene_idioma(""));
    }

    #[test]
    fn carpeta_de_tessdata_es_propia_de_la_app() {
        let dir = carpeta_tessdata();
        assert!(
            dir.ends_with(Path::new("lexmd").join("tessdata")),
            "{dir:?}"
        );
    }
}
