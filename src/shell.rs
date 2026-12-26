//! Sistema de archivos virtual y terminal de Óxido OS.

use std::collections::BTreeMap;

/// Árbol de archivos en memoria. `None` = carpeta, `Some(texto)` = archivo.
pub struct Vfs {
    pub nodes: BTreeMap<String, Option<String>>,
}

impl Vfs {
    pub fn new() -> Self {
        let mut v = Vfs { nodes: BTreeMap::new() };
        for d in [
            "/",
            "/home",
            "/home/usuario",
            "/home/usuario/Documentos",
            "/home/usuario/Imagenes",
            "/home/usuario/Descargas",
            "/sistema",
            "/sistema/drivers",
            "/sistema/kernel",
        ] {
            v.nodes.insert(d.to_string(), None);
        }
        // Lo que estos archivos dicen del equipo sale de su perfil (equipos/).
        let equipo = crate::perfil::actual();
        let (largo, corto) = equipo.lados();
        let leeme = format!(
            "Bienvenido a Oxido OS.\n\nEste es el simulador de tu sistema operativo escrito en Rust\npara la {}.\n\nAbre la app 'Guia tablet' para ver los pasos para llevarlo\na la tablet real.",
            equipo.presentacion()
        );
        let dispositivo = equipo.texto_dispositivo();
        let pantalla = format!("framebuffer simple {largo}x{corto} 32bpp (estado: listo)");
        let files = [
            ("/home/usuario/LEEME.txt", leeme.as_str()),
            (
                "/home/usuario/Documentos/ideas.txt",
                "- Pantalla de bloqueo con reloj\n- Escritorio con iconos\n- Terminal propia\n- App de dibujo para el lapiz o el dedo",
            ),
            (
                "/home/usuario/Documentos/tareas.txt",
                "1. Activar desbloqueo OEM\n2. Instalar Heimdall\n3. Compilar el kernel para aarch64",
            ),
            ("/sistema/version", "Oxido OS 0.2\nkernel oxido 0.1.0 aarch64"),
            ("/sistema/dispositivo", dispositivo.as_str()),
            ("/sistema/drivers/pantalla.drv", pantalla.as_str()),
            ("/sistema/drivers/tactil.drv", "panel tactil capacitivo (estado: simulado)"),
            ("/sistema/drivers/wifi.drv", "wlan0 2.4/5 GHz (estado: simulado)"),
            (
                "/sistema/kernel/main.rs",
                "#![no_std]\n#![no_main]\n\n#[no_mangle]\npub extern \"C\" fn kernel_main() -> ! {\n    pantalla::pintar_fondo(0x1E1E2E);\n    loop {}\n}",
            ),
        ];
        for (p, c) in files {
            v.nodes.insert(p.to_string(), Some(c.to_string()));
        }
        v
    }

    pub fn parent(p: &str) -> String {
        if p == "/" {
            return "/".into();
        }
        match p.rfind('/') {
            Some(0) | None => "/".into(),
            Some(i) => p[..i].into(),
        }
    }

    pub fn name(p: &str) -> &str {
        if p == "/" {
            "/"
        } else {
            p.rsplit('/').next().unwrap_or(p)
        }
    }

