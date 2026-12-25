//! Dibujante por software: convierte lo que egui quiere pintar (triángulos con color
//! y textura) en píxeles, usando solo el procesador.
//!
//! Lo usa Óxido OS cuando corre sin Android: ahí no hay controlador del chip gráfico
//! (el Mali solo funciona a través de Android), así que cada píxel de la pantalla lo
//! calcula este archivo. Reparte el trabajo en franjas horizontales, una por núcleo.
//!
//! Los píxeles se guardan como `u32` con los bytes R, G, B, A en ese orden en memoria
//! y con el color ya multiplicado por su transparencia, igual que `egui::Color32`.

use egui::epaint::textures::TextureFilter;
use egui::epaint::{ImageDelta, Primitive};
use egui::{ClippedPrimitive, ImageData, TextureId, TexturesDelta};
use std::collections::HashMap;

/// Una imagen en memoria: la pantalla entera o una textura.
#[derive(Clone)]
pub struct Lienzo {
    pub ancho: usize,
    pub alto: usize,
    pub px: Vec<u32>,
}

impl Lienzo {
    pub fn nuevo(ancho: usize, alto: usize) -> Self {
        Lienzo { ancho, alto, px: vec![0xFF00_0000; ancho * alto] }
    }

    /// Los bytes RGBA tal cual (para guardar una captura).
    pub fn rgba(&self) -> Vec<u8> {
        self.px.iter().flat_map(|p| p.to_le_bytes()).collect()
    }

    pub fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        self.px[y * self.ancho + x].to_le_bytes()
    }
}

struct Textura {
    ancho: usize,
    alto: usize,
    px: Vec<u32>,
    suave: bool,
}

/// Dibujante con sus texturas (el atlas de letras de egui, páginas de PDF, carátulas…).
#[derive(Default)]
pub struct Dibujante {
    texturas: HashMap<TextureId, Textura>,
    /// Cuántos hilos usar; 0 = uno por núcleo.
    pub hilos: usize,
}

#[inline(always)]
fn empaquetar(c: egui::Color32) -> u32 {
    u32::from_le_bytes(c.to_array())
}

/// `src` (ya multiplicado por su transparencia) encima de `dst`.
#[inline(always)]
fn mezclar(dst: u32, src: u32) -> u32 {
    let a = src >> 24;
    if a == 255 {
        return src;
    }
    if a == 0 && src == 0 {
        return dst;
    }
    // inv va de 0 a 256: así `x * inv >> 8` deja intacto el fondo cuando a = 0.
    let inv = 256 - (a + (a >> 7));
    let rb = (((dst & 0x00FF_00FF) * inv) >> 8) & 0x00FF_00FF;
    let ga = ((((dst >> 8) & 0x00FF_00FF) * inv) >> 8) & 0x00FF_00FF;
    // Suma con tope por canal: un color mal multiplicado no debe desbordar al canal vecino.
    let s_rb = (src & 0x00FF_00FF) + rb;
    let s_ga = ((src >> 8) & 0x00FF_00FF) + ga;
    let rb = (s_rb | (0x0100_0100 - ((s_rb >> 8) & 0x0001_0001))) & 0x00FF_00FF;
    let ga = (s_ga | (0x0100_0100 - ((s_ga >> 8) & 0x0001_0001))) & 0x00FF_00FF;
    rb | (ga << 8)
}

/// Multiplica dos colores canal por canal (color del vértice × color de la textura).
#[inline(always)]
fn modular(a: u32, b: u32) -> u32 {
    if b == 0xFFFF_FFFF {
        return a;
    }
    if a == 0xFFFF_FFFF {
        return b;
    }
    let m = |sa: u32, sb: u32| -> u32 {
        let v = sa * sb + 128;
        (v + (v >> 8)) >> 8
    };
    m(a & 255, b & 255) | (m((a >> 8) & 255, (b >> 8) & 255) << 8) | (m((a >> 16) & 255, (b >> 16) & 255) << 16) | (m(a >> 24, b >> 24) << 24)
}

impl Textura {
    #[inline(always)]
    fn cerca(&self, u: f32, v: f32) -> u32 {
        let x = (u as i32).clamp(0, self.ancho as i32 - 1) as usize;
        let y = (v as i32).clamp(0, self.alto as i32 - 1) as usize;
        self.px[y * self.ancho + x]
    }

