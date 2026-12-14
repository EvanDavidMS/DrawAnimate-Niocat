//! Exportar la animación: rasteriza los trazos fuera de pantalla (tiny-skia), un frame por
//! paso del bucle, y guarda secuencia PNG, tira (spritesheet), GIF o APNG. Todo en un hilo
//! aparte; el progreso llega por un canal.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::Pos2;

use super::{StrokeData, Talk, wiggle_points};
use crate::fill::{self, FillData};
use crate::geom::Affine;
use crate::keys::{self, Key, Timeline};

/// Límite de frames (bucles muy largos con fps distintos por capa).
const MAX_FRAMES: usize = 240;
/// Con animación por claves el bucle puede ser más largo (10 s ida y vuelta a 24 fps).
const MAX_FRAMES_ANIM: usize = 720;

#[derive(Clone, Copy, PartialEq)]
pub enum Format {
    Sequence,
    Sheet,
    Gif,
    Apng,
    Mp4,
}

impl Format {
    pub const ALL: [Format; 5] = [Format::Sequence, Format::Sheet, Format::Gif, Format::Apng, Format::Mp4];
    pub fn label(self) -> &'static str {
        match self {
            Format::Sequence => "Secuencia",
            Format::Sheet => "Tira",
            Format::Gif => "GIF",
            Format::Apng => "APNG",
            Format::Mp4 => "MP4",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            Format::Sequence => "Una carpeta con un PNG por frame",
            Format::Sheet => "Un PNG con los frames en fila (PNGTuber Plus)",
            Format::Gif => "Para compartir · el borde no queda suave",
            Format::Apng => "PNG animado con transparencia completa",
            Format::Mp4 => "Video para WhatsApp y redes · fondo blanco",
        }
    }
    fn ext(self) -> &'static str {
        match self {
            Format::Gif => "gif",
            Format::Mp4 => "mp4",
            _ => "png",
        }
    }
}

#[derive(Clone)]
pub struct LayerSnap {
    pub strokes: Vec<StrokeData>,
    pub fills: Vec<FillData>,
    pub amount: f32,
    pub fps: f32,
    pub variants: usize,
    pub opacity: f32,
    pub keys: Vec<Key>,
    pub pivot: egui::Pos2,
    pub talk: Talk,
}

impl LayerSnap {
    fn has_ink(&self) -> bool {
        !self.strokes.is_empty() || !self.fills.is_empty()
    }
    fn matrix(&self, t: f32) -> Affine {
        if self.keys.is_empty() { Affine::IDENTITY } else { keys::pose_at(&self.keys, t).matrix(self.pivot) }
    }
}

#[derive(Clone)]
pub struct Job {
    pub layers: Vec<LayerSnap>,
    pub format: Format,
    pub scale: f32,
    pub transparent: bool,
    pub crop: bool,
    /// tamaño del lienzo en px
    pub canvas: egui::Vec2,
    /// duración pedida para el MP4 (se redondea a vueltas completas del bucle)
    pub video_secs: u32,
    /// línea de tiempo, si alguna capa tiene claves
    pub anim: Option<Timeline>,
    /// PNGTuber: exportar dos versiones (callado y hablando)
    pub states: bool,
    /// estado que se exporta (lo pone `run` al exportar los dos)
    pub talking: bool,
}

impl Job {
    fn visible(&self) -> impl Iterator<Item = &LayerSnap> {
        self.layers.iter().filter(|l| l.talk.shows(self.talking))
    }
    /// ¿Hay capas de boca (callado / hablando)?
    pub fn has_states(&self) -> bool {
        self.layers.iter().any(|l| l.talk != Talk::Always && l.has_ink())
    }
}

pub enum Msg {
    /// el diálogo se cerró sin elegir nada
    Cancelled,
    Progress(usize, usize),
    Done(PathBuf),
    Failed(String),
}

pub struct Exporter {
    tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    pub busy: bool,
}

