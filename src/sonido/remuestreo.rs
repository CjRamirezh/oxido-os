//! Cambiar la frecuencia de muestreo de una canción.
//!
//! Cada archivo viene grabado a su frecuencia (44 100 muestras por segundo un disco, 22 050 una
//! grabación liviana, 48 000 un video) y la salida del equipo no las acepta todas: en la
//! SM-T510, a 22 050 no suena. Cuando la del archivo no es una de las que la salida acepta, se
//! convierte aquí a una que sí.
//!
//! Convertir es calcular cuánto valía la onda en los instantes nuevos, que caen entre muestra y
//! muestra. La manera correcta es reconstruir la onda con la función «sinc» (la que deja pasar
//! todo hasta una frecuencia y nada más arriba), recortada con una ventana para que alcance con
//! pocas muestras vecinas. Los coeficientes se calculan una vez, para una cantidad fija de
//! posiciones intermedias, y después cada muestra de salida es una suma de productos.

/// Cuántas muestras vecinas entran en cada cálculo.
const VECINAS: usize = 32;
/// En cuántas posiciones intermedias se divide el espacio entre dos muestras.
const POSICIONES: usize = 128;

pub struct Remuestreador {
    /// Cuántas muestras de entrada se avanza por cada una de salida.
    paso: f64,
    /// Dónde cae la próxima muestra de salida, medido en muestras de entrada desde el
    /// principio de `cola`.
    donde: f64,
    /// Lo de entrada que todavía hace falta (izquierda y derecha intercaladas).
    cola: Vec<f32>,
    /// Los coeficientes: una fila por posición intermedia.
    tabla: Vec<[f32; VECINAS]>,
}

impl Remuestreador {
    /// Para pasar de `entrada` muestras por segundo a `salida`.
    pub fn nuevo(entrada: u32, salida: u32) -> Remuestreador {
        let paso = entrada as f64 / salida.max(1) as f64;
        // Al bajar de frecuencia hay que quitar antes lo que la frecuencia nueva no puede
        // representar: el corte baja en la misma proporción. (Un poco menos del tope, para
        // que el filtro alcance a cerrarse.)
        let corte = (1.0 / paso).min(1.0) * 0.94;
        let medio = VECINAS as f64 / 2.0;
        let tabla = (0..=POSICIONES)
            .map(|p| {
                let fraccion = p as f64 / POSICIONES as f64;
                let mut fila = [0f32; VECINAS];
                let mut suma = 0.0;
                for (k, c) in fila.iter_mut().enumerate() {
                    // La distancia, en muestras de entrada, entre la vecina k y el instante buscado.
                    let t = k as f64 - (medio - 1.0) - fraccion;
                    let x = std::f64::consts::PI * t * corte;
                    let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
                    // Ventana de Blackman: se va a cero suavemente hacia los bordes.
                    let u = (t / medio).clamp(-1.0, 1.0);
                    let ventana = 0.42 + 0.5 * (std::f64::consts::PI * u).cos() + 0.08 * (2.0 * std::f64::consts::PI * u).cos();
                    let valor = corte * sinc * ventana;
                    suma += valor;
                    *c = valor as f32;
                }
                // Cada fila suma uno: un volumen parejo sale igual de parejo.
                fila.iter_mut().for_each(|c| *c = (*c as f64 / suma) as f32);
                fila
            })
            .collect();
        // Se parte con silencio por delante, para que la primera muestra tenga vecinas.
        Remuestreador { paso, donde: (VECINAS / 2 - 1) as f64, cola: vec![0.0; (VECINAS / 2 - 1) * 2], tabla }
    }

    /// Convierte un tramo (izquierda y derecha intercaladas) y agrega el resultado a `salida`.
    /// Lo que quede sin vecinas suficientes espera al tramo siguiente.
    pub fn convertir(&mut self, entrada: &[i16], salida: &mut Vec<i16>) {
        self.cola.extend(entrada.iter().map(|m| *m as f32));
        let cuadros = self.cola.len() / 2;
        loop {
            let base = self.donde.floor() as usize;
            // Hacen falta las vecinas de ambos lados.
            if base + VECINAS / 2 + 1 > cuadros {
                break;
            }
            let fila = &self.tabla[((self.donde - base as f64) * POSICIONES as f64).round() as usize];
            let primera = base + 1 - VECINAS / 2;
            let (mut izquierda, mut derecha) = (0f32, 0f32);
            for (k, c) in fila.iter().enumerate() {
                izquierda += self.cola[(primera + k) * 2] * c;
                derecha += self.cola[(primera + k) * 2 + 1] * c;
            }
            salida.push(izquierda.round().clamp(-32768.0, 32767.0) as i16);
            salida.push(derecha.round().clamp(-32768.0, 32767.0) as i16);
            self.donde += self.paso;
        }
        // Se bota lo que ya no va a hacer falta.
        let sobran = (self.donde.floor() as usize + 1).saturating_sub(VECINAS / 2).min(cuadros);
        self.cola.drain(..sobran * 2);
        self.donde -= sobran as f64;
    }
}
