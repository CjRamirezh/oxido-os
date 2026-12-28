//! El Bluetooth sin radio: la pila contra un audífono de mentira escrito aquí, y (si se pide)
//! contra un parlante de otra pila (`scripts/parlante_virtual.py`).

use crate::bluetooth::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// La música de prueba: una nota distinta por lado.
fn tono(desde: usize, cuadros: usize, frecuencia: f32) -> Vec<i16> {
    (desde..desde + cuadros)
        .flat_map(|i| {
            let t = i as f32 / frecuencia;
            [440.0, 880.0].map(|f| ((t * f * std::f32::consts::TAU).sin() * 12000.0) as i16)
        })
        .collect()
}

// ---------- Un chip y un audífono de mentira ----------

const SUYA: Direccion = Direccion([0x56, 0x34, 0x12, 0xEF, 0xCD, 0xAB]);
const AJENA: Direccion = Direccion([1, 2, 3, 4, 5, 6]);
const MANIJA: u16 = 0x0040;

/// Lo justo de un chip y de un audífono para que la pila haga todo el camino, con perillas para
/// portarse mal.
struct Aire {
    pila: pila::Pila,
    tubo: Arc<Tubo>,
    ahora: f64,
    /// Las órdenes que recibió el chip, con sus datos.
    ordenes: Vec<(u16, Vec<u8>)>,
    /// La clave que recuerda el audífono, si ya se emparejó.
    clave: Option<[u8; 16]>,
    tipo_de_clave: u8,
    largo_de_la_clave: u8,
    /// Los paquetes de datos que el chip tiene sin confirmar, y si los confirma.
    en_el_aire: usize,
    confirma: bool,
    /// El número del canal de la tablet para cada uno del audífono (0x50 + puerta) y cuántos abrió.
    senas: Option<u16>,
    musica: Option<u16>,
    canales_pedidos: Vec<u16>,
    paquetes: Vec<Vec<u8>>,
    preguntas: Vec<u8>,
}

