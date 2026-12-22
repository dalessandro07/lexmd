//! Interfaz gráfica de lexmd (egui/eframe).
//!
//! Diseño: fondo crema `#F7F7F7`, tarjetas blancas con filete tenue, rojo de
//! marca `#8A0314` reservado para el botón principal y los rótulos, tinta
//! `#241F1E` para el texto. La conversión corre en un hilo aparte y la UI sólo
//! lee el estado compartido, así la ventana nunca se congela.

use crate::config::{OcrMode, Options};
use crate::pipeline;
use eframe::egui::{self, Color32, RichText, Stroke};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

// --- Paleta de marca -------------------------------------------------------
const TINTA: Color32 = Color32::from_rgb(36, 31, 30);
const ROJO: Color32 = Color32::from_rgb(138, 3, 20);
const GRIS: Color32 = Color32::from_rgb(90, 83, 80);
const GRIS_TENUE: Color32 = Color32::from_rgb(150, 143, 140);
const CREMA: Color32 = Color32::from_rgb(247, 247, 247);
const BLANCO: Color32 = Color32::WHITE;
const HAIRLINE: Color32 = Color32::from_rgb(230, 226, 225);
const AMBAR_FONDO: Color32 = Color32::from_rgb(253, 246, 227);
const AMBAR: Color32 = Color32::from_rgb(160, 116, 6);
const VERDE: Color32 = Color32::from_rgb(24, 116, 72);

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Un archivo convertido, tal como se muestra en la lista de resultados.
struct Item {
    nombre: String,
    paginas: usize,
    ocr: usize,
    giradas: usize,
    chars: usize,
    segundos: f64,
    salida: String,
    avisos: Vec<String>,
}

/// Estado compartido entre la UI y el hilo de conversión.
struct Estado {
    corriendo: bool,
    hecho: usize,
    total: usize,
    actual: String,
    items: Vec<Item>,
    resumen: Option<String>,
    error: Option<String>,
    carpeta_salida: Option<String>,
}

impl Estado {
    fn nuevo() -> Self {
        Estado {
            corriendo: false,
            hecho: 0,
            total: 0,
            actual: String::new(),
            items: Vec::new(),
            resumen: None,
            error: None,
            carpeta_salida: None,
        }
    }
}

pub struct LexmdApp {
    entrada: String,
    salida: String,
    ocr: OcrMode,
    lang: String,
    ai: bool,
    marcadores: bool,
    logo: Option<egui::TextureHandle>,
    estado: Arc<Mutex<Estado>>,
    /// (instalación en curso, último mensaje) del motor OCR.
    ocr_estado: Arc<Mutex<(bool, Option<String>)>>,
    /// Convertir apenas se abre la ventana (argumento `--convertir`).
    auto_iniciar: bool,
}

/// Argumentos sencillos: `lexmd-gui [ruta] [--convertir]`.
fn opciones_iniciales() -> (String, bool) {
    let mut entrada = String::new();
    let mut auto = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--convertir" | "--convert" => auto = true,
            otro if !otro.starts_with('-') && entrada.is_empty() => entrada = otro.to_string(),
            _ => {}
        }
    }
    (entrada, auto)
}

