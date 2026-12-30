//! Canciones de ejemplo de Óxido OS, compuestas y sintetizadas aquí mismo (nota a nota),
//! para que la app Música tenga algo que tocar sin usar música de nadie.

const RATE: u32 = 22_050;

/// Frecuencia de una nota MIDI.
fn freq(n: i32) -> f32 {
    440.0 * 2f32.powf((n - 69) as f32 / 12.0)
}

#[derive(Clone, Copy)]
enum Voice {
    /// Seno con un poco de segundo armónico: suave.
    Soft,
    /// Cuerda pulsada: ataque rápido y caída larga.
    Pluck,
    /// Bajo redondo.
    Bass,
}

struct Song {
    bpm: f32,
    beats: f32,
    /// (inicio en tiempos, duración en tiempos, nota MIDI, volumen, voz)
    notes: Vec<(f32, f32, i32, f32, Voice)>,
    /// Golpes de percusión suaves (inicio en tiempos, volumen).
    hits: Vec<(f32, f32)>,
}

fn render(song: &Song) -> Vec<i16> {
    let spb = 60.0 / song.bpm;
    let total = ((song.beats * spb + 1.5) * RATE as f32) as usize;
    let mut buf = vec![0f32; total];
    for &(start, len, note, vol, voice) in &song.notes {
        let f = freq(note);
        let s0 = (start * spb * RATE as f32) as usize;
        let dur = len * spb;
        let tail = match voice {
            Voice::Pluck => 1.2,
            Voice::Soft => 0.35,
            Voice::Bass => 0.15,
        };
        let n = ((dur + tail) * RATE as f32) as usize;
        for i in 0..n {
            let idx = s0 + i;
            if idx >= total {
                break;
            }
            let t = i as f32 / RATE as f32;
            let ph = std::f32::consts::TAU * f * t;
            let (wave, env) = match voice {
                Voice::Soft => {
                    let a = (t / 0.04).min(1.0);
                    let r = if t > dur { (1.0 - (t - dur) / tail).max(0.0) } else { 1.0 };
                    (ph.sin() + 0.25 * (2.0 * ph).sin(), a * r * 0.9)
                }
                Voice::Pluck => {
                    let a = (t / 0.004).min(1.0);
                    ((ph.sin() + 0.4 * (2.0 * ph).sin() + 0.15 * (3.0 * ph).sin()) * 0.8, a * (-t * 3.2).exp())
                }
                Voice::Bass => {
                    let a = (t / 0.01).min(1.0);
                    let r = if t > dur { (1.0 - (t - dur) / tail).max(0.0) } else { 1.0 };
                    (ph.sin() + 0.3 * (ph * 0.5).sin(), a * r)
                }
            };
            buf[idx] += wave * env * vol;
        }
    }
    // Percusión: ruido corto filtrado (como un shaker).
    let mut seed = 0x1234_5678u32;
    for &(start, vol) in &song.hits {
        let s0 = (start * spb * RATE as f32) as usize;
        let mut lp = 0.0f32;
        for i in 0..(RATE as usize / 12) {
            let idx = s0 + i;
            if idx >= total {
                break;
            }
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let noise = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
            lp += (noise - lp) * 0.35;
            let t = i as f32 / RATE as f32;
            buf[idx] += (noise - lp) * (-t * 40.0).exp() * vol;
        }
    }
    let peak = buf.iter().fold(0.0f32, |a, b| a.max(b.abs())).max(1e-6);
    let gain = 0.8 / peak;
    let fade = RATE as usize;
    buf.iter()
        .enumerate()
        .map(|(i, s)| {
            let f = if i + fade > total { (total - i) as f32 / fade as f32 } else { 1.0 };
            (s * gain * f * 32767.0) as i16
        })
        .collect()
}

