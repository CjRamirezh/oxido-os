//! El protocolo de `adb`, del lado del equipo: lo justo para que la herramienta `adb` de
//! cualquier PC pueda hablar con Óxido OS por el puerto de diagnóstico.
//!
//! El protocolo es simple. Todo viaja en mensajes: 24 bytes de cabecera (una orden de cuatro
//! letras, dos números, y el largo y la suma de los datos) seguidos de los datos. El PC saluda
//! con `CNXN`; el equipo contesta con su propio `CNXN` (o antes pide permiso con `AUTH`). Después
//! el PC abre «servicios» con `OPEN` —por ejemplo `shell:estado`— y cada uno es un canal por el
//! que los datos van y vienen con `WRTE`, se acusan con `OKAY` y se cierra con `CLSE`.
//!
//! Aquí no hay intérprete de Unix: un servicio `shell:` corre una orden de Óxido OS (ver
//! `ordenes.rs`). Tampoco hay nada de USB: esto habla por cualquier canal que entregue y
//! reciba bytes (`Canal`), sea el USB de la tablet o un puerto serie en el emulador.

use std::io;

pub const A_CNXN: u32 = u32::from_le_bytes(*b"CNXN");
pub const A_AUTH: u32 = u32::from_le_bytes(*b"AUTH");
pub const A_OPEN: u32 = u32::from_le_bytes(*b"OPEN");
pub const A_OKAY: u32 = u32::from_le_bytes(*b"OKAY");
pub const A_CLSE: u32 = u32::from_le_bytes(*b"CLSE");
pub const A_WRTE: u32 = u32::from_le_bytes(*b"WRTE");

/// La versión del protocolo que se habla (desde ella, la suma de los datos ya no se revisa).
pub const VERSION: u32 = 0x0100_0001;
/// El mensaje más grande que se acepta o se envía.
pub const MAX_DATOS: usize = 256 * 1024;
/// `AUTH` con un desafío que el PC debe firmar.
const AUTH_DESAFIO: u32 = 1;
/// `AUTH` con la llave pública del PC: «no me conoces, pregúntale a la persona».
pub const AUTH_LLAVE_PUBLICA: u32 = 3;

/// Un mensaje del protocolo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mensaje {
    pub orden: u32,
    pub arg0: u32,
    pub arg1: u32,
    pub datos: Vec<u8>,
}

impl Mensaje {
    pub fn nuevo(orden: u32, arg0: u32, arg1: u32, datos: impl Into<Vec<u8>>) -> Mensaje {
        Mensaje { orden, arg0, arg1, datos: datos.into() }
    }

    /// Los 24 bytes de cabecera.
    pub fn cabecera(&self) -> [u8; 24] {
        let suma: u32 = self.datos.iter().fold(0u32, |s, b| s.wrapping_add(*b as u32));
        let mut c = [0u8; 24];
        for (i, v) in [self.orden, self.arg0, self.arg1, self.datos.len() as u32, suma, self.orden ^ 0xFFFF_FFFF].into_iter().enumerate() {
            c[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        c
    }
}

/// Por dónde viajan los mensajes. Lo que pide es poco: leer exactamente tantos bytes y
/// escribirlos todos. `leer` puede tardar lo que tarde el PC en decir algo.
pub trait Canal {
    fn leer(&mut self, destino: &mut [u8]) -> io::Result<()>;
    fn escribir(&mut self, datos: &[u8]) -> io::Result<()>;
}

/// Lee un mensaje completo. Un mensaje mal formado es un error: el canal se da por perdido.
pub fn leer_mensaje(canal: &mut dyn Canal) -> io::Result<Mensaje> {
    let mut c = [0u8; 24];
    canal.leer(&mut c)?;
    let n = |i: usize| u32::from_le_bytes(c[i * 4..i * 4 + 4].try_into().unwrap());
    let (orden, arg0, arg1, largo, magia) = (n(0), n(1), n(2), n(3) as usize, n(5));
    if magia != orden ^ 0xFFFF_FFFF {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "mensaje mal formado (la marca no calza)"));
    }
    if largo > MAX_DATOS {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("mensaje de {largo} bytes: más de lo que se acepta")));
    }
    let mut datos = vec![0u8; largo];
    canal.leer(&mut datos)?;
    Ok(Mensaje { orden, arg0, arg1, datos })
}

