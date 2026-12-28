//! SBC: cómo viaja la música por Bluetooth.
//!
//! El aire no da para mandar las muestras tal cual, así que se comprimen. Hay varios formatos;
//! SBC es el que todo parlante o audífono está obligado a entender, y es el que se usa aquí.
//!
//! Cada trama lleva 128 muestras por canal (unos 3 milésimos de segundo). El sonido se separa en
//! ocho franjas, de grave a agudo; se reparte una cantidad fija de bits entre las franjas, más
//! donde hay más que contar; y cada muestra se escribe con los bits que le tocaron. Los pasos y
//! las tablas son los de la especificación A2DP 1.3, apéndice B.

pub const FRANJAS: usize = 8;

/// El filtro que separa las franjas (tabla «Proto_8_80»). La segunda mitad es la primera al revés.
const FILTRO: [f32; 80] = filtro();

const MEDIO_FILTRO: [f32; 41] = [
    0.0, 1.565_754e-4, 3.432_564_3e-4, 5.546_202e-4, 8.239_195e-4, 1.139_925_1e-3, 1.476_401_7e-3, 1.783_717_3e-3, //
    2.011_825_4e-3, 2.103_719_9e-3, 1.994_545_5e-3, 1.616_562_8e-3, 9.021_545e-4, -1.788_053_6e-4, -1.649_731e-3, -3.497_174_5e-3, //
    5.659_494_7e-3, 8.029_412e-3, 1.045_844_4e-2, 1.274_723_4e-2, 1.465_252_6e-2, 1.590_456e-2, 1.622_084_7e-2, 1.531_841_1e-2, //
    1.293_718_1e-2, 8.857_575e-3, 2.924_084_4e-3, -4.915_780_2e-3, -1.464_040_8e-2, -2.610_987_5e-2, -3.907_514e-2, -5.318_730_3e-2, //
    6.799_894e-2, 8.298_476e-2, 9.757_539e-2, 1.111_966_9e-1, 1.232_645_5e-1, 1.332_644_2e-1, 1.407_535_1e-1, 1.453_898_5e-1, //
    1.469_550_7e-1,
];

const fn filtro() -> [f32; 80] {
    let mut c = [0.0; 80];
    let mut i = 0;
    while i < 80 {
        // Al reflejarse, los grupos de ocho impares cambian de signo salvo su primer valor.
        c[i] = if i <= 40 {
            MEDIO_FILTRO[i]
        } else if i % 16 == 0 {
            -MEDIO_FILTRO[80 - i]
        } else {
            MEDIO_FILTRO[80 - i]
        };
        i += 1;
    }
    c
}

/// Cómo se comprime: lo que se acordó con el parlante.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Forma {
    /// 44100 o 48000.
    pub frecuencia: u32,
    /// 4, 8, 12 o 16.
    pub bloques: usize,
    /// Guardar juntas la parte común de los dos canales y la diferencia, cuando conviene.
    pub conjunto: bool,
    /// Cuántos bits se reparten en cada bloque. Más es mejor sonido y más aire ocupado.
    pub bitpool: u8,
}

impl Forma {
    /// Muestras por canal que lleva una trama.
    pub fn muestras(&self) -> usize {
        self.bloques * FRANJAS
    }

    /// Cuántos bytes ocupa una trama.
    pub fn largo(&self) -> usize {
        let bits = self.bloques * self.bitpool as usize + if self.conjunto { FRANJAS } else { 0 };
        4 + FRANJAS + bits.div_ceil(8)
    }
}

/// Qué tan fuerte se oye cada franja (tabla de la especificación, para 44,1 y 48 kHz).
const AJUSTE_AL_OIDO: [i32; FRANJAS] = [-4, 0, 0, 0, 0, 0, 1, 2];

