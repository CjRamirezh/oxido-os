//! El teclado de números del PIN: el de la pantalla de bloqueo y el que aparece en Ajustes
//! para ponerlo, cambiarlo o quitarlo. Las reglas (cuándo calza, cuánto se espera) están en
//! `bloqueo.rs`; aquí solo se dibuja y se va de un paso al siguiente.

use crate::bloqueo::{en_palabras, es_valido, Intento, LARGO_MAXIMO, LARGO_MINIMO};
use crate::{labeled, wallpaper, OsApp, Palette, Phase};
use egui::{pos2, vec2, Align2, Color32, Event, FontId, Id, Key, Order, Rect, Sense, Stroke, StrokeKind, Ui};

/// Para qué se está escribiendo.
#[derive(Clone, Debug, PartialEq)]
pub enum Paso {
    /// Para desbloquear la tablet.
    Entrar,
    /// El PIN de ahora, antes de cambiarlo o de quitarlo.
    ActualParaCambiar,
    ActualParaQuitar,
    /// Uno nuevo, y el mismo otra vez para no dejar puesto un error de dedo.
    Nuevo,
    Repetir(String),
}

impl Paso {
    fn titulo(&self) -> &'static str {
        match self {
            Paso::Entrar => "Escribe tu PIN",
            Paso::ActualParaCambiar | Paso::ActualParaQuitar => "Escribe el PIN de ahora",
            Paso::Nuevo => "Elige un PIN",
            Paso::Repetir(_) => "Escríbelo otra vez",
        }
    }
}

pub struct TecladoPin {
    pub paso: Paso,
    escrito: String,
    mensaje: Option<String>,
}

/// Lo que la persona hizo en este fotograma.
enum Accion {
    Listo(String),
    Volver,
}

#[derive(Clone, Copy)]
struct Colores {
    texto: Color32,
    suave: Color32,
    tecla: Color32,
    acento: Color32,
}

const TECLAS: [[&str; 3]; 4] = [["1", "2", "3"], ["4", "5", "6"], ["7", "8", "9"], ["Borrar", "0", "Listo"]];
const TECLA: egui::Vec2 = vec2(96.0, 66.0);
const ENTRE: f32 = 12.0;
/// Lo que ocupa todo: título, puntos, mensaje, teclas y «Volver».
const ALTO: f32 = 470.0;

impl TecladoPin {
    pub fn nuevo(paso: Paso) -> Self {
        TecladoPin { paso, escrito: String::new(), mensaje: None }
    }

    fn pasar_a(&mut self, paso: Paso, mensaje: Option<String>) {
        *self = TecladoPin { paso, escrito: String::new(), mensaje };
    }

    /// Dibuja el teclado centrado en `zona`. `espera`: segundos que faltan para poder intentar.
    fn dibujar(&mut self, ui: &mut Ui, zona: Rect, espera: f64, c: Colores) -> Option<Accion> {
        let mut accion = None;
        let centro = zona.center().x;
        let arriba = zona.center().y - ALTO / 2.0;
        let p = ui.painter().clone();
        p.text(pos2(centro, arriba + 14.0), Align2::CENTER_CENTER, self.paso.titulo(), FontId::proportional(22.0), c.texto);
        // Un punto por número escrito: cuántos van, no cuáles.
        let n = self.escrito.len();
        for i in 0..n.max(LARGO_MINIMO) {
            let x = centro + (i as f32 - (n.max(LARGO_MINIMO) - 1) as f32 / 2.0) * 22.0;
            let punto = pos2(x, arriba + 54.0);
            if i < n {
                p.circle_filled(punto, 6.5, c.acento);
            } else {
                p.circle_stroke(punto, 6.0, Stroke::new(1.5, c.suave));
            }
        }
        let mensaje = if espera > 0.0 { Some(format!("Demasiados intentos. Espera {}", en_palabras(espera))) } else { self.mensaje.clone() };
        if let Some(m) = mensaje {
            let r = Rect::from_center_size(pos2(centro, arriba + 88.0), vec2(zona.width().min(520.0), 24.0));
            // (Con su nombre, para quien usa un lector de pantalla.)
            ui.interact(r, Id::unique("pin_mensaje"), Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, m.clone()));
            p.text(r.center(), Align2::CENTER_CENTER, m, FontId::proportional(15.0), Color32::from_rgb(255, 170, 120));
        }