impl Exporter {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self { tx, rx, busy: false }
    }

    pub fn start(&mut self, ctx: &egui::Context, job: Job) {
        if self.busy {
            return;
        }
        self.busy = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let send = |m: Msg| {
                let _ = tx.send(m);
                ctx.request_repaint();
            };
            let Some(dest) = ask_destination(job.format) else {
                send(Msg::Cancelled);
                return;
            };
            match run(&job, &dest, &|i, n| send(Msg::Progress(i, n))) {
                Ok(p) => send(Msg::Done(p)),
                Err(e) => send(Msg::Failed(e)),
            }
        });
    }
}

fn downloads() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads")
}

fn ask_destination(format: Format) -> Option<PathBuf> {
    let mut dir = downloads();
    if dir.join("Personaje").is_dir() {
        dir = dir.join("Personaje");
    }
    let dlg = rfd::FileDialog::new().set_directory(dir);
    match format {
        Format::Sequence => dlg.set_title("Carpeta para los frames").pick_folder(),
        _ => {
            let name = match format {
                Format::Sheet => "dibujo_tira.png",
                Format::Apng => "dibujo_animado.png",
                Format::Mp4 => "dibujo.mp4",
                _ => "dibujo.gif",
            };
            dlg.set_title("Guardar animación")
                .set_file_name(name)
                .add_filter(format.label(), &[format.ext()])
                .save_file()
        }
    }
}

// ------------------------------------------------------------------ tiempo del bucle

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn lcm(a: u64, b: u64) -> u64 {
    a / gcd(a, b).max(1) * b
}

/// Frames por segundo del archivo y cuántos frames hacen falta para que todas las capas
/// vuelvan a empezar a la vez (bucle perfecto). Con animación por claves: al menos 20 fps
/// (múltiplo de la velocidad del temblor) y la vuelta entera de la línea de tiempo.
pub fn timing(layers: &[LayerSnap], anim: Option<Timeline>) -> (u32, usize) {
    let live: Vec<(u64, u64)> = layers
        .iter()
        .filter(|l| l.has_ink())
        .map(|l| (l.variants.max(1) as u64, l.fps.round().max(1.0) as u64))
        .collect();
    if live.is_empty() {
        return (10, 1);
    }
    let wiggle_fps = live.iter().map(|l| l.1).max().unwrap_or(10);
    let out_fps = match anim {
        Some(_) => wiggle_fps * 20u64.div_ceil(wiggle_fps),
        None => wiggle_fps,
    };
    // periodo de cada capa = variantes / fps; mcm de fracciones = mcm(num) / mcd(den)
    let (mut num, mut den) = (1u64, 0u64);
    for &(n, f) in &live {
        let g = gcd(n, f);
        let (a, b) = (n / g, f / g);
        num = num / gcd(num, a) * a;
        den = gcd(den, b);
    }
    let frames = (num * out_fps).div_ceil(den.max(1)) as usize;
    let Some(tl) = anim else {
        return (out_fps as u32, frames.clamp(1, MAX_FRAMES));
    };
    let a = ((tl.cycle() * out_fps as f32).round() as u64).max(1);
    let both = lcm(a, frames as u64) as usize;
    // si el temblor y la animación juntos dan un bucle larguísimo, manda la animación
    let n = if both <= MAX_FRAMES_ANIM { both } else { a as usize };
    (out_fps as u32, n.clamp(1, MAX_FRAMES_ANIM))
}

/// Tiempo de la línea de tiempo en el frame `k`.
fn time_of(job: &Job, frame: usize, out_fps: u32) -> f32 {
    job.anim.map_or(0.0, |tl| tl.time_at(frame as f32 / out_fps.max(1) as f32))
}

fn variant_at(l: &LayerSnap, frame: usize, out_fps: u32) -> usize {
    let f = l.fps.round().max(1.0) as usize;
    (frame * f / out_fps as usize) % l.variants.max(1)
}

// ------------------------------------------------------------------ dibujo

fn frame_points(l: &LayerSnap, s: &StrokeData, variant: usize) -> Vec<Pos2> {
    wiggle_points(s, variant, l.amount)
}