    /// Resuelve una ruta relativa o absoluta (con `.` y `..`).
    pub fn resolve(cwd: &str, arg: &str) -> String {
        let arg = if arg == "~" {
            "/home/usuario".to_string()
        } else if let Some(rest) = arg.strip_prefix("~/") {
            format!("/home/usuario/{rest}")
        } else {
            arg.to_string()
        };
        let base = if arg.starts_with('/') { String::new() } else { cwd.to_string() };
        let mut parts: Vec<&str> = base.split('/').filter(|s| !s.is_empty()).collect();
        for seg in arg.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                s => parts.push(s),
            }
        }
        if parts.is_empty() {
            "/".into()
        } else {
            format!("/{}", parts.join("/"))
        }
    }

    pub fn exists(&self, p: &str) -> bool {
        self.nodes.contains_key(p)
    }

    pub fn is_dir(&self, p: &str) -> bool {
        matches!(self.nodes.get(p), Some(None))
    }

    pub fn read(&self, p: &str) -> Option<&String> {
        self.nodes.get(p).and_then(|n| n.as_ref())
    }

    /// Hijos directos: carpetas primero, luego archivos.
    pub fn children(&self, dir: &str) -> Vec<(String, bool)> {
        let mut out: Vec<(String, bool)> = self
            .nodes
            .iter()
            .filter(|(k, _)| k.as_str() != "/" && Vfs::parent(k) == dir)
            .map(|(k, v)| (k.clone(), v.is_none()))
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
        out
    }

    pub fn write(&mut self, p: &str, content: &str) -> Result<(), String> {
        if self.is_dir(p) {
            return Err(format!("{p}: es una carpeta"));
        }
        if !self.is_dir(&Vfs::parent(p)) {
            return Err(format!("{}: no existe la carpeta", Vfs::parent(p)));
        }
        self.nodes.insert(p.to_string(), Some(content.to_string()));
        Ok(())
    }

    pub fn mkdir(&mut self, p: &str) -> Result<(), String> {
        if self.exists(p) {
            return Err(format!("{p}: ya existe"));
        }
        if !self.is_dir(&Vfs::parent(p)) {
            return Err(format!("{}: no existe la carpeta", Vfs::parent(p)));
        }
        self.nodes.insert(p.to_string(), None);
        Ok(())
    }

    pub fn remove(&mut self, p: &str) -> Result<(), String> {
        if p == "/" || p == "/sistema" || p == "/home" || p == "/home/usuario" {
            return Err(format!("{p}: protegido por el sistema"));
        }
        if !self.exists(p) {
            return Err(format!("{p}: no existe"));
        }
        let prefix = format!("{p}/");
        self.nodes.retain(|k, _| k != p && !k.starts_with(&prefix));
        Ok(())
    }
}

/// Lo que la terminal pide al sistema después de un comando.
pub enum TermAction {
    None,
    Open(String),
    Install(String),
    Uninstall(String),
    Reboot,
    /// Reiniciar el equipo en su recuperación (solo cuando Óxido OS es el primer programa).
    Recovery,
    Lock,
}

pub struct SysInfo {
    pub uptime_s: f64,
    pub open_apps: Vec<String>,
    pub mem_used_mb: u32,
    pub mem_total_mb: u32,
    pub battery: f32,
    pub wifi: Option<String>,
    /// Apps instaladas: nombre visible y versión.
    pub installed: Vec<(String, String)>,
    /// Sobre qué corre el sistema: «simulador», «Android» o el kernel directo.
    pub origen: String,
}

pub struct Terminal {
    pub lines: Vec<String>,
    pub input: String,
    pub cwd: String,
    pub history: Vec<String>,
}

impl Terminal {
    pub fn new() -> Self {
        Terminal {
            lines: vec![
                "Oxido shell 0.1 — escribe 'ayuda' para ver los comandos.".into(),
                String::new(),
            ],
            input: String::new(),
            cwd: "/home/usuario".into(),
            history: Vec::new(),
        }
    }

    pub fn prompt(&self) -> String {
        let shown = if self.cwd == "/home/usuario" {
            "~".to_string()
        } else if let Some(r) = self.cwd.strip_prefix("/home/usuario/") {
            format!("~/{r}")
        } else {
            self.cwd.clone()
        };
        format!("usuario@{}:{shown}$", crate::perfil::actual().id)
    }

