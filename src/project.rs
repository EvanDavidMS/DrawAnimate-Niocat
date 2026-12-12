//! Proyecto `.dan`: JSON con capas, trazos, ajustes y las referencias incrustadas (base64),
//! para que el archivo se pueda mover sin romperse. Guardar y abrir van en un hilo aparte.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use super::reference::{Decoded, decode_bytes};

pub const EXT: &str = "dan";
const APP: &str = "DrawAnimate-Niocat";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct StrokeFile {
    pub color: [u8; 4],
    pub width: f32,
    pub seed: u32,
    /// x0, y0, x1, y1… (plano para que el archivo pese poco)
    pub points: Vec<f32>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct LayerFile {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub wiggle_amount: f32,
    pub wiggle_fps: f32,
    pub wiggle_variants: f32,
    pub strokes: Vec<StrokeFile>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct RefFile {
    pub name: String,
    /// archivo de imagen original, en base64
    pub data: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct RefSettings {
    pub visible: bool,
    pub opacity: f32,
    pub scale: f32,
    pub offset: [f32; 2],
    pub current: usize,
}

impl Default for RefSettings {
    fn default() -> Self {
        Self { visible: true, opacity: 0.35, scale: 1.0, offset: [0.0, 0.0], current: 0 }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct ExportPrefs {
    pub format: usize,
    pub scale: usize,
    pub transparent: bool,
    pub crop: bool,
    /// segundos del MP4
    pub video_secs: u32,
}

impl Default for ExportPrefs {
    fn default() -> Self {
        Self { format: 1, scale: 0, transparent: true, crop: true, video_secs: 6 }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct ProjectFile {
    pub app: String,
    pub version: u32,
    #[serde(default)]
    pub active: usize,
    pub layers: Vec<LayerFile>,
    #[serde(default)]
    pub reference: RefSettings,
    #[serde(default)]
    pub references: Vec<RefFile>,
    #[serde(default)]
    pub export: ExportPrefs,
    /// tamaño del lienzo (los proyectos viejos no lo tienen: 1000 × 1000)
    #[serde(default = "default_canvas")]
    pub canvas: [f32; 2],
}

fn default_canvas() -> [f32; 2] {
    [1000.0, 1000.0]
}

impl ProjectFile {
    pub fn new(
        active: usize,
        layers: Vec<LayerFile>,
        reference: RefSettings,
        refs: &[(String, &[u8])],
        export: ExportPrefs,
        canvas: [f32; 2],
    ) -> Self {
        Self {
            app: APP.to_owned(),
            version: VERSION,
            active,
            layers,
            reference,
            references: refs.iter().map(|(n, b)| RefFile { name: n.clone(), data: STANDARD.encode(b) }).collect(),
            export,
            canvas,
        }
    }
}

/// Lo que llega al abrir: el proyecto y sus referencias ya decodificadas.
pub struct Loaded {
    pub file: ProjectFile,
    pub refs: Vec<Decoded>,
}

pub enum Msg {
    Cancelled,
    Saved { path: PathBuf, sig: u64 },
    Opened { path: PathBuf, loaded: Box<Loaded> },
    Failed(String),
}

pub struct Io {
    tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    pub busy: bool,
}

fn downloads() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads")
}

fn default_dir() -> PathBuf {
    let d = downloads();
    if d.join("Personaje").is_dir() { d.join("Personaje") } else { d }
}

impl Io {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self { tx, rx, busy: false }
    }

    /// Guarda en `path` (o pregunta dónde si es `None`). `sig` identifica lo guardado
    /// para saber después si hay cambios sin guardar.
    pub fn save(&mut self, ctx: &egui::Context, file: ProjectFile, path: Option<PathBuf>, sig: u64) {
        if self.busy {
            return;
        }
        self.busy = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let path = path.or_else(|| {
                rfd::FileDialog::new()
                    .set_title("Guardar proyecto")
                    .set_directory(default_dir())
                    .set_file_name(format!("dibujo.{EXT}"))
                    .add_filter("Proyecto DrawAnimate", &[EXT])
                    .save_file()
            });
            let msg = match path {
                None => Msg::Cancelled,
                Some(p) => {
                    let p = if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT)) { p } else { p.with_extension(EXT) };
                    match write(&p, &file) {
                        Ok(()) => Msg::Saved { path: p, sig },
                        Err(e) => Msg::Failed(e),
                    }
                }
            };
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }

    /// Abre `path` (o pregunta cuál si es `None`).
    pub fn open(&mut self, ctx: &egui::Context, path: Option<PathBuf>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let path = path.or_else(|| {
                rfd::FileDialog::new()
                    .set_title("Abrir proyecto")
                    .set_directory(default_dir())
                    .add_filter("Proyecto DrawAnimate", &[EXT])
                    .pick_file()
            });
            let msg = match path {
                None => Msg::Cancelled,
                Some(p) => match read(&p) {
                    Ok(loaded) => Msg::Opened { path: p, loaded: Box::new(loaded) },
                    Err(e) => Msg::Failed(e),
                },
            };
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }
}

pub fn is_project(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT))
}

/// Escribe a un temporal y luego lo renombra: si algo falla, el archivo anterior queda intacto.
pub fn write(path: &Path, file: &ProjectFile) -> Result<(), String> {
    let json = serde_json::to_vec(file).map_err(|e| e.to_string())?;
    let tmp = path.with_extension(format!("{EXT}.tmp"));
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

pub fn read(path: &Path) -> Result<Loaded, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let file: ProjectFile = serde_json::from_slice(&bytes).map_err(|_| "no es un proyecto válido".to_owned())?;
    if file.app != APP {
        return Err("no es un proyecto de DrawAnimate".to_owned());
    }
    if file.version > VERSION {
        return Err("es de una versión más nueva de la app; actualízala".to_owned());
    }
    if file.layers.is_empty() {
        return Err("el proyecto no tiene capas".to_owned());
    }
    let mut refs = Vec::new();
    for r in &file.references {
        // una referencia dañada no impide abrir el dibujo
        if let Ok(b) = STANDARD.decode(&r.data) {
            if let Ok(d) = decode_bytes(r.name.clone(), b) {
                refs.push(d);
            }
        }
    }
    Ok(Loaded { file, refs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ProjectFile {
        let png = {
            let img = image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 10, 10, 255]));
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        ProjectFile::new(
            1,
            vec![
                LayerFile {
                    name: "Cuerpo".into(),
                    visible: true,
                    opacity: 0.8,
                    wiggle_amount: 2.0,
                    wiggle_fps: 10.0,
                    wiggle_variants: 3.0,
                    strokes: vec![StrokeFile { color: [1, 2, 3, 255], width: 6.0, seed: 42, points: vec![1.5, 2.0, 30.0, 40.25] }],
                },
                LayerFile {
                    name: "Ojos".into(),
                    visible: false,
                    opacity: 1.0,
                    wiggle_amount: 1.5,
                    wiggle_fps: 12.0,
                    wiggle_variants: 4.0,
                    strokes: vec![],
                },
            ],
            RefSettings { visible: true, opacity: 0.5, scale: 0.7, offset: [10.0, -5.0], current: 0 },
            &[("frame".to_owned(), &png)],
            ExportPrefs::default(),
            [1200.0, 900.0],
        )
    }

    #[test]
    fn round_trip() {
        let dir = std::env::temp_dir().join("drawanimate-test-project");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("prueba.dan");
        let f = sample();
        write(&p, &f).unwrap();
        let back = read(&p).unwrap();
        assert_eq!(back.file, f);
        assert_eq!(back.refs.len(), 1);
        assert_eq!(back.refs[0].size, [4, 3]);
        assert!(!p.with_extension("dan.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_other_files() {
        let dir = std::env::temp_dir().join("drawanimate-test-project-bad");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("malo.dan");
        std::fs::write(&p, b"{\"hola\": 1}").unwrap();
        assert!(read(&p).is_err());
        let mut f = sample();
        f.app = "Otra".into();
        write(&p, &f).unwrap();
        assert!(read(&p).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