    /// Mezcla de los cuatro puntos vecinos (para imágenes escaladas).
    #[inline(always)]
    fn suavizado(&self, u: f32, v: f32) -> u32 {
        let u = (u - 0.5).clamp(0.0, self.ancho as f32 - 1.0);
        let v = (v - 0.5).clamp(0.0, self.alto as f32 - 1.0);
        let x0 = u as usize;
        let y0 = v as usize;
        let x1 = (x0 + 1).min(self.ancho - 1);
        let y1 = (y0 + 1).min(self.alto - 1);
        let fx = ((u - x0 as f32) * 256.0) as u32;
        let fy = ((v - y0 as f32) * 256.0) as u32;
        let p00 = self.px[y0 * self.ancho + x0];
        let p10 = self.px[y0 * self.ancho + x1];
        let p01 = self.px[y1 * self.ancho + x0];
        let p11 = self.px[y1 * self.ancho + x1];
        let mix = |a: u32, b: u32, f: u32| -> u32 {
            let rb = (((a & 0x00FF_00FF) * (256 - f) + (b & 0x00FF_00FF) * f) >> 8) & 0x00FF_00FF;
            let ga = ((((a >> 8) & 0x00FF_00FF) * (256 - f) + ((b >> 8) & 0x00FF_00FF) * f) >> 8) & 0x00FF_00FF;
            rb | (ga << 8)
        };
        mix(mix(p00, p10, fx), mix(p01, p11, fx), fy)
    }
}

/// Una franja horizontal de la pantalla: las filas `y0..y1`.
struct Franja<'a> {
    px: &'a mut [u32],
    ancho: usize,
    y0: i32,
    y1: i32,
}

/// Un vértice ya en píxeles de pantalla.
#[derive(Clone, Copy)]
struct V {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    c: u32,
}

/// Recorte en píxeles: `x0..x1`, `y0..y1`.
#[derive(Clone, Copy)]
struct Recorte {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Dibujante {
    pub fn nuevo() -> Self {
        Self::default()
    }

    /// Aplica las texturas nuevas, cambiadas y borradas que egui informa en cada fotograma.
    pub fn actualizar_texturas(&mut self, delta: &TexturesDelta) {
        for (id, cambios) in &delta.set {
            for d in cambios.iter() {
                self.poner_textura(*id, d);
            }
        }
        for id in &delta.free {
            self.texturas.remove(id);
        }
    }

    fn poner_textura(&mut self, id: TextureId, d: &ImageDelta) {
        let ImageData::Color(img) = &d.image;
        let [w, h] = img.size;
        let nuevos: Vec<u32> = img.pixels.iter().map(|c| empaquetar(*c)).collect();
        let suave = d.options.magnification == TextureFilter::Linear || d.options.minification == TextureFilter::Linear;
        match d.pos {
            None => {
                self.texturas.insert(id, Textura { ancho: w, alto: h, px: nuevos, suave });
            }
            Some([x0, y0]) => {
                if let Some(t) = self.texturas.get_mut(&id) {
                    for fila in 0..h {
                        if y0 + fila >= t.alto || x0 >= t.ancho {
                            break;
                        }
                        let n = w.min(t.ancho - x0);
                        let dst = (y0 + fila) * t.ancho + x0;
                        t.px[dst..dst + n].copy_from_slice(&nuevos[fila * w..fila * w + n]);
                    }
                }
            }
        }
    }

    pub fn texturas(&self) -> usize {
        self.texturas.len()
    }

    /// Pinta un fotograma entero sobre `lienzo` (primero lo borra a negro).
    pub fn pintar(&self, lienzo: &mut Lienzo, primitivas: &[ClippedPrimitive], pixeles_por_punto: f32) {
        let ancho = lienzo.ancho;
        let alto = lienzo.alto;
        if ancho == 0 || alto == 0 {
            return;
        }
        // Los vértices pasan una sola vez de puntos a píxeles; las franjas los comparten.
        let mallas: Vec<Malla> = primitivas
            .iter()
            .filter_map(|p| {
                let Primitive::Mesh(m) = &p.primitive else { return None };
                let tex = self.texturas.get(&m.texture_id)?;
                let r = p.clip_rect;
                let recorte = Recorte {
                    x0: ((r.min.x * pixeles_por_punto).round() as i32).clamp(0, ancho as i32),
                    y0: ((r.min.y * pixeles_por_punto).round() as i32).clamp(0, alto as i32),
                    x1: ((r.max.x * pixeles_por_punto).round() as i32).clamp(0, ancho as i32),
                    y1: ((r.max.y * pixeles_por_punto).round() as i32).clamp(0, alto as i32),
                };
                if recorte.x0 >= recorte.x1 || recorte.y0 >= recorte.y1 {
                    return None;
                }
                let (tw, th) = (tex.ancho as f32, tex.alto as f32);
                let vs: Vec<V> = m
                    .vertices
                    .iter()
                    .map(|v| V {
                        x: v.pos.x * pixeles_por_punto,
                        y: v.pos.y * pixeles_por_punto,
                        u: v.uv.x * tw,
                        v: v.uv.y * th,
                        c: empaquetar(v.color),
                    })
                    .collect();
                Some(Malla { vs, indices: &m.indices, tex, recorte })
            })
            .collect();

        let hilos = if self.hilos == 0 { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) } else { self.hilos };
        let hilos = hilos.clamp(1, 16).min(alto);
        let filas = alto.div_ceil(hilos);
        if hilos == 1 {
            let mut f = Franja { px: &mut lienzo.px, ancho, y0: 0, y1: alto as i32 };
            pintar_franja(&mut f, &mallas);
            return;
        }
        std::thread::scope(|s| {
            for (i, trozo) in lienzo.px.chunks_mut(filas * ancho).enumerate() {
                let mallas = &mallas;
                let y0 = (i * filas) as i32;
                let y1 = y0 + (trozo.len() / ancho) as i32;
                s.spawn(move || {
                    let mut f = Franja { px: trozo, ancho, y0, y1 };
                    pintar_franja(&mut f, mallas);
                });
            }
        });
    }
}