impl Aire {
    fn nuevo(guardados: Vec<Guardado>) -> Aire {
        let tubo: Arc<Tubo> = Default::default();
        let clave = guardados.first().map(|g| g.clave);
        let pila = pila::Pila::nueva(guardados, tubo.clone(), 0.0);
        let mut a = Aire { pila, tubo, ahora: 0.0, ordenes: vec![], clave, tipo_de_clave: 4, largo_de_la_clave: 16, en_el_aire: 0, confirma: true, senas: None, musica: None, canales_pedidos: vec![], paquetes: vec![], preguntas: vec![] };
        a.correr();
        a
    }
    fn aviso(&mut self, que: u8, datos: &[u8]) {
        let p = [&[hci::AVISO, que, datos.len() as u8][..], datos].concat();
        self.pila.recibir(&p, self.ahora);
    }
    fn cumplida(&mut self, orden: u16, datos: &[u8]) {
        self.aviso(hci::ORDEN_CUMPLIDA, &[&[1][..], &orden.to_le_bytes(), datos].concat());
    }
    /// Mensaje del audífono por un canal, cortado en dos pedazos para que haya que juntarlo.
    fn dice(&mut self, canal: u16, cuerpo: &[u8]) {
        let m = [&(cuerpo.len() as u16).to_le_bytes()[..], &canal.to_le_bytes(), cuerpo].concat();
        let mitad = m.len().min(5);
        for (parte, t) in [(2u16, &m[..mitad]), (1, &m[mitad..])] {
            if !t.is_empty() {
                let cabeza = (MANIJA | parte << 12).to_le_bytes();
                let p = [&[hci::DATOS, cabeza[0], cabeza[1], t.len() as u8, (t.len() >> 8) as u8][..], t].concat();
                self.pila.recibir(&p, self.ahora);
            }
        }
    }
    fn sena(&mut self, codigo: u8, id: u8, datos: &[u8]) {
        self.dice(1, &[&[codigo, id, datos.len() as u8, 0][..], datos].concat());
    }
    fn correr(&mut self) {
        loop {
            let ps = self.pila.tomar();
            if ps.is_empty() {
                return;
            }
            for p in ps {
                match p[0] {
                    hci::ORDEN => self.orden(u16::from_le_bytes([p[1], p[2]]), &p[4..]),
                    hci::DATOS => self.datos(&p),
                    otro => panic!("paquete de tipo {otro}"),
                }
            }
        }
    }
    fn avanzar(&mut self, segundos: f64) {
        let hasta = self.ahora + segundos;
        while self.ahora < hasta {
            self.ahora += 0.01;
            self.pila.pulso(self.ahora);
            self.correr();
        }
    }
    fn hallar(&mut self) {
        let mut d = [&[1u8][..], &SUYA.0, &[1, 0, 0x04, 0x04, 0x24, 0x34, 0x12, 0xC4], &[7, 9], "Orejas".as_bytes()].concat();
        d.resize(255, 0);
        self.pila.pedir(Pedido::Buscar, self.ahora);
        self.correr();
        self.aviso(hci::HALLADO_CON_NOMBRE, &d);
        self.aviso(hci::FIN_DE_BUSQUEDA, &[0]);
        self.correr();
    }
    fn conectado(&mut self) {
        self.aviso(hci::CONECTADO, &[&[0][..], &MANIJA.to_le_bytes(), &SUYA.0, &[1, 0]].concat());
    }
    fn orden(&mut self, que: u16, d: &[u8]) {
        self.ordenes.push((que, d.to_vec()));
        let dir: Vec<u8> = d.iter().take(6).copied().collect();
        let m = MANIJA.to_le_bytes();
        match que {
            // Las largas: primero «en curso».
            hci::BUSCAR | hci::LLAMAR | hci::ACEPTAR_LLAMADA | hci::RECHAZAR_LLAMADA | hci::COLGAR | hci::AUTENTICAR | hci::CIFRAR | hci::PEDIR_NOMBRE => {
                self.aviso(hci::ORDEN_EN_CURSO, &[&[0, 1][..], &que.to_le_bytes()].concat());
                match que {
                    hci::LLAMAR | hci::ACEPTAR_LLAMADA if dir == SUYA.0 => self.conectado(),
                    hci::AUTENTICAR => self.aviso(hci::PIDEN_CLAVE, &SUYA.0),
                    hci::CIFRAR => self.aviso(hci::CIFRADO, &[0, m[0], m[1], 1]),
                    hci::COLGAR => self.aviso(hci::DESCONECTADO, &[0, m[0], m[1], 0x16]),
                    _ => {}
                }
            }
            hci::TAMANOS => self.cumplida(que, &[0, 0xFD, 3, 0, 8, 0, 0, 0]),
            hci::VERSION => self.cumplida(que, &[0, 9, 0, 0, 9, 0x75, 0, 0, 0]),
            hci::LARGO_DE_LA_CLAVE => self.cumplida(que, &[0, m[0], m[1], self.largo_de_la_clave]),
            hci::DAR_CLAVE => {
                self.cumplida(que, &[&[0][..], &dir].concat());
                let igual = self.clave.is_some_and(|c| c[..] == d[6..22]);
                self.aviso(hci::AUTENTICADO, &[if igual { 0 } else { 0x06 }, m[0], m[1]]);
            }
            hci::NO_HAY_CLAVE => {
                self.cumplida(que, &[&[0][..], &dir].concat());
                self.aviso(hci::PIDEN_CAPACIDADES, &SUYA.0);
            }
            hci::DAR_CAPACIDADES => {
                self.cumplida(que, &[&[0][..], &dir].concat());
                self.aviso(hci::SUS_CAPACIDADES, &[&SUYA.0[..], &[3, 0, 2]].concat());
                self.aviso(hci::PIDEN_CONFIRMAR, &[&SUYA.0[..], &123_456u32.to_le_bytes()].concat());
            }
            hci::CONFIRMAR => {
                self.cumplida(que, &[&[0][..], &dir].concat());
                self.clave = Some([7; 16]);
                self.aviso(hci::EMPAREJADO, &[&[0][..], &SUYA.0].concat());
                self.aviso(hci::CLAVE_NUEVA, &[&SUYA.0[..], &[7; 16], &[self.tipo_de_clave]].concat());
                self.aviso(hci::AUTENTICADO, &[0, m[0], m[1]]);
            }
            hci::NEGAR_CAPACIDADES => {
                self.cumplida(que, &[&[0][..], &dir].concat());
                self.aviso(hci::AUTENTICADO, &[0x18, m[0], m[1]]);
            }
            _ => self.cumplida(que, &[&[0][..], &dir].concat()),
        }
    }
    fn datos(&mut self, p: &[u8]) {
        assert!(p.len() - 5 <= 1021, "el chip no recibe paquetes más largos");
        self.en_el_aire += 1;
        assert!(self.en_el_aire <= 8, "más paquetes de los que el chip aguanta");
        if self.confirma {
            self.en_el_aire -= 1;
            let m = MANIJA.to_le_bytes();
            self.aviso(hci::ENTREGADOS, &[1, m[0], m[1], 1, 0]);
        }
        let canal = u16::from_le_bytes([p[7], p[8]]);
        let c = p[9..].to_vec();
        match canal {
            1 => self.sena_de_la_tablet(&c),
            // El canal de señas del sonido.
            0x51 => {
                let suyo = self.senas.unwrap();
                self.preguntas.push(c[1]);
                let datos: &[u8] = match c[1] {
                    // Dos salidas: una ocupada y una libre.
                    1 => &[1 << 2 | 2, 8, 5 << 2, 8],
                    2 => {
                        assert_eq!(c[2], 5 << 2, "la ocupada no sirve");
                        &[1, 0, 7, 6, 0, 0, 0xFF, 0xFF, 2, 40]
                    }
                    _ => &[],
                };
                self.dice(suyo, &[&[c[0] | 2, c[1]][..], datos].concat());
            }
            0x52 => self.paquetes.push(c),
            otro => panic!("la tablet habló por un canal que no se abrió: {otro}"),
        }
    }
    fn sena_de_la_tablet(&mut self, c: &[u8]) {
        let (codigo, id, d) = (c[0], c[1], &c[4..]);
        match codigo {
            // Pide un canal: se acepta, y se propone cómo usarlo.
            2 => {
                let (puerta, suyo) = (u16::from_le_bytes([d[0], d[1]]), u16::from_le_bytes([d[2], d[3]]));
                self.canales_pedidos.push(puerta);
                if puerta != 0x19 {
                    return self.sena(3, id, &[0, 0, d[2], d[3], 2, 0, 0, 0]);
                }
                let mio = if self.senas.is_none() { 0x51 } else { 0x52 };
                *(if mio == 0x51 { &mut self.senas } else { &mut self.musica }) = Some(suyo);
                self.sena(3, id, &[mio, 0, d[2], d[3], 0, 0, 0, 0]);
                self.sena(4, 9, &[d[2], d[3], 0, 0, 1, 2, 0xA0, 0x02]);
            }
            4 => {
                let suyo = if d[0] == 0x51 { self.senas } else { self.musica }.unwrap().to_le_bytes();
                self.sena(5, id, &[suyo[0], suyo[1], 0, 0, 0, 0]);
            }
            6 => self.sena(7, id, d),
            _ => {}
        }
    }
    fn enlace(&self) -> Enlace {
        self.pila.vista().aparatos.iter().find(|a| a.direccion == SUYA).map(|a| a.enlace).unwrap_or(Enlace::Suelto)
    }
    fn aviso_en_pantalla(&self) -> String {
        self.pila.vista().aparatos.iter().find_map(|a| a.aviso.clone()).unwrap_or_default()
    }
    fn mando(&self, que: u16) -> usize {
        self.ordenes.iter().filter(|(q, _)| *q == que).count()
    }
}

fn amigo() -> Guardado {
    Guardado { direccion: SUYA, nombre: "Orejas".into(), clase: 0x240404, clave: [7; 16], tipo_de_clave: 4 }
}