/// Caja (en coordenadas del lienzo) que contiene el dibujo en todos los frames.
fn content_bounds(job: &Job, out_fps: u32, frames: usize) -> Option<egui::Rect> {
    let mut r = egui::Rect::NOTHING;
    for l in &job.layers {
        // caja de la capa sin mover (con todas las variantes del temblor)…
        let mut lr = egui::Rect::NOTHING;
        for s in &l.strokes {
            let mut seen = Vec::new();
            for k in 0..frames {
                let v = variant_at(l, k, out_fps);
                if seen.contains(&v) {
                    continue;
                }
                seen.push(v);
                for p in frame_points(l, s, v) {
                    lr = lr.union(egui::Rect::from_center_size(p, egui::vec2(s.width, s.width)));
                }
            }
        }
        for f in &l.fills {
            lr = lr.union(f.bounds());
        }
        if lr.min.x > lr.max.x {
            continue;
        }
        // …y movida a cada pose de la animación
        if l.keys.is_empty() {
            r = r.union(lr);
        } else {
            for k in 0..frames {
                r = r.union(l.matrix(time_of(job, k, out_fps)).bounds(lr));
            }
        }
    }
    if !r.is_positive() {
        return None;
    }
    let canvas = egui::Rect::from_min_size(Pos2::ZERO, job.canvas);
    Some(r.expand(6.0).intersect(canvas))
}

struct Frame {
    w: u32,
    h: u32,
    /// RGBA sin premultiplicar
    rgba: Vec<u8>,
}

fn render(job: &Job, area: egui::Rect, frame: usize, out_fps: u32) -> Result<Frame, String> {
    let s = job.scale;
    let w = (area.width() * s).round().max(1.0) as u32;
    let h = (area.height() * s).round().max(1.0) as u32;
    let mut out = tiny_skia::Pixmap::new(w, h).ok_or("tamaño inválido")?;
    // MP4 no tiene transparencia: siempre sobre papel blanco
    if !job.transparent || job.format == Format::Mp4 {
        out.fill(tiny_skia::Color::WHITE);
    }
    let time = time_of(job, frame, out_fps);
    let out_m = Affine::scale(s).then_after(Affine::translate(-area.min.to_vec2()));
    for l in job.visible() {
        if !l.has_ink() || l.opacity <= 0.0 {
            continue;
        }
        let lm = l.matrix(time);
        let m = out_m.then_after(lm);
        let map = |p: Pos2| {
            let q = m.apply(p);
            (q.x, q.y)
        };
        // cada capa aparte: la opacidad se aplica a la capa entera (los cruces no se oscurecen)
        let mut layer = tiny_skia::Pixmap::new(w, h).ok_or("tamaño inválido")?;
        // rellenos debajo de los trazos
        for f in &l.fills {
            if let Some(pm) = fill::pixmap(f) {
                let pp = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
                layer.draw_pixmap(0, 0, pm.as_ref(), &pp, fill::to_skia(m.then_after(f.xf)), None);
            }
        }
        let v = variant_at(l, frame, out_fps);
        for st in &l.strokes {
            let pts = frame_points(l, st, v);
            let mut paint = tiny_skia::Paint::default();
            let c = st.color;
            paint.set_color_rgba8(c.r(), c.g(), c.b(), c.a());
            paint.anti_alias = true;
            let width = (st.width * s * lm.scale_factor()).max(0.5);
            if pts.len() == 1 {
                let (x, y) = map(pts[0]);
                if let Some(path) = tiny_skia::PathBuilder::from_circle(x, y, width * 0.5) {
                    layer.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
                }
                continue;
            }
            let mut pb = tiny_skia::PathBuilder::new();
            let (x0, y0) = map(pts[0]);
            pb.move_to(x0, y0);
            for p in &pts[1..] {
                let (x, y) = map(*p);
                pb.line_to(x, y);
            }
            if let Some(path) = pb.finish() {
                let stroke = tiny_skia::Stroke {
                    width,
                    line_cap: tiny_skia::LineCap::Round,
                    line_join: tiny_skia::LineJoin::Round,
                    ..Default::default()
                };
                layer.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
            }
        }
        let pp = tiny_skia::PixmapPaint { opacity: l.opacity.clamp(0.0, 1.0), ..Default::default() };
        out.draw_pixmap(0, 0, layer.as_ref(), &pp, tiny_skia::Transform::identity(), None);
    }
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for px in out.pixels() {
        let c = px.demultiply();
        rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Ok(Frame { w, h, rgba })
}

// ------------------------------------------------------------------ archivos

fn run(job: &Job, dest: &Path, progress: &dyn Fn(usize, usize)) -> Result<PathBuf, String> {
    if !(job.states && job.has_states()) {
        return run_one(job, dest, progress);
    }
    // PNGTuber: dos archivos (o dos carpetas), uno callado y otro hablando
    let mut first = None;
    for (talking, suffix) in [(false, "callado"), (true, "hablando")] {
        let j = Job { talking, ..job.clone() };
        let d = if job.format == Format::Sequence {
            let d = dest.join(suffix);
            std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
            d
        } else {
            let stem = dest.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "dibujo".into());
            dest.with_file_name(format!("{stem}_{suffix}.{}", job.format.ext()))
        };
        let p = run_one(&j, &d, progress)?;
        first.get_or_insert(p);
    }
    first.ok_or_else(|| "nada que exportar".to_owned())
}

