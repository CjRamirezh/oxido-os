//! Las apps incluidas en Óxido OS.

use crate::guide::STEPS;
use crate::shell::Vfs;
use crate::{gradient, labeled, lerp_color, AppId, Note, OsApp, Palette, Stroke2, WALLPAPERS};
use egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Margin, Pos2, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, UiBuilder,
};

/// Interruptor de encendido/apagado al estilo tablet.
pub(crate) fn switch(ui: &mut Ui, on: &mut bool, pal: Palette) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(46.0, 26.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    let col = lerp_color(pal.line, pal.accent, t);
    ui.painter().rect_filled(rect, 13.0, col);
    let x = rect.left() + 13.0 + t * (rect.width() - 26.0);
    ui.painter().circle_filled(pos2(x, rect.center().y), 10.0, Color32::WHITE);
    resp.clicked()
}

pub(crate) fn setting_row(ui: &mut Ui, pal: Palette, title: &str, sub: &str, on: &mut bool) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(pal.panel)
        .corner_radius(14.0)
        .inner_margin(Margin::symmetric(18, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).size(16.0).color(pal.text));
                    if !sub.is_empty() {
                        ui.label(RichText::new(sub).size(13.0).color(pal.sub));
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    changed = switch(ui, on, pal);
                });
            });
        });
    changed
}

pub(crate) fn card<R>(ui: &mut Ui, pal: Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(pal.panel)
        .corner_radius(14.0)
        .inner_margin(Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub(crate) fn heading(ui: &mut Ui, pal: Palette, t: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(t).size(24.0).strong().color(pal.text));
    ui.add_space(6.0);
}

/// Barra lateral con elementos seleccionables. Devuelve el área restante.
fn sidebar(ui: &mut Ui, content: Rect, pal: Palette, items: &[&str], sel: &mut usize, id: &str) -> Rect {
    let w = 260.0;
    let side = Rect::from_min_size(content.min, vec2(w, content.height()));
    let p = ui.painter().clone();
    p.rect_filled(side, 0.0, pal.panel);
    p.line_segment([side.right_top(), side.right_bottom()], Stroke::new(1.0, pal.line));
    for (i, name) in items.iter().enumerate() {
        let r = Rect::from_min_size(side.min + vec2(12.0, 14.0 + i as f32 * 50.0), vec2(w - 24.0, 42.0));
        let resp = labeled(ui, r, Id::unique((id, i)), Sense::click(), name.to_string());
        if *sel == i {
            p.rect_filled(r, 12.0, pal.accent.gamma_multiply(0.25));
        } else if resp.hovered() {
            p.rect_filled(r, 12.0, pal.panel2);
        }
        p.text(
            r.left_center() + vec2(16.0, 0.0),
            Align2::LEFT_CENTER,
            *name,
            FontId::proportional(16.0),
            if *sel == i { pal.accent } else { pal.text },
        );
        if resp.clicked() {
            *sel = i;
        }
    }
    Rect::from_min_max(pos2(side.right(), content.top()), content.max)
}

pub(crate) fn padded(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui)) {
    let inner = rect.shrink2(vec2(28.0, 18.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner).id_salt(id), |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(inner.width() - 12.0);
            add(ui);
        });
    });
}