#[test]
fn se_busca_se_empareja_y_suena() {
    let mut a = Aire::nuevo(vec![]);
    assert_eq!(a.pila.vista().encendido, Encendido::Listo);
    a.hallar();
    let v = a.pila.vista();
    assert_eq!((v.aparatos[0].nombre.as_str(), hci::tipo(v.aparatos[0].clase), v.aparatos[0].guardado), ("Orejas", "Audífonos", false));
    a.pila.pedir(Pedido::Conectar(SUYA), a.ahora);
    a.correr();
    a.avanzar(0.1);
    assert_eq!(a.enlace(), Enlace::Sonido);
    assert!(a.pila.guardar && a.pila.guardados[0].clave == [7; 16] && a.pila.guardados[0].nombre == "Orejas");
    // Del SBC se acordó lo que el audífono aguanta, no lo que la tablet quisiera.
    assert_eq!(a.preguntas, [1, 2, 3, 6]);
    assert_eq!(a.tubo.frecuencia(), Some(44100));
    // Sin música no se manda nada.
    a.avanzar(1.0);
    assert!(a.paquetes.is_empty());
    // Un segundo de música sale en un segundo, y llega la misma.
    let musica = tono(0, 44100, 44100.0);
    let mut puesto = 0;
    let parte = a.ahora;
    while a.ahora < parte + 2.1 {
        while puesto < musica.len() && a.tubo.quedan() < 4096 {
            let fin = (puesto + 1024).min(musica.len());
            a.tubo.escribir(&musica[puesto..fin]).unwrap();
            puesto = fin;
        }
        a.avanzar(0.02);
        let mandado = a.paquetes.iter().map(|p| p[12] as f64 * 128.0 / 44100.0).sum::<f64>();
        assert!(mandado < a.ahora - parte + 0.12, "no se adelanta más de lo que el audífono puede guardar");
    }
    assert!(a.preguntas.contains(&7), "se le avisó que partía");
    let (mut sbc, mut numero) = (Vec::new(), None);
    for p in &a.paquetes {
        assert_eq!((p[0], p[1] & 0x7F), (0x80, 96));
        let n = u16::from_be_bytes([p[2], p[3]]);
        assert!(numero.is_none_or(|x: u16| n == x.wrapping_add(1)));
        numero = Some(n);
        assert!(p.len() <= 672, "el audífono dijo que recibe hasta 672");
        sbc.extend_from_slice(&p[13..]);
    }
    let oido = sbc::decodificador::descomprimir(&sbc).unwrap();
    // Antes va un silencio, para el parlante que tarda en despertar; y después, la canción desde su
    // comienzo. (El codificador atrasa el sonido 73 muestras, o parecido: se busca el mejor calce.)
    let empieza = oido.iter().position(|m| m.unsigned_abs() > 100).unwrap() / 2;
    assert!((0.78..0.88).contains(&(empieza as f64 / 44100.0)), "parte a los {empieza} cuadros");
    let calce = (empieza - 150..empieza + 50).map(|k| senal_ruido(&musica[2000..60000], &oido[2000 + k * 2..60000 + k * 2])).fold(f64::MIN, f64::max);
    assert!(calce > 30.0, "señal/ruido {calce:.1} dB");
    // Tres segundos en silencio, y el audífono descansa.
    a.avanzar(3.5);
    assert_eq!(a.preguntas.last(), Some(&9));
}

fn senal_ruido(original: &[i16], oido: &[i16]) -> f64 {
    let (mut s, mut r) = (0.0, 1e-9);
    for (a, b) in original.iter().zip(oido) {
        s += (*a as f64).powi(2);
        r += (*a as f64 - *b as f64).powi(2);
    }
    10.0 * (s / r).log10()
}

#[test]
fn el_ultimo_usado_vuelve_solo_sin_emparejar() {
    let mut a = Aire::nuevo(vec![amigo()]);
    a.avanzar(0.1);
    assert_eq!(a.enlace(), Enlace::Sonido);
    assert_eq!(a.mando(hci::DAR_CAPACIDADES), 0);
    // Se pierde la señal: la tablet lo vuelve a llamar.
    let m = MANIJA.to_le_bytes();
    (a.senas, a.musica) = (None, None);
    a.aviso(hci::DESCONECTADO, &[0, m[0], m[1], 0x08]);
    assert_eq!((a.enlace(), a.tubo.frecuencia()), (Enlace::Suelto, None));
    a.avanzar(3.5);
    assert_eq!((a.enlace(), a.mando(hci::LLAMAR)), (Enlace::Sonido, 2));
    // Lo apaga su dueño: ahí no se insiste.
    a.aviso(hci::DESCONECTADO, &[0, m[0], m[1], 0x13]);
    a.avanzar(30.0);
    assert_eq!((a.enlace(), a.mando(hci::LLAMAR)), (Enlace::Suelto, 2));
}

#[test]
fn si_ya_no_reconoce_la_tablet_no_se_empareja_de_nuevo_sin_permiso() {
    let mut a = Aire::nuevo(vec![]);
    a.pila.guardados = vec![Guardado { clave: [1; 16], ..amigo() }];
    a.clave = Some([7; 16]);
    a.pila.pedir(Pedido::Conectar(SUYA), a.ahora);
    a.correr();
    assert_eq!(a.enlace(), Enlace::Suelto);
    assert!(a.aviso_en_pantalla().contains("Olvídalo"), "{}", a.aviso_en_pantalla());
    assert_eq!((a.mando(hci::DAR_CAPACIDADES), a.mando(hci::CIFRAR)), (0, 0));
    assert_eq!(a.pila.guardados[0].clave, [1; 16]);
}

#[test]
fn nadie_entra_sin_que_la_persona_lo_haya_pedido() {
    // Sin emparejados ni siquiera se escuchan llamadas; y aparecer en la búsqueda de otros, jamás.
    let a = Aire::nuevo(vec![]);
    assert_eq!(a.ordenes.iter().filter(|(q, _)| *q == hci::ESCUCHAR).map(|(_, d)| d[0]).collect::<Vec<_>>(), [0]);
    let mut a = Aire::nuevo(vec![amigo()]);
    assert!(a.ordenes.iter().filter(|(q, _)| *q == hci::ESCUCHAR).all(|(_, d)| d[0] == 2));
    // Llama un desconocido.
    a.aviso(hci::LLAMAN, &[&AJENA.0[..], &[4, 4, 0x24, 1]].concat());
    a.correr();
    assert_eq!((a.mando(hci::RECHAZAR_LLAMADA), a.mando(hci::ACEPTAR_LLAMADA)), (1, 0));
    // Un desconocido, o el amigo ya conectado, quieren emparejar por su cuenta: se niega todo.
    for d in [AJENA, SUYA] {
        for (que, resto) in [(hci::PIDEN_CAPACIDADES, vec![]), (hci::PIDEN_PIN, vec![]), (hci::PIDEN_CONFIRMAR, vec![0; 4]), (hci::PIDEN_CODIGO, vec![])] {
            a.aviso(que, &[&d.0[..], &resto].concat());
            a.pila.pulso(a.ahora);
            while a.pila.tomar().into_iter().map(|p| a.orden(u16::from_le_bytes([p[1], p[2]]), &p[4..])).count() > 0 {}
        }
        a.aviso(hci::CLAVE_NUEVA, &[&d.0[..], &[9; 16], &[4]].concat());
    }
    for negado in [hci::NEGAR_CAPACIDADES, hci::NO_HAY_PIN, hci::NO_CONFIRMAR, hci::NO_HAY_CODIGO] {
        assert_eq!(a.mando(negado), 2, "0x{negado:04x}");
    }
    assert_eq!((a.mando(hci::DAR_CAPACIDADES), a.mando(hci::CONFIRMAR), a.mando(hci::DAR_PIN)), (0, 0, 0));
    assert_eq!(a.pila.guardados, vec![amigo()], "la clave que trajeron no se guarda");
}