fn run_one(job: &Job, dest: &Path, progress: &dyn Fn(usize, usize)) -> Result<PathBuf, String> {
    let (out_fps, frames) = timing(&job.layers, job.anim);
    let canvas = egui::Rect::from_min_size(Pos2::ZERO, job.canvas);
    let area = if job.crop { content_bounds(job, out_fps, frames).unwrap_or(canvas) } else { canvas };
    let mut imgs = Vec::with_capacity(frames);
    for k in 0..frames {
        imgs.push(render(job, area, k, out_fps)?);
        progress(k + 1, frames);
    }
    let (w, h) = (imgs[0].w, imgs[0].h);
    let err = |e: &dyn std::fmt::Display| e.to_string();
    let dest = match job.format {
        Format::Sequence => dest.to_path_buf(),
        f => with_ext(dest, f.ext()),
    };
    match job.format {
        Format::Sequence => {
            let digits = frames.to_string().len().max(2);
            for (k, f) in imgs.iter().enumerate() {
                let p = dest.join(format!("frame_{:0digits$}.png", k + 1));
                image::save_buffer(&p, &f.rgba, w, h, image::ExtendedColorType::Rgba8).map_err(|e| err(&e))?;
            }
        }
        Format::Sheet => {
            let sw = w * frames as u32;
            let mut sheet = vec![0u8; (sw * h * 4) as usize];
            for (k, f) in imgs.iter().enumerate() {
                for y in 0..h as usize {
                    let src = &f.rgba[y * w as usize * 4..(y + 1) * w as usize * 4];
                    let off = (y * sw as usize + k * w as usize) * 4;
                    sheet[off..off + src.len()].copy_from_slice(src);
                }
            }
            image::save_buffer(&dest, &sheet, sw, h, image::ExtendedColorType::Rgba8).map_err(|e| err(&e))?;
        }
        Format::Gif => {
            use image::codecs::gif::{GifEncoder, Repeat};
            let file = std::fs::File::create(&dest).map_err(|e| err(&e))?;
            let mut enc = GifEncoder::new_with_speed(std::io::BufWriter::new(file), 10);
            enc.set_repeat(Repeat::Infinite).map_err(|e| err(&e))?;
            let delay = image::Delay::from_numer_denom_ms(1000, out_fps);
            for f in imgs {
                // GIF solo tiene transparencia de 1 bit: se corta a la mitad
                let mut rgba = f.rgba;
                for px in rgba.chunks_exact_mut(4) {
                    px[3] = if px[3] >= 128 { 255 } else { 0 };
                }
                let buf = image::RgbaImage::from_raw(w, h, rgba).ok_or("frame inválido")?;
                enc.encode_frame(image::Frame::from_parts(buf, 0, 0, delay)).map_err(|e| err(&e))?;
            }
        }
        Format::Apng => {
            let file = std::fs::File::create(&dest).map_err(|e| err(&e))?;
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_animated(frames as u32, 0).map_err(|e| err(&e))?;
            enc.set_frame_delay(1, out_fps as u16).map_err(|e| err(&e))?;
            let mut wr = enc.write_header().map_err(|e| err(&e))?;
            for f in &imgs {
                wr.write_image_data(&f.rgba).map_err(|e| err(&e))?;
            }
            wr.finish().map_err(|e| err(&e))?;
        }
        Format::Mp4 => write_mp4(&dest, &imgs, w, h, out_fps, video_loops(frames, out_fps, job.video_secs))?,
    }
    Ok(dest)
}