impl LexmdApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        aplicar_estilo(&cc.egui_ctx);
        let (entrada, auto_iniciar) = opciones_iniciales();
        LexmdApp {
            entrada,
            salida: String::new(),
            ocr: OcrMode::Auto,
            lang: "spa".to_string(),
            ai: false,
            marcadores: true,
            logo: cargar_logo(&cc.egui_ctx),
            estado: Arc::new(Mutex::new(Estado::nuevo())),
            ocr_estado: Arc::new(Mutex::new((false, None))),
            auto_iniciar,
        }
    }

    fn ruta_entrada(&self) -> Option<PathBuf> {
        let texto = self.entrada.trim().trim_matches('"');
        if texto.is_empty() {
            None
        } else {
            Some(PathBuf::from(texto))
        }
    }

    fn carpeta_salida(&self, input: &std::path::Path) -> PathBuf {
        let salida = self.salida.trim().trim_matches('"').to_string();
        if !salida.is_empty() {
            return PathBuf::from(salida);
        }
        let base = if input.is_file() {
            input
                .parent()
                .unwrap_or_else(|| std::path::Path::new("."))
                .to_path_buf()
        } else {
            input.to_path_buf()
        };
        base.join("lexmd")
    }

    fn lanzar(&mut self) {
        let Some(input) = self.ruta_entrada() else {
            if let Ok(mut e) = self.estado.lock() {
                e.error = Some("Elige un documento o una carpeta para empezar.".to_string());
            }
            return;
        };
        if !input.exists() {
            if let Ok(mut e) = self.estado.lock() {
                e.error = Some(format!("No se encontró la ruta: {}", input.display()));
            }
            return;
        }

        let out_dir = self.carpeta_salida(&input);
        let opts = Options {
            ocr: self.ocr,
            lang: self.lang.trim().to_string(),
            ai: self.ai,
            page_markers: self.marcadores,
            ..Default::default()
        };

        let estado = Arc::clone(&self.estado);
        {
            let mut e = estado.lock().unwrap();
            *e = Estado::nuevo();
            e.corriendo = true;
            e.carpeta_salida = Some(out_dir.display().to_string());
        }

        std::thread::spawn(move || {
            let est = Arc::clone(&estado);
            let progreso = move |hecho: usize, total: usize, nombre: &str| {
                if let Ok(mut e) = est.lock() {
                    e.hecho = hecho;
                    e.total = total;
                    e.actual = nombre.to_string();
                }
            };
            let res = pipeline::convert_input(&input, &out_dir, &opts, Some(&progreso));
            let mut e = estado.lock().unwrap();
            e.corriendo = false;
            match res {
                Ok(reps) => {
                    let paginas: usize = reps.iter().map(|r| r.pages).sum();
                    let ocr: usize = reps.iter().map(|r| r.ocr_pages).sum();
                    let giradas: usize = reps.iter().map(|r| r.rotated_pages).sum();
                    let segundos: f64 = reps.iter().map(|r| r.seconds).sum();
                    e.items = reps
                        .iter()
                        .map(|r| Item {
                            nombre: nombre_corto(&r.pdf),
                            paginas: r.pages,
                            ocr: r.ocr_pages,
                            giradas: r.rotated_pages,
                            chars: r.chars,
                            segundos: r.seconds,
                            salida: r.markdown.clone(),
                            avisos: r.notes.clone(),
                        })
                        .collect();
                    e.resumen = Some(format!(
                        "{} archivo(s) · {} páginas · {} por OCR · {} enderezadas · {:.1} s",
                        reps.len(),
                        paginas,
                        ocr,
                        giradas,
                        segundos
                    ));
                }
                Err(err) => e.error = Some(format!("{err:#}")),
            }
        });
    }
}

fn nombre_corto(p: &str) -> String {
    std::path::Path::new(p)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| p.to_string())
}

/// Ajusta el estilo global: tema claro, tarjetas y tipografía del sistema.
fn aplicar_estilo(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = CREMA;
    visuals.window_fill = BLANCO;
    visuals.extreme_bg_color = BLANCO;
    visuals.override_text_color = Some(TINTA);
    visuals.widgets.inactive.bg_fill = BLANCO;
    visuals.widgets.inactive.weak_bg_fill = BLANCO;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, GRIS_TENUE);
    visuals.selection.bg_fill = ROJO.linear_multiply(0.18);
    visuals.selection.stroke = Stroke::new(1.0_f32, ROJO);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.interact_size.y = 30.0;
    ctx.set_style(style);
}

/// Carga el icono de la app como textura para la cabecera.
fn cargar_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let color = egui::ColorImage::from_rgba_unmultiplied([w, h], img.as_raw());
    Some(ctx.load_texture("lexmd-logo", color, egui::TextureOptions::LINEAR))
}