#[test]
fn sin_un_cifrado_de_verdad_no_se_abre_nada() {
    // Una clave de un byte (el ataque KNOB).
    let mut a = Aire::nuevo(vec![]);
    a.largo_de_la_clave = 1;
    a.hallar();
    a.pila.pedir(Pedido::Conectar(SUYA), a.ahora);
    a.correr();
    assert!(a.aviso_en_pantalla().contains("demasiado corta"));
    assert!(a.canales_pedidos.is_empty() && a.pila.guardados.is_empty() && a.enlace() == Enlace::Suelto);
    // Una clave de prueba, de las que cualquiera conoce: no queda guardada.
    let mut a = Aire::nuevo(vec![]);
    a.tipo_de_clave = 3;
    a.hallar();
    a.pila.pedir(Pedido::Conectar(SUYA), a.ahora);
    a.correr();
    assert!(a.aviso_en_pantalla().contains("clave de prueba"));
    assert!(a.pila.guardados.is_empty() && a.mando(hci::CIFRAR) == 0);
    // Pide el canal del sonido antes de cifrar: queda en espera, y se le contesta después.
    let mut a = Aire::nuevo(vec![]);
    a.pila.guardados = vec![amigo()];
    a.aviso(hci::LLAMAN, &[&SUYA.0[..], &[4, 4, 0x24, 1]].concat());
    for p in a.pila.tomar() {
        assert_eq!(u16::from_le_bytes([p[1], p[2]]), hci::ACEPTAR_LLAMADA);
    }
    a.aviso(hci::ORDEN_EN_CURSO, &[&[0, 1][..], &hci::ACEPTAR_LLAMADA.to_le_bytes()].concat());
    a.conectado();
    a.sena(2, 1, &[0x19, 0, 0x51, 0]);
    let respuestas: Vec<Vec<u8>> = a.pila.tomar().into_iter().filter(|p| p[0] == hci::DATOS).collect();
    assert_eq!(respuestas.len(), 1);
    assert_eq!(respuestas[0][9..], [3, 1, 8, 0, 0, 0, 0x51, 0, 1, 0, 1, 0], "en camino: falta autenticar");
}

#[test]
fn el_chip_que_falla_o_calla_no_deja_nada_a_medias() {
    let mut a = Aire::nuevo(vec![amigo()]);
    a.avanzar(0.1);
    a.aviso(hci::FALLA_DEL_CHIP, &[0x20]);
    assert!(matches!(a.pila.vista().encendido, Encendido::Falla(_)));
    assert_eq!(a.tubo.frecuencia(), None);
    // Uno que ni siquiera contesta al partir.
    let mut p = pila::Pila::nueva(vec![], Default::default(), 0.0);
    assert_eq!(p.tomar().len(), 1, "una orden a la vez");
    p.pulso(5.0);
    assert_eq!(p.vista().encendido, Encendido::Encendiendo);
    p.pulso(9.0);
    assert!(p.falla().unwrap().contains("no contestó"));
    // Uno que deja de confirmar la música: la cola no crece, y la canción espera.
    let mut a = Aire::nuevo(vec![amigo()]);
    a.avanzar(0.1);
    a.confirma = false;
    for _ in 0..10 {
        if a.tubo.quedan() < 4096 {
            a.tubo.escribir(&[0; 8192]).unwrap();
        }
        a.avanzar(0.2);
    }
    assert!(a.paquetes.len() <= 8 && a.tubo.quedan() >= 4096);
}

#[test]
fn basura_por_el_aire_no_bota_el_sistema() {
    // Lo que llega por radio lo puede escribir cualquiera. Se mezclan paquetes al azar con otros
    // buenos a los que se les cambió algo; solo se pide que no se caiga ni crezca sin fin.
    let mut semilla = 0x9E37_79B9_7F4A_7C15u64;
    let mut azar = move |n: usize| {
        semilla ^= semilla << 13;
        semilla ^= semilla >> 7;
        semilla ^= semilla << 17;
        (semilla >> 20) as usize % n.max(1)
    };
    for vuelta in 0..60 {
        let mut a = Aire::nuevo(vec![amigo()]);
        if vuelta % 2 == 0 {
            a.avanzar(0.1);
        }
        for _ in 0..3000 {
            let largo = azar(40);
            let mut d: Vec<u8> = (0..largo).map(|_| azar(256) as u8).collect();
            match azar(3) {
                0 => {
                    let que = [1, 2, 3, 4, 5, 6, 7, 8, 0x0E, 0x0F, 0x13, 0x16, 0x17, 0x18, 0x22, 0x2F, 0x31, 0x32, 0x33, 0x34, 0x36, 0x3B][azar(22)];
                    if azar(2) == 0 && d.len() >= 9 {
                        let en = [0, 1, 3][azar(3)];
                        d[en..en + 6].copy_from_slice(&SUYA.0);
                    }
                    a.aviso(que, &d);
                }
                1 => {
                    // Un mensaje bien envuelto, con cualquier cosa adentro.
                    let canal = [1, 0x40, 0x41, 0x42, 0x43][azar(5)];
                    if canal == 1 && d.len() > 4 {
                        (d[0], d[2], d[3]) = (azar(12) as u8, (d.len() - 4) as u8, 0);
                        if d.len() >= 8 {
                            d[4..8].copy_from_slice(&[[1, 0x17, 0x19, 0x40, 0x41][azar(5)], 0, 0x40 + azar(4) as u8, 0]);
                        }
                    }
                    a.dice(canal, &d);
                }
                _ => {
                    let p = [&[hci::DATOS, 0x40, azar(4) as u8 * 16, d.len() as u8, 0][..], &d].concat();
                    a.pila.recibir(&p, a.ahora);
                }
            }
            a.ahora += 0.001;
            a.pila.pulso(a.ahora);
            for p in a.pila.tomar() {
                assert!(p.len() <= 1026);
                if p[0] == hci::ORDEN {
                    a.aviso(hci::ORDEN_CUMPLIDA, &[1, p[1], p[2], 0]);
                }
            }
        }
        assert!(a.pila.vista().aparatos.len() <= 65);
        a.pila.vista().aparatos.iter().for_each(|x| assert!(x.nombre.chars().count() <= 60));
    }
}

