//! Dibujante por software: convierte lo que egui quiere pintar (triángulos con color
//! y textura) en píxeles, usando solo el procesador.
//!
//! Lo usa Óxido OS cuando corre sin Android: ahí no hay controlador del chip gráfico
//! (el Mali solo funciona a través de Android), así que cada píxel de la pantalla lo
//! calcula este archivo. Para que alcance con el procesador de la tablet:
//!
//! - la pantalla se divide en baldosas de 64×64 píxeles y solo se repintan las que
//!   cambiaron respecto del fotograma anterior (cada baldosa guarda una «huella» de
//!   los triángulos que la tocan);
//! - si un rectángulo opaco tapa una baldosa entera, lo que había debajo no se pinta;
//! - las baldosas se reparten entre todos los núcleos.
//!
//! Los píxeles se guardan como `u32` con los bytes R, G, B, A en ese orden en memoria
//! y con el color ya multiplicado por su transparencia, igual que `egui::Color32`.

use egui::epaint::textures::TextureFilter;
use egui::epaint::{ImageDelta, Primitive};
use egui::{ClippedPrimitive, ImageData, TextureId, TexturesDelta};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Lado de una baldosa, en píxeles.
pub const LADO: usize = 64;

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

/// La zona de la imagen que cambió en un fotograma: `x0..x1`, `y0..y1` en píxeles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dano {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl Dano {
    pub fn todo(ancho: usize, alto: usize) -> Dano {
        Dano { x0: 0, y0: 0, x1: ancho, y1: alto }
    }

    pub fn unir(self, o: Dano) -> Dano {
        Dano { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }

    pub fn area(&self) -> usize {
        (self.x1 - self.x0) * (self.y1 - self.y0)
    }
}

struct Textura {
    ancho: usize,
    alto: usize,
    px: Vec<u32>,
    suave: bool,
    /// Cambia cada vez que cambia el contenido: así las baldosas que la usan se repintan.
    version: u64,
}

/// Dibujante con sus texturas (el atlas de letras de egui, páginas de PDF, carátulas…)
/// y la memoria de lo que pintó en el fotograma anterior.
#[derive(Default)]
pub struct Dibujante {
    texturas: HashMap<TextureId, Textura>,
    versiones: u64,
    /// Cuántos hilos usar; 0 = uno por núcleo.
    pub hilos: usize,
    /// Huella de cada baldosa en el fotograma anterior.
    huellas: Vec<u64>,
    tam: (usize, usize),
    /// Triángulos que tocan cada baldosa (se reutiliza entre fotogramas para no pedir memoria).
    cubos: Vec<Vec<u32>>,
    /// Pedir que el próximo fotograma se pinte entero.
    pub repintar_todo: bool,
    /// Baldosas repintadas en el último fotograma (para medir).
    pub baldosas_pintadas: usize,
    /// Para las pruebas: no saltarse lo que queda tapado por rectángulos opacos.
    pub sin_tapar: bool,
}

#[inline(always)]
fn empaquetar(c: egui::Color32) -> u32 {
    u32::from_le_bytes(c.to_array())
}

/// `src` (ya multiplicado por su transparencia) encima de `dst`, que es opaco.
#[inline(always)]
fn mezclar(dst: u32, src: u32) -> u32 {
    let a = src >> 24;
    if a == 255 {
        return src;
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
    // La pantalla es siempre opaca: el redondeo no debe dejarla «casi» opaca.
    rb | (ga << 8) | 0xFF00_0000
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

struct Malla<'a> {
    vs: Vec<V>,
    indices: &'a [u32],
    tex: &'a Textura,
    recorte: Recorte,
    /// Lo que distingue a esta malla en las huellas: su textura (y versión) y su recorte.
    clave: u64,
}

/// Un triángulo de una malla, en el orden en que hay que pintarlo.
#[derive(Clone, Copy)]
struct Tri {
    malla: u32,
    /// Posición de su primer índice dentro de `indices` de la malla.
    desde: u32,
}

/// Mezcla un número en una huella (multiplicar y girar: rápido y suficiente para detectar cambios).
#[inline(always)]
fn huella(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29)
}

const SEMILLA: u64 = 0x51A7_E0D1_5EED_0001;

/// La imagen compartida entre hilos. Cada hilo escribe solo en su baldosa.
#[derive(Clone, Copy)]
struct Destino {
    px: *mut u32,
    ancho: usize,
}
unsafe impl Send for Destino {}
unsafe impl Sync for Destino {}

