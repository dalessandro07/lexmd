//! Interfaz gráfica mínima (egui/eframe): elegir ruta, opciones y convertir.
//!
//! La conversión corre en un hilo aparte; la UI sólo lee el estado compartido
//! y repinta. Un solo archivo de estado evita bloqueos entre hilo y UI.

use eframe::egui;
use lexmd::config::{OcrMode, Options};
use lexmd::pipeline;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

struct Estado {
    corriendo: bool,
    hecho: usize,
    total: usize,
    actual: String,
    log: Vec<String>,
    resumen: Option<String>,
    error: Option<String>,
}

impl Estado {
    fn nuevo() -> Self {
        Estado {
            corriendo: false,
            hecho: 0,
            total: 0,
            actual: String::new(),
            log: Vec::new(),
            resumen: None,
            error: None,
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
    estado: Arc<Mutex<Estado>>,
}

impl LexmdApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        LexmdApp {
            entrada: String::new(),
            salida: String::new(),
            ocr: OcrMode::Auto,
            lang: "spa".to_string(),
            ai: false,
            marcadores: true,
            estado: Arc::new(Mutex::new(Estado::nuevo())),
        }
    }

    fn lanzar(&self) {
        let entrada = self.entrada.trim().to_string();
        if entrada.is_empty() {
            if let Ok(mut e) = self.estado.lock() {
                e.error = Some("Indique la ruta de un PDF o de una carpeta".to_string());
            }
            return;
        }
        let input = PathBuf::from(&entrada);
        let salida = self.salida.trim().to_string();
        let out_dir = if salida.is_empty() {
            if input.is_file() {
                input
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new("."))
                    .join("markdown")
            } else {
                input.join("markdown")
            }
        } else {
            PathBuf::from(&salida)
        };

        let opts = Options {
            ocr: self.ocr,
            lang: self.lang.clone(),
            ai: self.ai,
            page_markers: self.marcadores,
            ..Default::default()
        };

        let estado = Arc::clone(&self.estado);
        {
            let mut e = estado.lock().unwrap();
            *e = Estado::nuevo();
            e.corriendo = true;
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
                    let chars: usize = reps.iter().map(|r| r.chars).sum();
                    for r in &reps {
                        e.log.push(format!(
                            "{} | {} pág | OCR {} | giradas {} | {:.2} s -> {}",
                            nombre_corto(&r.pdf),
                            r.pages,
                            r.ocr_pages,
                            r.rotated_pages,
                            r.seconds,
                            r.markdown
                        ));
                        for n in &r.notes {
                            e.log.push(format!("  aviso: {n}"));
                        }
                    }
                    e.resumen = Some(format!(
                        "{} archivo(s) · {} páginas · {} por OCR · {} enderezadas · {} caracteres",
                        reps.len(),
                        paginas,
                        ocr,
                        giradas,
                        chars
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

impl eframe::App for LexmdApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (corriendo, hecho, total, actual) = {
            let e = self.estado.lock().unwrap();
            (e.corriendo, e.hecho, e.total, e.actual.clone())
        };

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("lexmd — PDF jurídico a Markdown");
            ui.add_space(4.0);
            ui.label("Convierte libros y expedientes en PDF a Markdown, con OCR en las páginas escaneadas y corrección de páginas giradas.");
            ui.add_space(10.0);

            egui::Grid::new("form").num_columns(2).spacing([8.0, 8.0]).show(ui, |ui| {
                ui.label("PDF o carpeta");
                ui.add(egui::TextEdit::singleline(&mut self.entrada).desired_width(f32::INFINITY).hint_text("/ruta/libro.pdf  o  /ruta/libros"));
                ui.end_row();

                ui.label("Carpeta de salida");
                ui.add(egui::TextEdit::singleline(&mut self.salida).desired_width(f32::INFINITY).hint_text("(opcional) <carpeta>/markdown"));
                ui.end_row();

                ui.label("Idioma OCR");
                ui.add(egui::TextEdit::singleline(&mut self.lang).desired_width(80.0));
                ui.end_row();
            });

            ui.add_space(8.0);
            ui.label("OCR:");
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.ocr, OcrMode::Auto, "Automático (sólo páginas escaneadas)");
                ui.radio_value(&mut self.ocr, OcrMode::Off, "Desactivado");
                ui.radio_value(&mut self.ocr, OcrMode::Force, "Forzar en todas");
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.marcadores, "Marcar páginas (<!-- pág. N -->)");
                ui.checkbox(&mut self.ai, "Verificación con IA (requiere LEXMD_AI_URL y LEXMD_AI_KEY)");
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let boton = ui.add_enabled(!corriendo, egui::Button::new("Convertir"));
                if boton.clicked() {
                    self.lanzar();
                }
                if corriendo {
                    ui.spinner();
                    if total > 0 {
                        let frac = hecho as f32 / total as f32;
                        ui.add(egui::ProgressBar::new(frac).desired_width(240.0).text(format!("{hecho}/{total}")));
                        ui.label(actual);
                    }
                }
            });

            ui.add_space(10.0);
            ui.separator();
            {
                let e = self.estado.lock().unwrap();
                if let Some(err) = &e.error {
                    ui.colored_label(egui::Color32::from_rgb(235, 90, 90), err);
                }
                if let Some(r) = &e.resumen {
                    ui.colored_label(egui::Color32::from_rgb(120, 200, 140), r);
                }
                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    for l in &e.log {
                        ui.monospace(l);
                    }
                });
            }
        });

        if corriendo {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }
}

/// Arranca la interfaz gráfica.
pub fn run() -> Result<(), eframe::Error> {
    let opciones = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([860.0, 600.0])
            .with_min_inner_size([640.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native(
        "lexmd",
        opciones,
        Box::new(|cc| Ok(Box::new(LexmdApp::new(cc)))),
    )
}