/// Reparte los bits de un bloque entre las franjas de los dos canales.
pub fn repartir(escalas: &[[u8; FRANJAS]; 2], bitpool: u8) -> [[u8; FRANJAS]; 2] {
    let bitpool = bitpool as i32;
    let mut necesidad = [[0i32; FRANJAS]; 2];
    let mut maxima = 0;
    for c in 0..2 {
        for f in 0..FRANJAS {
            let e = escalas[c][f] as i32;
            necesidad[c][f] = if e == 0 {
                -5
            } else {
                let fuerza = e - AJUSTE_AL_OIDO[f];
                if fuerza > 0 { fuerza / 2 } else { fuerza }
            };
            maxima = maxima.max(necesidad[c][f]);
        }
    }
    // Se baja un «nivel del agua» hasta que lo que asoma gasta los bits que hay.
    let (mut usados, mut tajada, mut nivel) = (0, 0, maxima + 1);
    loop {
        nivel -= 1;
        usados += tajada;
        tajada = 0;
        for n in necesidad.iter().flatten() {
            if *n > nivel + 1 && *n < nivel + 16 {
                tajada += 1;
            } else if *n == nivel + 1 {
                tajada += 2;
            }
        }
        if usados + tajada >= bitpool {
            break;
        }
    }
    if usados + tajada == bitpool {
        usados += tajada;
        nivel -= 1;
    }
    let mut bits = [[0i32; FRANJAS]; 2];
    for c in 0..2 {
        for f in 0..FRANJAS {
            bits[c][f] = if necesidad[c][f] < nivel + 2 { 0 } else { (necesidad[c][f] - nivel).min(16) };
        }
    }
    // Lo que sobra, de a uno, partiendo por los graves.
    'primera: for f in 0..FRANJAS {
        for c in 0..2 {
            if usados >= bitpool {
                break 'primera;
            }
            if bits[c][f] >= 2 && bits[c][f] < 16 {
                bits[c][f] += 1;
                usados += 1;
            } else if necesidad[c][f] == nivel + 1 && bitpool > usados + 1 {
                bits[c][f] = 2;
                usados += 2;
            }
        }
    }
    'segunda: for f in 0..FRANJAS {
        for c in 0..2 {
            if usados >= bitpool {
                break 'segunda;
            }
            if bits[c][f] < 16 {
                bits[c][f] += 1;
                usados += 1;
            }
        }
    }
    bits.map(|canal| canal.map(|b| b as u8))
}

/// La suma de comprobación de la cabecera.
pub fn suma(bytes: &[u8]) -> u8 {
    let mut s = 0x0Fu8;
    for b in bytes {
        s ^= b;
        for _ in 0..8 {
            s = if s & 0x80 != 0 { (s << 1) ^ 0x1D } else { s << 1 };
        }
    }
    s
}

/// Escribe números de cualquier cantidad de bits, uno detrás de otro.
struct Escritor<'a> {
    salida: &'a mut Vec<u8>,
    pendiente: u32,
    bits: u32,
}

impl Escritor<'_> {
    fn poner(&mut self, valor: u32, bits: u32) {
        self.pendiente = self.pendiente << bits | valor;
        self.bits += bits;
        while self.bits >= 8 {
            self.bits -= 8;
            self.salida.push((self.pendiente >> self.bits) as u8);
        }
        self.pendiente &= (1 << self.bits) - 1;
    }
    fn cerrar(mut self) {
        if self.bits > 0 {
            let faltan = 8 - self.bits;
            self.poner(0, faltan);
        }
    }
}

pub struct Codificador {
    pub forma: Forma,
    /// Las últimas 80 muestras de cada canal, la más nueva primero.
    historia: [[f32; 80]; 2],
    cosenos: [[f32; 16]; FRANJAS],
}

impl Codificador {
    pub fn nuevo(forma: Forma) -> Self {
        let mut cosenos = [[0.0; 16]; FRANJAS];
        for (f, fila) in cosenos.iter_mut().enumerate() {
            for (k, c) in fila.iter_mut().enumerate() {
                *c = ((f as f32 + 0.5) * (k as f32 - 4.0) * std::f32::consts::PI / 8.0).cos();
            }
        }
        Codificador { forma, historia: [[0.0; 80]; 2], cosenos }
    }

