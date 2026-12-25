//! Documentos PDF de ejemplo que trae Óxido OS, escritos a mano (sin bibliotecas):
//! así PDFCraft tiene algo que abrir la primera vez, sin usar archivos de nadie.

/// Un elemento de una página de ejemplo.
enum Item {
    /// Texto: x, y (puntos desde abajo a la izquierda), tamaño, negrita, color.
    Text(f32, f32, f32, bool, [f32; 3], &'static str),
    /// Rectángulo relleno: x, y, ancho, alto, color.
    Rect(f32, f32, f32, f32, [f32; 3]),
}

fn latin1(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for ch in s.chars() {
        let c = match ch {
            '·' => 0xB7,
            '—' => 0x97,
            '–' => 0x96,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            c if (c as u32) < 256 => c as u32 as u8,
            _ => b'?',
        };
        if matches!(c, b'(' | b')' | b'\\') {
            out.push(b'\\');
        }
        out.push(c);
    }
    out
}

fn page_stream(items: &[Item]) -> Vec<u8> {
    let mut s = Vec::new();
    for it in items {
        match it {
            Item::Rect(x, y, w, h, c) => {
                s.extend_from_slice(format!("{} {} {} rg {x} {y} {w} {h} re f\n", c[0], c[1], c[2]).as_bytes());
            }
            Item::Text(x, y, size, bold, c, t) => {
                let f = if *bold { "F2" } else { "F1" };
                s.extend_from_slice(format!("BT {} {} {} rg /{f} {size} Tf {x} {y} Td (", c[0], c[1], c[2]).as_bytes());
                s.extend(latin1(t));
                s.extend_from_slice(b") Tj ET\n");
            }
        }
    }
    s
}

/// Arma un PDF completo con título, autor, marcadores (uno por página) y las páginas dadas.
fn build_pdf(title: &str, author: &str, pages: &[(&str, Vec<Item>)], size: (f32, f32)) -> Vec<u8> {
    // Objetos: 1 catálogo, 2 árbol de páginas, 3-4 fuentes, 5 info, 6 marcadores,
    // luego por página: página, contenido y marcador.
    let n = pages.len();
    let first = 7;
    let mut objs: Vec<Vec<u8>> = Vec::new();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", first + i * 3)).collect();
    objs.push(b"<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R /PageMode /UseOutlines >>".to_vec());
    objs.push(format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).into_bytes());
    objs.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    objs.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
    let mut info = b"<< /Title (".to_vec();
    info.extend(latin1(title));
    info.extend_from_slice(b") /Author (");
    info.extend(latin1(author));
    info.extend_from_slice(b") /Creator (Oxido OS) /Producer (Oxido OS samples) >>");
    objs.push(info);
    objs.push(
        format!("<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {n} >>", first + 2, first + (n - 1) * 3 + 2).into_bytes(),
    );
    for (i, (mark, items)) in pages.iter().enumerate() {
        let me = first + i * 3;
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
                size.0,
                size.1,
                me + 1
            )
            .into_bytes(),
        );
        let stream = page_stream(items);
        let mut o = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
        o.extend(stream);
        o.extend_from_slice(b"\nendstream");
        objs.push(o);
        let mut m = b"<< /Title (".to_vec();
        m.extend(latin1(mark));
        m.extend_from_slice(format!(") /Parent 6 0 R /Dest [{me} 0 R /Fit]").as_bytes());
        if i > 0 {
            m.extend_from_slice(format!(" /Prev {} 0 R", me - 3 + 2).as_bytes());
        }
        if i + 1 < n {
            m.extend_from_slice(format!(" /Next {} 0 R", me + 3 + 2).as_bytes());
        }
        m.extend_from_slice(b" >>");
        objs.push(m);
    }
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

const INK: [f32; 3] = [0.12, 0.12, 0.16];
const GREY: [f32; 3] = [0.40, 0.42, 0.48];
const RUST: [f32; 3] = [0.88, 0.36, 0.17];
const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

fn header(items: &mut Vec<Item>, title: &'static str, sub: &'static str, color: [f32; 3]) {
    items.push(Item::Rect(0.0, 712.0, 595.0, 130.0, color));
    items.push(Item::Text(50.0, 780.0, 30.0, true, WHITE, title));
    items.push(Item::Text(50.0, 750.0, 14.0, false, WHITE, sub));
}