    pub fn run(&mut self, fs: &mut Vfs, info: &SysInfo) -> TermAction {
        let line = std::mem::take(&mut self.input);
        let trimmed = line.trim().to_string();
        self.lines.push(format!("{} {}", self.prompt(), trimmed));
        if trimmed.is_empty() {
            return TermAction::None;
        }
        self.history.push(trimmed.clone());

        // Redirección simple: echo texto > archivo
        if let Some((left, right)) = trimmed.split_once('>') {
            let left = left.trim();
            if let Some(text) = left.strip_prefix("echo") {
                let path = Vfs::resolve(&self.cwd, right.trim());
                let text = text.trim().trim_matches('"');
                match fs.write(&path, text) {
                    Ok(()) => {}
                    Err(e) => self.lines.push(format!("echo: {e}")),
                }
                return TermAction::None;
            }
        }

        let mut words = trimmed.split_whitespace();
        let cmd = words.next().unwrap_or("");
        let args: Vec<&str> = words.collect();
        let out = &mut self.lines;
        match cmd {
            // Cada comando tiene nombre en español y en inglés; «help» los muestra en inglés.
            "help" => {
                for l in [
                    "Available commands (each one also has a Spanish name: 'ayuda'):",
                    "  ls [path]        list a folder",
                    "  cd <path>        change folder",
                    "  pwd              show the current folder",
                    "  cat <file>       show a file",
                    "  echo txt > file  write text to a file",
                    "  mkdir <name>     make a folder",
                    "  touch <name>     make an empty file",
                    "  rm <path>        delete a file or folder",
                    "  uname            kernel version",
                    "  info             about this tablet",
                    "  free             memory in use",
                    "  ps               open apps",
                    "  date             date and time",
                    "  open <app>       open an app (notes, paint, files, ...)",
                    "  apps             installed apps",
                    "  install <app>    install an app",
                    "  uninstall <app>  remove an app",
                    "  lock             lock the screen",
                    "  reboot           restart the system",
                    "  recovery         reboot the device into its recovery (for maintenance)",
                    "  clear            clear the screen",
                    "  history          commands typed so far",
                ] {
                    out.push(l.into());
                }
            }
            "ayuda" => {
                for l in [
                    "Comandos disponibles (cada uno tiene también nombre en inglés: 'help'):",
                    "  ls [ruta]        lista una carpeta",
                    "  cd <ruta>        cambia de carpeta",
                    "  pwd              muestra la carpeta actual",
                    "  cat <archivo>    muestra un archivo",
                    "  echo txt > arch  escribe texto en un archivo",
                    "  mkdir <nombre>   crea una carpeta",
                    "  touch <nombre>   crea un archivo vacio",
                    "  rm <ruta>        borra un archivo o carpeta",
                    "  uname            version del kernel",
                    "  info             datos de la tablet",
                    "  free             memoria en uso",
                    "  ps               apps abiertas",
                    "  fecha            fecha y hora",
                    "  abrir <app>      abre una app (notas, dibujo, archivos, ...)",
                    "  apps             apps instaladas",
                    "  instalar <app>   instala una app",
                    "  desinstalar <app> quita una app",
                    "  bloquear         bloquea la pantalla",
                    "  reiniciar        reinicia el sistema",
                    "  recuperacion     reinicia el equipo en su recuperación (para darle mantenimiento)",
                    "  limpiar          limpia la pantalla",
                    "  historial        los comandos escritos hasta ahora",
                ] {
                    out.push(l.into());
                }
            }
            "ls" => {
                let p = args.first().map(|a| Vfs::resolve(&self.cwd, a)).unwrap_or(self.cwd.clone());
                if !fs.exists(&p) {
                    out.push(format!("ls: {p}: no existe"));
                } else if !fs.is_dir(&p) {
                    out.push(Vfs::name(&p).to_string());
                } else {
                    let items: Vec<String> = fs
                        .children(&p)
                        .into_iter()
                        .map(|(k, d)| if d { format!("{}/", Vfs::name(&k)) } else { Vfs::name(&k).to_string() })
                        .collect();
                    if items.is_empty() {
                        out.push("(vacia)".into());
                    } else {
                        out.push(items.join("   "));
                    }
                }
            }
            "cd" => {
                let p = Vfs::resolve(&self.cwd, args.first().copied().unwrap_or("~"));
                if fs.is_dir(&p) {
                    self.cwd = p;
                } else {
                    out.push(format!("cd: {p}: no es una carpeta"));
                }
            }
            "pwd" => out.push(self.cwd.clone()),
            "cat" => match args.first() {
                None => out.push("cat: falta el archivo".into()),
                Some(a) => {
                    let p = Vfs::resolve(&self.cwd, a);
                    match fs.read(&p) {
                        Some(t) => out.extend(t.lines().map(|l| l.to_string())),
                        None => out.push(format!("cat: {p}: no es un archivo")),
                    }
                }
            },
            "echo" => out.push(args.join(" ")),
            "mkdir" => match args.first() {
                None => out.push("mkdir: falta el nombre".into()),
                Some(a) => {
                    if let Err(e) = fs.mkdir(&Vfs::resolve(&self.cwd, a)) {
                        out.push(format!("mkdir: {e}"));
                    }
                }
            },
            "touch" => match args.first() {
                None => out.push("touch: falta el nombre".into()),
                Some(a) => {
                    let p = Vfs::resolve(&self.cwd, a);
                    if !fs.exists(&p) {
                        if let Err(e) = fs.write(&p, "") {
                            out.push(format!("touch: {e}"));
                        }
                    }
                }
            },
            "rm" => match args.first() {
                None => out.push("rm: falta la ruta".into()),
                Some(a) => {
                    if let Err(e) = fs.remove(&Vfs::resolve(&self.cwd, a)) {
                        out.push(format!("rm: {e}"));
                    }
                }
            },
            "uname" => {
                let equipo = crate::perfil::actual();
                out.push(format!("Oxido 0.1.0 {} aarch64 ({})", equipo.id, equipo.procesador.nombre));
            }
            "info" | "neofetch" => {
                for l in [
                    format!("   ___     usuario@{}", crate::perfil::actual().id),
                    "  / _ \\    ---------------".to_string(),
                    format!(" | (_) |   SO: Oxido OS 0.2 ({})", info.origen),
                    format!("  \\___/    Equipo: {}", crate::perfil::actual().nombre_y_modelo()),
                    format!("           CPU: {}", crate::perfil::actual().cpu_corta()),
                    format!("           GPU: {}", if crate::perfil::actual().graficos.is_empty() { "sin datos" } else { crate::perfil::actual().graficos.as_str() }),
                    format!("           Pantalla: {}x{}", crate::perfil::actual().lados().0, crate::perfil::actual().lados().1),
                    format!("           Encendido: {}", fmt_uptime(info.uptime_s)),
                    format!("           Memoria: {} MiB / {} MiB", info.mem_used_mb, info.mem_total_mb),
                    format!("           Bateria: {:.0}%", info.battery),
                    format!(
                        "           Wi-Fi: {}",
                        info.wifi.clone().unwrap_or_else(|| "desconectado".into())
                    ),
                ] {
                    out.push(l);
                }
            }
            "free" => {
                out.push("          total     usado     libre".into());
                out.push(format!(
                    "Mem:   {:>7}   {:>7}   {:>7}   (MiB)",
                    info.mem_total_mb,
                    info.mem_used_mb,
                    info.mem_total_mb - info.mem_used_mb.min(info.mem_total_mb)
                ));
            }
            "ps" => {
                out.push("  PID  NOMBRE".into());
                out.push("    1  init".into());
                out.push("    2  compositor".into());
                for (i, a) in info.open_apps.iter().enumerate() {
                    out.push(format!("  {:>3}  {}", 100 + i, a));
                }
            }
            "fecha" | "date" => out.push(crate::ahora_local().format("%d/%m/%Y %H:%M:%S").to_string()),
            "abrir" | "open" => match args.first() {
                None => {
                    // Las apps que trae esta compilación, por su nombre corto.
                    let nombres: Vec<&str> = crate::AppId::ALL.iter().map(|a| a.key()).collect();
                    out.push(format!("abrir: indica una app ({})", nombres.join(", ")));
                }
                Some(a) => return TermAction::Open(a.to_string()),
            },
            "apps" => {
                out.push(format!("{} apps instaladas:", info.installed.len()));
                for (name, ver) in &info.installed {
                    out.push(format!("  {name:<16} {ver}"));
                }
            }
            "instalar" | "install" => match args.first() {
                None => out.push("instalar: indica una app".into()),
                Some(a) => return TermAction::Install(args.join(" ").if_empty(a)),
            },
            "desinstalar" | "uninstall" => match args.first() {
                None => out.push("desinstalar: indica una app".into()),
                Some(a) => return TermAction::Uninstall(args.join(" ").if_empty(a)),
            },
            "bloquear" | "lock" => return TermAction::Lock,
            "reiniciar" | "reboot" => return TermAction::Reboot,
            "recuperacion" | "recovery" => return TermAction::Recovery,
            "limpiar" | "clear" => out.clear(),
            "historial" | "history" => {
                for (i, h) in self.history.iter().enumerate() {
                    out.push(format!("  {:>3}  {}", i + 1, h));
                }
            }
            other => out.push(format!("{other}: comando no encontrado (escribe 'ayuda' o 'help')")),
        }
        TermAction::None
    }
}

pub fn fmt_uptime(s: f64) -> String {
    let s = s as u64;
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} min {} s", s / 60, s % 60)
    } else {
        format!("{} h {} min", s / 3600, (s % 3600) / 60)
    }
}

trait IfEmpty {
    fn if_empty(self, other: &str) -> String;
}

impl IfEmpty for String {
    fn if_empty(self, other: &str) -> String {
        if self.is_empty() { other.to_string() } else { self }
    }
}