#[test]
fn la_ficha_se_entrega_entera_aunque_sea_a_pedazos() {
    // Un audífono pregunta quién manda música, con lugar para respuestas de 48 bytes.
    let pregunta = |marca: &[u8]| {
        let d = [&[0x35, 3, 0x19, 0x11, 0x0A, 0xFF, 0xFF, 0x35, 5, 0x0A, 0, 0, 0xFF, 0xFF][..], marca].concat();
        [&[6, 0, 7, 0, d.len() as u8][..], &d].concat()
    };
    let (mut entera, mut marca, mut vueltas) = (Vec::new(), vec![0u8], 0);
    loop {
        let r = sdp::contestar(&pregunta(&marca), 48).unwrap();
        assert!(r.len() <= 48 && r[..3] == [7, 0, 7] && r[4] as usize == r.len() - 5);
        let n = u16::from_be_bytes([r[5], r[6]]) as usize;
        entera.extend_from_slice(&r[7..7 + n]);
        marca = r[7 + n..].to_vec();
        vueltas += 1;
        if marca == [0] {
            break;
        }
        assert!(vueltas < 20);
    }
    assert!(vueltas > 1);
    assert_eq!(u16::from_be_bytes([entera[1], entera[2]]) as usize, entera.len() - 3);
    // Está la versión del perfil de música (A2DP 1.3) y no la ficha del control remoto.
    let tiene = |x: &[u8]| entera.windows(x.len()).any(|w| w == x);
    assert!(tiene(&[0x19, 0x11, 0x0D, 0x09, 0x01, 0x03]) && !tiene(&[0x19, 0x11, 0x0C]));
    // Una pregunta mal escrita recibe un error, no un silencio ni una caída.
    assert_eq!(sdp::contestar(&[6, 0, 1, 0, 2, 0x35, 9], 48).unwrap()[0], 1);
}

#[test]
fn los_botones_del_audifono() {
    let mut m = mando::Mando::default();
    let boton = |b: u8| [0x10, 0x11, 0x0E, 0, 0x48, 0x7C, b, 0];
    for b in [0x44, 0xC4, 0x4B, 0xCB, 0x41, 0xC1] {
        m.recibir(&boton(b));
    }
    assert_eq!(m.botones, [Boton::Tocar, Boton::Siguiente, Boton::Subir], "cuenta al apretar, no al soltar");
    assert_eq!(m.por_mandar.len(), 6);
    assert_eq!(m.por_mandar[0], [0x12, 0x11, 0x0E, 9, 0x48, 0x7C, 0x44, 0]);
    // Pide que se le avise cuándo suena; se le avisa una vez por pedido.
    m.por_mandar.clear();
    m.recibir(&[0x20, 0x11, 0x0E, 3, 0x48, 0, 0, 0x19, 0x58, 0x31, 0, 0, 5, 1, 0, 0, 0, 0]);
    m.fijar_sonando(true);
    m.fijar_sonando(false);
    assert_eq!(m.por_mandar.len(), 2);
    assert_eq!((m.por_mandar[0][3], m.por_mandar[0].last()), (0x0F, Some(&2)));
    assert_eq!((m.por_mandar[1][3], m.por_mandar[1].last()), (0x0D, Some(&1)));
    // Los que mandan siempre «tocar»: si ya suena, quieren pausar.
    m.fijar_sonando(true);
    m.botones.clear();
    m.recibir(&boton(0x44));
    assert_eq!(m.botones, [Boton::Alternar]);
}

#[test]
fn el_volumen_del_aparato_se_pregunta_y_se_fija() {
    let mut m = mando::Mando::default();
    let contesta = |e: u8, tipo: u8, cual: u8, d: &[u8]| [&[e << 4 | 2, 0x11, 0x0E, tipo, 0x48, 0, 0, 0x19, 0x58, cual, 0, 0, d.len() as u8][..], d].concat();
    m.fijar_volumen(50);
    assert!(m.por_mandar.is_empty(), "sin saber si se deja, no se le manda nada");
    m.abrir();
    assert_eq!(std::mem::take(&mut m.por_mandar), [vec![0x00, 0x11, 0x0E, 1, 0x48, 0, 0, 0x19, 0x58, 0x10, 0, 0, 1, 3]]);
    // Uno que no lo ofrece: ahí queda.
    m.recibir(&contesta(0, 0x0C, 0x10, &[3, 2, 1, 2]));
    m.recibir(&contesta(0, 0x08, 0x10, &[]));
    assert!(m.por_mandar.is_empty() && m.volumen.is_none());
    // Uno que sí: se pide el aviso, y dice cuánto tiene.
    m.recibir(&contesta(0, 0x0C, 0x10, &[3, 1, 0x0D]));
    assert_eq!(std::mem::take(&mut m.por_mandar), [vec![0x10, 0x11, 0x0E, 3, 0x48, 0, 0, 0x19, 0x58, 0x31, 0, 0, 5, 0x0D, 0, 0, 0, 0]]);
    m.recibir(&contesta(1, 0x0F, 0x31, &[0x0D, 64]));
    assert_eq!(m.volumen, Some(64));
    // Sus botones: avisa una vez, y se le pide el aviso siguiente.
    m.recibir(&contesta(1, 0x0D, 0x31, &[0x0D, 72]));
    assert_eq!((m.volumen, m.por_mandar.len()), (Some(72), 1));
    m.por_mandar.clear();
    // Arrastrar el control de la tablet: va uno a la vez, y llega el último.
    for v in [80, 85, 90] {
        m.fijar_volumen(v);
    }
    assert_eq!(m.por_mandar.len(), 1);
    assert_eq!((m.por_mandar[0][3], m.por_mandar[0][9], m.por_mandar[0][13]), (0, 0x50, 80));
    m.recibir(&contesta(3, 0x0D, 0x31, &[0x0D, 80]));
    assert_eq!(m.volumen, Some(90), "un aviso atrasado no lo mueve");
    m.recibir(&contesta(3, 0x09, 0x50, &[80]));
    assert_eq!(m.por_mandar.last().unwrap()[9..], [0x50, 0, 0, 1, 90]);
    // A uno que no contesta nunca se le sigue mandando, cada tanto.
    m.por_mandar.clear();
    (0..40).for_each(|v| m.fijar_volumen(v));
    assert!((3..8).contains(&m.por_mandar.len()), "{}", m.por_mandar.len());
}