impl Dibujante {
    pub fn nuevo() -> Self {
        Self::default()
    }

    /// Aplica las texturas nuevas, cambiadas y borradas que egui informa en cada fotograma.
    pub fn actualizar_texturas(&mut self, delta: &mut TexturesDelta) {
        for (id, cambios) in &delta.set {
            for d in cambios.iter() {
                self.poner_textura(*id, d);
            }
        }
        for id in &delta.free {
            self.texturas.remove(id);
        }
        // egui exige dejar constancia de que los cambios ya se aplicaron.
        delta.clear();
    }

    fn poner_textura(&mut self, id: TextureId, d: &ImageDelta) {
        let ImageData::Color(img) = &d.image;
        let [w, h] = img.size;
        let nuevos: Vec<u32> = img.pixels.iter().map(|c| empaquetar(*c)).collect();
        let suave = d.options.magnification == TextureFilter::Linear || d.options.minification == TextureFilter::Linear;
        self.versiones += 1;
        let version = self.versiones;
        match d.pos {
            None => {
                self.texturas.insert(id, Textura { ancho: w, alto: h, px: nuevos, suave, version });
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
                    t.version = version;
                }
            }
        }
    }

    pub fn texturas(&self) -> usize {
        self.texturas.len()
    }

    /// Pinta un fotograma sobre `lienzo`, que debe ser el mismo del fotograma anterior:
    /// solo se tocan las baldosas que cambiaron. Devuelve la zona que cambió (`None` = nada).
    pub fn pintar(&mut self, lienzo: &mut Lienzo, primitivas: &[ClippedPrimitive], pixeles_por_punto: f32) -> Option<Dano> {
        let ancho = lienzo.ancho;
        let alto = lienzo.alto;
        if ancho == 0 || alto == 0 {
            return None;
        }
        let cols = ancho.div_ceil(LADO);
        let filas = alto.div_ceil(LADO);
        let n = cols * filas;
        if self.tam != (ancho, alto) || self.huellas.len() != n {
            self.tam = (ancho, alto);
            self.huellas = vec![0; n];
            self.repintar_todo = true;
        }
        let mut cubos = std::mem::take(&mut self.cubos);
        cubos.resize_with(n, Vec::new);
        for c in cubos.iter_mut() {
            c.clear();
        }

        // 1. Los vértices pasan una sola vez de puntos a píxeles.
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
                let mut clave = huella(SEMILLA, tex.version);
                clave = huella(clave, ((recorte.x0 as u64) << 32) | recorte.y0 as u64);
                clave = huella(clave, ((recorte.x1 as u64) << 32) | recorte.y1 as u64);
                Some(Malla { vs, indices: &m.indices, tex, recorte, clave })
            })
            .collect();

        // 2. Repartir los triángulos en baldosas y calcular la huella de cada una.
        let mut nuevas = vec![SEMILLA; n];
        let mut tapada = vec![false; n];
        let mut tris: Vec<Tri> = Vec::new();
        for (mi, m) in mallas.iter().enumerate() {
            let rec = m.recorte;
            let mut k = 0;
            while k + 3 <= m.indices.len() {
                let Some((a, b, c)) = vertices(m, k) else {
                    k += 3;
                    continue;
                };
                let caja = caja_de(a, b, c, rec);
                let h = huella_de(m.clave, a, b, c);
                let mut idx1 = None;
                if let Some(caja) = caja {
                    let idx = tris.len() as u32;
                    idx1 = Some(idx);
                    tris.push(Tri { malla: mi as u32, desde: k as u32 });
                    for ty in caja.y0 as usize / LADO..=(caja.y1 as usize - 1) / LADO {
                        for tx in caja.x0 as usize / LADO..=(caja.x1 as usize - 1) / LADO {
                            let t = ty * cols + tx;
                            nuevas[t] = huella(nuevas[t], h);
                            cubos[t].push(idx);
                        }
                    }
                }
                // ¿Este triángulo y el siguiente forman un rectángulo opaco? Entonces en las
                // baldosas que tapa por completo no hace falta pintar nada de lo anterior.
                if k + 6 <= m.indices.len() && !self.sin_tapar {
                    if let Some((d, e, f)) = vertices(m, k + 3) {
                        if let Some(r) = rectangulo_opaco(m, [a, b, c], [d, e, f]) {
                            let h2 = huella_de(m.clave, d, e, f);
                            let idx2 = tris.len() as u32;
                            tris.push(Tri { malla: mi as u32, desde: (k + 3) as u32 });
                            let caja2 = caja_de(d, e, f, rec);
                            if let Some(caja2) = caja2 {
                                for ty in caja2.y0 as usize / LADO..=(caja2.y1 as usize - 1) / LADO {
                                    for tx in caja2.x0 as usize / LADO..=(caja2.x1 as usize - 1) / LADO {
                                        let t = ty * cols + tx;
                                        nuevas[t] = huella(nuevas[t], h2);
                                        cubos[t].push(idx2);
                                    }
                                }
                            }
                            // Baldosas enteras dentro del rectángulo (y del recorte).
                            let x0 = r.x0.max(rec.x0);
                            let y0 = r.y0.max(rec.y0);
                            let x1 = r.x1.min(rec.x1);
                            let y1 = r.y1.min(rec.y1);
                            if let (true, Some(idx), Some(_)) = (x1 > x0 && y1 > y0, idx1, caja2) {
                                let tx0 = (x0 as usize).div_ceil(LADO);
                                let ty0 = (y0 as usize).div_ceil(LADO);
                                // La última baldosa de cada fila/columna puede ser más chica que LADO.
                                let entera = |fin: usize, total: usize| if fin >= total { total.div_ceil(LADO) } else { fin / LADO };
                                let tx1 = entera(x1 as usize, ancho);
                                let ty1 = entera(y1 as usize, alto);
                                for ty in ty0..ty1 {
                                    for tx in tx0..tx1 {
                                        let t = ty * cols + tx;
                                        let cubo = &mut cubos[t];
                                        cubo.clear();
                                        cubo.push(idx);
                                        cubo.push(idx2);
                                        nuevas[t] = huella(huella(SEMILLA, h), h2);
                                        tapada[t] = true;
                                    }
                                }
                            }
                            k += 6;
                            continue;
                        }
                    }
                }
                k += 3;
            }
        }

        // 3. ¿Qué baldosas cambiaron?
        let todo = std::mem::take(&mut self.repintar_todo);
        let sucias: Vec<usize> = (0..n).filter(|t| todo || nuevas[*t] != self.huellas[*t]).collect();
        self.baldosas_pintadas = sucias.len();
        if sucias.is_empty() {
            self.huellas = nuevas;
            self.cubos = cubos;
            return None;
        }

        // 4. Pintarlas, repartidas entre los núcleos.
        let hilos = if self.hilos == 0 { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) } else { self.hilos };
        let hilos = hilos.clamp(1, 16).min(sucias.len());
        let destino = Destino { px: lienzo.px.as_mut_ptr(), ancho };
        let siguiente = AtomicUsize::new(0);
        let trabajo = || loop {
            let i = siguiente.fetch_add(1, Ordering::Relaxed);
            let Some(&t) = sucias.get(i) else { break };
            let (tx, ty) = (t % cols, t / cols);
            let zona = Recorte {
                x0: (tx * LADO) as i32,
                y0: (ty * LADO) as i32,
                x1: ((tx + 1) * LADO).min(ancho) as i32,
                y1: ((ty + 1) * LADO).min(alto) as i32,
            };
            if !tapada[t] {
                for y in zona.y0..zona.y1 {
                    // Cada baldosa la pinta un solo hilo: nadie más toca estas filas.
                    let fila = unsafe { std::slice::from_raw_parts_mut(destino.px.add(y as usize * ancho + zona.x0 as usize), (zona.x1 - zona.x0) as usize) };
                    fila.fill(0xFF00_0000);
                }
            }
            for idx in &cubos[t] {
                let tri = tris[*idx as usize];
                let m = &mallas[tri.malla as usize];
                let Some((a, b, c)) = vertices(m, tri.desde as usize) else { continue };
                let rec = Recorte { x0: m.recorte.x0.max(zona.x0), y0: m.recorte.y0.max(zona.y0), x1: m.recorte.x1.min(zona.x1), y1: m.recorte.y1.min(zona.y1) };
                if rec.x0 < rec.x1 && rec.y0 < rec.y1 {
                    triangulo(destino, rec, m.tex, a, b, c);
                }
            }
        };
        if hilos == 1 {
            trabajo();
        } else {
            std::thread::scope(|s| {
                for _ in 0..hilos {
                    s.spawn(&trabajo);
                }
            });
        }

        // 5. La zona que cambió, para copiar solo eso a la pantalla.
        let mut dano: Option<Dano> = None;
        for t in &sucias {
            let (tx, ty) = (t % cols, t / cols);
            let d = Dano { x0: tx * LADO, y0: ty * LADO, x1: ((tx + 1) * LADO).min(ancho), y1: ((ty + 1) * LADO).min(alto) };
            dano = Some(dano.map_or(d, |p| p.unir(d)));
        }
        self.huellas = nuevas;
        self.cubos = cubos;
        dano
    }
}

