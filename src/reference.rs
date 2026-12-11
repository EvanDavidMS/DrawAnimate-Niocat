//! Imágenes de referencia (calco): se eligen o se arrastran a la ventana, se decodifican
//! en un hilo aparte (la interfaz nunca se congela) y llegan por un canal.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Lado máximo: las imágenes más grandes se reducen (sobra para calcar y ahorra memoria).
const MAX_SIDE: u32 = 2048;

pub const EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "bmp"];

pub struct Decoded {
    pub name: String,
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
    /// archivo original (se guarda dentro del proyecto .dan)
    pub bytes: Arc<Vec<u8>>,
}

pub enum Msg {
    /// el diálogo se cerró; trae cuántas imágenes se van a cargar
    Picked(usize),
    Image(Decoded),
    Failed(String),
}

pub struct Loader {
    tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    /// imágenes pedidas que aún no llegan (o diálogo abierto si es usize::MAX)
    pub pending: usize,
}

impl Loader {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self { tx, rx, pending: 0 }
    }

    pub fn busy(&self) -> bool {
        self.pending > 0
    }

    /// Abre el diálogo de archivos (varias imágenes a la vez) sin bloquear la interfaz.
    pub fn pick(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        self.pending = usize::MAX;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut dlg = rfd::FileDialog::new()
                .set_title("Elegir imágenes de referencia")
                .add_filter("Imágenes", &EXTENSIONS);
            let mini = dirs_downloads().join("Personaje").join("Mini");
            if mini.is_dir() {
                dlg = dlg.set_directory(mini);
            }
            let files = dlg.pick_files().unwrap_or_default();
            let _ = tx.send(Msg::Picked(files.len()));
            ctx.request_repaint();
            decode_all(files, &tx, &ctx);
        });
    }

    /// Archivos soltados sobre la ventana.
    pub fn load_paths(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let files: Vec<PathBuf> = paths.into_iter().filter(|p| is_image(p)).collect();
        if files.is_empty() {
            return;
        }
        self.pending = self.pending.saturating_add(files.len()).min(usize::MAX - 1);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || decode_all(files, &tx, &ctx));
    }
}

pub fn is_image(p: &std::path::Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

fn dirs_downloads() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads")
}

fn decode_all(files: Vec<PathBuf>, tx: &Sender<Msg>, ctx: &egui::Context) {
    for path in files {
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let msg = match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| decode_bytes(name.clone(), b)) {
            Ok(d) => Msg::Image(d),
            Err(e) => Msg::Failed(format!("{name}: {e}")),
        };
        let _ = tx.send(msg);
        ctx.request_repaint();
    }
}

pub fn decode_bytes(name: String, bytes: Vec<u8>) -> Result<Decoded, String> {
    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let img = if img.width().max(img.height()) > MAX_SIDE {
        img.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Ok(Decoded {
        name,
        size: [rgba.width() as usize, rgba.height() as usize],
        rgba: rgba.into_raw(),
        bytes: Arc::new(bytes),
    })
}

/// Rectángulo (en coordenadas del documento) donde cabe la imagen entera, centrada.
pub fn fit_rect(img: egui::Vec2, canvas: egui::Vec2, scale: f32, offset: egui::Vec2) -> egui::Rect {
    let k = (canvas.x / img.x).min(canvas.y / img.y) * scale;
    egui::Rect::from_center_size((canvas * 0.5 + offset).to_pos2(), img * k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn fit_keeps_aspect_and_centers() {
        let r = fit_rect(vec2(2000.0, 1000.0), vec2(1000.0, 1000.0), 1.0, vec2(0.0, 0.0));
        assert_eq!(r.width(), 1000.0);
        assert_eq!(r.height(), 500.0);
        assert_eq!(r.center(), egui::pos2(500.0, 500.0));
    }

    #[test]
    fn image_extensions() {
        assert!(is_image(std::path::Path::new("a/B.PNG")));
        assert!(is_image(std::path::Path::new("x.jpeg")));
        assert!(!is_image(std::path::Path::new("x.txt")));
    }
}
