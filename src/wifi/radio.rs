//! El Wi-Fi del kernel, listo para usar: un enchufe para dar órdenes y otro para oír sus avisos.

use super::netlink::{Atributos, Enchufe};
use super::nl80211::{self as nl, Aviso, Red};
use std::io;
use std::time::Duration;

pub struct Radio {
    pedidos: Enchufe,
    avisos: Enchufe,
    familia: u16,
    /// El número con que el kernel conoce a la interfaz.
    pub indice: u32,
}

impl Radio {
    /// Abre el Wi-Fi del kernel para la interfaz dada (`wlan0`).
    pub fn abrir(interfaz: &str) -> io::Result<Radio> {
        let indice = super::interfaz::indice(interfaz)?;
        let mut pedidos = Enchufe::abrir()?;
        let (familia, grupos) = pedidos.familia("nl80211")?;
        let avisos = Enchufe::abrir()?;
        // Los avisos de búsquedas («scan») y de conexiones («mlme»).
        for (nombre, numero) in &grupos {
            if matches!(nombre.as_str(), "scan" | "mlme") {
                avisos.suscribir(*numero)?;
            }
        }
        Ok(Radio { pedidos, avisos, familia, indice })
    }

    /// Para esperar sobre él: tiene algo cuando el kernel avisa.
    pub fn fd_de_avisos(&self) -> i32 {
        self.avisos.fd()
    }

    fn base(&self) -> Atributos {
        Atributos::nuevo().u32(nl::ATTR_IFINDEX, self.indice)
    }

    /// Pide buscar redes. El resultado llega después, como aviso.
    pub fn buscar(&mut self) -> io::Result<()> {
        // Una lista con un nombre vacío = preguntar en voz alta por todas las redes.
        let nombres = Atributos::nuevo().bytes(1, &[]);
        self.pedidos.pedir(self.familia, nl::CMD_TRIGGER_SCAN, &self.base().anidado(nl::ATTR_SCAN_SSIDS, nombres), false).map(|_| ())
    }

    /// Las redes que el kernel tiene anotadas de la última búsqueda.
    pub fn redes(&mut self) -> io::Result<Vec<Red>> {
        let respuestas = self.pedidos.pedir(self.familia, nl::CMD_GET_SCAN, &self.base(), true)?;
        Ok(respuestas.iter().filter_map(|(_, a)| nl::leer_red(a)).collect())
    }

    pub fn conectar(&mut self, red: &Red, con_clave: bool) -> io::Result<()> {
        self.pedidos.pedir(self.familia, nl::CMD_CONNECT, &nl::pedido_de_conexion(self.indice, red, con_clave), false).map(|_| ())
    }

    pub fn desconectar(&mut self) -> io::Result<()> {
        // Razón 3: el equipo se va por su cuenta.
        self.pedidos.pedir(self.familia, nl::CMD_DISCONNECT, &self.base().u16(nl::ATTR_REASON_CODE, 3), false).map(|_| ())
    }

    /// Le entrega al kernel una clave acordada con la red.
    pub fn poner_clave(&mut self, bssid: &[u8; 6], par: bool, numero: u8, cifrado: u32, clave: &[u8], contador: &[u8]) -> io::Result<()> {
        // (La del grupo solo sirve para recibir: el equipo no manda nada con ella, así que no
        // hace falta dejarla además como clave «de turno». wpa_supplicant tampoco lo hace.)
        self.pedidos.pedir(self.familia, nl::CMD_NEW_KEY, &nl::pedido_de_clave(self.indice, bssid, par, numero, cifrado, clave, contador), false).map(|_| ())
    }

    /// Claves puestas: que el kernel deje pasar el tráfico normal. Los controladores que lo
    /// hacen todo en el chip no conocen esta orden: su «no» no es una falla.
    pub fn autorizar(&mut self, bssid: &[u8; 6]) -> io::Result<()> {
        let marcas = [nl::STA_FLAG_AUTHORIZED << 1, nl::STA_FLAG_AUTHORIZED << 1];
        let bytes: Vec<u8> = marcas.iter().flat_map(|m| m.to_ne_bytes()).collect();
        match self.pedidos.pedir(self.familia, nl::CMD_SET_STATION, &self.base().bytes(nl::ATTR_MAC, bssid).bytes(nl::ATTR_STA_FLAGS2, &bytes), false) {
            Err(e) if matches!(e.raw_os_error(), Some(libc::EOPNOTSUPP | libc::ENOENT | libc::EINVAL)) => Ok(()),
            otro => otro.map(|_| ()),
        }
    }

    /// Señal (dBm) y velocidad (Mb/s) de la conexión con ese punto de acceso.
    pub fn estacion(&mut self, bssid: &[u8; 6]) -> (Option<i32>, Option<f32>) {
        match self.pedidos.pedir(self.familia, nl::CMD_GET_STATION, &self.base().bytes(nl::ATTR_MAC, bssid), false) {
            Ok(r) => r.first().map(|(_, a)| nl::leer_estacion(a)).unwrap_or((None, None)),
            Err(_) => (None, None),
        }
    }

    /// Los avisos que hayan llegado, esperando hasta `espera` por el primero.
    pub fn avisos(&mut self, espera: Duration) -> Vec<Aviso> {
        let mut lista = Vec::new();
        let mut espera = espera;
        while let Ok(datos) = self.avisos.recibir(espera) {
            if datos.is_empty() {
                break;
            }
            for m in super::netlink::separar(&datos) {
                if let Some((orden, a)) = m.generico().filter(|_| m.tipo == self.familia) {
                    lista.extend(nl::leer_aviso(orden, a, self.indice));
                }
            }
            espera = Duration::ZERO;
        }
        lista
    }
}