        let mut pulsadas: Vec<&str> = Vec::new();
        let ancho = TECLA.x * 3.0 + ENTRE * 2.0;
        for (f, fila) in TECLAS.iter().enumerate() {
            for (k, tecla) in fila.iter().enumerate() {
                let r = Rect::from_min_size(pos2(centro - ancho / 2.0 + k as f32 * (TECLA.x + ENTRE), arriba + 112.0 + f as f32 * (TECLA.y + ENTRE)), TECLA);
                let numero = tecla.len() == 1;
                let nombre = if numero { format!("Número {tecla}") } else { tecla.to_string() };
                let resp = labeled(ui, r, Id::unique(("pin_tecla", *tecla)), Sense::click(), nombre);
                let lista = *tecla == "Listo" && n >= LARGO_MINIMO && espera == 0.0;
                let fondo = if lista { c.acento } else { c.tecla };
                p.rect_filled(r, 16.0, if resp.is_pointer_button_down_on() { fondo.gamma_multiply(0.6) } else { fondo });
                let tinta = if espera > 0.0 { c.suave } else if lista { Color32::WHITE } else { c.texto };
                p.text(r.center(), Align2::CENTER_CENTER, *tecla, FontId::proportional(if numero { 28.0 } else { 17.0 }), tinta);
                if resp.clicked() {
                    pulsadas.push(tecla);
                }
            }
        }
        let volver = Rect::from_center_size(pos2(centro, arriba + ALTO - 22.0), vec2(140.0, 40.0));
        let resp = labeled(ui, volver, Id::unique("pin_volver"), Sense::click(), "Volver");
        p.text(volver.center(), Align2::CENTER_CENTER, "Volver", FontId::proportional(16.0), c.suave);
        if resp.clicked() {
            accion = Some(Accion::Volver);
        }

        // Lo mismo con un teclado de verdad.
        let eventos = ui.input(|i| i.events.clone());
        for e in &eventos {
            match e {
                Event::Text(t) => pulsadas.extend(t.split("").filter_map(|l| TECLAS.iter().flatten().find(|k| k.len() == 1 && **k == l).copied())),
                Event::Key { key: Key::Backspace, pressed: true, .. } => pulsadas.push("Borrar"),
                Event::Key { key: Key::Enter, pressed: true, .. } => pulsadas.push("Listo"),
                Event::Key { key: Key::Escape, pressed: true, .. } => accion = Some(Accion::Volver),
                _ => {}
            }
        }
        // Mientras corre la espera no se escribe.
        for tecla in pulsadas.into_iter().filter(|_| espera == 0.0) {
            match tecla {
                "Borrar" => {
                    self.escrito.pop();
                }
                "Listo" if !self.escrito.is_empty() => {
                    accion = Some(Accion::Listo(std::mem::take(&mut self.escrito)));
                    break;
                }
                "Listo" => {}
                numero if self.escrito.len() < LARGO_MAXIMO => {
                    self.mensaje = None;
                    self.escrito.push_str(numero);
                }
                _ => {}
            }
        }
        accion
    }
}

impl OsApp {
    /// El teclado del PIN está en pantalla.
    pub fn escribiendo_pin(&self) -> bool {
        self.teclado_pin.is_some()
    }

    /// La persona quiere entrar desde la pantalla de bloqueo: con PIN aparece el teclado.
    pub(crate) fn abrir_bloqueo(&mut self) {
        if self.bloqueo.hay_pin() {
            let mut teclado = TecladoPin::nuevo(Paso::Entrar);
            if self.bloqueo.ilegible() {
                teclado.mensaje = Some("El PIN guardado está dañado: hay que quitarlo desde la recuperación".into());
            }
            self.teclado_pin = Some(teclado);
        } else {
            self.phase = Phase::Desktop;
        }
    }

    /// La pantalla de bloqueo con el teclado puesto.
    pub(crate) fn ui_lock_pin(&mut self, ui: &mut Ui, full: Rect) {
        let ahora = ui.input(|i| i.time);
        // Lo de atrás se queda con los toques que no caen en una tecla.
        ui.interact(full, Id::unique("pin_fondo"), Sense::click_and_drag());
        wallpaper(ui.painter(), full, self.settings.wallpaper);
        ui.painter().rect_filled(full, 0.0, Color32::from_black_alpha(130));
        ui.painter().text(pos2(full.center().x, full.top() + 54.0), Align2::CENTER_CENTER, crate::hora(), FontId::proportional(40.0), Color32::WHITE);
        let colores = Colores { texto: Color32::WHITE, suave: Color32::from_white_alpha(150), tecla: Color32::from_white_alpha(34), acento: Color32::from_rgb(255, 122, 69) };
        let espera = self.bloqueo.falta(ahora);
        let Some(teclado) = self.teclado_pin.as_mut() else { return };
        match teclado.dibujar(ui, full.with_min_y(full.top() + 60.0), espera, colores) {
            Some(Accion::Volver) => self.teclado_pin = None,
            Some(Accion::Listo(pin)) => match self.bloqueo.probar(&pin, ahora) {
                Intento::Bien => {
                    self.teclado_pin = None;
                    self.phase = Phase::Desktop;
                }
                otro => teclado.mensaje = mensaje_de(otro, self.bloqueo.ilegible()),
            },
            None => {}
        }
    }