pub fn escribir_mensaje(canal: &mut dyn Canal, m: &Mensaje) -> io::Result<()> {
    // Cabecera y datos van en dos envíos: por USB, cada uno es una transferencia aparte.
    canal.escribir(&m.cabecera())?;
    if !m.datos.is_empty() {
        canal.escribir(&m.datos)?;
    }
    Ok(())
}

/// Cómo pide el PC que se le hable por un canal `shell:`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    /// Los bytes tal cual (`exec:`, `shell:` a la antigua). No hay cómo decir si la orden falló.
    Crudo,
    /// En paquetes con etiqueta (`shell,v2`): salida, errores y, al final, el código de salida.
    Paquetes,
}

/// Lo que el PC pide al abrir un servicio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Servicio {
    /// Una orden de Óxido OS (`shell:…`, `exec:…`).
    Orden { texto: String, modo: Modo },
    /// `reboot:` con su destino («», «recovery»…).
    Reinicio(String),
    /// Un canal que queda abierto, con datos en los dos sentidos (`pantalla:…`, la segunda
    /// pantalla). Va el nombre entero.
    Corriente(String),
    /// Algo que Óxido OS no ofrece.
    Desconocido(String),
}

/// Interpreta el nombre de servicio de un `OPEN`.
pub fn servicio(nombre: &[u8]) -> Servicio {
    let texto = String::from_utf8_lossy(nombre);
    let texto = texto.trim_end_matches('\0');
    if let Some(resto) = texto.strip_prefix("reboot:") {
        return Servicio::Reinicio(resto.trim().to_string());
    }
    if texto.starts_with(crate::segunda::SERVICIO) {
        return Servicio::Corriente(texto.to_string());
    }
    if let Some(orden) = texto.strip_prefix("exec:") {
        return Servicio::Orden { texto: orden.trim().to_string(), modo: Modo::Crudo };
    }
    // «shell:orden», o con opciones antes de los dos puntos: «shell,v2,raw:orden».
    if let Some(resto) = texto.strip_prefix("shell") {
        if let Some((opciones, orden)) = resto.split_once(':') {
            if opciones.is_empty() || opciones.starts_with(',') {
                let modo = if opciones.split(',').any(|o| o == "v2") { Modo::Paquetes } else { Modo::Crudo };
                return Servicio::Orden { texto: orden.trim().to_string(), modo };
            }
        }
    }
    Servicio::Desconocido(texto.to_string())
}

// Etiquetas de los paquetes de `shell,v2`.
const P_ENTRADA: u8 = 0;
const P_SALIDA: u8 = 1;
const P_ERRORES: u8 = 2;
const P_CODIGO: u8 = 3;
const P_FIN_DE_ENTRADA: u8 = 4;

fn paquete(etiqueta: u8, datos: &[u8]) -> Vec<u8> {
    let mut p = Vec::with_capacity(5 + datos.len());
    p.push(etiqueta);
    p.extend_from_slice(&(datos.len() as u32).to_le_bytes());
    p.extend_from_slice(datos);
    p
}

/// Lo que devuelve una orden.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Respuesta {
    pub salida: Vec<u8>,
    pub errores: Vec<u8>,
    /// 0 = resultó.
    pub codigo: u8,
    /// Qué hacer después de contestar (reiniciar, apagar): se hace con el canal ya cerrado.
    pub despues: Option<String>,
}

