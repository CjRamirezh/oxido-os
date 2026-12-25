//! Teclado en pantalla de Óxido OS.
//!
//! Aparece solo cuando se toca un campo de texto, empuja el contenido hacia
//! arriba (la app se encoge para que el campo no quede tapado) y escribe
//! enviando los mismos eventos que un teclado físico: texto, borrar e intro.

use crate::{labeled, lerp_color, Palette};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Event, FontId, Id, Key, Modifiers, Pos2, Rect, Sense, Shape, Stroke, Ui,
};

pub const HEIGHT: f32 = 268.0;

#[derive(Clone, Copy, PartialEq)]
enum K {
    Char(&'static str),
    Shift,
    Back,
    Symbols,
    Letters,
    Space,
    Enter,
    Accent,
    Hide,
    Left,
    Right,
}

const LETTERS: [&[K]; 4] = [
    &[K::Char("q"), K::Char("w"), K::Char("e"), K::Char("r"), K::Char("t"), K::Char("y"), K::Char("u"), K::Char("i"), K::Char("o"), K::Char("p")],
    &[K::Char("a"), K::Char("s"), K::Char("d"), K::Char("f"), K::Char("g"), K::Char("h"), K::Char("j"), K::Char("k"), K::Char("l"), K::Char("ñ")],
    &[K::Shift, K::Char("z"), K::Char("x"), K::Char("c"), K::Char("v"), K::Char("b"), K::Char("n"), K::Char("m"), K::Accent, K::Back],
    &[K::Symbols, K::Char(","), K::Left, K::Space, K::Right, K::Char("."), K::Enter, K::Hide],
];

const SYMBOLS: [&[K]; 4] = [
    &[K::Char("1"), K::Char("2"), K::Char("3"), K::Char("4"), K::Char("5"), K::Char("6"), K::Char("7"), K::Char("8"), K::Char("9"), K::Char("0")],
    &[K::Char("@"), K::Char("#"), K::Char("$"), K::Char("_"), K::Char("&"), K::Char("-"), K::Char("+"), K::Char("("), K::Char(")"), K::Char("/")],
    &[K::Char("="), K::Char("*"), K::Char("\""), K::Char("'"), K::Char(":"), K::Char(";"), K::Char("!"), K::Char("?"), K::Char(">"), K::Back],
    &[K::Letters, K::Char(","), K::Left, K::Space, K::Right, K::Char("."), K::Enter, K::Hide],
];

pub struct Keyboard {
    /// Activado en Ajustes.
    pub enabled: bool,
    /// Campo de texto que recibe lo que se escribe.
    pub target: Option<Id>,
    pub shift: bool,
    pub caps: bool,
    pub symbols: bool,
    pub accent: bool,
    pending: Vec<Event>,
    tapped: bool,
    unfocused_frames: u8,
    last_shift_tap: f64,
    rect: Rect,
}

impl Keyboard {
    pub fn new() -> Self {
        Keyboard {
            enabled: true,
            target: None,
            shift: false,
            caps: false,
            symbols: false,
            accent: false,
            pending: Vec::new(),
            tapped: false,
            unfocused_frames: 0,
            last_shift_tap: -10.0,
            rect: Rect::NOTHING,
        }
    }

    pub fn visible(&self) -> bool {
        self.enabled && self.target.is_some()
    }

    /// Al empezar cada fotograma: devuelve el foco al campo y entrega las teclas pulsadas.
    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        self.tapped = false;
        if self.pending.is_empty() {
            return;
        }
        if let Some(t) = self.target {
            ctx.memory_mut(|m| m.request_focus(t));
        }
        let events = std::mem::take(&mut self.pending);
        ctx.input_mut(|i| i.events.extend(events));
    }

    /// Al acabar cada fotograma: decide si el teclado sigue visible.
    pub fn end_frame(&mut self, ctx: &egui::Context) {
        if !self.enabled {
            self.target = None;
            return;
        }
        // Tocar fuera del campo y fuera del teclado lo cierra, como en una tablet.
        let press = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
        if let (Some(p), Some(t)) = (press, self.target) {
            let on_field = ctx.read_response(t).is_some_and(|r| r.rect.contains(p));
            if !on_field && !(self.visible() && self.rect.contains(p)) {
                ctx.memory_mut(|m| m.surrender_focus(t));
            }
        }
        if ctx.text_edit_focused() {
            self.target = ctx.memory(|m| m.focused());
            self.unfocused_frames = 0;
        } else if !self.tapped && self.pending.is_empty() {
            // Se espera un par de fotogramas: algunas apps devuelven el foco tras pulsar intro.
            self.unfocused_frames = self.unfocused_frames.saturating_add(1);
            if self.unfocused_frames > 2 {
                self.target = None;
                self.accent = false;
            }
        }
    }

    pub fn hide(&mut self, ctx: &egui::Context) {
        if let Some(t) = self.target.take() {
            ctx.memory_mut(|m| m.surrender_focus(t));
        }
        self.pending.clear();
        self.accent = false;
    }