    /// Ocho muestras nuevas de un canal, separadas en franjas.
    fn separar(&mut self, canal: usize, nuevas: impl Iterator<Item = i16>) -> [f32; FRANJAS] {
        let h = &mut self.historia[canal];
        h.copy_within(0..72, 8);
        for (i, m) in nuevas.enumerate().take(8) {
            h[7 - i] = m as f32;
        }
        let mut suma = [0.0f32; 16];
        for (i, s) in suma.iter_mut().enumerate() {
            *s = (0..5).map(|j| FILTRO[i + j * 16] * h[i + j * 16]).sum();
        }
        std::array::from_fn(|f| self.cosenos[f].iter().zip(&suma).map(|(c, s)| c * s).sum())
    }

    /// Comprime una trama (`forma.muestras()` muestras por canal, intercaladas) y la agrega a
    /// `salida`.
    pub fn trama(&mut self, muestras: &[i16], salida: &mut Vec<u8>) {
        let bloques = self.forma.bloques;
        debug_assert_eq!(muestras.len(), self.forma.muestras() * 2);
        let mut franjas = [[[0.0f32; FRANJAS]; 16]; 2];
        for (b, trozo) in muestras.chunks_exact(FRANJAS * 2).take(bloques).enumerate() {
            for (c, canal) in franjas.iter_mut().enumerate() {
                canal[b] = self.separar(c, trozo.iter().skip(c).step_by(2).copied());
            }
        }
        // La escala de una franja: la potencia de dos donde cabe su muestra más grande.
        let escala = |de: &dyn Fn(usize) -> f32| -> u8 {
            let maximo = (0..bloques).map(|b| de(b).abs()).fold(0.0f32, f32::max);
            (0..15).find(|e| maximo < (2u32 << e) as f32).unwrap_or(15)
        };
        let mut escalas = [[0u8; FRANJAS]; 2];
        let mut juntas = 0u8;
        for f in 0..FRANJAS {
            let (izq, der) = (escala(&|b| franjas[0][b][f]), escala(&|b| franjas[1][b][f]));
            (escalas[0][f], escalas[1][f]) = (izq, der);
            // (La última franja nunca va junta: así es el formato.)
            if self.forma.conjunto && f < FRANJAS - 1 {
                let comun = escala(&|b| (franjas[0][b][f] + franjas[1][b][f]) / 2.0);
                let distinto = escala(&|b| (franjas[0][b][f] - franjas[1][b][f]) / 2.0);
                if comun + distinto < izq + der {
                    juntas |= 0x80 >> f;
                    (escalas[0][f], escalas[1][f]) = (comun, distinto);
                    for b in 0..bloques {
                        let (i, d) = (franjas[0][b][f], franjas[1][b][f]);
                        (franjas[0][b][f], franjas[1][b][f]) = ((i + d) / 2.0, (i - d) / 2.0);
                    }
                }
            }
        }
        let bits = repartir(&escalas, self.forma.bitpool);

        // Cabecera, escalas y suma.
        let frecuencia = if self.forma.frecuencia == 48000 { 3 } else { 2 };
        let modo = if self.forma.conjunto { 3 } else { 2 };
        let segundo = frecuencia << 6 | (bloques as u8 / 4 - 1) << 4 | modo << 2 | 1;
        let inicio = salida.len();
        salida.extend_from_slice(&[0x9C, segundo, self.forma.bitpool, 0]);
        if self.forma.conjunto {
            salida.push(juntas);
        }
        for canal in &escalas {
            salida.extend(canal.chunks_exact(2).map(|p| p[0] << 4 | p[1]));
        }
        let mut comprobado = vec![segundo, self.forma.bitpool];
        comprobado.extend_from_slice(&salida[inicio + 4..]);
        salida[inicio + 3] = suma(&comprobado);

        let mut escritor = Escritor { salida, pendiente: 0, bits: 0 };
        for b in 0..bloques {
            for c in 0..2 {
                for f in 0..FRANJAS {
                    let n = bits[c][f] as u32;
                    if n == 0 {
                        continue;
                    }
                    let niveles = ((1u32 << n) - 1) as f32;
                    let tope = (2u32 << escalas[c][f]) as f32;
                    let v = ((franjas[c][b][f] / tope + 1.0) * niveles / 2.0).floor();
                    escritor.poner(v.clamp(0.0, niveles) as u32, n);
                }
            }
        }
        escritor.cerrar();
    }
}