impl Respuesta {
    pub fn bien(texto: impl Into<Vec<u8>>) -> Respuesta {
        Respuesta { salida: texto.into(), ..Default::default() }
    }

    pub fn mal(texto: impl AsRef<str>) -> Respuesta {
        Respuesta { errores: format!("{}\n", texto.as_ref().trim_end()).into_bytes(), codigo: 1, ..Default::default() }
    }
}

/// Quien atiende lo que llega por el puerto.
pub trait Atencion {
    /// Las señas con que el equipo se presenta ante `adb` (producto, modelo, nombre clave).
    fn senas(&self) -> (String, String, String);
    /// Un PC saludó. `true` = puede pasar. Si hay que preguntarle a la persona, esto se
    /// queda esperando su respuesta. `llave` es la llave pública del PC, si la mandó.
    fn permitir(&mut self, llave: Option<&[u8]>) -> bool;
    /// ¿Lee esta orden lo que el PC le mande (un archivo, por ejemplo)?
    fn lee_entrada(&self, orden: &str) -> bool;
    /// Corre una orden de Óxido OS. `entrada` es lo que el PC mandó, si la orden lo lee.
    fn ejecutar(&mut self, orden: &str, entrada: Vec<u8>) -> Respuesta;
    /// El PC pidió reiniciar (`adb reboot …`).
    fn reiniciar(&mut self, destino: &str) -> Respuesta;
    /// Lo que la respuesta dejó pedido (ya con el canal cerrado).
    fn despues(&mut self, que: &str);
    /// El PC pide un canal de los que quedan abiertos. `None` = no se le da.
    fn abrir_corriente(&mut self, _nombre: &str) -> Option<Box<dyn Corriente>> {
        None
    }
}

/// Un canal que queda abierto: los datos del PC se le entregan apenas llegan, y lo que tenga
/// para el PC sale cuando el PC acusa lo anterior. No hay orden ni respuesta: dura hasta que
/// uno de los dos lo cierra. (Al soltarlo, sabe que se cerró.)
pub trait Corriente {
    /// Llegaron datos del PC. `false` = cerrar el canal.
    fn recibir(&mut self, datos: &[u8]) -> bool;
    /// Lo próximo que hay para mandarle al PC, si hay algo: a lo más `max` bytes.
    fn por_enviar(&mut self, max: usize) -> Option<Vec<u8>>;
}

/// Un canal abierto de esos.
struct Abierta {
    suyo: u32,
    mio: u32,
    corriente: Box<dyn Corriente>,
    /// Se le mandó algo al PC y todavía no lo acusa: hasta entonces no se le manda más.
    sin_acuse: bool,
}

/// Un canal abierto por el PC que está recibiendo datos para una orden.
struct Entrante {
    /// Número del canal del lado del PC y del nuestro.
    suyo: u32,
    mio: u32,
    orden: String,
    modo: Modo,
    recibido: Vec<u8>,
    /// En modo paquetes, bytes que aún no forman un paquete entero.
    a_medias: Vec<u8>,
}

/// Una conversación con un PC, de su saludo en adelante. Termina cuando el canal falla
/// (se desenchufó el cable) y devuelve ese error.
pub struct Sesion<'a> {
    canal: &'a mut dyn Canal,
    atencion: &'a mut dyn Atencion,
    /// Lo más que el PC acepta por mensaje.
    max: usize,
    saludado: bool,
    proximo: u32,
    entrantes: Vec<Entrante>,
    corrientes: Vec<Abierta>,
    /// Mensajes que llegaron mientras se esperaba otra cosa.
    pendientes: std::collections::VecDeque<Mensaje>,
}

