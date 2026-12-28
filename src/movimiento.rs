//! El sensor de movimiento (un acelerómetro): de sus lecturas, qué borde de la pantalla quedó
//! hacia arriba. Con eso el sistema gira lo que dibuja cuando la persona gira el equipo.
//!
//! Aquí no se lee ni se escribe nada: entran números y salen decisiones, para poder probarlo
//! entero. Quien abre el sensor del kernel es `directo/acelerometro.rs`.
//!
//! Un acelerómetro quieto mide la fuerza que lo sostiene contra la gravedad: 1 g apuntando al
//! cielo. Visto desde la pantalla, esa flecha dice cuál de sus bordes está arriba.

/// El borde del panel que apunta al cielo. El panel se mira como lo numera el kernel (en una
/// tablet, normalmente en vertical): «arriba» es su borde superior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lado {
    Arriba,
    Derecha,
    Abajo,
    Izquierda,
}

impl Lado {
    const TODOS: [Lado; 4] = [Lado::Arriba, Lado::Derecha, Lado::Abajo, Lado::Izquierda];

    /// Hacia dónde apunta ese borde, en grados: 0 arriba, 90 a la derecha, 180 abajo, −90 a la izquierda.
    fn grados(self) -> f32 {
        match self {
            Lado::Arriba => 0.0,
            Lado::Derecha => 90.0,
            Lado::Abajo => 180.0,
            Lado::Izquierda => -90.0,
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Lado::Arriba => "arriba",
            Lado::Derecha => "derecha",
            Lado::Abajo => "abajo",
            Lado::Izquierda => "izquierda",
        }
    }

    pub fn nombre_en(self) -> &'static str {
        match self {
            Lado::Arriba => "top",
            Lado::Derecha => "right",
            Lado::Abajo => "bottom",
            Lado::Izquierda => "left",
        }
    }
}

/// La diferencia entre dos ángulos, en grados, por el camino corto (0 a 180).
fn distancia(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Cómo está puesto el sensor respecto del panel: de cuál de sus ejes, y con qué signo, sale
/// cada eje del panel. Los del panel son, en este orden: hacia su borde derecho, hacia su borde
/// de arriba y hacia afuera de la pantalla (hacia quien la mira).
///
/// Se escribe como tres textos: `["x", "y", "z"]` si coinciden, `["-y", "x", "z"]` si el
/// «derecha» del panel es el «y» del sensor al revés y el «arriba» es su «x».
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ejes([(usize, f32); 3]);

impl Default for Ejes {
    fn default() -> Self {
        Ejes([(0, 1.0), (1, 1.0), (2, 1.0)])
    }
}

impl Ejes {
    pub fn desde<T: AsRef<str>>(textos: &[T]) -> Result<Ejes, String> {
        if textos.len() != 3 {
            return Err(format!("los ejes son tres (derecha, arriba y afuera del panel); hay {}", textos.len()));
        }
        let mut ejes = [(0usize, 1.0f32); 3];
        let mut usados = [false; 3];
        for (i, texto) in textos.iter().enumerate() {
            let texto = texto.as_ref().trim();
            let (signo, letra) = match texto.strip_prefix('-') {
                Some(resto) => (-1.0, resto),
                None => (1.0, texto.strip_prefix('+').unwrap_or(texto)),
            };
            let cual = match letra.trim() {
                "x" | "X" => 0,
                "y" | "Y" => 1,
                "z" | "Z" => 2,
                _ => return Err(format!("eje desconocido: «{texto}» (se escribe x, y o z, con un - delante si va al revés)")),
            };
            if usados[cual] {
                return Err(format!("el eje «{letra}» del sensor está dos veces"));
            }
            usados[cual] = true;
            ejes[i] = (cual, signo);
        }
        Ok(Ejes(ejes))
    }

    /// Una lectura del sensor, llevada a los ejes del panel.
    pub fn al_panel(&self, v: [f32; 3]) -> [f32; 3] {
        [v[self.0[0].0] * self.0[0].1, v[self.0[1].0] * self.0[1].1, v[self.0[2].0] * self.0[2].1]
    }
}

/// Lo que se entiende de la última lectura (para mostrarlo en el diagnóstico).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lectura {
    /// La fuerza en los ejes del panel (derecha, arriba, afuera), en g, ya suavizada.
    pub g: [f32; 3],
    /// Cuánta fuerza hay en total: 1 si el equipo está quieto.
    pub fuerza: f32,
    /// Hacia qué lado del panel está el cielo: 0° su borde de arriba, 90° el derecho, ±180° el
    /// de abajo, −90° el izquierdo.
    pub angulo: f32,
    /// Cuánto se levanta la pantalla de la horizontal: 0° acostada en una mesa, 90° parada.
    pub inclinacion: f32,
}

// Cuánto se suavizan las lecturas: lo que tarda en seguir un cambio, en segundos.
const SUAVIZADO: f64 = 0.25;
// Con menos o más fuerza que esto, el equipo se está moviendo o sacudiendo: no se decide nada.
const FUERZA: std::ops::RangeInclusive<f32> = 0.6..=1.4;
// Más acostada que esto (en grados sobre la horizontal), ningún borde está claramente arriba.
const INCLINACION_MINIMA: f32 = 24.0;
// Para cambiar de lado, el cielo tiene que quedar a menos de estos grados del lado nuevo (a 45
// está justo entre dos: sin este margen, sostenerla en diagonal la haría ir y venir).
const CERCA: f32 = 30.0;
// Y quedarse ahí este tiempo, en segundos.
const ESPERA: f64 = 0.5;