fn lines(items: &mut Vec<Item>, top: f32, rows: &[&'static str]) {
    for (i, r) in rows.iter().enumerate() {
        let bold = r.starts_with('#');
        let t: &'static str = if bold { &r[1..] } else { r };
        items.push(Item::Text(50.0, top - i as f32 * 22.0, if bold { 15.0 } else { 12.5 }, bold, if bold { INK } else { GREY }, t));
    }
}

/// Guía de bienvenida de PDFCraft en Óxido OS (A4, 4 páginas).
pub fn welcome() -> Vec<u8> {
    let mut p1 = Vec::new();
    header(&mut p1, "Bienvenida a PDFCraft", "El taller de PDF, ahora como app de Óxido OS", RUST);
    lines(
        &mut p1,
        670.0,
        &[
            "#Qué puedes hacer",
            "• Leer documentos página a página, con zoom y miniaturas.",
            "• Buscar palabras dentro de todo el documento.",
            "• Girar, borrar, mover y duplicar páginas.",
            "• Añadir páginas en blanco y combinar varios PDF en uno.",
            "• Extraer las páginas elegidas a un documento nuevo.",
            "• Deshacer y rehacer cualquier cambio, y guardar.",
            "",
            "#Cómo moverte",
            "Toca las miniaturas de la izquierda para saltar de página.",
            "Usa los botones + y – para acercar o alejar.",
            "Desliza la página con el dedo para recorrerla.",
        ],
    );
    p1.push(Item::Rect(50.0, 90.0, 495.0, 70.0, [0.98, 0.93, 0.88]));
    p1.push(Item::Text(66.0, 130.0, 13.0, true, RUST, "Consejo"));
    p1.push(Item::Text(66.0, 108.0, 12.0, false, INK, "Abre «Buscar» y escribe cualquier palabra: la encuentra en todas las páginas."));
    let mut p2 = Vec::new();
    header(&mut p2, "Organizar páginas", "Las páginas son como cartas sobre la mesa", [0.20, 0.42, 0.78]);
    lines(
        &mut p2,
        670.0,
        &[
            "#Elegir páginas",
            "En el modo Organizar, toca una miniatura para elegirla.",
            "Toca más miniaturas para elegir varias a la vez.",
            "",
            "#Herramientas",
            "Girar: da un cuarto de vuelta a las páginas elegidas.",
            "Borrar: quita las páginas elegidas del documento.",
            "Mover: adelanta o atrasa las páginas elegidas.",
            "Duplicar: copia las páginas elegidas justo detrás.",
            "En blanco: añade una página vacía al final.",
            "Combinar: añade al final las páginas de otro PDF.",
            "Extraer: guarda las páginas elegidas en un PDF nuevo.",
        ],
    );
    for (i, c) in [[0.95, 0.55, 0.35], [0.35, 0.65, 0.95], [0.45, 0.80, 0.55], [0.85, 0.55, 0.90]].iter().enumerate() {
        p2.push(Item::Rect(60.0 + i as f32 * 122.0, 120.0, 100.0, 130.0, *c));
        p2.push(Item::Text(100.0 + i as f32 * 122.0, 175.0, 28.0, true, WHITE, ["1", "2", "3", "4"][i]));
    }
    let mut p3 = Vec::new();
    header(&mut p3, "PDFCraft en la tablet", "Pensado para el dedo y la pantalla de 10,1\"", [0.30, 0.62, 0.42]);
    lines(
        &mut p3,
        670.0,
        &[
            "#Hecho en Rust, como Óxido OS",
            "PDFCraft está escrito en Rust de principio a fin. Su motor abre,",
            "dibuja y guarda los documentos sin depender de programas externos,",
            "por eso puede funcionar dentro de Óxido OS en tu tablet.",
            "",
            "#Dónde están tus documentos",
            "PDFCraft guarda los PDF en la carpeta Documentos del sistema.",
            "Desde la biblioteca puedes traer PDF de tu computadora.",
            "",
            "#Pantalla",
            "1920 × 1200 píxeles · la página se ajusta al ancho disponible.",
        ],
    );
    let mut p4 = Vec::new();
    header(&mut p4, "Notas de la versión", "PDFCraft para Óxido OS", [0.45, 0.35, 0.75]);
    lines(
        &mut p4,
        670.0,
        &[
            "#Incluido",
            "Lector, búsqueda, marcadores, información del documento.",
            "Organizar páginas con deshacer y rehacer.",
            "",
            "#Más adelante",
            "Comentarios, formularios y firmas, que el motor ya sabe hacer,",
            "esperan una interfaz táctil cómoda en la tablet.",
        ],
    );
    build_pdf(
        "Bienvenida a PDFCraft",
        "Óxido OS",
        &[("Bienvenida", p1), ("Organizar páginas", p2), ("PDFCraft en la tablet", p3), ("Notas de la versión", p4)],
        (595.0, 842.0),
    )
}

/// Ficha técnica de la tablet (A4, 2 páginas).
pub fn tablet_sheet() -> Vec<u8> {
    let mut p1 = Vec::new();
    header(&mut p1, "Galaxy Tab A 10.1 (2019)", "Ficha técnica · SM-T510 (solo Wi-Fi)", [0.15, 0.17, 0.22]);
    let rows: [(&'static str, &'static str); 8] = [
        ("Procesador", "Exynos 7904 · 8 núcleos"),
        ("Gráficos", "Mali-G71 MP2"),
        ("Memoria", "2 o 3 GB"),
        ("Pantalla", "10,1\" · 1920 × 1200"),
        ("Batería", "6150 mAh"),
        ("Nombre clave", "gta3xlwifi"),
        ("Sistema actual", "LineageOS"),
        ("Sistema nuevo", "Óxido OS"),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        let y = 660.0 - i as f32 * 40.0;
        if i % 2 == 0 {
            p1.push(Item::Rect(50.0, y - 12.0, 495.0, 36.0, [0.95, 0.95, 0.97]));
        }
        p1.push(Item::Text(64.0, y, 13.0, true, INK, k));
        p1.push(Item::Text(240.0, y, 13.0, false, GREY, v));
    }
    let mut p2 = Vec::new();
    header(&mut p2, "Antes de flashear", "Copia de seguridad de la tablet", RUST);
    lines(
        &mut p2,
        670.0,
        &[
            "#Lista corta",
            "1. Carga la batería por encima del 60 %.",
            "2. Guarda una copia del arranque de LineageOS.",
            "3. Ten a mano el cable USB-C de datos.",
            "4. Sigue la Guía tablet de Óxido OS paso a paso.",
        ],
    );
    build_pdf("Ficha técnica SM-T510", "Óxido OS", &[("Ficha técnica", p1), ("Antes de flashear", p2)], (595.0, 842.0))
}