#[cfg(test)]
pub mod decodificador {
    //! Lo contrario, para comprobar en las pruebas que lo comprimido se vuelve a oír igual.
    use super::*;

    /// Descomprime tramas seguidas. Devuelve las muestras intercaladas.
    pub fn descomprimir(mut datos: &[u8]) -> Result<Vec<i16>, String> {
        let mut salida = Vec::new();
        let mut v = [[0.0f32; 160]; 2];
        while datos.len() >= 4 {
            if datos[0] != 0x9C || datos[1] & 1 != 1 {
                return Err(format!("no es una trama: {:02x?}", &datos[..4]));
            }
            let forma = Forma {
                frecuencia: if datos[1] >> 6 == 3 { 48000 } else { 44100 },
                bloques: ((datos[1] >> 4 & 3) as usize + 1) * 4,
                conjunto: datos[1] >> 2 & 3 == 3,
                bitpool: datos[2],
            };
            let largo = forma.largo();
            if datos.len() < largo {
                return Err("trama cortada".into());
            }
            let cabeza = if forma.conjunto { 13 } else { 12 };
            let mut comprobado = datos[1..3].to_vec();
            comprobado.extend_from_slice(&datos[4..cabeza]);
            if suma(&comprobado) != datos[3] {
                return Err("la suma no calza".into());
            }
            let juntas = if forma.conjunto { datos[4] } else { 0 };
            let mut escalas = [[0u8; FRANJAS]; 2];
            for (i, b) in datos[cabeza - 8..cabeza].iter().enumerate() {
                escalas[i / 4][i % 4 * 2] = b >> 4;
                escalas[i / 4][i % 4 * 2 + 1] = b & 15;
            }
            let bits = repartir(&escalas, forma.bitpool);
            let mut punto = cabeza * 8;
            let mut leer = |n: u8| {
                (0..n).fold(0u32, |v, _| {
                    let bit = datos[punto / 8] >> (7 - punto % 8) & 1;
                    punto += 1;
                    v << 1 | bit as u32
                })
            };
            for _ in 0..forma.bloques {
                let mut s = [[0.0f32; FRANJAS]; 2];
                for c in 0..2 {
                    for f in 0..FRANJAS {
                        if bits[c][f] > 0 {
                            let niveles = ((1u32 << bits[c][f]) - 1) as f32;
                            s[c][f] = (2u32 << escalas[c][f]) as f32 * ((leer(bits[c][f]) as f32 * 2.0 + 1.0) / niveles - 1.0);
                        }
                    }
                }
                for f in 0..FRANJAS {
                    if juntas & 0x80 >> f != 0 {
                        (s[0][f], s[1][f]) = (s[0][f] + s[1][f], s[0][f] - s[1][f]);
                    }
                }
                let mut fuera = [[0i16; 8]; 2];
                for c in 0..2 {
                    v[c].copy_within(0..144, 16);
                    for i in 0..16 {
                        v[c][i] = (0..8).map(|k| ((k as f32 + 0.5) * (i as f32 + 4.0) * std::f32::consts::PI / 8.0).cos() * s[c][k]).sum();
                    }
                    for j in 0..8 {
                        let x: f32 = (0..5).map(|i| v[c][i * 32 + j] * -8.0 * FILTRO[i * 16 + j] + v[c][i * 32 + 24 + j] * -8.0 * FILTRO[i * 16 + 8 + j]).sum();
                        fuera[c][j] = x.clamp(-32768.0, 32767.0) as i16;
                    }
                }
                salida.extend((0..8).flat_map(|j| [fuera[0][j], fuera[1][j]]));
            }
            datos = &datos[largo..];
        }
        Ok(salida)
    }
}