#[inline(always)]
fn vertices(m: &Malla, k: usize) -> Option<(V, V, V)> {
    let i = &m.indices[k..k + 3];
    Some((*m.vs.get(i[0] as usize)?, *m.vs.get(i[1] as usize)?, *m.vs.get(i[2] as usize)?))
}

/// La caja de píxeles que puede tocar un triángulo, ya recortada. `None` si queda fuera.
#[inline(always)]
fn caja_de(a: V, b: V, c: V, rec: Recorte) -> Option<Recorte> {
    let min_x = a.x.min(b.x).min(c.x);
    let max_x = a.x.max(b.x).max(c.x);
    let min_y = a.y.min(b.y).min(c.y);
    let max_y = a.y.max(b.y).max(c.y);
    if !(min_x.is_finite() && max_x.is_finite() && min_y.is_finite() && max_y.is_finite()) {
        return None;
    }
    // Un píxel se pinta si su centro (x + 0,5) cae dentro: de ahí el redondeo.
    let caja = Recorte {
        x0: ((min_x - 0.5).ceil().max(rec.x0 as f32) as i32),
        y0: ((min_y - 0.5).ceil().max(rec.y0 as f32) as i32),
        x1: ((max_x - 0.5).ceil().min(rec.x1 as f32) as i32),
        y1: ((max_y - 0.5).ceil().min(rec.y1 as f32) as i32),
    };
    (caja.x0 < caja.x1 && caja.y0 < caja.y1).then_some(caja)
}