#[test]
fn hay_un_solo_volumen_lo_cambie_quien_lo_cambie() {
    let mut c = VolumenComun::default();
    assert_eq!(c.cuadrar(None, 0.6, 0.0), Cuadre::Nada);
    // Al conectarse se toma el del aparato, sin aviso.
    assert_eq!(c.cuadrar(Some(127), 0.6, 1.0), Cuadre::Tomar { volumen: 1.0, avisar: false });
    assert_eq!(c.cuadrar(Some(127), 1.0, 1.1), Cuadre::Nada);
    // El control de la tablet.
    assert_eq!(c.cuadrar(Some(127), 0.5, 2.0), Cuadre::Mandar(64));
    assert_eq!(c.cuadrar(Some(127), 0.5, 2.01), Cuadre::Nada, "se manda una vez");
    assert_eq!(c.cuadrar(Some(64), 0.5, 2.02), Cuadre::Nada);
    assert_eq!(c.cuadrar(Some(60), 0.5, 2.1), Cuadre::Nada, "su redondeo no mueve el control");
    // Los botones del aparato.
    assert_eq!(c.cuadrar(Some(72), 0.5, 5.0), Cuadre::Tomar { volumen: 72.0 / 127.0, avisar: true });
    assert_eq!(c.cuadrar(Some(72), 72.0 / 127.0, 5.1), Cuadre::Nada);
    // Se fue: la próxima vez se parte de nuevo.
    assert_eq!(c.cuadrar(None, 0.6, 6.0), Cuadre::Nada);
    assert_eq!(c.cuadrar(Some(72), 0.6, 7.0), Cuadre::Tomar { volumen: 72.0 / 127.0, avisar: false });
    // Todos los pasos de ida y vuelta calzan: ninguno queda rebotando.
    for v in 0..=127u8 {
        assert_eq!((v as f32 / 127.0 * 127.0).round() as u8, v);
    }
}

#[test]
fn direcciones_nombres_y_paquetes_cortados() {
    let d: Direccion = "AB:CD:ef:12:34:56".parse().unwrap();
    assert_eq!((d, d.to_string().as_str(), d.corta().as_str()), (SUYA, "AB:CD:EF:12:34:56", "…34:56"));
    for mala in ["", "AB:CD:EF:12:34", "AB:CD:EF:12:34:5", "AB:CD:EF:12:34:56:78", "GG:CD:EF:12:34:56"] {
        assert!(mala.parse::<Direccion>().is_err(), "{mala}");
    }
    assert_eq!(serde_json::from_str::<Direccion>("\"AB:CD:EF:12:34:56\"").unwrap(), SUYA);
    // Un nombre viene de afuera: sin controles, sin dar vuelta el texto y con un largo sano.
    assert_eq!(hci::limpio("Ore\u{202E}jas\n\0basura".as_bytes()).as_deref(), Some("Orejas"));
    assert_eq!(hci::limpio(b" \x07 "), None);
    assert_eq!(hci::limpio(&[b'a'; 248]).unwrap().len(), 60);
    // De a un byte, los paquetes se juntan igual; y lo que no es nada, se dice.
    let mut s = hci::Separador::default();
    let mut salieron = Vec::new();
    for b in [4u8, 0x13, 5, 1, 0x40, 0, 1, 0, 2, 0x40, 0x20, 2, 0, 9, 9] {
        s.agregar(&[b]);
        salieron.extend(s.siguiente().unwrap());
    }
    assert_eq!(salieron, [vec![4, 0x13, 5, 1, 0x40, 0, 1, 0], vec![2, 0x40, 0x20, 2, 0, 9, 9]]);
    s.agregar(&[0x77]);
    assert!(s.siguiente().is_err());
}

#[test]
fn el_tubo_marca_el_ritmo_y_suelta_a_quien_espera() {
    let t: Arc<Tubo> = Default::default();
    assert!(t.escribir(&[0; 64]).is_err(), "sin audífono no hay por dónde");
    t.fijar(Some(44100));
    t.escribir(&(0..100).collect::<Vec<i16>>()).unwrap();
    let mut diez = [0i16; 10];
    assert!(t.sacar(&mut diez) && diez[..3] == [0, 1, 2] && t.quedan() == 45, "saca lo pedido y deja el resto");
    assert!(!t.sacar(&mut [0; 200]) && t.quedan() == 45);
    // Lleno, quien escribe espera; si el audífono se va, no se queda esperando para siempre.
    let otro = t.clone();
    let hilo = std::thread::spawn(move || otro.escribir(&vec![0; 40000]));
    std::thread::sleep(Duration::from_millis(50));
    assert!(!hilo.is_finished());
    t.fijar(None);
    assert!(hilo.join().unwrap().unwrap_err().contains("desconectó"));
    assert_eq!(t.quedan(), 0);
}

#[test]
fn si_el_chip_no_puede_recibir_se_le_espera_un_rato() {
    use std::io::Read;
    let (mut chip, mut otro) = std::os::unix::net::UnixStream::pair().unwrap();
    chip.set_nonblocking(true).unwrap();
    let todo: Vec<u8> = (0..2_000_000).map(|i| i as u8).collect();
    // Nadie lee: se llena, y no se espera para siempre.
    let e = hilo::mandar(&mut chip, &todo, Duration::from_millis(50)).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::WouldBlock);
    // Alguien lee, aunque tarde: llega entero y en orden.
    let (mut chip, mut otro2) = std::os::unix::net::UnixStream::pair().unwrap();
    chip.set_nonblocking(true).unwrap();
    let lector = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        let mut v = vec![0; 2_000_000];
        otro2.read_exact(&mut v).map(|_| v)
    });
    hilo::mandar(&mut chip, &todo, Duration::from_secs(5)).unwrap();
    assert!(lector.join().unwrap().unwrap() == todo);
    let _ = otro.read(&mut [0]);
}