/// Decide qué borde está arriba a partir de las lecturas, sin apuro: suaviza, no hace caso
/// mientras el equipo se mueve o está acostado, y pide que el lado nuevo se mantenga un rato.
#[derive(Clone, Debug)]
pub struct Orientador {
    ejes: Ejes,
    /// Cuánto marca el sensor por cada g.
    por_g: f32,
    suave: Option<[f32; 3]>,
    ultimo: f64,
    lado: Option<Lado>,
    candidato: Option<(Lado, f64)>,
}

impl Orientador {
    pub fn nuevo(ejes: Ejes, por_g: f32) -> Orientador {
        Orientador { ejes, por_g: if por_g > 0.0 { por_g } else { 1.0 }, suave: None, ultimo: 0.0, lado: None, candidato: None }
    }

    /// Olvida lo anterior (el sensor estuvo apagado: el equipo pudo girarse mientras tanto).
    pub fn reiniciar(&mut self) {
        self.suave = None;
        self.lado = None;
        self.candidato = None;
    }

    /// El lado decidido, si ya hay uno.
    pub fn lado(&self) -> Option<Lado> {
        self.lado
    }

    /// Lo que dice la lectura suavizada de ahora.
    pub fn lectura(&self) -> Option<Lectura> {
        let g = self.suave?;
        let fuerza = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
        let plano = (g[0] * g[0] + g[1] * g[1]).sqrt();
        Some(Lectura { g, fuerza, angulo: g[0].atan2(g[1]).to_degrees(), inclinacion: if fuerza > 0.0 { (plano / fuerza).min(1.0).asin().to_degrees() } else { 0.0 } })
    }

    /// Una lectura del sensor (tal como la entrega, en sus ejes y unidades) tomada en el
    /// segundo `t`. Devuelve el lado decidido tras ella.
    pub fn muestra(&mut self, cruda: [i32; 3], t: f64) -> Option<Lado> {
        let nueva = self.ejes.al_panel([cruda[0] as f32 / self.por_g, cruda[1] as f32 / self.por_g, cruda[2] as f32 / self.por_g]);
        let paso = t - self.ultimo;
        self.ultimo = t;
        let suave = match self.suave {
            // Tras una pausa larga lo anterior ya no dice nada: se parte de esta lectura.
            Some(antes) if (0.0..1.0).contains(&paso) => {
                let peso = (paso / (SUAVIZADO + paso)) as f32;
                [antes[0] + (nueva[0] - antes[0]) * peso, antes[1] + (nueva[1] - antes[1]) * peso, antes[2] + (nueva[2] - antes[2]) * peso]
            }
            _ => {
                self.candidato = None;
                nueva
            }
        };
        self.suave = Some(suave);
        let Some(l) = self.lectura() else { return self.lado };
        let ahora = (nueva[0] * nueva[0] + nueva[1] * nueva[1] + nueva[2] * nueva[2]).sqrt();
        if !FUERZA.contains(&ahora) || !FUERZA.contains(&l.fuerza) || l.inclinacion < INCLINACION_MINIMA {
            self.candidato = None;
            return self.lado;
        }
        let Some(propuesto) = Lado::TODOS.into_iter().find(|lado| distancia(l.angulo, lado.grados()) <= CERCA) else {
            // En diagonal: se queda como estaba.
            self.candidato = None;
            return self.lado;
        };
        if Some(propuesto) == self.lado {
            self.candidato = None;
            return self.lado;
        }
        match self.candidato {
            Some((lado, desde)) if lado == propuesto => {
                if t - desde >= ESPERA {
                    self.lado = Some(propuesto);
                    self.candidato = None;
                }
            }
            _ => self.candidato = Some((propuesto, t)),
        }
        self.lado
    }
}

/// Arma las lecturas del sensor a partir de los avisos «tipo, código, valor» del kernel.
///
/// Hay dos costumbres. Los kernel de Samsung entregan el acelerómetro como movimientos
/// relativos (`EV_REL`: X, Y, Z, y la hora en otros dos códigos); los demás, como posiciones
/// (`EV_ABS`). En los dos casos los ejes son los códigos 0, 1 y 2, y un `SYN_REPORT` cierra la
/// lectura. Un eje que no viene conserva su valor: el kernel se guarda los relativos que valen
/// cero y las posiciones que no cambiaron.
#[derive(Clone, Copy, Debug, Default)]
pub struct Armador {
    ejes: [i32; 3],
    hay: bool,
}

const EV_SYN: u16 = 0;
const EV_REL: u16 = 2;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;

impl Armador {
    /// Un aviso del kernel. Devuelve la lectura cuando se completa.
    pub fn aviso(&mut self, tipo: u16, codigo: u16, valor: i32) -> Option<[i32; 3]> {
        match (tipo, codigo) {
            (EV_REL | EV_ABS, 0..=2) => {
                self.ejes[codigo as usize] = valor;
                self.hay = true;
                None
            }
            (EV_SYN, SYN_REPORT) if self.hay => {
                self.hay = false;
                Some(self.ejes)
            }
            _ => None,
        }
    }
}