/// Duraciones que se ofrecen para el MP4. El bucle dura muy poco (0,3–1 s) y WhatsApp/redes
/// no lo repiten, así que el video lo repite las vueltas necesarias.
pub const VIDEO_SECS: [u32; 5] = [2, 4, 6, 8, 10];

/// Vueltas completas del bucle para durar al menos `secs` (así el final empalma con el inicio).
pub fn video_loops(frames: usize, fps: u32, secs: u32) -> usize {
    ((secs as f32 * fps.max(1) as f32) / frames.max(1) as f32).ceil().max(1.0) as usize
}

/// Video H.264 (OpenH264, compilado dentro del .exe) en contenedor MP4.
fn write_mp4(dest: &Path, imgs: &[Frame], w: u32, h: u32, fps: u32, loops: usize) -> Result<(), String> {
    use openh264::encoder::{BitRate, Encoder, EncoderConfig, FrameRate};
    use openh264::formats::{RgbaSliceU8, YUVBuffer};
    let err = |e: &dyn std::fmt::Display| e.to_string();
    // H.264 (4:2:0) necesita lados pares: se rellena con blanco a la derecha/abajo
    let (ew, eh) = (w.div_ceil(2) * 2, h.div_ceil(2) * 2);
    let fps = fps.max(1);
    let bps = ((ew * eh) as f32 * fps as f32 * 0.35).clamp(1_000_000.0, 40_000_000.0) as u32;
    let cfg = EncoderConfig::new().bitrate(BitRate::from_bps(bps)).max_frame_rate(FrameRate::from_hz(fps as f32));
    let mut enc = Encoder::with_api_config(openh264::OpenH264API::from_source(), cfg).map_err(|e| err(&e))?;

    // cada frame del bucle se codifica una sola vez como YUV
    let yuvs: Vec<YUVBuffer> = imgs
        .iter()
        .map(|f| {
            let mut rgba = vec![255u8; (ew * eh * 4) as usize];
            for y in 0..h as usize {
                let src = &f.rgba[y * w as usize * 4..(y + 1) * w as usize * 4];
                rgba[y * ew as usize * 4..y * ew as usize * 4 + src.len()].copy_from_slice(src);
            }
            YUVBuffer::from_rgba8_source(RgbaSliceU8::new(&rgba, (ew as usize, eh as usize)))
        })
        .collect();

    let file = std::fs::File::create(dest).map_err(|e| err(&e))?;
    let mp4cfg = mp4::Mp4Config {
        major_brand: "isom".parse().map_err(|e| err(&e))?,
        minor_version: 512,
        compatible_brands: ["isom", "iso2", "avc1", "mp41"].iter().filter_map(|b| b.parse().ok()).collect(),
        timescale: 1000,
    };
    let mut mux = mp4::Mp4Writer::write_start(std::io::BufWriter::new(file), &mp4cfg).map_err(|e| err(&e))?;
    let mut track_added = false;
    let timescale = fps * 100;
    for k in 0..imgs.len() * loops {
        let bits = enc.encode(&yuvs[k % yuvs.len()]).map_err(|e| err(&e))?.to_vec();
        let (mut sps, mut pps, mut sample, mut sync) = (None, None, Vec::new(), false);
        for nal in split_nals(&bits) {
            match nal[0] & 0x1f {
                7 => sps = Some(nal.to_vec()),
                8 => pps = Some(nal.to_vec()),
                t => {
                    sync |= t == 5;
                    sample.extend_from_slice(&(nal.len() as u32).to_be_bytes());
                    sample.extend_from_slice(nal);
                }
            }
        }
        if !track_added {
            let (Some(sps), Some(pps)) = (sps, pps) else { return Err("el codificador no dio SPS/PPS".into()) };
            mux.add_track(&mp4::TrackConfig {
                track_type: mp4::TrackType::Video,
                timescale,
                language: "und".into(),
                media_conf: mp4::MediaConfig::AvcConfig(mp4::AvcConfig { width: ew as u16, height: eh as u16, seq_param_set: sps, pic_param_set: pps }),
            })
            .map_err(|e| err(&e))?;
            track_added = true;
        }
        if sample.is_empty() {
            continue;
        }
        let s = mp4::Mp4Sample {
            start_time: k as u64 * 100,
            duration: 100,
            rendering_offset: 0,
            is_sync: sync,
            bytes: mp4::Bytes::from(sample),
        };
        mux.write_sample(1, &s).map_err(|e| err(&e))?;
    }
    mux.write_end().map_err(|e| err(&e))?;
    use std::io::Write;
    mux.into_writer().flush().map_err(|e| err(&e))?;
    Ok(())
}