impl<'a> Sesion<'a> {
    pub fn nueva(canal: &'a mut dyn Canal, atencion: &'a mut dyn Atencion) -> Sesion<'a> {
        Sesion { canal, atencion, max: 4096, saludado: false, proximo: 1, entrantes: Vec::new(), corrientes: Vec::new(), pendientes: Default::default() }
    }

    /// Parte con un mensaje que ya se leyó (el saludo encontrado al resincronizar).
    pub fn empezar_con(&mut self, m: Mensaje) {
        self.pendientes.push_back(m);
    }

    /// Atiende hasta que el canal falle.
    pub fn atender(&mut self) -> io::Error {
        loop {
            let m = match self.pendientes.pop_front() {
                Some(m) => m,
                None => match leer_mensaje(self.canal) {
                    Ok(m) => m,
                    Err(e) => return e,
                },
            };
            if let Err(e) = self.un_mensaje(m).and_then(|()| self.bombear()) {
                return e;
            }
        }
    }

    /// Manda lo que los canales abiertos tengan para el PC (uno por canal, y solo si el PC ya
    /// acusó el anterior).
    fn bombear(&mut self) -> io::Result<()> {
        for i in 0..self.corrientes.len() {
            if self.corrientes[i].sin_acuse {
                continue;
            }
            if let Some(datos) = self.corrientes[i].corriente.por_enviar(self.max) {
                let (mio, suyo) = (self.corrientes[i].mio, self.corrientes[i].suyo);
                self.corrientes[i].sin_acuse = true;
                self.enviar(A_WRTE, mio, suyo, &datos)?;
            }
        }
        Ok(())
    }

    fn enviar(&mut self, orden: u32, arg0: u32, arg1: u32, datos: &[u8]) -> io::Result<()> {
        escribir_mensaje(self.canal, &Mensaje::nuevo(orden, arg0, arg1, datos))
    }

    fn saludo(&mut self) -> io::Result<()> {
        let (producto, modelo, clave) = self.atencion.senas();
        let senas = format!("device::ro.product.name={producto};ro.product.model={modelo};ro.product.device={clave};features=shell_v2");
        self.saludado = true;
        self.enviar(A_CNXN, VERSION, MAX_DATOS as u32, senas.as_bytes())
    }

    fn un_mensaje(&mut self, m: Mensaje) -> io::Result<()> {
        match m.orden {
            A_CNXN => {
                // Un saludo empieza de cero: lo que hubiera a medias ya no vale.
                self.saludado = false;
                self.entrantes.clear();
                self.corrientes.clear();
                self.max = (m.arg1 as usize).clamp(4096, MAX_DATOS);
                if self.atencion.permitir(None) {
                    return self.saludo();
                }
                // No pasa sin permiso: se le pide que se identifique. `adb` muestra el equipo
                // como «unauthorized» mientras tanto. (El desafío es fijo porque ninguna firma
                // se da por buena: solo sirve para que el PC termine mandando su llave pública.)
                self.enviar(A_AUTH, AUTH_DESAFIO, 0, &[0x4F; 20])
            }
            A_AUTH if !self.saludado => {
                // No se guardan llaves conocidas: una firma no basta. Con la llave pública en
                // la mano, decide la persona en la pantalla del equipo.
                if m.arg0 == AUTH_LLAVE_PUBLICA {
                    if self.atencion.permitir(Some(&m.datos)) {
                        return self.saludo();
                    }
                    return Ok(());
                }
                self.enviar(A_AUTH, AUTH_DESAFIO, 0, &[0x4F; 20])
            }
            _ if !self.saludado => Ok(()), // nada antes del saludo
            A_OPEN => self.abrir(m.arg0, &m.datos),
            A_WRTE => self.recibir(m.arg0, m.arg1, &m.datos),
            A_OKAY => {
                // El acuse de algo que se mandó por un canal abierto: ya se le puede mandar más.
                if let Some(c) = self.corrientes.iter_mut().find(|c| c.mio == m.arg1) {
                    c.sin_acuse = false;
                }
                Ok(())
            }
            A_CLSE => {
                self.corrientes.retain(|c| c.suyo != m.arg0);
                // El PC cerró un canal. Si estaba mandando datos en crudo, ese es su «terminé».
                if let Some(i) = self.entrantes.iter().position(|e| e.suyo == m.arg0) {
                    let e = self.entrantes.remove(i);
                    if e.modo == Modo::Crudo {
                        // Ya no hay a quién contestarle: se ejecuta y el resultado se pierde.
                        let r = self.atencion.ejecutar(&e.orden, e.recibido);
                        if let Some(que) = r.despues {
                            self.atencion.despues(&que);
                        }
                    }
                }
                Ok(())
            }
            _ => Ok(()), // OKAY sueltos y órdenes que no se conocen: se dejan pasar
        }
    }

    fn abrir(&mut self, suyo: u32, nombre: &[u8]) -> io::Result<()> {
        let mio = self.proximo;
        self.proximo = self.proximo.wrapping_add(1).max(1);
        match servicio(nombre) {
            Servicio::Desconocido(_) => self.enviar(A_CLSE, 0, suyo, &[]),
            Servicio::Corriente(nombre) => match self.atencion.abrir_corriente(&nombre) {
                Some(corriente) => {
                    self.corrientes.push(Abierta { suyo, mio, corriente, sin_acuse: false });
                    self.enviar(A_OKAY, mio, suyo, &[])
                }
                None => self.enviar(A_CLSE, 0, suyo, &[]),
            },
            Servicio::Reinicio(destino) => {
                self.enviar(A_OKAY, mio, suyo, &[])?;
                let r = self.atencion.reiniciar(&destino);
                self.responder(mio, suyo, Modo::Crudo, r)
            }
            Servicio::Orden { texto, modo } => {
                self.enviar(A_OKAY, mio, suyo, &[])?;
                if self.atencion.lee_entrada(&texto) {
                    self.entrantes.push(Entrante { suyo, mio, orden: texto, modo, recibido: Vec::new(), a_medias: Vec::new() });
                    return Ok(());
                }
                let r = self.atencion.ejecutar(&texto, Vec::new());
                self.responder(mio, suyo, modo, r)
            }
        }
    }

    /// Llegaron datos del PC para un canal.
    fn recibir(&mut self, suyo: u32, mio: u32, datos: &[u8]) -> io::Result<()> {
        // Un canal abierto: se le entregan los datos y recién entonces se acusa (si quien los
        // recibe va atrasado, el PC espera).
        if let Some(i) = self.corrientes.iter().position(|c| c.suyo == suyo) {
            if self.corrientes[i].corriente.recibir(datos) {
                return self.enviar(A_OKAY, self.corrientes[i].mio, suyo, &[]);
            }
            // Lo último que tenga para el PC (su despedida) alcanza a salir si el PC no debe acuses.
            let mut c = self.corrientes.remove(i);
            self.enviar(A_OKAY, c.mio, suyo, &[])?;
            if !c.sin_acuse {
                if let Some(datos) = c.corriente.por_enviar(self.max) {
                    self.enviar(A_WRTE, c.mio, suyo, &datos)?;
                }
            }
            return self.enviar(A_CLSE, c.mio, suyo, &[]);
        }
        // Datos para un canal que ya no existe (una orden que no lee entrada y ya contestó):
        // se ignoran, sin acuse, como hace Android.
        let Some(i) = self.entrantes.iter().position(|e| e.suyo == suyo) else { return Ok(()) };
        // Se acusa recibo: el PC no manda más hasta que le llega.
        self.enviar(A_OKAY, mio, suyo, &[])?;
        let mut terminado = false;
        {
            let e = &mut self.entrantes[i];
            match e.modo {
                Modo::Crudo => e.recibido.extend_from_slice(datos),
                Modo::Paquetes => {
                    e.a_medias.extend_from_slice(datos);
                    // Cada paquete: etiqueta (1 byte), largo (4 bytes) y sus datos.
                    while e.a_medias.len() >= 5 {
                        let largo = u32::from_le_bytes(e.a_medias[1..5].try_into().unwrap()) as usize;
                        if e.a_medias.len() < 5 + largo {
                            break;
                        }
                        let etiqueta = e.a_medias[0];
                        let cuerpo: Vec<u8> = e.a_medias.drain(..5 + largo).skip(5).collect();
                        match etiqueta {
                            P_ENTRADA => e.recibido.extend_from_slice(&cuerpo),
                            P_FIN_DE_ENTRADA => terminado = true,
                            _ => {}
                        }
                    }
                }
            }
        }
        if terminado {
            let e = self.entrantes.remove(i);
            let r = self.atencion.ejecutar(&e.orden, e.recibido);
            return self.responder(e.mio, e.suyo, e.modo, r);
        }
        Ok(())
    }

    /// Manda la respuesta de una orden por su canal y lo cierra.
    fn responder(&mut self, mio: u32, suyo: u32, modo: Modo, r: Respuesta) -> io::Result<()> {
        let cuerpo = match modo {
            Modo::Crudo => [r.salida, r.errores].concat(),
            Modo::Paquetes => {
                // Paquetes de a lo más lo que cabe en un mensaje, con su etiqueta cada uno.
                let trozo = self.max.saturating_sub(5).max(1024);
                let mut c = Vec::new();
                for (etiqueta, datos) in [(P_SALIDA, &r.salida), (P_ERRORES, &r.errores)] {
                    for parte in datos.chunks(trozo) {
                        c.push(paquete(etiqueta, parte));
                    }
                }
                c.push(paquete(P_CODIGO, &[r.codigo]));
                c.concat()
            }
        };
        // Modo paquetes: cada mensaje lleva paquetes enteros (no se parte uno entre dos
        // mensajes), así que se arman de nuevo por mensaje.
        let mensajes: Vec<Vec<u8>> = match modo {
            Modo::Crudo => cuerpo.chunks(self.max).map(|c| c.to_vec()).collect(),
            Modo::Paquetes => {
                let mut lista: Vec<Vec<u8>> = Vec::new();
                let mut pos = 0;
                while pos < cuerpo.len() {
                    let largo = 5 + u32::from_le_bytes(cuerpo[pos + 1..pos + 5].try_into().unwrap()) as usize;
                    let p = &cuerpo[pos..pos + largo];
                    match lista.last_mut() {
                        Some(ultimo) if ultimo.len() + p.len() <= self.max => ultimo.extend_from_slice(p),
                        _ => lista.push(p.to_vec()),
                    }
                    pos += largo;
                }
                lista
            }
        };
        let mut sigue = true;
        for datos in mensajes {
            self.enviar(A_WRTE, mio, suyo, &datos)?;
            // El PC acusa cada envío antes del siguiente. Mientras, puede llegar otra cosa.
            if !self.esperar_acuse(mio)? {
                sigue = false; // el PC cerró el canal: no quiere más
                break;
            }
        }
        if sigue {
            self.enviar(A_CLSE, mio, suyo, &[])?;
        }
        if let Some(que) = r.despues {
            self.atencion.despues(&que);
        }
        Ok(())
    }

    /// Espera el acuse de nuestro último envío por el canal `mio`. `false` si el PC lo cerró.
    fn esperar_acuse(&mut self, mio: u32) -> io::Result<bool> {
        loop {
            let m = leer_mensaje(self.canal)?;
            match m.orden {
                A_OKAY if m.arg1 == mio => return Ok(true),
                A_CLSE if m.arg1 == mio => return Ok(false),
                // Un saludo nuevo: el PC empezó de cero y ya no va a acusar nada de lo anterior.
                A_CNXN => {
                    self.pendientes.push_back(m);
                    return Ok(false);
                }
                // Cualquier otra cosa se atiende después, en orden.
                _ => self.pendientes.push_back(m),
            }
        }
    }
}