/// WAV mono de 16 bits con etiquetas de título, artista y álbum (bloque LIST/INFO).
fn wav(samples: &[i16], title: &str, artist: &str, album: &str) -> Vec<u8> {
    let mut info = b"INFO".to_vec();
    for (id, text) in [(b"INAM", title), (b"IART", artist), (b"IPRD", album)] {
        let mut v = text.as_bytes().to_vec();
        v.push(0);
        if v.len() % 2 == 1 {
            v.push(0);
        }
        info.extend_from_slice(id);
        info.extend_from_slice(&(v.len() as u32).to_le_bytes());
        info.extend(v);
    }
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(data_len as usize + 200);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(4 + 24 + 8 + info.len() as u32 + 8 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"LIST");
    out.extend_from_slice(&(info.len() as u32).to_le_bytes());
    out.extend(info);
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// «Amanecer en Rust»: arpegios luminosos en Do mayor sobre un bajo lento.
fn amanecer() -> Song {
    let chords = [[48, 52, 55, 60], [45, 48, 52, 57], [41, 45, 48, 53], [43, 47, 50, 55]];
    let mut notes = Vec::new();
    for bar in 0..8 {
        let ch = chords[bar % 4];
        let b0 = bar as f32 * 4.0;
        notes.push((b0, 3.8, ch[0] - 12, 0.5, Voice::Bass));
        for k in 0..8 {
            let n = ch[[0, 1, 2, 3, 2, 1, 2, 3][k]] + 12;
            notes.push((b0 + k as f32 * 0.5, 0.45, n, 0.28, Voice::Pluck));
        }
    }
    let melody = [(0.0, 76, 2.0), (2.0, 74, 1.0), (3.0, 72, 1.0), (4.0, 69, 3.0), (8.0, 65, 2.0), (10.0, 67, 1.0), (11.0, 69, 1.0), (12.0, 67, 4.0)];
    for half in [16.0, 0.0] {
        for &(s, n, l) in &melody {
            notes.push((half + s, l, n, 0.32, Voice::Soft));
        }
    }
    Song { bpm: 96.0, beats: 32.0, notes, hits: (0..32).map(|b| (b as f32 + 0.5, 0.18)).collect() }
}

/// «Bucle del kernel»: un patrón que se repite y crece, en La menor.
fn bucle() -> Song {
    let mut notes = Vec::new();
    let bass = [45, 45, 52, 45, 48, 45, 52, 50];
    for bar in 0..10 {
        let b0 = bar as f32 * 4.0;
        for (k, n) in bass.iter().enumerate() {
            notes.push((b0 + k as f32 * 0.5, 0.4, *n - 12, 0.55, Voice::Bass));
        }
        if bar >= 2 {
            let riff = [69, 72, 76, 74, 72, 69, 71, 72];
            for (k, n) in riff.iter().enumerate() {
                if (k + bar) % 3 != 0 {
                    notes.push((b0 + k as f32 * 0.5, 0.3, *n, 0.22, Voice::Pluck));
                }
            }
        }
        if bar >= 4 {
            let pad = if bar % 2 == 0 { [57, 60, 64] } else { [55, 59, 62] };
            for n in pad {
                notes.push((b0, 3.9, n, 0.12, Voice::Soft));
            }
        }
    }
    let hits = (0..80).filter(|k| k % 2 == 1 || k % 8 == 0).map(|k| (k as f32 * 0.5, if k % 4 == 0 { 0.3 } else { 0.15 })).collect();
    Song { bpm: 112.0, beats: 40.0, notes, hits }
}

/// «Lluvia en la tablet»: gotas en escala pentatónica, tranquila.
fn lluvia() -> Song {
    let scale = [62, 64, 66, 69, 71, 74, 76, 78, 81];
    let mut notes = Vec::new();
    let mut seed = 0xBEEFu32;
    let mut t = 0.0;
    while t < 30.0 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let n = scale[(seed >> 16) as usize % scale.len()];
        notes.push((t, 0.6, n, 0.25, Voice::Pluck));
        t += [0.5, 0.75, 1.0, 0.5][(seed >> 8) as usize % 4];
    }
    for bar in 0..8 {
        let root = [50, 47, 43, 45][bar % 4];
        notes.push((bar as f32 * 4.0, 3.9, root, 0.35, Voice::Soft));
        notes.push((bar as f32 * 4.0, 3.9, root + 7, 0.2, Voice::Soft));
    }
    Song { bpm: 80.0, beats: 32.0, notes, hits: Vec::new() }
}

/// (nombre de archivo, contenido) de cada canción de ejemplo.
/// La primera canción de ejemplo como muestras sueltas (un canal), con su frecuencia: es la
/// música del video de ejemplo, que se arma con `scripts/video_de_ejemplo.sh`.
#[cfg(test)]
pub(crate) fn amanecer_en_muestras() -> (u32, Vec<i16>) {
    (RATE, render(&amanecer()))
}

pub fn all() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("Óxido - Amanecer en Rust.wav", wav(&render(&amanecer()), "Amanecer en Rust", "Óxido", "Canciones de ejemplo")),
        ("Óxido - Bucle del kernel.wav", wav(&render(&bucle()), "Bucle del kernel", "Óxido", "Canciones de ejemplo")),
        ("Óxido - Lluvia en la tablet.wav", wav(&render(&lluvia()), "Lluvia en la tablet", "Óxido", "Canciones de ejemplo")),
    ]
}