    fn key_event(&mut self, key: Key) {
        for pressed in [true, false] {
            self.pending.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
        }
    }

    fn type_text(&mut self, s: &str) {
        self.pending.push(Event::Text(s.to_string()));
    }

    fn upper(&self) -> bool {
        self.shift || self.caps
    }

    fn shown(&self, s: &'static str) -> String {
        let s = if self.accent { accented(s).unwrap_or(s) } else { s };
        if self.upper() {
            s.to_uppercase()
        } else {
            s.to_string()
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, rect: Rect, pal: Palette) {
        self.rect = rect;
        let now = ui.input(|i| i.time);
        let p = ui.painter().clone();
        // El fondo del teclado se traga los toques para que no lleguen a la app.
        let _ = labeled(ui, rect, Id::unique("kb_bg"), Sense::click(), "Teclado");
        let bg = if pal.bg.r() < 100 { Color32::from_rgb(26, 27, 34) } else { Color32::from_rgb(214, 217, 226) };
        p.rect_filled(rect, 0.0, bg);
        p.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, pal.line));

        let rows = if self.symbols { SYMBOLS } else { LETTERS };
        let pad = 8.0;
        let gap = 7.0;
        let inner = rect.shrink2(vec2((rect.width() * 0.06).max(pad), 10.0));
        let row_h = (inner.height() - gap * 3.0) / 4.0;
        let unit = (inner.width() - gap * 9.0) / 10.0;
        let key_bg = if pal.bg.r() < 100 { Color32::from_rgb(58, 61, 76) } else { Color32::WHITE };
        let fn_bg = if pal.bg.r() < 100 { Color32::from_rgb(40, 42, 54) } else { Color32::from_rgb(176, 181, 196) };
        let text = pal.text;