/// Icono de la ventana (barra de tareas / Alt-Tab).
fn icono_ventana() -> Option<Arc<egui::IconData>> {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = (img.width(), img.height());
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width: w,
        height: h,
    }))
}

fn tarjeta(ui: &mut egui::Ui, contenido: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(BLANCO)
        .stroke(Stroke::new(1.0_f32, HAIRLINE))
        .corner_radius(14)
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contenido(ui);
        });
}

fn rotulo(ui: &mut egui::Ui, texto: &str) {
    ui.label(
        RichText::new(texto.to_uppercase())
            .size(11.0)
            .color(ROJO)
            .strong(),
    );
}

/// Botón de opción (chip): rojo cuando está activo, blanco con filete si no.
fn chip(ui: &mut egui::Ui, activo: bool, texto: &str) -> egui::Response {
    let color_texto = if activo { BLANCO } else { TINTA };
    ui.add(
        egui::Button::new(RichText::new(texto).size(13.5).color(color_texto))
            .fill(if activo { ROJO } else { BLANCO })
            .stroke(Stroke::new(1.0_f32, if activo { ROJO } else { HAIRLINE }))
            .corner_radius(8)
            .min_size(egui::vec2(0.0, 32.0)),
    )
}

fn boton_secundario(ui: &mut egui::Ui, texto: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(texto).size(13.5).color(TINTA))
            .fill(BLANCO)
            .stroke(Stroke::new(1.0_f32, HAIRLINE))
            .corner_radius(8)
            .min_size(egui::vec2(0.0, 34.0)),
    )
}

impl eframe::App for LexmdApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.auto_iniciar {
            self.auto_iniciar = false;
            self.lanzar();
        }

        // Arrastrar y soltar sobre la ventana.
        let soltados = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(p) = soltados.iter().find_map(|f| f.path.clone()) {
            self.entrada = p.display().to_string();
        }
        let arrastrando = ctx.input(|i| !i.raw.hovered_files.is_empty());

        let (corriendo, hecho, total, actual) = {
            let e = self.estado.lock().unwrap();
            (e.corriendo, e.hecho, e.total, e.actual.clone())
        };

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(CREMA).inner_margin(0))
            .show(ctx, |ui| {
                self.cabecera(ui);
                // Al terminar, la tarjeta de resultado queda a la vista.
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(26, 20))
                        .show(ui, |ui| {
                            self.tarjeta_archivo(ui, arrastrando);
                            ui.add_space(10.0);
                            self.tarjeta_opciones(ui);
                            ui.add_space(10.0);
                            self.boton_convertir(ui, corriendo, hecho, total, &actual);
                            ui.add_space(10.0);
                            self.tarjeta_resultados(ui);
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(
                                    "Todo se procesa en tu equipo: los PDF no se envían a ningún servidor.",
                                )
                                .size(11.5)
                                .color(GRIS_TENUE),
                            );
                        });
                });
            });

        let instalando = self.ocr_estado.lock().map(|g| g.0).unwrap_or(false);
        if corriendo || instalando {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }
}