#[inline(always)]
fn huella_de(clave: u64, a: V, b: V, c: V) -> u64 {
    let mut h = clave;
    for v in [a, b, c] {
        h = huella(h, ((v.x.to_bits() as u64) << 32) | v.y.to_bits() as u64);
        h = huella(h, ((v.u.to_bits() as u64) << 32) | v.v.to_bits() as u64);
        h = huella(h, v.c as u64);
    }
    h
}

/// Si dos triángulos seguidos forman un rectángulo derecho, de un solo color opaco y sin
/// textura, devuelve los píxeles que cubre por completo.
fn rectangulo_opaco(m: &Malla, t1: [V; 3], t2: [V; 3]) -> Option<Recorte> {
    let c = t1[0].c;
    if c >> 24 != 255 {
        return None;
    }
    let todos = [t1[0], t1[1], t1[2], t2[0], t2[1], t2[2]];
    if todos.iter().any(|v| v.c != c || v.u != t1[0].u || v.v != t1[0].v) {
        return None;
    }
    // El punto de textura debe ser blanco opaco (el de «sin textura» de egui).
    if m.tex.cerca(t1[0].u, t1[0].v) != 0xFFFF_FFFF {
        return None;
    }
    let min_x = todos.iter().map(|v| v.x).fold(f32::INFINITY, f32::min);
    let max_x = todos.iter().map(|v| v.x).fold(f32::NEG_INFINITY, f32::max);
    let min_y = todos.iter().map(|v| v.y).fold(f32::INFINITY, f32::min);
    let max_y = todos.iter().map(|v| v.y).fold(f32::NEG_INFINITY, f32::max);
    // Todos los vértices en las esquinas de la caja…
    let en_esquina = |v: &V| (v.x == min_x || v.x == max_x) && (v.y == min_y || v.y == max_y);
    if !todos.iter().all(en_esquina) {
        return None;
    }
    // …y entre los dos triángulos, las cuatro esquinas (comparten una diagonal).
    let esquina = |v: &V| ((v.x == max_x) as u8) | (((v.y == max_y) as u8) << 1);
    let mascara = |t: &[V; 3]| t.iter().fold(0u8, |m, v| m | (1 << esquina(v)));
    let (m1, m2) = (mascara(&t1), mascara(&t2));
    if m1.count_ones() != 3 || m2.count_ones() != 3 || (m1 | m2) != 0b1111 {
        return None;
    }
    // Solo los píxeles cuyo centro queda dentro están cubiertos seguro.
    let r = Recorte {
        x0: (min_x - 0.5).ceil() as i32,
        y0: (min_y - 0.5).ceil() as i32,
        x1: (max_x - 0.5).ceil() as i32,
        y1: (max_y - 0.5).ceil() as i32,
    };
    (r.x1 - r.x0 >= LADO as i32 && r.y1 - r.y0 >= LADO as i32).then_some(r)
}