    /// Poner, cambiar o quitar el PIN desde Ajustes: el teclado por encima de todo.
    pub(crate) fn ui_cambiar_pin(&mut self, ctx: &egui::Context, full: Rect, pal: Palette, ahora: f64) {
        let espera = match self.teclado_pin.as_ref().map(|t| &t.paso) {
            Some(Paso::ActualParaCambiar | Paso::ActualParaQuitar) => self.bloqueo.falta(ahora),
            _ => 0.0,
        };
        let Some(teclado) = self.teclado_pin.as_mut() else { return };
        let colores = Colores { texto: pal.text, suave: pal.sub, tecla: pal.panel2, acento: pal.accent };
        let accion = egui::Area::new(Id::unique("cambiar_pin"))
            .order(Order::Foreground)
            .fixed_pos(full.min)
            .show(ctx, |ui| {
                labeled(ui, full, Id::unique("cambiar_pin_fondo"), Sense::click_and_drag(), "Fondo del PIN");
                ui.painter().rect_filled(full, 0.0, Color32::from_black_alpha(170));
                let caja = Rect::from_center_size(full.center(), vec2(full.width().min(460.0) - 24.0, ALTO + 40.0));
                ui.painter().rect_filled(caja, 18.0, pal.panel);
                ui.painter().rect_stroke(caja, 18.0, Stroke::new(1.0, pal.line), StrokeKind::Inside);
                teclado.dibujar(ui, caja, espera, colores)
            })
            .inner;
        let Some(accion) = accion else { return };
        let Accion::Listo(pin) = accion else {
            self.teclado_pin = None;
            return;
        };
        match teclado.paso.clone() {
            // (El de desbloquear no se usa aquí.)
            Paso::Entrar => self.teclado_pin = None,
            paso @ (Paso::ActualParaCambiar | Paso::ActualParaQuitar) => match self.bloqueo.probar(&pin, ahora) {
                Intento::Bien if paso == Paso::ActualParaCambiar => teclado.pasar_a(Paso::Nuevo, None),
                Intento::Bien => {
                    let texto = match self.bloqueo.quitar() {
                        Ok(()) => "PIN quitado: la tablet se desbloquea deslizando".to_string(),
                        Err(e) => format!("No se pudo quitar el PIN: {e}"),
                    };
                    self.teclado_pin = None;
                    self.avisar_a(texto, ahora);
                }
                otro => teclado.mensaje = mensaje_de(otro, self.bloqueo.ilegible()),
            },
            Paso::Nuevo if es_valido(&pin) => teclado.pasar_a(Paso::Repetir(pin), None),
            Paso::Nuevo => teclado.mensaje = Some(format!("Tiene que llevar entre {LARGO_MINIMO} y {LARGO_MAXIMO} números")),
            Paso::Repetir(primero) if primero == pin => {
                let texto = match self.bloqueo.poner(&pin) {
                    Ok(()) => "PIN puesto: se pedirá al desbloquear".to_string(),
                    Err(e) => format!("El PIN no quedó puesto: {e}"),
                };
                self.teclado_pin = None;
                self.avisar_a(texto, ahora);
            }
            Paso::Repetir(_) => teclado.pasar_a(Paso::Nuevo, Some("No eran iguales. Elígelo de nuevo".into())),
        }
    }
}

fn mensaje_de(intento: Intento, ilegible: bool) -> Option<String> {
    match intento {
        Intento::Mal if ilegible => Some("El PIN guardado está dañado: hay que quitarlo desde la recuperación".into()),
        Intento::Mal => Some("Ese no es el PIN".into()),
        // La espera se muestra sola mientras corre.
        Intento::Espera(_) | Intento::Bien => None,
    }
}