#[test]
fn las_claves_se_guardan_solo_para_el_sistema() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("oxido-bt-claves-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    escribir_guardados(&dir, &[amigo()]).unwrap();
    assert_eq!(leer_guardados(&dir), vec![amigo()]);
    assert_eq!(std::fs::metadata(dir.join(ARCHIVO)).unwrap().permissions().mode() & 0o777, 0o600);
    for ruta in ["bluetooth.json", "./bluetooth.json", "bluetooth.json.nuevo"] {
        assert!(crate::directo::puerto::ordenes::ruta_segura(&dir, ruta).is_none(), "{ruta}: el puerto no la entrega");
    }
    // Un archivo estropeado no impide partir.
    std::fs::write(dir.join(ARCHIVO), "{").unwrap();
    assert!(leer_guardados(&dir).is_empty());
    // Si la última vez no se llegó a encender el chip, no se intenta solo; si la persona insiste, sí.
    std::fs::write(dir.join("bluetooth-probando"), "").unwrap();
    let mut e = hilo::Encargado::nuevo(hilo::Donde::desde("/dev/no-existe"), dir.clone(), Default::default());
    let falla = |v: Vista| match v.encendido {
        Encendido::Falla(t) => t,
        otro => panic!("{otro:?}"),
    };
    assert!(falla(e.atender(true, false, vec![]).0).contains("la última vez"));
    assert!(matches!(e.atender(true, false, vec![Pedido::Buscar]).0.encendido, Encendido::Falla(_)));
    assert_eq!(e.atender(true, false, vec![Pedido::Encender]).0.encendido, Encendido::Encendiendo);
    let hasta = Instant::now() + Duration::from_secs(5);
    let mut v = e.atender(true, false, vec![]).0;
    while v.encendido == Encendido::Encendiendo && Instant::now() < hasta {
        std::thread::sleep(Duration::from_millis(5));
        v = e.atender(true, false, vec![]).0;
    }
    assert!(falla(v).contains("abrir el chip"));
    assert!(!dir.join("bluetooth-probando").exists(), "falló en orden: no es para asustarse");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sbc_suena_igual_que_lo_que_entro() {
    for (forma, minimo) in [
        (sbc::Forma { frecuencia: 44100, bloques: 16, conjunto: true, bitpool: 53 }, 50.0),
        (sbc::Forma { frecuencia: 48000, bloques: 16, conjunto: false, bitpool: 51 }, 50.0),
        (sbc::Forma { frecuencia: 44100, bloques: 8, conjunto: true, bitpool: 35 }, 35.0),
    ] {
        let musica = tono(0, forma.muestras() * 100, forma.frecuencia as f32);
        let (mut c, mut bytes) = (sbc::Codificador::nuevo(forma), Vec::new());
        musica.chunks_exact(forma.muestras() * 2).for_each(|t| c.trama(t, &mut bytes));
        assert_eq!(bytes.len(), forma.largo() * 100);
        let oido = sbc::decodificador::descomprimir(&bytes).unwrap();
        let mejor = (0..200).map(|k| senal_ruido(&musica[2000..12000], &oido[2000 + k * 2..12000 + k * 2])).fold(f64::MIN, f64::max);
        assert!(mejor > minimo, "{forma:?}: {mejor:.1} dB");
    }
}

// ---------- Contra otra pila ----------
//
// Con `scripts/parlante_virtual.py` corriendo (ahí se explica cómo) y OXIDO_CHIP=tcp:127.0.0.1:9000.

/// Un Bluetooth encendido, como lo tiene el sistema, con lo que ha ido pasando.
struct Ensayo {
    encargado: hilo::Encargado,
    tubo: Arc<Tubo>,
    datos: std::path::PathBuf,
    vista: Vista,
    botones: Vec<Boton>,
    sonando: bool,
}

impl Ensayo {
    fn nuevo(nombre: &str) -> Ensayo {
        let datos = std::env::temp_dir().join(format!("oxido-bt-{nombre}-{}", std::process::id()));
        std::fs::create_dir_all(&datos).unwrap();
        let mut e = Ensayo::en(datos);
        e.hasta("encender", |v| v.encendido == Encendido::Listo);
        e
    }
    fn en(datos: std::path::PathBuf) -> Ensayo {
        let donde = hilo::Donde::desde(&std::env::var("OXIDO_CHIP").expect("OXIDO_CHIP"));
        let tubo: Arc<Tubo> = Default::default();
        Ensayo { encargado: hilo::Encargado::nuevo(donde, datos.clone(), tubo.clone()), tubo, datos, vista: Vista::default(), botones: Vec::new(), sonando: false }
    }
    fn pedir(&mut self, pedidos: Vec<Pedido>) {
        let (vista, botones) = self.encargado.atender(true, self.sonando, pedidos);
        self.vista = vista;
        self.botones.extend(botones);
    }
    fn hasta(&mut self, que: &str, listo: impl Fn(&Vista) -> bool) {
        let limite = Instant::now() + Duration::from_secs(20);
        loop {
            self.pedir(vec![]);
            if listo(&self.vista) {
                return;
            }
            assert!(Instant::now() < limite, "no llegó a pasar: {que}. Quedó así: {:?}", self.vista);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    /// Busca, y toca el primero que aparezca.
    fn emparejar(&mut self) -> Direccion {
        self.pedir(vec![Pedido::Buscar]);
        self.hasta("hallarlo", |v| !v.aparatos.is_empty() && !v.buscando);
        let d = self.vista.aparatos[0].direccion;
        self.pedir(vec![Pedido::Conectar(d)]);
        d
    }
    fn aviso(&self) -> Option<&str> {
        self.vista.aparatos.first().and_then(|a| a.aviso.as_deref())
    }
    fn sonar(&mut self, segundos: usize) {
        self.sonando = true;
        self.pedir(vec![]);
        let f = self.tubo.frecuencia().expect("hay por dónde mandar");
        for i in 0..segundos * f as usize / 1024 {
            self.tubo.escribir(&tono(i * 1024, 1024, f as f32)).unwrap();
        }
        self.tubo.vaciar();
    }
}

/// Emparejar, sonar cuatro segundos, descansar, sonar de nuevo.
#[test]
#[ignore = "necesita scripts/parlante_virtual.py y OXIDO_CHIP"]
fn otra_pila_sonar() {
    let mut e = Ensayo::nuevo("sonar");
    e.emparejar();
    e.hasta("conectar", |v| v.con_sonido().is_some());
    assert_eq!(e.vista.aparatos[0].nombre, "Parlante de prueba");
    let t = Instant::now();
    e.sonar(4);
    let tardo = t.elapsed().as_secs_f64();
    assert!((4.5..5.1).contains(&tardo), "la música va al ritmo en que suena, tras el silencio que despierta al parlante: {tardo}");
    e.sonando = false;
    e.pedir(vec![]);
    std::thread::sleep(Duration::from_millis(3600));
    e.sonar(1);
    e.pedir(vec![]);
    println!("botones: {:?}", e.botones);
    e.encargado.cerrar();
    let _ = std::fs::remove_dir_all(&e.datos);
}

/// El parlante se va y vuelve por su cuenta; después, es la tablet la que se apaga y lo llama.
/// (Órdenes para el parlante: «irse» y, después, «volver».)
#[test]
#[ignore = "necesita scripts/parlante_virtual.py y OXIDO_CHIP"]
fn otra_pila_volver() {
    let mut e = Ensayo::nuevo("volver");
    e.emparejar();
    e.hasta("conectar", |v| v.con_sonido().is_some());
    e.hasta("que se vaya", |v| v.aparatos[0].enlace == Enlace::Suelto);
    assert_eq!(e.tubo.frecuencia(), None, "sin parlante no hay por dónde mandar");
    e.hasta("que vuelva", |v| v.con_sonido().is_some());
    e.sonar(1);
    e.encargado.cerrar();
    let mut e = Ensayo::en(e.datos.clone());
    e.hasta("que la tablet lo llame sola", |v| v.con_sonido().is_some());
    e.sonar(1);
    let d = e.vista.aparatos[0].direccion;
    e.pedir(vec![Pedido::Olvidar(d)]);
    e.hasta("olvidarlo", |v| v.aparatos.is_empty());
    assert!(leer_guardados(&e.datos).is_empty());
    e.encargado.cerrar();
    let _ = std::fs::remove_dir_all(&e.datos);
}

/// El volumen del parlante se ve, cambia con sus botones y se le puede fijar.
/// (Orden para el parlante: «volumen 80».)
#[test]
#[ignore = "necesita scripts/parlante_virtual.py y OXIDO_CHIP"]
fn otra_pila_volumen() {
    let mut e = Ensayo::nuevo("volumen");
    e.emparejar();
    e.hasta("conectar", |v| v.con_sonido().is_some());
    e.hasta("saber su volumen", |v| v.volumen == Some(40));
    for v in [50, 55, 60, 65, 70] {
        e.pedir(vec![Pedido::Volumen(v)]);
    }
    e.hasta("fijarlo", |v| v.volumen == Some(70));
    e.hasta("que lo cambie con sus botones", |v| v.volumen == Some(80));
    e.encargado.cerrar();
    let _ = std::fs::remove_dir_all(&e.datos);
}

/// Con `--con-pantalla`: hay que comparar un número.
#[test]
#[ignore = "necesita scripts/parlante_virtual.py --con-pantalla y OXIDO_CHIP"]
fn otra_pila_comparar() {
    let mut e = Ensayo::nuevo("comparar");
    e.emparejar();
    e.hasta("la pregunta", |v| v.pregunta.is_some());
    let p = e.vista.pregunta.clone().unwrap();
    assert!(!p.escribirlo && p.codigo < 1_000_000, "{p:?}");
    e.pedir(vec![Pedido::Contestar(false)]);
    e.hasta("el rechazo", |v| v.pregunta.is_none() && v.aparatos[0].enlace == Enlace::Suelto);
    println!("al decir que no: {:?}", e.aviso());
    assert!(e.aviso().unwrap().contains("no se completó") && leer_guardados(&e.datos).is_empty());
    let d = e.vista.aparatos[0].direccion;
    e.pedir(vec![Pedido::Conectar(d)]);
    e.hasta("la pregunta otra vez", |v| v.pregunta.is_some());
    e.pedir(vec![Pedido::Contestar(true)]);
    e.hasta("conectar", |v| v.con_sonido().is_some());
    e.encargado.cerrar();
    let _ = std::fs::remove_dir_all(&e.datos);
}

/// Con `--clave-corta`: un cifrado de mentira no se acepta.
#[test]
#[ignore = "necesita scripts/parlante_virtual.py --clave-corta y OXIDO_CHIP"]
fn otra_pila_clave_corta() {
    let mut e = Ensayo::nuevo("corta");
    e.emparejar();
    e.hasta("el rechazo", |v| v.aparatos[0].aviso.is_some() && v.aparatos[0].enlace == Enlace::Suelto);
    println!("{:?}", e.aviso());
    assert!(e.aviso().unwrap().contains("clave demasiado corta"));
    assert!(leer_guardados(&e.datos).is_empty() && e.tubo.frecuencia().is_none());
    e.encargado.cerrar();
    let _ = std::fs::remove_dir_all(&e.datos);
}

/// El parlante se restableció y ya no conoce la tablet. (Orden: «olvidar» y luego «irse».)
#[test]
#[ignore = "necesita scripts/parlante_virtual.py y OXIDO_CHIP"]
fn otra_pila_olvido() {
    let mut e = Ensayo::nuevo("olvido");
    let d = e.emparejar();
    e.hasta("conectar", |v| v.con_sonido().is_some());
    e.hasta("que se vaya", |v| v.aparatos[0].enlace == Enlace::Suelto);
    e.pedir(vec![Pedido::Conectar(d)]);
    e.hasta("el aviso", |v| v.aparatos[0].aviso.is_some());
    println!("{:?}", e.aviso());
    assert!(e.aviso().unwrap().contains("Olvídalo"), "no se empareja de nuevo sin que la persona lo pida");
    assert_eq!(leer_guardados(&e.datos).len(), 1);
    e.encargado.cerrar();
    let _ = std::fs::remove_dir_all(&e.datos);
}