/// Pinta un triángulo dentro de `rec`, fila por fila. Un píxel se pinta si su centro cae dentro.
fn triangulo(dst: Destino, rec: Recorte, tex: &Textura, a: V, b: V, c: V) {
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
    let opaco = (a.c & b.c & c.c) >> 24 == 255;

    let modo = if texel_fijo {
        let texel = tex.cerca(a.u, a.v);
        if color_plano {
            Modo::Plano(modular(a.c, texel))
        } else if texel == 0xFFFF_FFFF && opaco {
            Modo::DegradadoOpaco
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
        // `rec` está dentro de la baldosa de este hilo: nadie más escribe aquí.
        let tramo = unsafe { std::slice::from_raw_parts_mut(dst.px.add(y as usize * dst.ancho + x0 as usize), (x1 - x0) as usize) };
        let xc = x0 as f32 + 0.5;
        match modo {
            Modo::Plano(c) => {
                if c >> 24 == 255 {
                    tramo.fill(c);
                } else if c != 0 {
                    // Mismo color sobre toda la fila: la parte que no depende del fondo se calcula una vez.
                    let a = c >> 24;
                    let inv = 256 - (a + (a >> 7));
                    let s_rb = c & 0x00FF_00FF;
                    let s_ga = (c >> 8) & 0x00FF_00FF;
                    for p in tramo.iter_mut() {
                        let d = *p;
                        let rb = ((((d & 0x00FF_00FF) * inv) >> 8) & 0x00FF_00FF) + s_rb;
                        let ga = (((((d >> 8) & 0x00FF_00FF) * inv) >> 8) & 0x00FF_00FF) + s_ga;
                        let rb = (rb | (0x0100_0100 - ((rb >> 8) & 0x0001_0001))) & 0x00FF_00FF;
                        let ga = (ga | (0x0100_0100 - ((ga >> 8) & 0x0001_0001))) & 0x00FF_00FF;
                        *p = rb | (ga << 8) | 0xFF00_0000;
                    }
                }
            }
            Modo::DegradadoOpaco => {
                // Degradado sin transparencia (el fondo de pantalla): solo hay que calcular el color.
                // Punto fijo 16.16 por canal: sumar es más rápido que convertir cada píxel.
                let mut val = [0i32; 3];
                let mut paso = [0i32; 3];
                for i in 0..3 {
                    let (f0, dx, dy) = col[i];
                    let ini = f0 + dx * (xc - a.x) + dy * (yc - a.y);
                    val[i] = (ini.clamp(0.0, 255.0) * 65536.0) as i32;
                    paso[i] = (dx * 65536.0) as i32;
                }
                let (mut r, mut g, mut b) = (val[0], val[1], val[2]);
                let (pr, pg, pb) = (paso[0], paso[1], paso[2]);
                // Dentro del triángulo el color no se sale de 0..255 salvo por redondeo: basta un tope barato.
                let tope = |v: i32| ((v >> 16).clamp(0, 255)) as u32;
                for p in tramo.iter_mut() {
                    *p = tope(r) | (tope(g) << 8) | (tope(b) << 16) | 0xFF00_0000;
                    r = r.wrapping_add(pr);
                    g = g.wrapping_add(pg);
                    b = b.wrapping_add(pb);
                }
            }
            Modo::Degradado(texel) => {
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
                    if !suave {
                        for p in tramo.iter_mut() {
                            let t = tex.cerca(u, v);
                            if t != 0 {
                                *p = mezclar(*p, modular(c, t));
                            }
                            u += dudx;
                            v += dvdx;
                        }
                    } else {
                        for p in tramo.iter_mut() {
                            let t = tex.suavizado(u, v);
                            if t != 0 {
                                *p = mezclar(*p, modular(c, t));
                            }
                            u += dudx;
                            v += dvdx;
                        }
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
    /// El color cambia de un vértice a otro, sin transparencia ni textura.
    DegradadoOpaco,
    /// El color cambia de un vértice a otro; la textura aporta un solo punto.
    Degradado(u32),
    /// Hay que leer la textura en cada píxel (letras, imágenes).
    Textura,
}