        let mut action: Option<K> = None;
        for (r, row) in rows.iter().enumerate() {
            let widths: Vec<f32> = row.iter().map(|k| width_of(*k)).collect();
            let total: f32 = widths.iter().sum::<f32>() * unit + gap * (row.len() as f32 - 1.0);
            let mut x = inner.center().x - total / 2.0;
            let y = inner.top() + r as f32 * (row_h + gap);
            for (k, w) in row.iter().zip(widths) {
                let kr = Rect::from_min_size(pos2(x, y), vec2(w * unit + gap * (w - 1.0).max(0.0), row_h));
                x = kr.right() + gap;
                let label = key_label(*k);
                let resp = labeled(ui, kr, Id::unique(("kb", r, label.clone())), Sense::click(), label);
                let special = !matches!(k, K::Char(_) | K::Space);
                let active = (*k == K::Shift && self.upper()) || (*k == K::Accent && self.accent) || *k == K::Enter;
                let mut col = if active { pal.accent } else if special { fn_bg } else { key_bg };
                if resp.is_pointer_button_down_on() {
                    col = lerp_color(col, pal.accent, 0.45);
                } else if resp.hovered() {
                    col = lerp_color(col, Color32::WHITE, 0.08);
                }
                p.rect_filled(kr.translate(vec2(0.0, 1.5)), 7.0, Color32::from_black_alpha(50));
                p.rect_filled(kr, 7.0, col);
                let fg = if active { Color32::WHITE } else { text };
                self.draw_key(&p, kr, *k, fg);
                if resp.is_pointer_button_down_on() {
                    if let K::Char(c) = k {
                        // Burbuja con la letra sobre el dedo.
                        let bub = Rect::from_center_size(kr.center_top() - vec2(0.0, row_h * 0.55), vec2(kr.width() + 10.0, row_h * 1.0));
                        p.rect_filled(bub, 9.0, key_bg);
                        p.text(bub.center(), Align2::CENTER_CENTER, self.shown(c), FontId::proportional(row_h * 0.6), text);
                    }
                }
                if resp.clicked() {
                    action = Some(*k);
                }
                // Mientras el dedo está sobre una tecla, el campo de texto conserva el foco.
                if resp.is_pointer_button_down_on() || resp.clicked() {
                    self.tapped = true;
                    if let Some(t) = self.target {
                        ui.ctx().memory_mut(|m| m.request_focus(t));
                    }
                }
            }
        }
        if let Some(k) = action {
            self.tapped = true;
            match k {
                K::Char(c) => {
                    let s = self.shown(c);
                    self.type_text(&s);
                    self.accent = false;
                    if self.shift && !self.caps {
                        self.shift = false;
                    }
                }
                K::Accent => self.accent = !self.accent,
                K::Shift => {
                    // Doble toque rápido = bloqueo de mayúsculas.
                    if now - self.last_shift_tap < 0.4 {
                        self.caps = true;
                        self.shift = true;
                    } else if self.caps {
                        self.caps = false;
                        self.shift = false;
                    } else {
                        self.shift = !self.shift;
                    }
                    self.last_shift_tap = now;
                }
                K::Back => self.key_event(Key::Backspace),
                K::Space => self.type_text(" "),
                K::Enter => self.key_event(Key::Enter),
                K::Left => self.key_event(Key::ArrowLeft),
                K::Right => self.key_event(Key::ArrowRight),
                K::Symbols => self.symbols = true,
                K::Letters => self.symbols = false,
                K::Hide => self.hide(ui.ctx()),
            }
            ui.ctx().request_repaint();
        }
    }

    fn draw_key(&self, p: &egui::Painter, r: Rect, k: K, fg: Color32) {
        let c = r.center();
        let s = Stroke::new(1.8, fg);
        let f = FontId::proportional((r.height() * 0.42).min(22.0));
        let small = FontId::proportional((r.height() * 0.3).min(15.0));
        match k {
            K::Char(ch) => {
                p.text(c, Align2::CENTER_CENTER, self.shown(ch), f, fg);
            }
            K::Space => {
                p.text(c, Align2::CENTER_CENTER, "espacio", small, fg.gamma_multiply(0.6));
            }
            K::Enter => {
                p.text(c, Align2::CENTER_CENTER, "Intro", small, fg);
            }
            K::Symbols => {
                p.text(c, Align2::CENTER_CENTER, "?123", small, fg);
            }
            K::Letters => {
                p.text(c, Align2::CENTER_CENTER, "ABC", small, fg);
            }
            K::Accent => {
                p.text(c, Align2::CENTER_CENTER, "´", f, fg);
            }
            K::Shift => {
                // Flecha hacia arriba (rellena si está el bloqueo de mayúsculas).
                let h = r.height() * 0.22;
                let pts = vec![
                    c + vec2(0.0, -h),
                    c + vec2(h, 0.0),
                    c + vec2(h * 0.45, 0.0),
                    c + vec2(h * 0.45, h),
                    c + vec2(-h * 0.45, h),
                    c + vec2(-h * 0.45, 0.0),
                    c + vec2(-h, 0.0),
                ];
                let fill = if self.caps { fg } else { Color32::TRANSPARENT };
                p.add(Shape::closed_line(pts.clone(), s));
                if self.caps {
                    p.add(Shape::convex_polygon(vec![pts[0], pts[1], pts[6]], fill, Stroke::NONE));
                    p.rect_filled(Rect::from_min_max(pts[5], pts[3]), 0.0, fill);
                }
            }
            K::Back => {
                let h = r.height() * 0.17;
                let w = h * 1.6;
                let pts = vec![c + vec2(-w, 0.0), c + vec2(-w * 0.45, -h), c + vec2(w, -h), c + vec2(w, h), c + vec2(-w * 0.45, h)];
                p.add(Shape::closed_line(pts, s));
                let xc = c + vec2(w * 0.25, 0.0);
                let d = h * 0.5;
                p.line_segment([xc + vec2(-d, -d), xc + vec2(d, d)], s);
                p.line_segment([xc + vec2(d, -d), xc + vec2(-d, d)], s);
            }
            K::Left | K::Right => {
                let d = if k == K::Left { -1.0 } else { 1.0 };
                let h = r.height() * 0.16;
                p.line_segment([c + vec2(-h * 0.5 * d, -h), c + vec2(h * 0.5 * d, 0.0)], s);
                p.line_segment([c + vec2(h * 0.5 * d, 0.0), c + vec2(-h * 0.5 * d, h)], s);
            }
            K::Hide => {
                // Teclado pequeño con flecha hacia abajo.
                let kb = Rect::from_center_size(c - vec2(0.0, r.height() * 0.08), vec2(r.height() * 0.5, r.height() * 0.28));
                p.rect_stroke(kb, 2.0, s, egui::StrokeKind::Inside);
                let a: Pos2 = pos2(c.x, kb.bottom() + r.height() * 0.16);
                p.line_segment([a + vec2(-4.0, -4.0), a], s);
                p.line_segment([a, a + vec2(4.0, -4.0)], s);
            }
        }
    }
}

fn width_of(k: K) -> f32 {
    match k {
        K::Space => 2.2,
        K::Enter | K::Symbols | K::Letters => 1.4,
        _ => 1.0,
    }
}

fn key_label(k: K) -> String {
    match k {
        K::Char(c) => format!("Tecla {c}"),
        K::Shift => "Tecla mayúsculas".into(),
        K::Back => "Tecla borrar".into(),
        K::Symbols => "Tecla números".into(),
        K::Letters => "Tecla letras".into(),
        K::Space => "Tecla espacio".into(),
        K::Enter => "Tecla intro".into(),
        K::Accent => "Tecla tilde".into(),
        K::Hide => "Ocultar teclado".into(),
        K::Left => "Tecla izquierda".into(),
        K::Right => "Tecla derecha".into(),
    }
}

fn accented(s: &str) -> Option<&'static str> {
    Some(match s {
        "a" => "á",
        "e" => "é",
        "i" => "í",
        "o" => "ó",
        "u" => "ú",
        _ => return None,
    })
}