struct Malla<'a> {
    vs: Vec<V>,
    indices: &'a [u32],
    tex: &'a Textura,
    recorte: Recorte,
}

fn pintar_franja(f: &mut Franja, mallas: &[Malla]) {
    f.px.fill(0xFF00_0000);
    for m in mallas {
        let rec = Recorte { x0: m.recorte.x0, x1: m.recorte.x1, y0: m.recorte.y0.max(f.y0), y1: m.recorte.y1.min(f.y1) };
        if rec.y0 >= rec.y1 {
            continue;
        }
        for t in m.indices.chunks_exact(3) {
            let (Some(a), Some(b), Some(c)) = (m.vs.get(t[0] as usize), m.vs.get(t[1] as usize), m.vs.get(t[2] as usize)) else { continue };
            triangulo(f, rec, m.tex, *a, *b, *c);
        }
    }
}

/// Pinta un triángulo, fila por fila. Un píxel se pinta si su centro cae dentro.
fn triangulo(f: &mut Franja, rec: Recorte, tex: &Textura, a: V, b: V, c: V) {
    // Fuera de la franja o del recorte: nada que hacer (lo más común con varias franjas).
    let min_y = a.y.min(b.y).min(c.y);
    let max_y = a.y.max(b.y).max(c.y);
    if max_y <= rec.y0 as f32 || min_y >= rec.y1 as f32 {
        return;
    }
    let min_x = a.x.min(b.x).min(c.x);
    let max_x = a.x.max(b.x).max(c.x);
    if max_x <= rec.x0 as f32 || min_x >= rec.x1 as f32 {
        return;
    }
    let det = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
    if det.abs() < 1e-5 || !det.is_finite() {
        return;
    }

    // Ordena los vértices de arriba a abajo.
    let (mut v0, mut v1, mut v2) = (a, b, c);
    if v1.y < v0.y {
        std::mem::swap(&mut v0, &mut v1);
    }
    if v2.y < v1.y {
        std::mem::swap(&mut v1, &mut v2);
    }
    if v1.y < v0.y {
        std::mem::swap(&mut v0, &mut v1);
    }

    // ¿Cómo cambia cada dato (color, textura) al avanzar un píxel a la derecha o abajo?
    let inv = 1.0 / det;
    let grad = |f0: f32, f1: f32, f2: f32| -> (f32, f32) {
        (
            ((f1 - f0) * (c.y - a.y) - (f2 - f0) * (b.y - a.y)) * inv,
            ((f2 - f0) * (b.x - a.x) - (f1 - f0) * (c.x - a.x)) * inv,
        )
    };

    let color_plano = a.c == b.c && b.c == c.c;
    let texel_fijo = a.u == b.u && b.u == c.u && a.v == b.v && b.v == c.v;

    let modo = if texel_fijo {
        let texel = tex.cerca(a.u, a.v);
        if color_plano {
            Modo::Plano(modular(a.c, texel))
        } else {
            Modo::Degradado(texel)
        }
    } else {
        Modo::Textura
    };

    // Planos de color (solo si el color cambia dentro del triángulo).
    let canal = |c: u32, i: u32| ((c >> (8 * i)) & 255) as f32;
    let mut col = [(0.0f32, 0.0f32, 0.0f32); 4];
    if !color_plano {
        for (i, pl) in col.iter_mut().enumerate() {
            let (dx, dy) = grad(canal(a.c, i as u32), canal(b.c, i as u32), canal(c.c, i as u32));
            *pl = (canal(a.c, i as u32), dx, dy);
        }
    }
    let (dudx, dudy) = if texel_fijo { (0.0, 0.0) } else { grad(a.u, b.u, c.u) };
    let (dvdx, dvdy) = if texel_fijo { (0.0, 0.0) } else { grad(a.v, b.v, c.v) };
    // Letras: la textura va punto por punto con la pantalla; no hace falta suavizar.
    let uno_a_uno = (dudx - 1.0).abs() < 0.01 && (dvdy - 1.0).abs() < 0.01 && dudy.abs() < 0.01 && dvdx.abs() < 0.01;
    let suave = tex.suave && !uno_a_uno;

    let fila0 = ((v0.y - 0.5).ceil() as i32).max(rec.y0);
    let fila1 = ((v2.y - 0.5).ceil() as i32).min(rec.y1);
    let largo = (v2.x - v0.x) / (v2.y - v0.y);
    let arriba = if v1.y > v0.y { (v1.x - v0.x) / (v1.y - v0.y) } else { 0.0 };
    let abajo = if v2.y > v1.y { (v2.x - v1.x) / (v2.y - v1.y) } else { 0.0 };

    for y in fila0..fila1 {
        let yc = y as f32 + 0.5;
        let xa = v0.x + (yc - v0.y) * largo;
        let xb = if yc < v1.y { v0.x + (yc - v0.y) * arriba } else { v1.x + (yc - v1.y) * abajo };
        let (xi, xd) = if xa < xb { (xa, xb) } else { (xb, xa) };
        let x0 = ((xi - 0.5).ceil() as i32).max(rec.x0);
        let x1 = ((xd - 0.5).ceil() as i32).min(rec.x1);
        if x0 >= x1 {
            continue;
        }
        let base = (y - f.y0) as usize * f.ancho;
        let tramo = &mut f.px[base + x0 as usize..base + x1 as usize];
        let xc = x0 as f32 + 0.5;
        match modo {
            Modo::Plano(c) => {
                if c >> 24 == 255 {
                    tramo.fill(c);
                } else if c != 0 {
                    for p in tramo.iter_mut() {
                        *p = mezclar(*p, c);
                    }
                }
            }
            Modo::Degradado(texel) => {
                // Punto fijo 16.16 por canal: sumar es más rápido que convertir cada píxel.
                let mut val = [0i32; 4];
                let mut paso = [0i32; 4];
                for i in 0..4 {
                    let (f0, dx, dy) = col[i];
                    let ini = f0 + dx * (xc - a.x) + dy * (yc - a.y);
                    val[i] = (ini * 65536.0) as i32;
                    paso[i] = (dx * 65536.0) as i32;
                }
                for p in tramo.iter_mut() {
                    let c = (val[0] >> 16).clamp(0, 255) as u32
                        | ((val[1] >> 16).clamp(0, 255) as u32) << 8
                        | ((val[2] >> 16).clamp(0, 255) as u32) << 16
                        | ((val[3] >> 16).clamp(0, 255) as u32) << 24;
                    *p = mezclar(*p, modular(c, texel));
                    for i in 0..4 {
                        val[i] = val[i].wrapping_add(paso[i]);
                    }
                }
            }
            Modo::Textura => {
                let mut u = a.u + dudx * (xc - a.x) + dudy * (yc - a.y);
                let mut v = a.v + dvdx * (xc - a.x) + dvdy * (yc - a.y);
                if color_plano {
                    let c = a.c;
                    for p in tramo.iter_mut() {
                        let t = if suave { tex.suavizado(u, v) } else { tex.cerca(u, v) };
                        if t != 0 {
                            *p = mezclar(*p, modular(c, t));
                        }
                        u += dudx;
                        v += dvdx;
                    }
                } else {
                    let mut val = [0.0f32; 4];
                    let mut paso = [0.0f32; 4];
                    for i in 0..4 {
                        let (f0, dx, dy) = col[i];
                        val[i] = f0 + dx * (xc - a.x) + dy * (yc - a.y);
                        paso[i] = dx;
                    }
                    for p in tramo.iter_mut() {
                        let t = if suave { tex.suavizado(u, v) } else { tex.cerca(u, v) };
                        let c = (val[0] as i32).clamp(0, 255) as u32
                            | ((val[1] as i32).clamp(0, 255) as u32) << 8
                            | ((val[2] as i32).clamp(0, 255) as u32) << 16
                            | ((val[3] as i32).clamp(0, 255) as u32) << 24;
                        *p = mezclar(*p, modular(c, t));
                        u += dudx;
                        v += dvdx;
                        for i in 0..4 {
                            val[i] += paso[i];
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Modo {
    /// Un solo color en todo el triángulo.
    Plano(u32),
    /// El color cambia de un vértice a otro; la textura aporta un solo punto.
    Degradado(u32),
    /// Hay que leer la textura en cada píxel (letras, imágenes).
    Textura,
}