impl OsApp {
    // ---------------- Ajustes ----------------
    /// El Wi-Fi que maneja Óxido OS: encenderlo, ver las redes, conectarse y olvidarlas.
    fn tarjeta_wifi(&mut self, ui: &mut Ui, pal: Palette) {
        use crate::wifi::{Encendido, Enlace, Pedido, Seguridad};
        setting_row(ui, pal, "Wi-Fi", "Redes con clave (WPA2) y abiertas", &mut self.settings.wifi_directo);
        if !self.settings.wifi_directo {
            self.wifi.pidiendo_clave = None;
            return;
        }
        let chico = |t: &str| RichText::new(t).size(13.0).color(pal.sub);
        if self.settings.airplane {
            card(ui, pal, |ui| ui.label(chico("Apagado mientras esté el modo avión.")));
            return;
        }
        let v = self.wifi.vista.clone();
        // La hora por la red: el interruptor, y debajo lo último que pasó.
        let de_la_hora = if self.settings.hora_por_red {
            format!("Con el Wi-Fi conectado se le pregunta la hora a un servidor público ({}). {}", crate::wifi::hora::SERVIDOR, crate::wifi::hora::en_palabras(&v.hora, &v.hora_falla, v.conexion.is_some()))
        } else {
            "El reloj queda como esté: el sistema no le pregunta la hora a nadie.".to_string()
        };
        setting_row(ui, pal, "Poner la hora por la red", &de_la_hora, &mut self.settings.hora_por_red);
        let rojizo = Color32::from_rgb(214, 96, 70);
        let ahora = ui.ctx().input(|i| i.time);
        let mut pedidos = Vec::new();
        let mut escribiendo = self.wifi.pidiendo_clave.take();
        let mut ver = self.wifi.ver_clave;
        let mut enfocar = std::mem::take(&mut self.wifi.enfocar_clave);
        card(ui, pal, |ui| {
            match &v.encendido {
                Encendido::Falla(e) => {
                    ui.label(RichText::new("El Wi-Fi no partió").size(15.0).color(rojizo));
                    ui.label(chico(&format!("Motivo: {}.", e.trim_end_matches('.'))));
                    ui.add_space(4.0);
                    if ui.add(egui::Button::new(RichText::new("Intentar de nuevo").size(15.0).color(pal.text)).fill(pal.panel2)).clicked() {
                        pedidos.push(Pedido::Encender);
                    }
                    return;
                }
                Encendido::Listo => {}
                _ => {
                    ui.label(RichText::new("Encendiendo…").size(15.0).color(pal.sub));
                    return;
                }
            }
            if let Some(c) = &v.conexion {
                let mut detalle = format!("Dirección {} · {}", c.ip, c.banda());
                if let Some(s) = c.senal {
                    detalle += &format!(" · {s} dBm");
                }
                if let Some(mb) = c.velocidad {
                    detalle += &format!(" · {mb:.0} Mb/s");
                }
                ui.label(chico(&detalle));
                ui.add_space(4.0);
            }
            let boton = |ui: &mut Ui, letrero: &str| ui.add(egui::Button::new(RichText::new(letrero).size(15.0).color(pal.text)).fill(pal.panel2)).clicked();
            for r in &v.redes {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 250.0).max(160.0));
                        ui.add(egui::Label::new(RichText::new(&r.nombre).size(16.0).color(pal.text)).truncate());
                        let senal = ["muy débil", "débil", "regular", "buena", "excelente"][r.barras.min(4) as usize];
                        let (estado, color) = match (r.enlace, r.guardada) {
                            (Enlace::Conectada, _) => ("conectada".to_string(), pal.accent),
                            (Enlace::Conectando(etapa), _) => (etapa.texto().to_lowercase(), pal.sub),
                            (Enlace::Suelta, true) => ("guardada".to_string(), pal.sub),
                            (Enlace::Suelta, false) if r.seguridad == Seguridad::Abierta => ("sin clave: lo que viaja no va cifrado".to_string(), pal.sub),
                            (Enlace::Suelta, false) => (String::new(), pal.sub),
                        };
                        let mut linea = format!("{} · señal {senal}", r.seguridad.nombre());
                        if !estado.is_empty() {
                            linea += &format!(" · {estado}");
                        }
                        ui.label(RichText::new(linea).size(13.0).color(color));
                        if let Some(aviso) = &r.aviso {
                            ui.label(RichText::new(format!("No se conectó: {}.", aviso.trim_end_matches('.'))).size(13.0).color(rojizo));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if r.guardada && boton(ui, "Olvidar") {
                            pedidos.push(Pedido::Olvidar(r.nombre.clone()));
                        }
                        match r.enlace {
                            Enlace::Conectada => {
                                if boton(ui, "Desconectar") {
                                    pedidos.push(Pedido::Desconectar);
                                }
                            }
                            Enlace::Conectando(_) => {
                                if boton(ui, "Cancelar") {
                                    pedidos.push(Pedido::Desconectar);
                                }
                            }
                            Enlace::Suelta if !r.se_puede() => {
                                ui.label(chico(match r.seguridad {
                                    Seguridad::Wpa3 => "Solo WPA3: todavía no",
                                    Seguridad::Empresa => "De empresa: todavía no",
                                    _ => "Seguridad antigua: no",
                                }));
                            }
                            Enlace::Suelta => {
                                // Con una clave guardada que ya no sirve, se pide de nuevo.
                                let pedir_clave = r.seguridad == Seguridad::Wpa2 && (!r.guardada || r.aviso.is_some());
                                if boton(ui, if r.guardada && r.aviso.is_some() { "Cambiar clave" } else { "Conectar" }) {
                                    if pedir_clave {
                                        escribiendo = Some((r.nombre.clone(), String::new()));
                                        enfocar = true;
                                    } else {
                                        pedidos.push(Pedido::Conectar { nombre: r.nombre.clone(), clave: None });
                                    }
                                }
                            }
                        }
                    });
                });
                // El campo para la clave, debajo de la red elegida.
                if let Some((_, clave)) = escribiendo.as_mut().filter(|(n, _)| *n == r.nombre) {
                    let mut cerrar = false;
                    ui.horizontal(|ui| {
                        let campo = ui.add(egui::TextEdit::singleline(clave).password(!ver).hint_text("clave de la red").desired_width(260.0));
                        // Recién abierto, el cursor va al campo: así aparece el teclado sin tener que tocarlo.
                        if std::mem::take(&mut enfocar) {
                            campo.request_focus();
                        }
                        let intro = campo.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let sirve = crate::wifi::wpa::clave_valida(clave);
                        if (boton(ui, "Conectar") || intro) && sirve {
                            pedidos.push(Pedido::Conectar { nombre: r.nombre.clone(), clave: Some(clave.clone()) });
                            cerrar = true;
                        }
                        if boton(ui, if ver { "Ocultar" } else { "Ver" }) {
                            ver = !ver;
                        }
                        if boton(ui, "Cancelar") {
                            cerrar = true;
                        }
                    });
                    if !clave.is_empty() && !crate::wifi::wpa::clave_valida(clave) {
                        ui.label(chico("La clave tiene entre 8 y 63 letras, números o signos."));
                    }
                    if cerrar {
                        escribiendo = None;
                    }
                }
                ui.add_space(6.0);
            }
            if v.redes.is_empty() && !v.buscando {
                ui.label(chico("No se ve ninguna red."));
                ui.add_space(4.0);
            }
            if v.buscando {
                ui.label(chico("Buscando redes…"));
            } else if boton(ui, "Buscar redes") {
                pedidos.push(Pedido::Buscar);
            }
            ui.add_space(4.0);
            ui.label(chico(
                "De una red no se guarda la clave que escribes, sino una derivada que solo sirve para esa red. A una red abierta la tablet no vuelve a entrar sola. Las redes ocultas, las que solo aceptan WPA3 y las de empresa todavía no funcionan.",
            ));
        });
        // Mientras se miran las redes, la lista se refresca sola cada tanto (no mientras se escribe
        // una clave: la lista se reordenaría bajo los dedos).
        if v.encendido == Encendido::Listo && !v.buscando && pedidos.is_empty() && escribiendo.is_none() && ahora - self.wifi.ultima_busqueda > 15.0 {
            self.wifi.ultima_busqueda = ahora;
            pedidos.push(Pedido::Buscar);
        }
        // Si la red para la que se escribía ya no está en la lista, el campo se cierra.
        self.wifi.pidiendo_clave = escribiendo.filter(|(n, _)| v.redes.iter().any(|r| r.nombre == *n));
        self.wifi.ver_clave = ver;
        self.wifi.enfocar_clave = enfocar;
        pedidos.into_iter().for_each(|p| self.wifi.pedir(p));
    }

    /// El Bluetooth que maneja Óxido OS: encenderlo, buscar, conectar y olvidar.
    fn tarjeta_bluetooth(&mut self, ui: &mut Ui, pal: Palette) {
        use crate::bluetooth::{hci, Encendido, Enlace, Pedido};
        setting_row(ui, pal, "Bluetooth", "Para audífonos y parlantes", &mut self.settings.bluetooth);
        if !self.settings.bluetooth {
            return;
        }
        let v = self.bluetooth.vista.clone();
        let rojizo = Color32::from_rgb(214, 96, 70);
        let mut pedidos = Vec::new();
        card(ui, pal, |ui| {
            let chico = |t: &str| RichText::new(t).size(13.0).color(pal.sub);
            match &v.encendido {
                Encendido::Falla(e) => {
                    ui.label(RichText::new("El Bluetooth no partió").size(15.0).color(rojizo));
                    ui.label(chico(&format!("Motivo: {}.", e.trim_end_matches('.'))));
                    ui.add_space(4.0);
                    if ui.add(egui::Button::new(RichText::new("Intentar de nuevo").size(15.0).color(pal.text)).fill(pal.panel2)).clicked() {
                        pedidos.push(Pedido::Encender);
                    }
                    return;
                }
                Encendido::Listo => {}
                _ => {
                    ui.label(RichText::new("Encendiendo…").size(15.0).color(pal.sub));
                    return;
                }
            }
            for a in &v.aparatos {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 250.0).max(160.0));
                        ui.add(egui::Label::new(RichText::new(&a.nombre).size(16.0).color(pal.text)).truncate());
                        let (estado, color) = match (a.enlace, a.guardado) {
                            (Enlace::Sonido, _) => ("conectado: el sonido sale por aquí", pal.accent),
                            (Enlace::Conectado, _) => ("conectado", pal.accent),
                            (Enlace::Conectando, _) => ("conectando…", pal.sub),
                            (Enlace::Suelto, true) => ("emparejado", pal.sub),
                            (Enlace::Suelto, false) => ("cerca", pal.sub),
                        };
                        ui.label(RichText::new(format!("{} · {estado}", hci::tipo(a.clase))).size(13.0).color(color));
                        if let Some(aviso) = &a.aviso {
                            ui.label(RichText::new(format!("No se conectó: {aviso}.")).size(13.0).color(rojizo));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut boton = |ui: &mut Ui, letrero: &str, pedido: Pedido| {
                            let b = egui::Button::new(RichText::new(letrero).size(15.0).color(pal.text)).fill(pal.panel2);
                            if ui.add(b).clicked() {
                                pedidos.push(pedido);
                            }
                        };
                        if a.guardado {
                            boton(ui, "Olvidar", Pedido::Olvidar(a.direccion));
                        }
                        match a.enlace {
                            Enlace::Suelto => boton(ui, "Conectar", Pedido::Conectar(a.direccion)),
                            Enlace::Conectando => boton(ui, "Cancelar", Pedido::Desconectar(a.direccion)),
                            _ => boton(ui, "Desconectar", Pedido::Desconectar(a.direccion)),
                        }
                    });
                });
                ui.add_space(6.0);
            }
            if v.aparatos.is_empty() && !v.buscando {
                ui.label(chico("Pon los audífonos o el parlante en modo de emparejar y toca «Buscar aparatos»."));
                ui.add_space(4.0);
            }
            let (letrero, pedido) = if v.buscando { ("Buscando… (tocar para detener)", Pedido::DejarDeBuscar) } else { ("Buscar aparatos", Pedido::Buscar) };
            if ui.add(egui::Button::new(RichText::new(letrero).size(15.0).color(pal.text)).fill(pal.panel2)).clicked() {
                pedidos.push(pedido);
            }
            ui.add_space(4.0);
            ui.label(chico("La tablet no aparece cuando otros buscan, y solo les contesta a los aparatos emparejados. Los teclados y ratones todavía no funcionan."));
        });
        pedidos.into_iter().for_each(|p| self.bluetooth.pedir(p));
    }

    pub fn app_settings(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let items = ["Conexiones", "Pantalla", "Fondo de pantalla", "Batería", "Seguridad", "Acerca de la tablet"];
        let mut page = self.settings.page;
        let rest = sidebar(ui, content, pal, &items, &mut page, "set_side");
        self.settings.page = page;
        let ctx = ui.ctx().clone();
        padded(ui, rest, ("set_page", page), |ui| match page {
            0 if self.equipo.es_real() => {
                // En un equipo real se muestra lo que hay, no una lista de redes inventada.
                heading(ui, pal, "Conexiones");
                let wifi = self.equipo.lectura.wifi;
                let con_android = self.equipo.acciones().iter().any(|a| a.0 == "ajustes-android");
                let mut abrir = false;
                if self.wifi.disponible {
                    self.tarjeta_wifi(ui, pal);
                } else {
                card(ui, pal, |ui| {
                    ui.label(RichText::new("Wi-Fi").size(16.0).color(pal.text));
                    let estado = match wifi {
                        Some(true) => "Conectada a una red Wi-Fi",
                        Some(false) => "Sin conexión Wi-Fi",
                        None => "El equipo no informa si hay Wi-Fi",
                    };
                    ui.label(RichText::new(estado).size(15.0).color(if wifi == Some(true) { pal.accent } else { pal.sub }));
                    ui.add_space(4.0);
                    let nota = if con_android {
                        "Estado real de la tablet. Las redes, el Bluetooth y el modo avión se manejan en los Ajustes de Android."
                    } else {
                        "Estado real de la tablet. Sin Android, Óxido OS todavía no puede elegir redes."
                    };
                    ui.label(RichText::new(nota).size(13.0).color(pal.sub));
                    if con_android {
                        ui.add_space(6.0);
                        abrir = ui.button(RichText::new("Abrir Ajustes de Android").size(15.0)).clicked();
                    }
                });
                }
                if abrir {
                    self.equipo.accion("ajustes-android");
                }
                if self.bluetooth.disponible {
                    self.tarjeta_bluetooth(ui, pal);
                }
                if self.wifi.disponible || self.bluetooth.disponible {
                    setting_row(ui, pal, "Modo avión", "Apaga el Wi-Fi y el Bluetooth", &mut self.settings.airplane);
                }
                if self.archivos_usb.disponible {
                    use crate::plataforma::PermisoUsb;
                    card(ui, pal, |ui| {
                        ui.label(RichText::new("Archivos por USB").size(16.0).color(pal.text));
                        ui.label(
                            RichText::new("La tablet aparece en el administrador de archivos de un computador conectado por el cable, para copiarle y sacarle documentos, música, videos y fotos. El computador ve las carpetas Documentos, Música, Videos y Fotos, y nada más.")
                                .size(13.0)
                                .color(pal.sub),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            for (permiso, letrero) in [(PermisoUsb::Cerrado, "No compartir"), (PermisoUsb::Preguntar, "Preguntar cada vez"), (PermisoUsb::Siempre, "Compartir siempre")] {
                                let elegido = self.archivos_usb.permiso == permiso;
                                let texto = RichText::new(letrero).size(15.0).color(if elegido { Color32::WHITE } else { pal.text });
                                if ui.add(egui::Button::new(texto).fill(if elegido { pal.accent } else { pal.panel2 })).clicked() {
                                    self.archivos_usb.permiso = permiso;
                                }
                            }
                        });
                        let estado = match (self.archivos_usb.permiso, self.archivos_usb.conectado) {
                            _ if self.archivos_usb.falla => "No se pudieron ofrecer por el cable: el kernel de este equipo no lo aceptó. Quedó anotado en el registro.",
                            (_, true) => "Hay un computador viendo tus archivos ahora.",
                            (PermisoUsb::Cerrado, _) => "La tablet no ofrece sus archivos por el cable.",
                            (PermisoUsb::Preguntar, _) => "Cada computador que se conecte tendrá que ser aceptado aquí, con la tablet desbloqueada.",
                            (PermisoUsb::Siempre, _) => "Cualquier computador que se enchufe con la tablet desbloqueada ve tus archivos.",
                        };
                        ui.label(RichText::new(estado).size(13.0).color(if self.archivos_usb.conectado { pal.accent } else { pal.sub }));
                    });
                }
                if self.puerto.disponible {
                    use crate::plataforma::PermisoUsb;
                    card(ui, pal, |ui| {
                        ui.label(RichText::new("Puerto de diagnóstico (USB)").size(16.0).color(pal.text));
                        ui.label(
                            RichText::new("Deja que un computador conectado por el cable vea la pantalla, maneje la tablet y lea sus datos con la herramienta adb. Es una puerta: mejor cerrada cuando no se usa.")
                                .size(13.0)
                                .color(pal.sub),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            for (permiso, letrero) in [(PermisoUsb::Cerrado, "Cerrado"), (PermisoUsb::Preguntar, "Preguntar cada vez"), (PermisoUsb::Siempre, "Siempre abierto")] {
                                let elegido = self.puerto.permiso == permiso;
                                let texto = RichText::new(letrero).size(15.0).color(if elegido { Color32::WHITE } else { pal.text });
                                if ui.add(egui::Button::new(texto).fill(if elegido { pal.accent } else { pal.panel2 })).clicked() {
                                    self.puerto.permiso = permiso;
                                }
                            }
                        });
                        let estado = match (self.puerto.permiso, self.puerto.conectado) {
                            (_, true) => "Hay un computador conectado ahora.",
                            (PermisoUsb::Cerrado, _) => "La tablet no se anuncia por el cable.",
                            (PermisoUsb::Preguntar, _) => "Cada computador que se conecte tendrá que ser aceptado aquí, en la pantalla.",
                            (PermisoUsb::Siempre, _) => "Cualquier computador que se enchufe puede manejar la tablet. Para desarrollar.",
                        };
                        ui.label(RichText::new(estado).size(13.0).color(if self.puerto.conectado { pal.accent } else { pal.sub }));
                    });
                    card(ui, pal, |ui| {
                        ui.label(RichText::new("Segunda pantalla").size(16.0).color(pal.text));
                        ui.label(
                            RichText::new("Con el puerto de diagnóstico abierto, la tablet puede ser otro monitor de un computador con Linux. Se empieza con la app «Segunda pantalla», que dice qué tiene que estar corriendo en el computador. Los toques mueven su puntero; para volver aquí, se toca con tres dedos.")
                                .size(13.0)
                                .color(pal.sub),
                        );
                    });
                }
            }
            0 => {
                heading(ui, pal, "Conexiones");
                let s = &mut self.settings;
                setting_row(ui, pal, "Wi-Fi", if s.wifi { "Activado" } else { "Desactivado" }, &mut s.wifi);
                if s.wifi && !s.airplane {
                    card(ui, pal, |ui| {
                        ui.label(RichText::new("Redes disponibles").size(13.0).color(pal.sub));
                        for (name, bars) in [("Casa", 3), ("Casa_5G", 3), ("Vecino-2.4", 2), ("Cafetería libre", 1)] {
                            let connected = s.wifi_ssid.as_deref() == Some(name);
                            ui.horizontal(|ui| {
                                let txt = format!("{name}   · señal {}", ["", "baja", "media", "alta"][bars]);
                                let rt = RichText::new(txt).size(15.0).color(if connected { pal.accent } else { pal.text });
                                if ui.add(egui::Button::new(rt).frame(false)).clicked() {
                                    s.wifi_ssid = Some(name.to_string());
                                }
                                if connected {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(RichText::new("Conectado").size(13.0).color(pal.accent));
                                    });
                                }
                            });
                        }
                    });
                }
                setting_row(ui, pal, "Bluetooth", "Para teclados, ratones y auriculares", &mut s.bluetooth);
                setting_row(ui, pal, "Modo avión", "Apaga todas las conexiones", &mut s.airplane);
            }
            1 => {
                heading(ui, pal, "Pantalla");
                card(ui, pal, |ui| {
                    let l = ui.label(RichText::new("Brillo").size(16.0).color(pal.text));
                    ui.spacing_mut().slider_width = ui.available_width() - 70.0;
                    ui.add(egui::Slider::new(&mut self.settings.brightness, 0.15..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0))).labelled_by(l.id);
                });
                setting_row(ui, pal, "Modo oscuro", "Colores oscuros, cansan menos la vista", &mut self.settings.dark);
                setting_row(ui, pal, "Rotación automática", "Gira la pantalla con la tablet", &mut self.settings.autorotate);
                setting_row(ui, pal, "Teclado en pantalla", "Aparece al tocar un campo de texto", &mut self.kb.enabled);
                if self.doble_toque_disponible {
                    setting_row(ui, pal, "Despertar con dos toques", "Con la pantalla apagada, dos toques seguidos la encienden", &mut self.settings.doble_toque);
                }
                if self.apaga_la_pantalla {
                    card(ui, pal, |ui| {
                        ui.label(RichText::new("Apagar la pantalla sola").size(16.0).color(pal.text));
                        ui.label(RichText::new("Tras este rato sin tocarla. También la bloquea; la música sigue.").size(13.0).color(pal.sub));
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for minutos in crate::APAGAR_TRAS {
                                let letrero = if minutos == 0 { "Nunca".to_string() } else { format!("{minutos} min") };
                                let elegido = self.settings.apagar_tras == minutos;
                                let (fondo, tinta) = if elegido { (pal.accent, Color32::WHITE) } else { (pal.panel2, pal.text) };
                                if ui.add(egui::Button::new(RichText::new(letrero).size(15.0).color(tinta)).fill(fondo)).clicked() {
                                    self.settings.apagar_tras = minutos;
                                }
                            }
                        });
                    });
                }
                card(ui, pal, |ui| {
                    let l = ui.label(RichText::new("Tamaño de los iconos").size(16.0).color(pal.text));
                    ui.spacing_mut().slider_width = ui.available_width() - 70.0;
                    ui.add(egui::Slider::new(&mut self.settings.icon_size, 56.0..=96.0).show_value(false)).labelled_by(l.id);
                });
                card(ui, pal, |ui| {
                    ui.label(RichText::new("Resolución").size(16.0).color(pal.text));
                    ui.label(RichText::new(crate::perfil::actual().linea_resolucion()).size(13.0).color(pal.sub));
                });
            }
            2 => {
                heading(ui, pal, "Fondo de pantalla");
                ui.horizontal_wrapped(|ui| {
                    for (i, (name, a, b)) in WALLPAPERS.iter().enumerate() {
                        ui.vertical(|ui| {
                            let (r, resp) = ui.allocate_exact_size(vec2(160.0, 100.0), Sense::click());
                            gradient(ui.painter(), r, *a, *b);
                            if self.settings.wallpaper == i {
                                ui.painter().rect_stroke(r, 0.0, Stroke::new(4.0, pal.accent), StrokeKind::Inside);
                            } else if resp.hovered() {
                                ui.painter().rect_stroke(r, 0.0, Stroke::new(2.0, pal.sub), StrokeKind::Inside);
                            }
                            if resp.clicked() {
                                self.settings.wallpaper = i;
                            }
                            ui.label(RichText::new(*name).size(14.0).color(pal.text));
                        });
                    }
                });
            }
            3 => {
                heading(ui, pal, "Batería");
                let b = self.battery;
                card(ui, pal, |ui| {
                    ui.label(RichText::new(format!("{b:.0}%")).size(40.0).strong().color(pal.text));
                    let hours = b / 100.0 * if self.settings.saver { 18.0 } else { 12.0 } * (1.3 - self.settings.brightness * 0.4);
                    ui.label(RichText::new(format!("Quedan unas {:.0} h {:.0} min de uso", hours.floor(), hours.fract() * 60.0)).size(14.0).color(pal.sub));
                    ui.add(egui::ProgressBar::new(b / 100.0).desired_height(10.0));
                    ui.label(RichText::new("Capacidad: 6150 mAh").size(13.0).color(pal.sub));
                });
                setting_row(ui, pal, "Ahorro de energía", "Alarga la batería bajando el consumo", &mut self.settings.saver);
            }
            4 => {
                use crate::pin::{Paso, TecladoPin};
                heading(ui, pal, "Seguridad");
                let hay = self.bloqueo.hay_pin();
                card(ui, pal, |ui| {
                    ui.label(RichText::new("PIN de la pantalla de bloqueo").size(16.0).color(pal.text));
                    ui.label(
                        RichText::new(if hay { "La tablet pide el PIN para desbloquearse." } else { "Sin PIN: cualquiera la desbloquea deslizando." })
                            .size(15.0)
                            .color(if hay { pal.accent } else { pal.sub }),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let botones: &[(&str, Paso)] = if hay { &[("Cambiar el PIN", Paso::ActualParaCambiar), ("Quitar el PIN", Paso::ActualParaQuitar)] } else { &[("Poner un PIN", Paso::Nuevo)] };
                        for (letrero, paso) in botones {
                            if ui.add(egui::Button::new(RichText::new(*letrero).size(15.0).color(pal.text)).fill(pal.panel2)).clicked() {
                                self.teclado_pin = Some(TecladoPin::nuevo(paso.clone()));
                            }
                        }
                    });
                });
                card(ui, pal, |ui| {
                    ui.label(RichText::new("Qué protege").size(16.0).color(pal.text));
                    for t in [
                        "Bloqueada, nadie entra por la pantalla, y un computador que se conecte por USB no ve tus archivos ni tus datos.",
                        "Uno al que ya dejaste ver tus documentos los sigue viendo hasta que saques el cable.",
                        "No cifra la tablet: quien la arranque en su recuperación puede leer lo guardado y sacar el PIN.",
                        "Si lo olvidas se quita así mismo, desde la recuperación y con un computador. No se pierde nada.",
                    ] {
                        ui.label(RichText::new(t).size(13.0).color(pal.sub));
                    }
                });
            }
            _ => {
                heading(ui, pal, "Acerca de la tablet");
                card(ui, pal, |ui| {
                    egui::Grid::new("about").num_columns(2).spacing([40.0, 10.0]).show(ui, |ui| {
                        // Lo que no se puede medir sale del perfil del equipo (equipos/); lo vacío no se muestra.
                        let equipo = crate::perfil::actual();
                        let memoria = if equipo.memoria.nominal.is_empty() {
                            format!("{} MiB utilizables", self.mem_total())
                        } else {
                            format!("{} ({} MiB utilizables)", equipo.memoria.nominal, self.mem_total())
                        };
                        let sistema = format!("Óxido OS 0.2 ({})", self.equipo.origen());
                        let kernel = match self.equipo.origen() {
                            "simulador" => "simulado en el PC".to_string(),
                            "Android" => format!("{} (el de Android; Óxido OS corre como app)", crate::plataforma::version_del_kernel()),
                            _ => format!("{} (Óxido OS es el único programa en pantalla)", crate::plataforma::version_del_kernel()),
                        };
                        let bateria = if equipo.bateria_mah > 0 { format!("{} mAh", equipo.bateria_mah) } else { String::new() };
                        let rows = [
                            ("Modelo", equipo.linea_modelo()),
                            ("Nombre clave", equipo.nombre_clave.clone()),
                            ("Procesador", equipo.linea_procesador()),
                            ("Gráficos", equipo.graficos.clone()),
                            ("Memoria", memoria),
                            ("Pantalla", equipo.linea_pantalla()),
                            ("Batería", bateria),
                            ("Sistema", sistema),
                            ("Estado real", equipo.estado.clone()),
                            ("Kernel", kernel),
                            ("Escrito en", "Rust".to_string()),
                        ];
                        for (k, v) in rows.iter().filter(|(_, v)| !v.is_empty()) {
                            ui.label(RichText::new(*k).size(14.0).color(pal.sub));
                            ui.label(RichText::new(v).size(14.0).color(pal.text));
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(6.0);
                if ui.button(RichText::new("Reiniciar el sistema").size(15.0)).clicked() {
                    let now = ctx.input(|i| i.time);
                    self.reboot(now);
                }
            }
        });
    }

    // ---------------- Notas ----------------
    pub fn app_notes(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let w = 280.0;
        let side = Rect::from_min_size(content.min, vec2(w, content.height()));
        let p = ui.painter().clone();
        p.rect_filled(side, 0.0, pal.panel);
        p.line_segment([side.right_top(), side.right_bottom()], Stroke::new(1.0, pal.line));
        let mut new_note = false;
        ui.scope_builder(UiBuilder::new().max_rect(side.shrink(12.0)).id_salt("notes_side"), |ui| {
            if ui
                .add_sized([w - 24.0, 38.0], egui::Button::new(RichText::new("+  Nueva nota").size(15.0).color(Color32::WHITE)).fill(pal.accent))
                .clicked()
            {
                new_note = true;
            }
            ui.add_space(4.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (i, n) in self.notes.iter().enumerate() {
                    let sel = i == self.sel_note;
                    let resp = egui::Frame::new()
                        .fill(if sel { pal.accent.gamma_multiply(0.22) } else { pal.panel2 })
                        .corner_radius(12.0)
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(w - 48.0);
                            let t = if n.title.trim().is_empty() { "Sin título" } else { n.title.as_str() };
                            ui.label(RichText::new(t).size(15.0).strong().color(pal.text));
                            let first = n.body.lines().next().unwrap_or("");
                            ui.label(RichText::new(first).size(12.5).color(pal.sub));
                        })
                        .response
                        .interact(Sense::click());
                    if resp.clicked() {
                        self.sel_note = i;
                    }
                }
            });
        });
        if new_note {
            self.notes.insert(0, Note { title: String::new(), body: String::new() });
            self.sel_note = 0;
        }
        let rest = Rect::from_min_max(pos2(side.right(), content.top()), content.max).shrink2(vec2(28.0, 18.0));
        let mut delete = false;
        ui.scope_builder(UiBuilder::new().max_rect(rest).id_salt("notes_edit"), |ui| {
            if let Some(n) = self.notes.get_mut(self.sel_note) {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut n.title)
                            .hint_text("Título")
                            .font(FontId::proportional(24.0))
                            .frame(egui::Frame::NONE)
                            .desired_width(rest.width() - 120.0),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(RichText::new("Borrar").size(14.0)).clicked() {
                            delete = true;
                        }
                    });
                });
                ui.separator();
                ui.label(RichText::new(format!("{} palabras", n.body.split_whitespace().count())).size(12.0).color(pal.sub));
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut n.body)
                            .hint_text("Escribe aquí…")
                            .font(FontId::proportional(17.0))
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .desired_rows(20),
                    );
                });
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new("No hay notas. Crea una con «Nueva nota».").size(18.0).color(pal.sub));
                });
            }
        });
        if delete && self.sel_note < self.notes.len() {
            self.notes.remove(self.sel_note);
            self.sel_note = self.sel_note.saturating_sub(1);
        }
    }

    // ---------------- Terminal ----------------
    pub fn app_terminal(&mut self, ui: &mut Ui, content: Rect, _pal: Palette) {
        let bg = Color32::from_rgb(16, 17, 22);
        ui.painter().rect_filled(content, 0.0, bg);
        let green = Color32::from_rgb(130, 220, 150);
        let inner = content.shrink2(vec2(18.0, 12.0));
        let mut submit = false;
        let ctx = ui.ctx().clone();
        ui.scope_builder(UiBuilder::new().max_rect(inner).id_salt("term"), |ui| {
            let input_h = 30.0;
            egui::ScrollArea::vertical()
                .max_height(inner.height() - input_h - 8.0)
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for l in &self.term.lines {
                        ui.label(RichText::new(l).monospace().size(14.0).color(Color32::from_gray(225)));
                    }
                });
            ui.horizontal(|ui| {
                let prompt = ui.label(RichText::new(self.term.prompt()).monospace().size(14.0).color(green));
                let resp = ui
                    .add(
                        egui::TextEdit::singleline(&mut self.term.input)
                            .font(FontId::monospace(14.0))
                            .text_color(Color32::WHITE)
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(prompt.id);
                if self.term_focus {
                    resp.request_focus();
                    self.term_focus = false;
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
                if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                    if let Some(last) = self.term.history.last() {
                        self.term.input = last.clone();
                    }
                }
            });
        });
        if submit {
            self.run_terminal(&ctx);
            self.term_focus = true;
        }
    }

    // ---------------- Dibujo ----------------
    pub fn app_paint(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let bar = Rect::from_min_size(content.min, vec2(content.width(), 58.0));
        ui.painter().rect_filled(bar, 0.0, pal.panel);
        let palette = [
            Color32::from_rgb(25, 25, 30),
            Color32::from_rgb(230, 80, 60),
            Color32::from_rgb(255, 170, 40),
            Color32::from_rgb(250, 220, 60),
            Color32::from_rgb(70, 190, 100),
            Color32::from_rgb(60, 140, 240),
            Color32::from_rgb(150, 90, 230),
            Color32::from_rgb(240, 120, 180),
            Color32::WHITE,
        ];
        ui.scope_builder(UiBuilder::new().max_rect(bar.shrink2(vec2(18.0, 10.0))).id_salt("paint_bar"), |ui| {
            ui.horizontal_centered(|ui| {
                for c in palette {
                    let (r, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                    ui.painter().circle_filled(r.center(), 13.0, c);
                    ui.painter().circle_stroke(r.center(), 13.0, Stroke::new(1.0, pal.line));
                    if self.paint.color == c {
                        ui.painter().circle_stroke(r.center(), 16.0, Stroke::new(2.5, pal.accent));
                    }
                    if resp.clicked() {
                        self.paint.color = c;
                    }
                }
                ui.add_space(16.0);
                let l = ui.label(RichText::new("Grosor").color(pal.text));
                ui.add(egui::Slider::new(&mut self.paint.width, 1.0..=30.0).show_value(false)).labelled_by(l.id);
                ui.add_space(16.0);
                if ui.button("Deshacer").clicked() {
                    self.paint.strokes.pop();
                }
                if ui.button("Borrar todo").clicked() {
                    self.paint.strokes.clear();
                }
                ui.label(RichText::new(format!("{} trazos", self.paint.strokes.len())).color(pal.sub));
            });
        });
        let canvas = Rect::from_min_max(pos2(content.left(), bar.bottom()), content.max).shrink(16.0);
        let p = ui.painter().clone();
        p.rect_filled(canvas.translate(vec2(0.0, 3.0)), 10.0, Color32::from_black_alpha(40));
        p.rect_filled(canvas, 10.0, Color32::from_rgb(252, 252, 248));
        let resp = labeled(ui, canvas, Id::unique("canvas"), Sense::drag(), "Lienzo");
        if resp.drag_started() {
            self.paint.strokes.push(Stroke2 { points: Vec::new(), color: self.paint.color, width: self.paint.width });
        }
        if resp.dragged() {
            if let (Some(pos), Some(s)) = (resp.interact_pointer_pos(), self.paint.strokes.last_mut()) {
                if s.points.last().map_or(true, |l| l.distance(pos) > 1.0) {
                    s.points.push(pos);
                }
            }
        }
        let painter = p.with_clip_rect(canvas);
        if self.paint.strokes.is_empty() {
            painter.text(
                canvas.center(),
                Align2::CENTER_CENTER,
                "Dibuja aquí con el dedo o el ratón",
                FontId::proportional(20.0),
                Color32::from_gray(170),
            );
        }
        for s in &self.paint.strokes {
            if s.points.len() == 1 {
                painter.circle_filled(s.points[0], s.width / 2.0, s.color);
            } else {
                painter.add(Shape::line(s.points.clone(), Stroke::new(s.width, s.color)));
            }
        }
        if let Some(h) = resp.hover_pos() {
            painter.circle_stroke(h, self.paint.width / 2.0, Stroke::new(1.0, Color32::from_gray(120)));
        }
    }

    // ---------------- Calculadora ----------------
    pub fn app_calc(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let w = 400.0f32.min(content.width() - 40.0);
        let area = Rect::from_center_size(content.center(), vec2(w, (content.height() - 30.0).min(560.0)));
        let p = ui.painter().clone();
        p.rect_filled(area, 22.0, pal.panel);
        let disp = Rect::from_min_size(area.min, vec2(w, 120.0)).shrink(16.0);
        let c = &self.calc;
        if let (Some(acc), Some(op)) = (c.acc, c.op) {
            p.text(disp.right_top(), Align2::RIGHT_TOP, format!("{} {}", fmt_num(acc), op), FontId::proportional(18.0), pal.sub);
        }
        p.text(disp.right_bottom(), Align2::RIGHT_BOTTOM, &c.display, FontId::proportional(48.0), pal.text);
        let keys = [
            ["C", "±", "%", "÷"],
            ["7", "8", "9", "×"],
            ["4", "5", "6", "−"],
            ["1", "2", "3", "+"],
            ["0", ",", "DEL", "="],
        ];
        let grid = Rect::from_min_max(pos2(area.left() + 16.0, area.top() + 130.0), area.max - vec2(16.0, 16.0));
        let kw = (grid.width() - 3.0 * 10.0) / 4.0;
        let kh = (grid.height() - 4.0 * 10.0) / 5.0;
        let mut pressed = None;
        for (r, row) in keys.iter().enumerate() {
            for (ci, k) in row.iter().enumerate() {
                let kr = Rect::from_min_size(grid.min + vec2(ci as f32 * (kw + 10.0), r as f32 * (kh + 10.0)), vec2(kw, kh));
                let resp = labeled(ui, kr, Id::unique(("calc", r, ci)), Sense::click(), k.to_string());
                let is_op = ci == 3;
                let base = if is_op { pal.accent } else if r == 0 { pal.line } else { pal.panel2 };
                let col = if resp.is_pointer_button_down_on() {
                    lerp_color(base, Color32::BLACK, 0.2)
                } else if resp.hovered() {
                    lerp_color(base, Color32::WHITE, 0.12)
                } else {
                    base
                };
                p.rect_filled(kr, 16.0, col);
                p.text(kr.center(), Align2::CENTER_CENTER, *k, FontId::proportional(24.0), if is_op { Color32::WHITE } else { pal.text });
                if resp.clicked() {
                    pressed = Some(*k);
                }
            }
        }
        // Teclado físico.
        let typed: Vec<String> = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(t) => Some(t.clone()),
                    egui::Event::Key { key: egui::Key::Enter, pressed: true, .. } => Some("=".into()),
                    egui::Event::Key { key: egui::Key::Backspace, pressed: true, .. } => Some("DEL".into()),
                    egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } => Some("C".into()),
                    _ => None,
                })
                .collect()
        });
        if let Some(k) = pressed {
            self.calc_key(k);
        }
        for t in typed {
            let k = match t.as_str() {
                "*" | "x" => "×",
                "/" => "÷",
                "-" => "−",
                "." => ",",
                other => other,
            };
            self.calc_key(k);
        }
    }

    fn calc_key(&mut self, k: &str) {
        let c = &mut self.calc;
        let cur = || -> f64 { 0.0 };
        let _ = cur;
        let value = |s: &str| s.replace(',', ".").parse::<f64>().unwrap_or(0.0);
        match k {
            "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                if c.fresh || c.display == "0" {
                    c.display = k.to_string();
                } else if c.display.len() < 14 {
                    c.display.push_str(k);
                }
                c.fresh = false;
            }
            "," => {
                if c.fresh {
                    c.display = "0,".into();
                    c.fresh = false;
                } else if !c.display.contains(',') {
                    c.display.push(',');
                }
            }
            "C" => {
                c.display = "0".into();
                c.acc = None;
                c.op = None;
                c.fresh = true;
            }
            "DEL" => {
                if !c.fresh {
                    c.display.pop();
                    if c.display.is_empty() || c.display == "-" {
                        c.display = "0".into();
                    }
                }
            }
            "±" => {
                let v = -value(&c.display);
                c.display = fmt_num(v);
            }
            "%" => {
                let v = value(&c.display) / 100.0;
                c.display = fmt_num(v);
            }
            "+" | "−" | "×" | "÷" | "=" => {
                let v = value(&c.display);
                let result = match (c.acc, c.op) {
                    (Some(a), Some(op)) if !c.fresh || k == "=" => match op {
                        '+' => a + v,
                        '−' => a - v,
                        '×' => a * v,
                        '÷' => {
                            if v == 0.0 {
                                f64::NAN
                            } else {
                                a / v
                            }
                        }
                        _ => v,
                    },
                    (Some(a), Some(_)) => a,
                    _ => v,
                };
                c.display = if result.is_nan() { "Error".into() } else { fmt_num(result) };
                if k == "=" {
                    c.acc = None;
                    c.op = None;
                } else {
                    c.acc = if result.is_nan() { None } else { Some(result) };
                    c.op = k.chars().next();
                }
                c.fresh = true;
            }
            _ => {}
        }
    }

    // ---------------- Archivos ----------------
    pub fn app_files(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let bar = Rect::from_min_size(content.min, vec2(content.width(), 56.0));
        ui.painter().rect_filled(bar, 0.0, pal.panel);
        let mut go: Option<String> = None;
        let mut create: Option<bool> = None;
        ui.scope_builder(UiBuilder::new().max_rect(bar.shrink2(vec2(18.0, 10.0))).id_salt("files_bar"), |ui| {
            ui.horizontal_centered(|ui| {
                if ui.add_enabled(self.files.cwd != "/", egui::Button::new("Subir")).clicked() {
                    go = Some(Vfs::parent(&self.files.cwd));
                }
                // Migas de pan.
                let mut acc = String::new();
                if ui.add(egui::Button::new(RichText::new("Tablet").color(pal.accent)).frame(false)).clicked() {
                    go = Some("/".into());
                }
                for seg in self.files.cwd.split('/').filter(|s| !s.is_empty()) {
                    acc.push('/');
                    acc.push_str(seg);
                    ui.label(RichText::new("›").color(pal.sub));
                    if ui.add(egui::Button::new(RichText::new(seg).color(pal.text)).frame(false)).clicked() {
                        go = Some(acc.clone());
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("+ Archivo").clicked() {
                        create = Some(false);
                    }
                    if ui.button("+ Carpeta").clicked() {
                        create = Some(true);
                    }
                    ui.add(egui::TextEdit::singleline(&mut self.files.new_name).hint_text("nombre nuevo").desired_width(150.0));
                });
            });
        });
        let ctx = ui.ctx().clone();
        if let Some(is_dir) = create {
            let name = self.files.new_name.trim().replace('/', "_");
            let name = if name.is_empty() {
                if is_dir { "Carpeta nueva".to_string() } else { "nuevo.txt".to_string() }
            } else {
                name
            };
            let path = Vfs::resolve(&self.files.cwd, &name);
            let r = if is_dir { self.fs.mkdir(&path) } else if self.fs.exists(&path) { Err("ya existe".into()) } else { self.fs.write(&path, "") };
            match r {
                Ok(()) => self.notify(&ctx, format!("Creado: {name}")),
                Err(e) => self.notify(&ctx, format!("No se pudo crear: {e}")),
            }
            self.files.new_name.clear();
        }

        let body = Rect::from_min_max(pos2(content.left(), bar.bottom()), content.max);
        let (list_rect, edit_rect) = if self.files.open.is_some() {
            let split = body.left() + body.width() * 0.42;
            (
                Rect::from_min_max(body.min, pos2(split, body.bottom())),
                Some(Rect::from_min_max(pos2(split, body.top()), body.max)),
            )
        } else {
            (body, None)
        };
        let children = self.fs.children(&self.files.cwd);
        let mut open_file: Option<String> = None;
        ui.scope_builder(UiBuilder::new().max_rect(list_rect.shrink2(vec2(18.0, 12.0))).id_salt("files_list"), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if children.is_empty() {
                    ui.add_space(30.0);
                    ui.label(RichText::new("Esta carpeta está vacía").size(16.0).color(pal.sub));
                }
                for (path, is_dir) in &children {
                    let selected = self.files.open.as_deref() == Some(path.as_str());
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
                    let row_name = Vfs::name(path).to_string();
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, row_name.clone()));
                    if selected {
                        ui.painter().rect_filled(r, 10.0, pal.accent.gamma_multiply(0.22));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 10.0, pal.panel2);
                    }
                    let icon = Rect::from_center_size(r.left_center() + vec2(24.0, 0.0), vec2(28.0, 24.0));
                    if *is_dir {
                        ui.painter().rect_filled(icon, 4.0, Color32::from_rgb(90, 170, 255));
                        ui.painter().rect_filled(Rect::from_min_size(icon.min - vec2(0.0, 4.0), vec2(12.0, 6.0)), 2.0, Color32::from_rgb(90, 170, 255));
                    } else {
                        let f = Rect::from_center_size(icon.center(), vec2(20.0, 26.0));
                        ui.painter().rect_filled(f, 3.0, pal.sub);
                        for k in 0..3 {
                            let y = f.top() + 8.0 + k as f32 * 5.0;
                            ui.painter().line_segment([pos2(f.left() + 4.0, y), pos2(f.right() - 4.0, y)], Stroke::new(1.5, pal.panel));
                        }
                    }
                    ui.painter().text(r.left_center() + vec2(52.0, 0.0), Align2::LEFT_CENTER, Vfs::name(path), FontId::proportional(16.0), pal.text);
                    let info = if *is_dir {
                        format!("{} elementos", self.fs.children(path).len())
                    } else {
                        crate::tamano_legible(self.fs.size(path).unwrap_or(0))
                    };
                    ui.painter().text(r.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, info, FontId::proportional(13.0), pal.sub);
                    if resp.clicked() {
                        if *is_dir {
                            go = Some(path.clone());
                        } else {
                            open_file = Some(path.clone());
                        }
                    }
                }
            });
        });
        if let Some(f) = open_file {
            // Lo que no es texto (un PDF, una foto) no se abre en el editor: se dice qué es.
            let texto = self.fs.read(&f);
            self.files.no_es_texto = texto.is_none();
            self.files.buf = texto.unwrap_or_default();
            self.files.open = Some(f);
        }
        if let Some(g) = go {
            self.files.cwd = g;
            self.files.open = None;
        }
        if let (Some(er), Some(path)) = (edit_rect, self.files.open.clone()) {
            ui.painter().rect_filled(er, 0.0, pal.panel);
            ui.painter().line_segment([er.left_top(), er.left_bottom()], Stroke::new(1.0, pal.line));
            let mut action = 0;
            let mut con_app: Option<AppId> = None;
            ui.scope_builder(UiBuilder::new().max_rect(er.shrink2(vec2(20.0, 14.0))).id_salt("files_edit"), |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(Vfs::name(&path)).size(18.0).strong().color(pal.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Cerrar").clicked() {
                            action = 3;
                        }
                        if ui.button("Borrar").clicked() {
                            action = 2;
                        }
                        if !self.files.no_es_texto && ui.button("Guardar").clicked() {
                            action = 1;
                        }
                    });
                });
                ui.label(RichText::new(&path).size(12.0).color(pal.sub));
                if self.files.no_es_texto {
                    ui.add_space(14.0);
                    let tamano = crate::tamano_legible(self.fs.size(&path).unwrap_or(0));
                    ui.label(RichText::new(format!("{tamano} · no es un archivo de texto")).size(15.0).color(pal.text));
                    ui.add_space(6.0);
                    con_app = crate::app_que_abre(&path).filter(|a| self.is_installed(*a));
                    if let Some(app) = con_app {
                        if ui.button(RichText::new(format!("Abrir en {}", app.name())).size(15.0)).clicked() {
                            action = 4;
                        }
                    } else {
                        ui.label(RichText::new("Óxido OS todavía no tiene una app para abrir este tipo de archivo. Está guardado en la tablet y se puede copiar a un computador por USB.").size(13.0).color(pal.sub));
                    }
                    return;
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.files.buf)
                            .font(FontId::monospace(14.0))
                            .desired_width(f32::INFINITY)
                            .desired_rows(18),
                    );
                });
            });
            match action {
                1 => {
                    let buf = self.files.buf.clone();
                    match self.fs.write(&path, &buf) {
                        Ok(()) => self.notify(&ctx, "Archivo guardado"),
                        Err(e) => self.notify(&ctx, e),
                    }
                }
                2 => {
                    match self.fs.remove(&path) {
                        Ok(()) => self.notify(&ctx, "Archivo borrado"),
                        Err(e) => self.notify(&ctx, e),
                    }
                    self.files.open = None;
                }
                3 => self.files.open = None,
                4 => {
                    if let Some(app) = con_app {
                        self.abrir_desde_archivos(&ctx, &path, app);
                    }
                }
                _ => {}
            }
        }
    }

    /// Abre un archivo elegido en Archivos con la app que lo entiende.
    fn abrir_desde_archivos(&mut self, ctx: &egui::Context, ruta: &str, app: AppId) {
        let Some(en_disco) = self.fs.en_disco(ruta) else {
            self.notify(ctx, "No se pudo abrir el documento");
            return;
        };
        let abierto: Result<(), String> = match app {
            #[cfg(feature = "pdfcraft")]
            AppId::Pdf => self.pdf.open(&en_disco, None),
            #[cfg(feature = "gridcraft")]
            AppId::Grid => self.grid_abrir(&en_disco),
            #[cfg(feature = "wordcraft")]
            AppId::Word => self.word_abrir(&en_disco),
            #[cfg(feature = "deckcraft")]
            AppId::Deck => self.deck_abrir(&en_disco),
            AppId::Video => {
                let ahora = ctx.input(|i| i.time);
                self.video_abrir(&en_disco, ahora)
            }
            AppId::Photos => self.fotos.abrir_ruta(&en_disco),
            _ => Err(format!("No se pudo abrir {}", en_disco.display())),
        };
        match abierto {
            Ok(()) => self.open_app(app),
            Err(e) => self.notify(ctx, e),
        }
    }

    // ---------------- Monitor ----------------
    pub fn app_monitor(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let now = ui.input(|i| i.time);
        // Datos reales una vez por segundo, si el equipo deja medirlos.
        if now - self.monitor.real_sample > 1.0 {
            self.monitor.real_sample = now;
            self.monitor.real = self.equipo.actividad();
            if let Some(a) = &self.monitor.real {
                if !a.nucleos.is_empty() {
                    let avg = a.nucleos.iter().sum::<f32>() / a.nucleos.len() as f32;
                    self.monitor.hist.push(avg);
                    if self.monitor.hist.len() > 120 {
                        self.monitor.hist.remove(0);
                    }
                }
            }
        }
        if self.monitor.real.is_none() && now - self.monitor.last_sample > 0.25 {
            self.monitor.last_sample = now;
            let load = 0.08 + self.open.len() as f32 * 0.05;
            let mut cores = [0.0f32; 8];
            for (i, c) in cores.iter_mut().enumerate() {
                let big = i < 2;
                let target = load * if big { 1.6 } else { 0.8 } + self.rand() * 0.25;
                *c = (self.monitor.cores[i] * 0.6 + target.min(1.0) * 0.4).clamp(0.02, 1.0);
            }
            self.monitor.cores = cores;
            let avg = cores.iter().sum::<f32>() / 8.0;
            self.monitor.hist.push(avg);
            if self.monitor.hist.len() > 120 {
                self.monitor.hist.remove(0);
            }
        }
        let open = self.open.clone();
        let mem = self.mem_used();
        let uptime = now - self.boot_time;
        let real = self.monitor.real.clone();
        let cores: Vec<f32> = match &real {
            Some(a) if !a.nucleos.is_empty() => a.nucleos.clone(),
            _ => self.monitor.cores.to_vec(),
        };
        // Sin medición real: en el PC es un simulador; en la tablet con Android, una estimación.
        let origen = match (&real, self.equipo.origen()) {
            (Some(_), _) => "medido por el kernel",
            (None, "simulador") => "simulado",
            (None, _) => "estimado: Android no deja que una app lo mida",
        };
        let hist = self.monitor.hist.clone();
        let wifi_on = self.settings.wifi && !self.settings.airplane;
        let mut kill = None;
        padded(ui, content, "monitor", |ui| {
            ui.columns(2, |cols| {
                card(&mut cols[0], pal, |ui| {
                    let equipo = crate::perfil::actual();
                    let titulo = if equipo.procesador.nombre == "Procesador" { "Procesador".to_string() } else { format!("Procesador · {}", equipo.procesador.nombre) };
                    ui.label(RichText::new(titulo).size(16.0).strong().color(pal.text));
                    ui.label(RichText::new(format!("Uso por núcleo ({origen})")).size(12.5).color(pal.sub));
                    for (i, c) in cores.iter().enumerate() {
                        ui.horizontal(|ui| {
                            // El tipo de cada núcleo lo dice el perfil (en la SM-T510 los dos rápidos, A73, son CPU6 y CPU7),
                            // siempre que el equipo tenga los núcleos que el perfil describe.
                            let kind = if cores.len() == equipo.total_nucleos() as usize { equipo.nucleo_corto(i) } else { "" };
                            ui.label(RichText::new(format!("CPU{i} {kind:<3}")).monospace().size(12.5).color(pal.sub));
                            ui.add(egui::ProgressBar::new(*c).desired_height(12.0).text(format!("{:.0}%", c * 100.0)));
                        });
                    }
                });
                card(&mut cols[1], pal, |ui| {
                    ui.label(RichText::new("Uso total de CPU").size(16.0).strong().color(pal.text));
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(r, 8.0, pal.panel2);
                    for k in 1..4 {
                        let y = r.top() + r.height() * k as f32 / 4.0;
                        p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(1.0, pal.line));
                    }
                    let n = hist.len().max(2);
                    let pts: Vec<Pos2> = hist
                        .iter()
                        .enumerate()
                        .map(|(i, v)| pos2(r.left() + r.width() * i as f32 / (n - 1) as f32, r.bottom() - v * r.height()))
                        .collect();
                    p.add(Shape::line(pts, Stroke::new(2.0, pal.accent)));
                    ui.add_space(6.0);
                    ui.label(RichText::new("Memoria").size(16.0).strong().color(pal.text));
                    let total = self.mem_total();
                    ui.add(egui::ProgressBar::new(mem as f32 / total as f32).desired_height(14.0).text(format!("{mem} MiB de {total} MiB")));
                    ui.label(RichText::new(format!("Encendido: {}", crate::shell::fmt_uptime(uptime))).size(13.0).color(pal.sub));
                });
            });
            ui.add_space(8.0);
            card(ui, pal, |ui| {
                ui.label(RichText::new("Procesos").size(16.0).strong().color(pal.text));
                if real.is_none() {
                    ui.label(RichText::new("Lista de ejemplo: solo las apps de Óxido OS abiertas son reales.").size(12.5).color(pal.sub));
                }
                egui::Grid::new("procs").num_columns(5).striped(true).spacing([30.0, 8.0]).show(ui, |ui| {
                    for h in ["PID", "Nombre", "Tipo", "Memoria", ""] {
                        ui.label(RichText::new(h).size(13.0).color(pal.sub));
                    }
                    ui.end_row();
                    // Con medición real, la lista es la del kernel: los programas que más memoria usan.
                    if let Some(a) = &real {
                        for pr in &a.procesos {
                            ui.label(RichText::new(pr.pid.to_string()).monospace());
                            ui.label(&pr.nombre);
                            ui.label(RichText::new(if pr.pid == std::process::id() { "Óxido OS" } else { "programa" }).color(pal.sub));
                            ui.label(format!("{:.0} MiB", pr.mem_mib));
                            ui.label("");
                            ui.end_row();
                        }
                    }
                    let mut sys = vec![(1, "init", "sistema", 4), (2, "planificador", "kernel", 2), (14, "compositor", "sistema", 96), (21, "tactil", "driver", 3)];
                    if wifi_on {
                        sys.push((33, "wlan0", "driver", 6));
                    }
                    if real.is_some() {
                        sys.clear();
                    }
                    for (pid, name, kind, m) in sys {
                        ui.label(RichText::new(pid.to_string()).monospace());
                        ui.label(name);
                        ui.label(RichText::new(kind).color(pal.sub));
                        ui.label(format!("{m} MiB"));
                        ui.label("");
                        ui.end_row();
                    }
                    for (i, a) in open.iter().enumerate() {
                        ui.label(RichText::new((100 + i).to_string()).monospace());
                        ui.label(a.name());
                        ui.label(RichText::new("app").color(pal.sub));
                        ui.label(format!("{} MiB", if *a == AppId::Paint { 180 } else if *a == AppId::Monitor { 90 } else { 60 }));
                        if *a != AppId::Monitor && ui.small_button("Finalizar").clicked() {
                            kill = Some(*a);
                        } else if *a == AppId::Monitor {
                            ui.label("");
                        }
                        ui.end_row();
                    }
                });
            });
        });
        if let Some(a) = kill {
            self.close_app(a);
        }
    }

    // ---------------- Guía ----------------
    pub fn app_guide(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let w = 300.0;
        let side = Rect::from_min_size(content.min, vec2(w, content.height()));
        let p = ui.painter().clone();
        p.rect_filled(side, 0.0, pal.panel);
        p.line_segment([side.right_top(), side.right_bottom()], Stroke::new(1.0, pal.line));
        let done = self.guide_done.iter().filter(|d| **d).count();
        p.text(side.left_top() + vec2(20.0, 20.0), Align2::LEFT_TOP, format!("{done} de {} pasos", STEPS.len()), FontId::proportional(14.0), pal.sub);
        let pb = Rect::from_min_size(side.left_top() + vec2(20.0, 44.0), vec2(w - 40.0, 6.0));
        p.rect_filled(pb, 3.0, pal.line);
        p.rect_filled(Rect::from_min_size(pb.min, vec2(pb.width() * done as f32 / STEPS.len() as f32, 6.0)), 3.0, pal.accent);
        for (i, s) in STEPS.iter().enumerate() {
            let r = Rect::from_min_size(side.left_top() + vec2(12.0, 62.0 + i as f32 * 44.0), vec2(w - 24.0, 38.0));
            let resp = labeled(ui, r, Id::unique(("gstep", i)), Sense::click(), s.title);
            if self.guide_step == i {
                p.rect_filled(r, 10.0, pal.accent.gamma_multiply(0.22));
            } else if resp.hovered() {
                p.rect_filled(r, 10.0, pal.panel2);
            }
            let dot = r.left_center() + vec2(18.0, 0.0);
            if self.guide_done[i] {
                p.circle_filled(dot, 11.0, Color32::from_rgb(80, 190, 110));
                let w = Stroke::new(2.2, Color32::WHITE);
                p.line_segment([dot + vec2(-5.0, 0.0), dot + vec2(-1.5, 4.0)], w);
                p.line_segment([dot + vec2(-1.5, 4.0), dot + vec2(5.0, -4.0)], w);
            } else {
                p.circle_stroke(dot, 11.0, Stroke::new(1.5, pal.sub));
                p.text(dot, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(12.0), pal.sub);
            }
            p.text(r.left_center() + vec2(40.0, 0.0), Align2::LEFT_CENTER, s.title, FontId::proportional(14.5), pal.text);
            if resp.clicked() {
                self.guide_step = i;
            }
        }
        let rest = Rect::from_min_max(pos2(side.right(), content.top()), content.max);
        let step = self.guide_step.min(STEPS.len() - 1);
        let s = &STEPS[step];
        let mut nav: i32 = 0;
        let mut toggle = false;
        let is_done = self.guide_done[step];
        padded(ui, rest, ("guide", step), |ui| {
            ui.label(RichText::new(format!("PASO {}", step + 1)).size(13.0).strong().color(pal.accent));
            ui.label(RichText::new(s.title).size(28.0).strong().color(pal.text));
            ui.add_space(8.0);
            for para in s.body.split("\n\n") {
                ui.label(RichText::new(para).size(16.0).color(pal.text));
                ui.add_space(4.0);
            }
            if let Some(code) = s.code {
                egui::Frame::new()
                    .fill(Color32::from_rgb(16, 17, 22))
                    .corner_radius(10.0)
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(code).monospace().size(13.5).color(Color32::from_rgb(170, 230, 180)));
                    });
                ui.add_space(4.0);
            }
            if let Some(w) = s.warning {
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(255, 170, 40, 40))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(230, 150, 40)))
                    .corner_radius(10.0)
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(format!("Atención: {w}")).size(15.0).color(pal.text));
                    });
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(step > 0, egui::Button::new(RichText::new("‹ Anterior").size(15.0))).clicked() {
                    nav = -1;
                }
                let label = if is_done { "Hecho" } else { "Marcar como hecho" };
                let fill = if is_done { Color32::from_rgb(80, 190, 110) } else { pal.accent };
                if ui.add(egui::Button::new(RichText::new(label).size(15.0).color(Color32::WHITE)).fill(fill)).clicked() {
                    toggle = true;
                }
                if ui.add_enabled(step + 1 < STEPS.len(), egui::Button::new(RichText::new("Siguiente ›").size(15.0))).clicked() {
                    nav = 1;
                }
            });
            ui.add_space(10.0);
            ui.label(
                RichText::new("Esta guía es orientativa: revisa cada paso con fuentes actuales antes de tocar tu tablet.")
                    .size(12.5)
                    .italics()
                    .color(pal.sub),
            );
        });
        if toggle {
            self.guide_done[step] = !self.guide_done[step];
            if self.guide_done[step] && step + 1 < STEPS.len() {
                self.guide_step = step + 1;
            }
        }
        if nav != 0 {
            self.guide_step = (step as i32 + nav).clamp(0, STEPS.len() as i32 - 1) as usize;
        }
        let _ = CornerRadius::ZERO;
    }
}

fn fmt_num(v: f64) -> String {
    if v.is_nan() || v.is_infinite() {
        return "Error".into();
    }
    let s = if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{:.8}", v);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    s.replace('.', ",")
}