impl LexmdApp {
    fn cabecera(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(BLANCO)
            .inner_margin(egui::Margin::symmetric(26, 14))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(logo) = &self.logo {
                        ui.add(
                            egui::Image::new(egui::load::SizedTexture::new(
                                logo.id(),
                                egui::vec2(42.0, 42.0),
                            ))
                            .corner_radius(10),
                        );
                        ui.add_space(6.0);
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new("lexmd").size(24.0).strong().color(TINTA));
                        ui.label(
                            RichText::new("PDF jurídico a Markdown, con OCR")
                                .size(12.5)
                                .color(GRIS),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("v{VERSION}"))
                                .size(11.5)
                                .color(GRIS_TENUE),
                        );
                        ui.hyperlink_to(
                            RichText::new("dalessandro07/lexmd").size(11.5).color(GRIS),
                            "https://github.com/dalessandro07/lexmd",
                        );
                    });
                });
            });
        // Filete inferior de la cabecera.
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.top()),
                egui::pos2(rect.right(), rect.top() + 1.0),
            ),
            0.0,
            HAIRLINE,
        );
    }

    fn tarjeta_archivo(&mut self, ui: &mut egui::Ui, arrastrando: bool) {
        tarjeta(ui, |ui| {
            rotulo(ui, "1 · Archivo");
            ui.add_space(6.0);

            // Zona de arrastre.
            let relleno = if arrastrando {
                Color32::from_rgb(252, 240, 241)
            } else {
                Color32::from_rgb(251, 250, 249)
            };
            egui::Frame::new()
                .fill(relleno)
                .stroke(Stroke::new(
                    1.0_f32,
                    if arrastrando { ROJO } else { HAIRLINE },
                ))
                .corner_radius(10)
                .inner_margin(egui::Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(if arrastrando {
                                "Suelta el archivo, el .zip o la carpeta aquí"
                            } else {
                                "Arrastra un PDF, un Word/Excel, un .zip o una carpeta"
                            })
                            .size(14.0)
                            .color(TINTA)
                            .strong(),
                        );
                        ui.label(
                            RichText::new("o elige la ruta con los botones de abajo")
                                .size(12.0)
                                .color(GRIS_TENUE),
                        );
                    });
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if boton_secundario(ui, "Elegir archivo…").clicked() {
                    if let Some(f) = rfd::FileDialog::new()
                        .add_filter(
                            "Documentos",
                            &[
                                "pdf", "zip", "docx", "xlsx", "pptx", "html", "epub", "csv", "msg",
                                "txt",
                            ],
                        )
                        .add_filter("PDF", &["pdf"])
                        .add_filter("Paquete .zip", &["zip"])
                        .add_filter("Office", &["docx", "xlsx", "xls", "pptx"])
                        .pick_file()
                    {
                        self.entrada = f.display().to_string();
                    }
                }
                if boton_secundario(ui, "Elegir carpeta…").clicked() {
                    if let Some(d) = rfd::FileDialog::new().pick_folder() {
                        self.entrada = d.display().to_string();
                    }
                }
                if !self.entrada.trim().is_empty() && boton_secundario(ui, "Limpiar").clicked() {
                    self.entrada.clear();
                }
            });

            ui.add_space(8.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.entrada)
                    .desired_width(f32::INFINITY)
                    .hint_text("…o pega aquí la ruta: C:\\libros\\lote.zip")
                    .font(egui::TextStyle::Monospace),
            );

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Salida").size(12.0).color(GRIS));
                ui.add(
                    egui::TextEdit::singleline(&mut self.salida)
                        .desired_width(f32::INFINITY)
                        .hint_text("(opcional) carpeta de salida: dentro van md/ y json/")
                        .font(egui::TextStyle::Monospace),
                );
            });
        });
    }

    fn tarjeta_opciones(&mut self, ui: &mut egui::Ui) {
        tarjeta(ui, |ui| {
            rotulo(ui, "2 · Opciones");
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("OCR").size(13.0).color(GRIS));
                ui.add_space(4.0);
                if chip(ui, self.ocr == OcrMode::Auto, "Automático").clicked() {
                    self.ocr = OcrMode::Auto;
                }
                if chip(ui, self.ocr == OcrMode::Off, "Desactivado").clicked() {
                    self.ocr = OcrMode::Off;
                }
                if chip(ui, self.ocr == OcrMode::Force, "Forzar todo").clicked() {
                    self.ocr = OcrMode::Force;
                }
                ui.add_space(8.0);
                ui.label(RichText::new("Idioma").size(13.0).color(GRIS));
                ui.add(
                    egui::TextEdit::singleline(&mut self.lang)
                        .desired_width(64.0)
                        .font(egui::TextStyle::Monospace),
                );
            });
            ui.label(
                RichText::new(
                    "Automático reconoce sólo las páginas escaneadas; Forzar todo sirve para libros sin capa de texto.",
                )
                .size(11.5)
                .color(GRIS_TENUE),
            );

            self.fila_motor_ocr(ui);

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.marcadores, "Marcar páginas (<!-- pág. N -->)");
                let ia_lista = crate::ai::config_from_env().is_some();
                ui.add_enabled(
                    ia_lista,
                    egui::Checkbox::new(&mut self.ai, "Verificación con IA"),
                );
                if !ia_lista {
                    ui.label(
                        RichText::new("define LEXMD_AI_URL y LEXMD_AI_KEY para activarla")
                            .size(11.5)
                            .color(GRIS_TENUE),
                    );
                }
            });
        });
    }

    /// Estado del motor OCR, con botón para instalarlo sin esperar al convertido.
    fn fila_motor_ocr(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        let est = crate::ocr_setup::estado();
        let (en_curso, mensaje) = self.ocr_estado.lock().unwrap().clone();
        ui.horizontal_wrapped(|ui| {
            if en_curso {
                ui.spinner();
                ui.label(
                    RichText::new("Instalando el motor OCR (Tesseract)…")
                        .size(12.0)
                        .color(AMBAR),
                );
                return;
            }
            if est.disponible() {
                let idioma_ok = est.tiene_idioma(&self.lang);
                ui.label(
                    RichText::new(if idioma_ok {
                        "Motor OCR listo (Tesseract en el sistema)"
                    } else {
                        "Motor OCR instalado; los datos del idioma se descargan al convertir"
                    })
                    .size(12.0)
                    .color(if idioma_ok { VERDE } else { AMBAR }),
                );
            } else {
                ui.label(
                    RichText::new("Sin motor OCR: se instala solo al convertir")
                        .size(12.0)
                        .color(AMBAR),
                );
                if boton_secundario(ui, "Instalar ahora").clicked() {
                    let estado = Arc::clone(&self.ocr_estado);
                    let lang = self.lang.clone();
                    {
                        let mut g = estado.lock().unwrap();
                        g.0 = true;
                        g.1 = None;
                    }
                    std::thread::spawn(move || {
                        let avisos = crate::ocr_setup::preparar(&lang);
                        let est = crate::ocr_setup::estado();
                        let texto = if est.disponible() {
                            if avisos.is_empty() {
                                "Motor OCR listo.".to_string()
                            } else {
                                avisos.join(" · ")
                            }
                        } else {
                            avisos.join(" · ")
                        };
                        let mut g = estado.lock().unwrap();
                        g.0 = false;
                        g.1 = Some(texto);
                    });
                }
            }
            if let Some(m) = &mensaje {
                ui.label(RichText::new(m).size(11.5).color(GRIS));
            }
        });
    }

    fn boton_convertir(
        &mut self,
        ui: &mut egui::Ui,
        corriendo: bool,
        hecho: usize,
        total: usize,
        actual: &str,
    ) {
        let ancho = ui.available_width();
        let listo = self.ruta_entrada().is_some();
        let boton = ui.add_enabled(
            listo && !corriendo,
            egui::Button::new(
                RichText::new(if corriendo {
                    "Convirtiendo…"
                } else {
                    "Convertir a Markdown"
                })
                .size(16.0)
                .strong()
                .color(BLANCO),
            )
            .fill(if listo && !corriendo {
                ROJO
            } else {
                GRIS_TENUE
            })
            .corner_radius(10)
            .min_size(egui::vec2(ancho, 46.0)),
        );
        if boton.clicked() {
            self.lanzar();
        }

        if corriendo {
            ui.add_space(8.0);
            let frac = if total > 0 {
                hecho as f32 / total as f32
            } else {
                0.0
            };
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add(
                    egui::ProgressBar::new(frac)
                        .desired_width(ui.available_width() - 8.0)
                        .fill(ROJO),
                );
            });
            // El texto va aparte: dentro de la barra roja quedaría oscuro sobre rojo.
            ui.label(
                RichText::new(format!("{} de {} · {}", hecho, total, actual))
                    .size(12.0)
                    .color(GRIS),
            );
        }
    }

    fn tarjeta_resultados(&mut self, ui: &mut egui::Ui) {
        let e = self.estado.lock().unwrap();
        let hay_algo =
            e.resumen.is_some() || e.error.is_some() || !e.items.is_empty() || e.corriendo;
        if !hay_algo && e.carpeta_salida.is_none() {
            drop(e);
            tarjeta(ui, |ui| {
                rotulo(ui, "3 · Resultado");
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Aquí verás los archivos convertidos y sus cifras.")
                        .size(13.0)
                        .color(GRIS_TENUE),
                );
            });
            return;
        }

        let mut abrir_carpeta: Option<String> = None;
        tarjeta(ui, |ui| {
            rotulo(ui, "3 · Resultado");
            ui.add_space(6.0);

            if let Some(err) = &e.error {
                egui::Frame::new()
                    .fill(Color32::from_rgb(253, 240, 240))
                    .stroke(Stroke::new(1.0_f32, ROJO))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(err).size(12.5).color(ROJO));
                    });
                ui.add_space(8.0);
            }

            if let Some(r) = &e.resumen {
                ui.label(RichText::new(r).size(13.5).color(VERDE).strong());
                ui.add_space(4.0);
            }

            for it in &e.items {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&it.nombre).size(13.0).strong().color(TINTA));
                    let detalle = if it.paginas == 0 {
                        format!(
                            "· MarkItDown · {:.2} s · {} caracteres",
                            it.segundos, it.chars
                        )
                    } else {
                        format!(
                            "· {} pág · OCR {} · enderezadas {} · {:.2} s · {} caracteres",
                            it.paginas, it.ocr, it.giradas, it.segundos, it.chars
                        )
                    };
                    ui.label(RichText::new(detalle).size(12.0).color(GRIS));
                });
                ui.label(
                    RichText::new(&it.salida)
                        .size(11.0)
                        .color(GRIS_TENUE)
                        .monospace(),
                );
                for aviso in &it.avisos {
                    egui::Frame::new()
                        .fill(AMBAR_FONDO)
                        .stroke(Stroke::new(1.0_f32, AMBAR.linear_multiply(0.6)))
                        .corner_radius(6)
                        .inner_margin(egui::Margin::same(6))
                        .show(ui, |ui| {
                            ui.label(RichText::new(aviso).size(11.5).color(AMBAR));
                        });
                }
                ui.add_space(6.0);
            }

            if let Some(carpeta) = &e.carpeta_salida {
                ui.add_space(4.0);
                if boton_secundario(ui, "Abrir carpeta de salida").clicked() {
                    abrir_carpeta = Some(carpeta.clone());
                }
            }
        });
        drop(e);

        if let Some(carpeta) = abrir_carpeta {
            // Se abre la carpeta de los .md: es lo que el usuario necesita.
            let md = crate::config::md_dir(std::path::Path::new(&carpeta));
            abrir_en_el_sistema(&md.display().to_string());
        }
    }
}

/// Abre una carpeta en el explorador del sistema.
fn abrir_en_el_sistema(ruta: &str) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(ruta).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(ruta).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(ruta).spawn();
}

/// Arranca la interfaz gráfica.
pub fn run() -> Result<(), eframe::Error> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([900.0, 760.0])
        .with_min_inner_size([720.0, 560.0])
        .with_title("lexmd — PDF a Markdown");
    if let Some(icono) = icono_ventana() {
        viewport = viewport.with_icon(icono);
    }
    let opciones = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "lexmd",
        opciones,
        Box::new(|cc| Ok(Box::new(LexmdApp::new(cc)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_icono_es_un_png_valido() {
        let bytes = include_bytes!("../assets/icon.png");
        let img = image::load_from_memory(bytes).expect("icono");
        assert!(img.width() >= 256 && img.height() >= 256);
        assert_eq!(img.width(), img.height());
    }

    #[test]
    fn el_icono_de_ventana_tiene_pixeles() {
        let icono = icono_ventana().expect("icono de ventana");
        assert_eq!(icono.rgba.len(), (icono.width * icono.height * 4) as usize);
    }
}
