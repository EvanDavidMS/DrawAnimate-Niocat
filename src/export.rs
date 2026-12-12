//! Exportar la animación: rasteriza los trazos fuera de pantalla (tiny-skia), un frame por
//! paso del bucle, y guarda secuencia PNG, tira (spritesheet), GIF o APNG. Todo en un hilo
//! aparte; el progreso llega por un canal.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::Pos2;

use super::{StrokeData, wiggle_points};

/// Límite de frames (bucles muy largos con fps distintos por capa).
const MAX_FRAMES: usize = 240;

#[derive(Clone, Copy, PartialEq)]
pub enum Format {
    Sequence,
    Sheet,
    Gif,
    Apng,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Sequence, Format::Sheet, Format::Gif, Format::Apng];
    pub fn label(self) -> &'static str {
        match self {
            Format::Sequence => "Secuencia",
            Format::Sheet => "Tira",
            Format::Gif => "GIF",
            Format::Apng => "APNG",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            Format::Sequence => "Una carpeta con un PNG por frame",
            Format::Sheet => "Un PNG con los frames en fila (PNGTuber Plus)",
            Format::Gif => "Para compartir · el borde no queda suave",
            Format::Apng => "PNG animado con transparencia completa",
        }
    }
    fn ext(self) -> &'static str {
        match self {
            Format::Gif => "gif",
            _ => "png",
        }
    }
}

#[derive(Clone)]
pub struct LayerSnap {
    pub strokes: Vec<StrokeData>,
    pub amount: f32,
    pub fps: f32,
    pub variants: usize,
    pub opacity: f32,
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

/// Frames por segundo del archivo y cuántos frames hacen falta para que todas las capas
/// vuelvan a empezar a la vez (bucle perfecto).
pub fn timing(layers: &[LayerSnap]) -> (u32, usize) {
    let live: Vec<(u64, u64)> = layers
        .iter()
        .filter(|l| !l.strokes.is_empty())
        .map(|l| (l.variants.max(1) as u64, l.fps.round().max(1.0) as u64))
        .collect();
    if live.is_empty() {
        return (10, 1);
    }
    let out_fps = live.iter().map(|l| l.1).max().unwrap_or(10);
    // periodo de cada capa = variantes / fps; mcm de fracciones = mcm(num) / mcd(den)
    let (mut num, mut den) = (1u64, 0u64);
    for &(n, f) in &live {
        let g = gcd(n, f);
        let (a, b) = (n / g, f / g);
        num = num / gcd(num, a) * a;
        den = gcd(den, b);
    }
    let frames = (num * out_fps).div_ceil(den.max(1)) as usize;
    (out_fps as u32, frames.clamp(1, MAX_FRAMES))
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
        for s in &l.strokes {
            let mut seen = Vec::new();
            for k in 0..frames {
                let v = variant_at(l, k, out_fps);
                if seen.contains(&v) {
                    continue;
                }
                seen.push(v);
                for p in frame_points(l, s, v) {
                    r = r.union(egui::Rect::from_center_size(p, egui::vec2(s.width, s.width)));
                }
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
    if !job.transparent {
        out.fill(tiny_skia::Color::WHITE);
    }
    let map = |p: Pos2| ((p.x - area.min.x) * s, (p.y - area.min.y) * s);
    for l in &job.layers {
        if l.strokes.is_empty() || l.opacity <= 0.0 {
            continue;
        }
        // cada capa aparte: la opacidad se aplica a la capa entera (los cruces no se oscurecen)
        let mut layer = tiny_skia::Pixmap::new(w, h).ok_or("tamaño inválido")?;
        let v = variant_at(l, frame, out_fps);
        for st in &l.strokes {
            let pts = frame_points(l, st, v);
            let mut paint = tiny_skia::Paint::default();
            let c = st.color;
            paint.set_color_rgba8(c.r(), c.g(), c.b(), c.a());
            paint.anti_alias = true;
            let width = (st.width * s).max(0.5);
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
    let (out_fps, frames) = timing(&job.layers);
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
    }
    Ok(dest)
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
            amount: 2.0,
            fps,
            variants,
            opacity: 1.0,
        }
    }

    #[test]
    fn loop_timing() {
        assert_eq!(timing(&[layer(3, 10.0)]), (10, 3));
        assert_eq!(timing(&[layer(3, 10.0), layer(2, 10.0)]), (10, 6));
        // 3 variantes a 10 fps (0,3 s) y 2 a 5 fps (0,4 s) → 1,2 s a 10 fps = 12 frames
        assert_eq!(timing(&[layer(3, 10.0), layer(2, 5.0)]), (10, 12));
    }

    #[test]
    fn renders_and_crops() {
        let job = Job { layers: vec![layer(3, 10.0)], format: Format::Apng, scale: 0.5, transparent: true, crop: true, canvas: egui::vec2(1000.0, 1000.0) };
        let (fps, n) = timing(&job.layers);
        let b = content_bounds(&job, fps, n).unwrap();
        assert!(b.width() < 260.0 && b.width() > 200.0);
        let f = render(&job, b, 0, fps).unwrap();
        assert_eq!(f.w, (b.width() * 0.5).round() as u32);
        assert!(f.rgba.chunks_exact(4).any(|p| p[3] == 255), "debe haber tinta");
        assert!(f.rgba.chunks_exact(4).any(|p| p[3] == 0), "el fondo debe ser transparente");
    }

    #[test]
    fn writes_every_format() {
        let dir = std::env::temp_dir().join("drawanimate-test-export");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in Format::ALL {
            let job = Job { layers: vec![layer(3, 10.0)], format: f, scale: 0.25, transparent: f != Format::Gif, crop: false, canvas: egui::vec2(1000.0, 1000.0) };
            let dest = if f == Format::Sequence { dir.clone() } else { dir.join(format!("out_{}", f.label())) };
            let p = run(&job, &dest, &|_, _| {}).unwrap();
            assert!(p.exists());
        }
        assert!(dir.join("frame_01.png").exists());
        let sheet = image::open(dir.join("out_Tira.png")).unwrap();
        assert_eq!((sheet.width(), sheet.height()), (750, 250));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