/// Separa un flujo H.264 "Annex B" (00 00 01 / 00 00 00 01) en sus NAL.
fn split_nals(b: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= b.len() {
        if b[i] == 0 && b[i + 1] == 0 && b[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::new();
    for (n, &s) in starts.iter().enumerate() {
        let mut e = starts.get(n + 1).map(|&x| x - 3).unwrap_or(b.len());
        // quitar el cero extra de un código de inicio de 4 bytes
        while e > s && b[e - 1] == 0 && starts.get(n + 1).is_some() {
            e -= 1;
        }
        if e > s {
            out.push(&b[s..e]);
        }
    }
    out
}

fn with_ext(p: &Path, ext: &str) -> PathBuf {
    let ok = p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext));
    if ok { p.to_path_buf() } else { p.with_extension(ext) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, pos2};

    fn layer(variants: usize, fps: f32) -> LayerSnap {
        LayerSnap {
            strokes: vec![StrokeData {
                points: vec![pos2(100.0, 100.0), pos2(300.0, 200.0)],
                color: Color32::BLACK,
                width: 10.0,
                seed: 7,
            }],
            fills: vec![],
            amount: 2.0,
            fps,
            variants,
            opacity: 1.0,
            keys: vec![],
            pivot: pos2(100.0, 100.0),
            talk: Talk::Always,
        }
    }

    fn job(layers: Vec<LayerSnap>, format: Format) -> Job {
        Job {
            layers,
            format,
            scale: 0.25,
            transparent: format != Format::Gif,
            crop: false,
            canvas: egui::vec2(1000.0, 1000.0),
            video_secs: 6,
            anim: None,
            states: true,
            talking: false,
        }
    }

    #[test]
    fn loop_timing() {
        assert_eq!(timing(&[layer(3, 10.0)], None), (10, 3));
        assert_eq!(timing(&[layer(3, 10.0), layer(2, 10.0)], None), (10, 6));
        // 3 variantes a 10 fps (0,3 s) y 2 a 5 fps (0,4 s) → 1,2 s a 10 fps = 12 frames
        assert_eq!(timing(&[layer(3, 10.0), layer(2, 5.0)], None), (10, 12));
        // con animación de 2 s: 20 fps (múltiplo de 10) y 40 frames (2 s, que también cierra el temblor de 6 frames → mcm 120)
        let tl = Timeline { len: 2.0, mode: keys::Mode::Loop };
        assert_eq!(timing(&[layer(3, 10.0)], Some(tl)), (20, 120));
        let tl = Timeline { len: 1.5, mode: keys::Mode::Loop };
        assert_eq!(timing(&[layer(2, 10.0)], Some(tl)), (20, 60));
        // 3 frames a 10 fps = 0,3 s → 2 s = 7 vueltas (2,1 s), 6 s = 20 vueltas exactas
        assert_eq!(video_loops(3, 10, 2), 7);
        assert_eq!(video_loops(3, 10, 6), 20);
        // un bucle más largo que lo pedido se exporta una vez entero
        assert_eq!(video_loops(40, 10, 2), 1);
    }

    #[test]
    fn renders_and_crops() {
        let job = Job { scale: 0.5, crop: true, ..job(vec![layer(3, 10.0)], Format::Apng) };
        let (fps, n) = timing(&job.layers, None);
        let b = content_bounds(&job, fps, n).unwrap();
        assert!(b.width() < 260.0 && b.width() > 200.0);
        let f = render(&job, b, 0, fps).unwrap();
        assert_eq!(f.w, (b.width() * 0.5).round() as u32);
        assert!(f.rgba.chunks_exact(4).any(|p| p[3] == 255), "debe haber tinta");
        assert!(f.rgba.chunks_exact(4).any(|p| p[3] == 0), "el fondo debe ser transparente");
    }

    #[test]
    fn animated_layer_moves_and_states_split() {
        use crate::geom::Pose;
        let mut l = layer(2, 10.0);
        l.keys = vec![
            Key { uid: 1, t: 0.0, pose: Pose::REST, ease: keys::Ease::Linear },
            Key { uid: 2, t: 1.0, pose: Pose { pos: egui::vec2(400.0, 0.0), rot: 0.0, scale: 1.0 }, ease: keys::Ease::Linear },
        ];
        let mut j = job(vec![l], Format::Apng);
        j.anim = Some(Timeline { len: 1.0, mode: keys::Mode::Loop });
        j.crop = true;
        j.scale = 1.0;
        let (fps, n) = timing(&j.layers, j.anim);
        let b = content_bounds(&j, fps, n).unwrap();
        // el trazo (100..300) se desplaza hasta +400: la caja cubre todo el recorrido
        assert!(b.right() > 650.0 && b.left() < 110.0, "{b:?}");

        // capa de boca: dos archivos
        let dir = std::env::temp_dir().join("drawanimate-test-states");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut a = layer(2, 10.0);
        a.talk = Talk::Talking;
        let j = job(vec![layer(2, 10.0), a], Format::Sheet);
        run(&j, &dir.join("pj.png"), &|_, _| {}).unwrap();
        assert!(dir.join("pj_callado.png").exists());
        assert!(dir.join("pj_hablando.png").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_every_format() {
        let dir = std::env::temp_dir().join("drawanimate-test-export");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in Format::ALL {
            let job = job(vec![layer(3, 10.0)], f);
            let dest = if f == Format::Sequence { dir.clone() } else { dir.join(format!("out_{}", f.label())) };
            let p = run(&job, &dest, &|_, _| {}).unwrap();
            assert!(p.exists());
        }
        assert!(dir.join("frame_01.png").exists());
        // MP4: 3 frames a 10 fps se repiten hasta 6 s = 60 muestras, lados pares (250 → 250)
        let mp4 = std::fs::read(dir.join("out_MP4.mp4")).unwrap();
        let r = mp4::Mp4Reader::read_header(std::io::Cursor::new(&mp4), mp4.len() as u64).unwrap();
        let tr = r.tracks().values().next().unwrap();
        assert_eq!(tr.sample_count(), 60);
        assert_eq!((tr.width(), tr.height()), (250, 250));
        let sheet = image::open(dir.join("out_Tira.png")).unwrap();
        assert_eq!((sheet.width(), sheet.height()), (750, 250));
        // DRAWANIMATE_KEEP=1 deja los archivos para mirarlos (p. ej. con ffprobe)
        if std::env::var_os("DRAWANIMATE_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
