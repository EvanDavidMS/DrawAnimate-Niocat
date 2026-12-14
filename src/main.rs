#![windows_subsystem = "windows"]

mod anim;
mod export;
mod fill;
mod geom;
mod icons;
mod install;
mod keys;
mod panels;
mod project;
mod reference;
mod settings;
mod theme;
mod timeline;
mod tools;
mod updater;
mod widgets;

use std::sync::Arc;

use eframe::egui;
use egui::{Align2, Color32, Id, Pos2, Rect, Sense, Stroke, UiBuilder, Vec2, pos2, vec2};

use anim::{Curve, anim, anim_bool, glide, since};
use icons::{Icon, icon};
use theme::{PAPER, Tok, medium, regular, semi};
use widgets::{Kind, paint_swap, pill, round_icon, section, segmented, theme_switch, vdivider};

/// Tamaño del lienzo al empezar (se puede cambiar en Lienzo).
const CANVAS_DEFAULT: Vec2 = vec2(1000.0, 1000.0);
const CANVAS_MIN: f32 = 100.0;
const CANVAS_MAX: f32 = 4000.0;

/// Colores del pincel: son contenido del dibujo (no de la interfaz), por eso sí hay color.
const PALETTE: [Color32; 16] = [
    Color32::from_rgb(0x1D, 0x1D, 0x1B),
    Color32::from_rgb(0xFF, 0xFF, 0xFF),
    Color32::from_rgb(0x8B, 0x8B, 0x84),
    Color32::from_rgb(0xE5, 0x48, 0x4D),
    Color32::from_rgb(0xF2, 0x8C, 0x38),
    Color32::from_rgb(0xF5, 0xC8, 0x42),
    Color32::from_rgb(0x8B, 0xC3, 0x4A),
    Color32::from_rgb(0x3D, 0xA8, 0x6B),
    Color32::from_rgb(0x2B, 0xB3, 0xA8),
    Color32::from_rgb(0x4F, 0xA8, 0xE0),
    Color32::from_rgb(0x3B, 0x6F, 0xD9),
    Color32::from_rgb(0x70, 0x14, 0xF2),
    Color32::from_rgb(0xB0, 0x6A, 0xE8),
    Color32::from_rgb(0xE8, 0x6A, 0xA8),
    Color32::from_rgb(0xF6, 0xC9, 0xB0),
    Color32::from_rgb(0x8E, 0x5E, 0x3C),
];

const DISCARD: &str = "¿Descartar cambios?";

const INK_FIXED: Color32 = Color32::from_rgb(0x1D, 0x1D, 0x1B);

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--desinstalar") {
        install::uninstall();
        return Ok(());
    }
    let prefs = settings::load();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("DrawAnimate · Niocat")
        .with_inner_size([1400.0, 860.0])
        .with_min_inner_size([1080.0, 680.0]);
    // la ventana vuelve a donde estaba (y con su tamaño)
    let placed = settings::window(&prefs);
    if let Some((pos, size)) = placed {
        viewport = viewport.with_position(pos).with_inner_size(size);
    }
    if prefs.maximized {
        viewport = viewport.with_maximized(true);
    }
    if let Ok(img) = image::load_from_memory(include_bytes!("../assets/icon-192.png")) {
        let img = img.to_rgba8();
        let (w, h) = img.dimensions();
        viewport = viewport.with_icon(Arc::new(egui::IconData { rgba: img.into_raw(), width: w, height: h }));
    }
    let options = eframe::NativeOptions { viewport, centered: placed.is_none(), ..Default::default() };
    eframe::run_native("DrawAnimate-Niocat", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

// ---------------------------------------------------------------- datos

#[derive(Clone)]
pub struct StrokeData {
    pub points: Vec<Pos2>,
    pub color: Color32,
    pub width: f32,
    pub seed: u32,
}

/// Para PNGTuber: en qué estado se ve la capa (p. ej. boca cerrada / abierta).
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Talk {
    #[default]
    Always,
    Quiet,
    Talking,
}

impl Talk {
    pub const ALL: [Talk; 3] = [Talk::Always, Talk::Quiet, Talk::Talking];
    pub fn label(self) -> &'static str {
        match self {
            Talk::Always => "Siempre",
            Talk::Quiet => "Callado",
            Talk::Talking => "Hablando",
        }
    }
    /// ¿Se ve cuando el personaje está (o no) hablando?
    pub fn shows(self, talking: bool) -> bool {
        match self {
            Talk::Always => true,
            Talk::Quiet => !talking,
            Talk::Talking => talking,
        }
    }
}

/// Lo dibujado en una capa (para deshacer cambios que tocan muchos trazos a la vez).
#[derive(Clone)]
pub struct Content {
    pub strokes: Vec<StrokeData>,
    pub fills: Vec<fill::FillData>,
}

impl Content {
    fn same(&self, o: &Content) -> bool {
        self.strokes.len() == o.strokes.len()
            && self.fills.len() == o.fills.len()
            && self.strokes.iter().zip(&o.strokes).all(|(a, b)| a.seed == b.seed && a.points == b.points && a.width == b.width)
            && self.fills.iter().zip(&o.fills).all(|(a, b)| Arc::ptr_eq(&a.mask, &b.mask) && a.xf == b.xf)
    }
}

/// La animación de una capa (claves y pivote).
#[derive(Clone, PartialEq)]
pub struct AnimState {
    pub keys: Vec<keys::Key>,
    pub pivot: Option<Pos2>,
}

struct Layer {
    uid: u64,
    name: String,
    visible: bool,
    opacity: f32,
    strokes: Vec<StrokeData>,
    /// rellenos (van debajo de los trazos de la capa)
    fills: Vec<fill::FillData>,
    /// fotogramas clave (vacío = capa quieta)
    keys: Vec<keys::Key>,
    /// punto de giro, en coordenadas de la capa (`None` = centro de lo dibujado)
    pivot: Option<Pos2>,
    talk: Talk,
    wiggle_amount: f32,
    wiggle_fps: f32,
    wiggle_variants: f32,
    /// cuándo nació (para entrar desplegándose)
    born: f64,
    /// cuándo empezó a irse (primero se apaga el contenido, luego se pliega)
    dying: Option<f64>,
}

impl Layer {
    fn new(uid: u64, name: &str, born: f64) -> Self {
        Self {
            uid,
            name: name.to_owned(),
            visible: true,
            opacity: 1.0,
            strokes: Vec::new(),
            fills: Vec::new(),
            keys: Vec::new(),
            pivot: None,
            talk: Talk::Always,
            wiggle_amount: 2.0,
            wiggle_fps: 10.0,
            wiggle_variants: 3.0,
            born,
            dying: None,
        }
    }
    fn variants(&self) -> usize {
        self.wiggle_variants.round().max(2.0) as usize
    }
    fn animated(&self) -> bool {
        self.keys.len() >= 2 || self.keys.first().is_some_and(|k| !k.pose.is_rest())
    }
    fn is_empty(&self) -> bool {
        self.strokes.is_empty() && self.fills.is_empty()
    }
    /// Caja de lo dibujado, en coordenadas de la capa.
    fn local_bounds(&self) -> Option<Rect> {
        if self.is_empty() {
            return None;
        }
        let mut r = Rect::NOTHING;
        for s in &self.strokes {
            for p in &s.points {
                r.extend_with(*p);
            }
        }
        for f in &self.fills {
            r = r.union(f.bounds());
        }
        Some(r)
    }
    fn pivot_or(&self, fallback: Pos2) -> Pos2 {
        self.pivot.or_else(|| self.local_bounds().map(|b| b.center())).unwrap_or(fallback)
    }
    /// De coordenadas de la capa al lienzo en el tiempo `t`.
    fn matrix(&self, t: f32, fallback_pivot: Pos2) -> geom::Affine {
        if self.keys.is_empty() {
            return geom::Affine::IDENTITY;
        }
        keys::pose_at(&self.keys, t).matrix(self.pivot_or(fallback_pivot))
    }
    fn content(&self) -> Content {
        Content { strokes: self.strokes.clone(), fills: self.fills.clone() }
    }
    fn set_content(&mut self, c: Content) {
        self.strokes = c.strokes;
        self.fills = c.fills;
    }
    fn anim_state(&self) -> AnimState {
        AnimState { keys: self.keys.clone(), pivot: self.pivot }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Brush,
    Eraser,
    Shape,
    Fill,
    Lasso,
    Pose,
    Hand,
}

/// Imagen de calco: se ve semitransparente debajo del dibujo y nunca se exporta.
struct RefImage {
    uid: u64,
    name: String,
    tex: egui::TextureHandle,
    /// píxeles (para el cuentagotas)
    rgba: Arc<Vec<u8>>,
    /// archivo original, para guardarlo dentro del proyecto
    bytes: Arc<Vec<u8>>,
    size: Vec2,
    born: f64,
    dying: Option<f64>,
}

/// Pasos de deshacer. Las capas se nombran por `uid` (no por posición), así reordenar o
/// borrar capas no rompe el historial; si la capa ya no existe, ese paso no hace nada.
enum Action {
    Added { layer: u64, stroke: StrokeData },
    /// borrar, rellenar, mover con el lazo…: lo dibujado de la capa antes y después
    Content { layer: u64, before: Content, after: Content },
    /// claves o pivote de una capa
    Anim { layer: u64, before: AnimState, after: AnimState },
    Cleared { layers: Vec<(u64, Content, AnimState)> },
    /// cambio de tamaño del lienzo (el dibujo se recentra)
    Resized { from: Vec2, to: Vec2 },
}

/// Herramientas y su tecla.
const TOOL_KEYS: [(egui::Key, Tool); 7] = [
    (egui::Key::B, Tool::Brush),
    (egui::Key::E, Tool::Eraser),
    (egui::Key::U, Tool::Shape),
    (egui::Key::G, Tool::Fill),
    (egui::Key::L, Tool::Lasso),
    (egui::Key::P, Tool::Pose),
    (egui::Key::H, Tool::Hand),
];

/// Máximo de frames (variantes) de temblor por capa.
pub const MAX_FRAMES: usize = 12;

const PRESETS: [(&str, f32, f32); 3] = [("Suave", 1.0, 8.0), ("Normal", 2.0, 10.0), ("Loco", 4.5, 14.0)];

struct ViewAnim {
    from_zoom: f32,
    from_pan: Vec2,
    to_zoom: f32,
    to_pan: Vec2,
    start: f64,
}

struct App {
    layers: Vec<Layer>,
    active: usize,
    next_uid: u64,
    tool: Tool,
    color: Color32,
    width: f32,
    playing: bool,
    zoom: f32,
    pan: Vec2,
    view_anim: Option<ViewAnim>,
    fit_pending: bool,
    current: Option<StrokeData>,
    /// lo que había en la capa al empezar a borrar (para deshacer)
    erase_before: Option<Content>,
    /// punto suavizado del estabilizador
    smooth: Option<Pos2>,
    /// 0 = sin estabilizar, 1 = muy suave
    stabilizer: f32,
    /// radio del borrador en pantalla
    eraser: f32,
    shape: tools::ShapeKind,
    lasso: Vec<Pos2>,
    sel: Option<tools::Selection>,
    sel_drag: Option<tools::SelDrag>,
    pose_drag: Option<tools::PoseDrag>,
    /// aviso corto junto al cursor (p. ej. "Haz clic dentro de un área cerrada")
    tool_hint: Option<(&'static str, f64)>,
    timeline: keys::Timeline,
    /// punto de la vuelta de animación (segundos)
    phase: f32,
    timeline_open: bool,
    tl_was_open: bool,
    tl_scroll: usize,
    sel_key: Option<u64>,
    key_drag: Option<timeline::KeyDrag>,
    onion: bool,
    /// vista previa PNGTuber: hablando o callado
    talking: bool,
    export_states: bool,
    saved_settings: settings::Settings,
    settings_changed: Option<f64>,
    next_seed: u32,
    undo: Vec<Action>,
    redo: Vec<Action>,
    export_transparent: bool,
    dark: bool,
    last_dark_t: f32,
    more_colors: bool,
    more_colors_h: f32,
    rename: Option<panels::Rename>,
    layer_drag: Option<panels::LayerDrag>,
    flyout: Option<panels::Flyout>,
    flyout_shown: Option<panels::Flyout>,
    rail_rects: Vec<Rect>,
    dock_swatch: Rect,
    shape_btn: Rect,
    canvas_area: Rect,
    canvas_size: Vec2,
    canvas_pending: Vec2,
    refit: bool,
    soon: Vec<(&'static str, &'static str, f64)>,
    refs: Vec<RefImage>,
    ref_current: usize,
    ref_visible: bool,
    ref_opacity: f32,
    ref_scale: f32,
    ref_offset: Vec2,
    ref_moving: bool,
    ref_loader: reference::Loader,
    ref_error: Option<(String, f64)>,
    export_open: bool,
    export_btn: Rect,
    export_format: export::Format,
    export_scale: usize,
    /// segundos del MP4 (uno de `export::VIDEO_SECS`)
    export_secs: u32,
    export_crop: bool,
    exporter: export::Exporter,
    export_progress: (usize, usize),
    export_done: Option<std::path::PathBuf>,
    export_msg: Option<(String, f64)>,
    io: project::Io,
    /// qué botón empezó la operación de archivo ("abrir" / "guardar")
    io_kind: &'static str,
    file_path: Option<std::path::PathBuf>,
    saved_sig: u64,
    title: String,
    /// aviso de cambios sin guardar al cerrar (cuándo apareció)
    closing: Option<f64>,
    close_after_save: bool,
    allow_close: bool,
    toast: Option<(String, f64)>,
    logo: Option<egui::TextureHandle>,
    start: Option<f64>,
    /// hora del frame actual (para avisos lanzados desde atajos)
    now: f64,
    tray_w: f32,
    update: updater::Shared,
    update_shown: Option<(String, bool, f64)>,
    install_card: InstallCard,
    install_job: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    install_done_at: Option<f64>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        let t = theme::tokens(0.0);
        theme::apply_style(&cc.egui_ctx, &t, false);
        let logo = image::load_from_memory(include_bytes!("../assets/logo.png")).ok().map(|img| {
            let img = img.to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let ci = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            cc.egui_ctx.load_texture("logo", ci, egui::TextureOptions::LINEAR)
        });
        // imágenes pasadas al .exe (p. ej. soltadas sobre su icono) → referencia
        let mut ref_loader = reference::Loader::new();
        let args: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
        let (dans, imgs): (Vec<_>, Vec<_>) = args.into_iter().partition(|p| project::is_project(p));
        ref_loader.load_paths(&cc.egui_ctx, imgs);
        let mut io = project::Io::new();
        if let Some(p) = dans.into_iter().next() {
            io.open(&cc.egui_ctx, Some(p));
        }
        let mut ojos = Layer::new(2, "Ojos", -10.0);
        ojos.wiggle_amount = 1.5;
        let prefs = settings::load();
        settings::register_dan_files();
        install::refresh_if_installed();
        // ofrecer instalar: una vez, si esta copia no es la instalada
        let offer_install = !prefs.install_asked && !install::is_dev() && !install::running_installed();
        let mut app = Self {
            layers: vec![Layer::new(1, "Cuerpo", -10.0), ojos, Layer::new(3, "Boca", -10.0)],
            active: 0,
            next_uid: 4,
            tool: Tool::Brush,
            color: PALETTE[0],
            width: prefs.width,
            playing: true,
            zoom: 0.7,
            pan: Vec2::ZERO,
            view_anim: None,
            fit_pending: true,
            current: None,
            erase_before: None,
            smooth: None,
            stabilizer: prefs.stabilizer,
            eraser: prefs.eraser,
            shape: tools::ShapeKind::Ellipse,
            lasso: Vec::new(),
            sel: None,
            sel_drag: None,
            pose_drag: None,
            tool_hint: None,
            timeline: keys::Timeline::default(),
            phase: 0.0,
            timeline_open: false,
            tl_was_open: false,
            tl_scroll: 0,
            sel_key: None,
            key_drag: None,
            onion: prefs.onion,
            talking: false,
            export_states: true,
            saved_settings: prefs.clone(),
            settings_changed: None,
            next_seed: 1,
            undo: Vec::new(),
            redo: Vec::new(),
            export_transparent: true,
            dark: prefs.dark,
            last_dark_t: -1.0,
            more_colors: false,
            more_colors_h: 0.0,
            rename: None,
            layer_drag: None,
            flyout: None,
            flyout_shown: None,
            rail_rects: Vec::new(),
            dock_swatch: Rect::NOTHING,
            shape_btn: Rect::NOTHING,
            canvas_area: Rect::NOTHING,
            canvas_size: CANVAS_DEFAULT,
            canvas_pending: CANVAS_DEFAULT,
            refit: false,
            soon: Vec::new(),
            refs: Vec::new(),
            ref_current: 0,
            ref_visible: true,
            ref_opacity: 0.35,
            ref_scale: 1.0,
            ref_offset: Vec2::ZERO,
            ref_moving: false,
            ref_loader,
            ref_error: None,
            export_open: false,
            export_btn: Rect::NOTHING,
            export_format: export::Format::Sheet,
            export_scale: 0,
            export_secs: 6,
            export_crop: true,
            exporter: export::Exporter::new(),
            export_progress: (0, 0),
            export_done: None,
            export_msg: None,
            io,
            io_kind: "abrir",
            file_path: None,
            saved_sig: 0,
            title: String::new(),
            closing: None,
            close_after_save: false,
            allow_close: false,
            toast: None,
            logo,
            start: None,
            now: 0.0,
            tray_w: 470.0,
            update: updater::start(cc.egui_ctx.clone()),
            update_shown: None,
            install_card: if offer_install { InstallCard::Ask(None) } else { InstallCard::Hidden },
            install_job: None,
            install_done_at: None,
        };
        app.saved_sig = app.signature();
        app
    }

    // ------------------------------------------------------------ proyecto

    /// Huella barata de todo lo que se guarda: si cambia, hay cambios sin guardar.
    fn signature(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for l in self.layers.iter().filter(|l| l.dying.is_none()) {
            l.name.hash(&mut h);
            l.visible.hash(&mut h);
            for v in [l.opacity, l.wiggle_amount, l.wiggle_fps, l.wiggle_variants] {
                v.to_bits().hash(&mut h);
            }
            l.strokes.len().hash(&mut h);
            for st in &l.strokes {
                st.seed.hash(&mut h);
                st.points.len().hash(&mut h);
                st.color.to_array().hash(&mut h);
                if let (Some(a), Some(b)) = (st.points.first(), st.points.last()) {
                    for v in [a.x, a.y, b.x, b.y, st.width] {
                        v.to_bits().hash(&mut h);
                    }
                }
            }
            for f in &l.fills {
                (Arc::as_ptr(&f.mask) as usize).hash(&mut h);
                f.color.to_array().hash(&mut h);
                for v in f.xf.to_array() {
                    v.to_bits().hash(&mut h);
                }
            }
            for k in &l.keys {
                for v in [k.t, k.pose.pos.x, k.pose.pos.y, k.pose.rot, k.pose.scale] {
                    v.to_bits().hash(&mut h);
                }
                k.ease.index().hash(&mut h);
            }
            l.pivot.map(|p| (p.x.to_bits(), p.y.to_bits())).hash(&mut h);
            (l.talk as u8).hash(&mut h);
        }
        self.timeline.len.to_bits().hash(&mut h);
        (self.timeline.mode == keys::Mode::PingPong).hash(&mut h);
        for r in self.refs.iter().filter(|r| r.dying.is_none()) {
            r.uid.hash(&mut h);
        }
        self.ref_visible.hash(&mut h);
        self.canvas_size.x.to_bits().hash(&mut h);
        self.canvas_size.y.to_bits().hash(&mut h);
        for v in [self.ref_opacity, self.ref_scale, self.ref_offset.x, self.ref_offset.y] {
            v.to_bits().hash(&mut h);
        }
        h.finish()
    }

    fn dirty(&self) -> bool {
        self.signature() != self.saved_sig
    }

    fn to_file(&self) -> project::ProjectFile {
        let live: Vec<&Layer> = self.layers.iter().filter(|l| l.dying.is_none()).collect();
        let active = live.iter().position(|l| l.uid == self.layers[self.active].uid).unwrap_or(0);
        let layers = live
            .iter()
            .map(|l| project::LayerFile {
                name: l.name.clone(),
                visible: l.visible,
                opacity: l.opacity,
                wiggle_amount: l.wiggle_amount,
                wiggle_fps: l.wiggle_fps,
                wiggle_variants: l.wiggle_variants,
                strokes: l
                    .strokes
                    .iter()
                    .map(|st| project::StrokeFile {
                        color: st.color.to_array(),
                        width: st.width,
                        seed: st.seed,
                        points: st.points.iter().flat_map(|p| [p.x, p.y]).collect(),
                    })
                    .collect(),
                fills: l
                    .fills
                    .iter()
                    .map(|f| project::FillFile {
                        color: f.color.to_array(),
                        w: f.w,
                        h: f.h,
                        xf: f.xf.to_array(),
                        mask: fill::encode_mask(&f.mask, f.w, f.h),
                    })
                    .collect(),
                keys: l
                    .keys
                    .iter()
                    .map(|k| project::KeyFile {
                        t: k.t,
                        pos: [k.pose.pos.x, k.pose.pos.y],
                        rot: k.pose.rot,
                        scale: k.pose.scale,
                        ease: k.ease.index(),
                    })
                    .collect(),
                pivot: l.pivot.map(|p| [p.x, p.y]),
                talk: l.talk as u8,
            })
            .collect();
        let live_refs: Vec<&RefImage> = self.refs.iter().filter(|r| r.dying.is_none()).collect();
        let current = self.refs.get(self.ref_current).and_then(|c| live_refs.iter().position(|r| r.uid == c.uid)).unwrap_or(0);
        let refs: Vec<(String, &[u8])> = live_refs.iter().map(|r| (r.name.clone(), r.bytes.as_slice())).collect();
        project::ProjectFile::new(
            active,
            layers,
            project::RefSettings {
                visible: self.ref_visible,
                opacity: self.ref_opacity,
                scale: self.ref_scale,
                offset: [self.ref_offset.x, self.ref_offset.y],
                current,
            },
            &refs,
            project::ExportPrefs {
                format: export::Format::ALL.iter().position(|f| *f == self.export_format).unwrap_or(1),
                scale: self.export_scale,
                transparent: self.export_transparent,
                crop: self.export_crop,
                video_secs: self.export_secs,
            },
            [self.canvas_size.x, self.canvas_size.y],
            project::AnimFile { len: self.timeline.len, ping_pong: self.timeline.mode == keys::Mode::PingPong },
        )
    }

    fn save(&mut self, ctx: &egui::Context, save_as: bool) {
        if self.io.busy {
            return;
        }
        self.io_kind = "guardar";
        let path = if save_as { None } else { self.file_path.clone() };
        self.io.save(ctx, self.to_file(), path, self.signature());
    }

    /// Abrir: si hay cambios sin guardar, el botón pide confirmar con un segundo clic.
    fn open(&mut self, ctx: &egui::Context, now: f64) {
        if self.io.busy {
            return;
        }
        if self.dirty() && self.label_for("abrir", "", now) != DISCARD {
            self.mark_for("abrir", DISCARD, now, 3.0);
            return;
        }
        self.soon.retain(|(k, _, _)| *k != "abrir");
        self.io_kind = "abrir";
        self.io.open(ctx, None);
    }

    /// Cambia el dibujo por el del proyecto: las capas viejas se pliegan y las nuevas se despliegan.
    fn apply_loaded(&mut self, ctx: &egui::Context, loaded: project::Loaded, path: std::path::PathBuf, now: f64) {
        let f = loaded.file;
        for l in &mut self.layers {
            l.dying.get_or_insert(now);
        }
        let base = self.layers.len();
        for lf in &f.layers {
            let uid = self.next_uid;
            self.next_uid += 1;
            let mut l = Layer::new(uid, &lf.name, now);
            l.visible = lf.visible;
            l.opacity = lf.opacity.clamp(0.0, 1.0);
            l.wiggle_amount = lf.wiggle_amount.clamp(0.0, 8.0);
            l.wiggle_fps = lf.wiggle_fps.clamp(2.0, 24.0);
            l.wiggle_variants = lf.wiggle_variants.clamp(2.0, MAX_FRAMES as f32);
            l.strokes = lf
                .strokes
                .iter()
                .filter(|st| st.points.len() >= 2)
                .map(|st| StrokeData {
                    points: st.points.chunks_exact(2).map(|c| pos2(c[0], c[1])).collect(),
                    color: Color32::from_rgba_premultiplied(st.color[0], st.color[1], st.color[2], st.color[3]),
                    width: st.width,
                    seed: st.seed,
                })
                .collect();
            l.fills = lf
                .fills
                .iter()
                .filter_map(|ff| {
                    let mask = fill::decode_mask(&ff.mask, ff.w, ff.h)?;
                    Some(fill::FillData {
                        color: Color32::from_rgba_premultiplied(ff.color[0], ff.color[1], ff.color[2], ff.color[3]),
                        w: ff.w,
                        h: ff.h,
                        mask: Arc::new(mask),
                        xf: geom::Affine::from_array(ff.xf),
                        tex: None,
                    })
                })
                .collect();
            l.keys = lf
                .keys
                .iter()
                .map(|k| {
                    let uid = self.next_uid;
                    self.next_uid += 1;
                    keys::Key {
                        uid,
                        t: k.t.max(0.0),
                        pose: geom::Pose { pos: vec2(k.pos[0], k.pos[1]), rot: k.rot, scale: k.scale.clamp(0.02, 50.0) },
                        ease: keys::Ease::from_index(k.ease),
                    }
                })
                .collect();
            keys::sort(&mut l.keys);
            l.pivot = lf.pivot.map(|p| pos2(p[0], p[1]));
            l.talk = Talk::ALL.get(lf.talk as usize).copied().unwrap_or_default();
            self.next_seed = self.next_seed.max(l.strokes.len() as u32 + 1);
            self.layers.push(l);
        }
        self.active = base + f.active.min(f.layers.len() - 1);
        self.next_seed = self.next_seed.wrapping_add(hash(now.to_bits() as u32));

        for r in &mut self.refs {
            r.dying.get_or_insert(now);
        }
        let rbase = self.refs.len();
        for d in loaded.refs {
            let uid = self.next_uid;
            self.next_uid += 1;
            let ci = egui::ColorImage::from_rgba_unmultiplied(d.size, &d.rgba);
            let tex = ctx.load_texture(format!("ref-{uid}"), ci, egui::TextureOptions::LINEAR);
            self.refs.push(RefImage {
                uid,
                name: d.name,
                tex,
                rgba: Arc::new(d.rgba),
                bytes: d.bytes,
                size: vec2(d.size[0] as f32, d.size[1] as f32),
                born: now,
                dying: None,
            });
        }
        let nref = self.refs.len() - rbase;
        if nref > 0 {
            self.ref_current = rbase + f.reference.current.min(nref - 1);
        }
        self.ref_visible = f.reference.visible;
        self.ref_opacity = f.reference.opacity.clamp(0.05, 1.0);
        self.ref_scale = f.reference.scale.clamp(0.2, 3.0);
        self.ref_offset = vec2(f.reference.offset[0], f.reference.offset[1]);
        self.ref_moving = false;

        self.export_format = export::Format::ALL.get(f.export.format).copied().unwrap_or(export::Format::Sheet);
        self.export_scale = f.export.scale.min(2);
        self.export_transparent = f.export.transparent;
        self.export_crop = f.export.crop;
        self.export_secs = if export::VIDEO_SECS.contains(&f.export.video_secs) { f.export.video_secs } else { 6 };
        self.canvas_size = vec2(f.canvas[0].clamp(CANVAS_MIN, CANVAS_MAX), f.canvas[1].clamp(CANVAS_MIN, CANVAS_MAX));
        self.canvas_pending = self.canvas_size;
        self.refit = true;
        self.timeline = keys::Timeline {
            len: f.anim.len.clamp(keys::LEN_MIN, keys::LEN_MAX),
            mode: if f.anim.ping_pong { keys::Mode::PingPong } else { keys::Mode::Loop },
        };
        self.phase = 0.0;
        self.sel_key = None;
        self.sel = None;
        if self.layers.iter().any(|l| l.dying.is_none() && l.animated()) {
            self.timeline_open = true;
        }

        self.current = None;
        self.erase_before = None;
        self.undo.clear();
        self.redo.clear();
        self.rename = None;
        self.layer_drag = None;
        self.file_path = Some(path);
        self.saved_sig = self.signature();
    }

    fn poll_project(&mut self, ctx: &egui::Context, now: f64) {
        while let Ok(m) = self.io.rx.try_recv() {
            self.io.busy = false;
            match m {
                project::Msg::Cancelled => self.close_after_save = false,
                project::Msg::Saved { path, sig } => {
                    self.file_path = Some(path);
                    self.saved_sig = sig;
                    self.mark("guardar", "Guardado", now);
                    if self.close_after_save {
                        self.allow_close = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                project::Msg::Opened { path, loaded } => {
                    self.apply_loaded(ctx, *loaded, path, now);
                    self.mark("abrir", "Abierto", now);
                }
                project::Msg::Failed(e) => {
                    self.close_after_save = false;
                    let what = if self.io_kind == "guardar" { "guardar" } else { "abrir" };
                    self.mark(self.io_kind, "No se pudo", now);
                    self.toast = Some((format!("No se pudo {what}: {e}"), now));
                }
            }
        }
    }

    /// Título de la ventana: nombre del proyecto y un punto si hay cambios sin guardar.
    fn sync_title(&mut self, ctx: &egui::Context) {
        let name = self
            .file_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Sin título".to_owned());
        let dot = if self.dirty() { " •" } else { "" };
        let title = format!("{name}{dot} · DrawAnimate");
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// Al cerrar con cambios sin guardar: cancela el cierre y pregunta en un aviso.
    fn guard_close(&mut self, ctx: &egui::Context, now: f64) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing.get_or_insert(now);
        }
    }

    pub(crate) fn live_layers(&self) -> usize {
        self.layers.iter().filter(|l| l.dying.is_none()).count()
    }

    /// El botón `key` muestra `text` un momento y luego vuelve a su texto normal.
    fn mark(&mut self, key: &'static str, text: &'static str, now: f64) {
        self.mark_for(key, text, now, 1.6);
    }

    fn mark_for(&mut self, key: &'static str, text: &'static str, now: f64, secs: f64) {
        self.soon.retain(|(k, _, _)| *k != key);
        self.soon.push((key, text, now + secs));
    }

    fn label_for(&self, key: &'static str, normal: &'static str, now: f64) -> &'static str {
        self.soon.iter().find(|(k, _, until)| *k == key && now < *until).map_or(normal, |(_, t, _)| t)
    }

    fn live_refs(&self) -> usize {
        self.refs.iter().filter(|r| r.dying.is_none()).count()
    }

    /// Recibe lo que cargó el hilo de referencias y crea las texturas.
    fn poll_refs(&mut self, ctx: &egui::Context, now: f64) {
        let dropped: Vec<std::path::PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        let (dans, imgs): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|p| project::is_project(p));
        if !imgs.is_empty() {
            self.ref_loader.load_paths(ctx, imgs);
        }
        if let Some(p) = dans.into_iter().next() {
            if !self.io.busy {
                self.io_kind = "abrir";
                self.io.open(ctx, Some(p));
            }
        }
        while let Ok(msg) = self.ref_loader.rx.try_recv() {
            match msg {
                reference::Msg::Picked(n) => {
                    self.ref_loader.pending = if self.ref_loader.pending == usize::MAX { n } else { self.ref_loader.pending + n };
                }
                reference::Msg::Image(d) => {
                    self.ref_loader.pending = self.ref_loader.pending.saturating_sub(1);
                    let uid = self.next_uid;
                    self.next_uid += 1;
                    let ci = egui::ColorImage::from_rgba_unmultiplied(d.size, &d.rgba);
                    let tex = ctx.load_texture(format!("ref-{uid}"), ci, egui::TextureOptions::LINEAR);
                    let first = self.live_refs() == 0;
                    self.refs.push(RefImage {
                        uid,
                        name: d.name,
                        tex,
                        rgba: Arc::new(d.rgba),
                        bytes: d.bytes,
                        size: vec2(d.size[0] as f32, d.size[1] as f32),
                        born: now,
                        dying: None,
                    });
                    // la primera que llega se muestra; las demás esperan en las miniaturas
                    if first {
                        self.ref_current = self.refs.len() - 1;
                        self.ref_visible = true;
                    }
                    if self.ref_loader.pending == 0 {
                        self.mark("ref", "Lista", now);
                    }
                }
                reference::Msg::Failed(e) => {
                    self.ref_loader.pending = self.ref_loader.pending.saturating_sub(1);
                    self.ref_error = Some((e, now));
                    self.mark("ref", "No se pudo abrir", now);
                }
            }
        }
        // quitar las que terminaron de irse
        let mut i = 0;
        while i < self.refs.len() {
            if self.refs[i].dying.is_some_and(|d| now - d > 0.6) {
                self.refs.remove(i);
                if self.ref_current > i || self.ref_current >= self.refs.len() {
                    self.ref_current = self.ref_current.saturating_sub(1);
                }
            } else {
                i += 1;
            }
        }
    }

    fn remove_ref(&mut self, i: usize, now: f64) {
        self.refs[i].dying = Some(now);
        if self.ref_current == i {
            let pick = (0..self.refs.len())
                .filter(|&j| j != i && self.refs[j].dying.is_none())
                .min_by_key(|&j| (j as i64 - i as i64).abs());
            if let Some(j) = pick {
                self.ref_current = j;
            }
        }
        if self.live_refs() == 0 {
            self.ref_moving = false;
        }
    }

    fn layer_idx(&self, uid: u64) -> Option<usize> {
        self.layers.iter().position(|l| l.uid == uid)
    }

    /// Mueve todo el dibujo (al cambiar el tamaño del lienzo se recentra).
    fn shift_all(&mut self, d: Vec2) {
        fn shift_content(c: &mut Content, d: Vec2) {
            c.strokes.iter_mut().for_each(|st| st.points.iter_mut().for_each(|p| *p += d));
            c.fills.iter_mut().for_each(|f| f.xf = geom::Affine::translate(d).then_after(f.xf));
        }
        fn shift_anim(a: &mut AnimState, d: Vec2) {
            if let Some(p) = &mut a.pivot {
                *p += d;
            }
        }
        for l in &mut self.layers {
            let mut c = Content { strokes: std::mem::take(&mut l.strokes), fills: std::mem::take(&mut l.fills) };
            shift_content(&mut c, d);
            l.set_content(c);
            if let Some(p) = &mut l.pivot {
                *p += d;
            }
        }
        for a in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            match a {
                Action::Added { stroke, .. } => stroke.points.iter_mut().for_each(|p| *p += d),
                Action::Content { before, after, .. } => {
                    shift_content(before, d);
                    shift_content(after, d);
                }
                Action::Anim { before, after, .. } => {
                    shift_anim(before, d);
                    shift_anim(after, d);
                }
                Action::Cleared { layers } => layers.iter_mut().for_each(|(_, c, a)| {
                    shift_content(c, d);
                    shift_anim(a, d);
                }),
                Action::Resized { .. } => {}
            }
        }
    }

    fn apply_resize(&mut self, to: Vec2) {
        let d = (to - self.canvas_size) * 0.5;
        self.canvas_size = to;
        self.shift_all(d);
    }

    /// Cambia el tamaño del lienzo (se puede deshacer).
    fn resize_canvas(&mut self, to: Vec2) {
        let to = vec2(to.x.clamp(CANVAS_MIN, CANVAS_MAX).round(), to.y.clamp(CANVAS_MIN, CANVAS_MAX).round());
        if to == self.canvas_size {
            return;
        }
        let from = self.canvas_size;
        self.apply_resize(to);
        self.undo.push(Action::Resized { from, to });
        self.redo.clear();
        self.refit = true;
    }

    fn do_undo(&mut self) {
        let Some(a) = self.undo.pop() else { return };
        self.sel = None;
        match &a {
            Action::Added { layer, .. } => {
                if let Some(i) = self.layer_idx(*layer) {
                    self.layers[i].strokes.pop();
                }
            }
            Action::Content { layer, before, .. } => {
                if let Some(i) = self.layer_idx(*layer) {
                    self.layers[i].set_content(before.clone());
                }
            }
            Action::Anim { layer, before, .. } => {
                if let Some(i) = self.layer_idx(*layer) {
                    self.layers[i].keys = before.keys.clone();
                    self.layers[i].pivot = before.pivot;
                }
            }
            Action::Cleared { layers } => {
                for (uid, c, a) in layers {
                    if let Some(i) = self.layer_idx(*uid) {
                        self.layers[i].set_content(c.clone());
                        self.layers[i].keys = a.keys.clone();
                        self.layers[i].pivot = a.pivot;
                    }
                }
            }
            Action::Resized { from, .. } => {
                // el historial se desplaza dentro de apply_resize: sacar `a` antes evita moverla dos veces
                let from = *from;
                self.apply_resize(from);
                self.refit = true;
            }
        }
        self.redo.push(a);
    }

    fn do_redo(&mut self) {
        let Some(a) = self.redo.pop() else { return };
        self.sel = None;
        match &a {
            Action::Added { layer, stroke } => {
                if let Some(i) = self.layer_idx(*layer) {
                    self.layers[i].strokes.push(stroke.clone());
                }
            }
            Action::Content { layer, after, .. } => {
                if let Some(i) = self.layer_idx(*layer) {
                    self.layers[i].set_content(after.clone());
                }
            }
            Action::Anim { layer, after, .. } => {
                if let Some(i) = self.layer_idx(*layer) {
                    self.layers[i].keys = after.keys.clone();
                    self.layers[i].pivot = after.pivot;
                }
            }
            Action::Cleared { layers } => {
                for (uid, _, _) in layers {
                    if let Some(i) = self.layer_idx(*uid) {
                        let l = &mut self.layers[i];
                        l.strokes.clear();
                        l.fills.clear();
                        l.keys.clear();
                        l.pivot = None;
                    }
                }
            }
            Action::Resized { to, .. } => {
                let to = *to;
                self.apply_resize(to);
                self.refit = true;
            }
        }
        self.undo.push(a);
    }

    fn clear_all(&mut self) {
        if self.layers.iter().all(|l| l.is_empty() && l.keys.is_empty()) {
            return;
        }
        let snapshot: Vec<(u64, Content, AnimState)> =
            self.layers.iter().map(|l| (l.uid, l.content(), l.anim_state())).collect();
        for l in &mut self.layers {
            l.strokes.clear();
            l.fills.clear();
            l.keys.clear();
            l.pivot = None;
        }
        self.sel = None;
        self.sel_key = None;
        self.file_path = None;
        self.undo.push(Action::Cleared { layers: snapshot });
        self.redo.clear();
    }

    /// Guarda en el historial un cambio de lo dibujado (si de verdad cambió algo).
    fn push_content(&mut self, uid: u64, before: Content) {
        if let Some(i) = self.layer_idx(uid) {
            let after = self.layers[i].content();
            if !before.same(&after) {
                self.undo.push(Action::Content { layer: uid, before, after });
                self.redo.clear();
            }
        }
    }

    /// Guarda en el historial un cambio de claves o pivote.
    fn push_anim(&mut self, uid: u64, before: AnimState) {
        if let Some(i) = self.layer_idx(uid) {
            let after = self.layers[i].anim_state();
            if before != after {
                self.undo.push(Action::Anim { layer: uid, before, after });
                self.redo.clear();
            }
        }
    }

    /// Tiempo actual de la línea de tiempo (segundos, 0..duración).
    fn anim_t(&self) -> f32 {
        self.timeline.time_at(self.phase)
    }

    fn any_animated(&self) -> bool {
        self.layers.iter().any(|l| l.dying.is_none() && l.visible && l.animated())
    }

    fn canvas_center(&self) -> Pos2 {
        (self.canvas_size * 0.5).to_pos2()
    }

    /// Transformación de la capa `i` (de sus coordenadas al lienzo) ahora mismo.
    fn layer_m(&self, i: usize) -> geom::Affine {
        self.layers[i].matrix(self.anim_t(), self.canvas_center())
    }

    fn set_tool(&mut self, tool: Tool) {
        if self.tool != tool {
            self.sel = None;
            self.lasso.clear();
        }
        self.tool = tool;
        self.ref_moving = false;
        if tool == Tool::Pose {
            self.timeline_open = true;
        }
    }

    /// Guarda las preferencias (tema, ventana, pincel…) un momento después de cambiar.
    fn persist_settings(&mut self, ctx: &egui::Context, now: f64) {
        let (outer, inner, maxi, mon) =
            ctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect, i.viewport().maximized, i.viewport().monitor_size));
        // en Windows a veces dice "maximizada" sin estarlo: solo se cree si de verdad llena la pantalla
        let maxi = match (maxi, outer, mon) {
            (Some(true), Some(o), Some(m)) => Some(o.width() >= m.x - 4.0 && o.height() >= m.y - 80.0),
            _ => Some(false),
        };
        let mut cur = settings::Settings {
            dark: self.dark,
            width: self.width,
            eraser: self.eraser,
            stabilizer: self.stabilizer,
            onion: self.onion,
            window: self.saved_settings.window,
            maximized: maxi.unwrap_or(false),
            install_asked: self.saved_settings.install_asked,
        };
        if let (Some(o), Some(i), false) = (outer, inner, cur.maximized) {
            cur.window = Some([o.min.x, o.min.y, i.width(), i.height()]);
        }
        if cur != self.saved_settings {
            let at = *self.settings_changed.get_or_insert(now);
            if now - at > 0.8 {
                settings::save(&cur);
                self.saved_settings = cur;
                self.settings_changed = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(900));
            }
        }
    }

    fn animate_view(&mut self, to_zoom: f32, to_pan: Vec2, now: f64) {
        self.view_anim = Some(ViewAnim { from_zoom: self.zoom, from_pan: self.pan, to_zoom, to_pan, start: now });
    }
}

// ---------------------------------------------------------------- temblor

pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

fn rnd(seed: u32, variant: u32, k: u32, axis: u32) -> f32 {
    let h = hash(seed ^ hash(variant.wrapping_mul(7919) ^ hash(k.wrapping_mul(31) ^ axis)));
    (h as f32 / u32::MAX as f32) * 2.0 - 1.0
}

/// Desplaza los puntos con ruido suave a lo largo del trazo (determinista → bucle perfecto).
pub fn wiggle_points(s: &StrokeData, variant: usize, amount: f32) -> Vec<Pos2> {
    if amount <= 0.0 {
        return s.points.clone();
    }
    const SPACING: f32 = 14.0;
    let v = variant as u32;
    let mut out = Vec::with_capacity(s.points.len());
    // trazos cerrados (círculos, rectángulos…): el ruido da la vuelta completa y empalma
    let n = s.points.len();
    let closed = n > 3 && (s.points[0] - s.points[n - 1]).length() < 0.01;
    let (spacing, wrap) = if closed {
        let total: f32 = s.points.windows(2).map(|w| (w[1] - w[0]).length()).sum();
        let k = (total / SPACING).round().max(3.0);
        (total / k, k as u32)
    } else {
        (SPACING, u32::MAX)
    };
    let mut dist = 0.0;
    for (i, p) in s.points.iter().enumerate() {
        if i > 0 {
            dist += (*p - s.points[i - 1]).length();
        }
        let t = dist / spacing;
        let k = t.floor() as u32;
        let f = t.fract();
        let f = f * f * (3.0 - 2.0 * f);
        let (k0, k1) = if closed { (k % wrap, (k + 1) % wrap) } else { (k, k + 1) };
        let dx = rnd(s.seed, v, k0, 0) * (1.0 - f) + rnd(s.seed, v, k1, 0) * f;
        let dy = rnd(s.seed, v, k0, 1) * (1.0 - f) + rnd(s.seed, v, k1, 1) * f;
        out.push(*p + vec2(dx, dy) * amount);
    }
    if closed {
        out[n - 1] = out[0];
    }
    out
}

pub fn paint_stroke(painter: &egui::Painter, pts: &[Pos2], width: f32, color: Color32) {
    if pts.is_empty() {
        return;
    }
    if pts.len() == 1 {
        painter.circle_filled(pts[0], width * 0.5, color);
        return;
    }
    painter.add(egui::Shape::line(pts.to_vec(), Stroke::new(width, color)));
    if width > 2.5 {
        let step = if width > 10.0 { 1 } else { 2 };
        for p in pts.iter().step_by(step) {
            painter.circle_filled(*p, width * 0.5, color);
        }
        painter.circle_filled(*pts.last().unwrap(), width * 0.5, color);
    }
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 < 1e-6 {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

pub fn stroke_hit(s: &StrokeData, p: Pos2, radius: f32) -> bool {
    let r = radius + s.width * 0.5;
    if s.points.len() == 1 {
        return (s.points[0] - p).length() <= r;
    }
    s.points.windows(2).any(|w| dist_to_segment(p, w[0], w[1]) <= r)
}

// ---------------------------------------------------------------- ciclo principal

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.now = now;
        let start = *self.start.get_or_insert(now);

        // tema animado (claro ↔ oscuro en .45 s)
        let dark_t = anim(&ctx, Id::unique("theme"), if self.dark { 1.0 } else { 0.0 }, 0.45, Curve::Ease);
        let t = theme::tokens(dark_t);
        if (dark_t - self.last_dark_t).abs() > 1e-4 {
            theme::apply_style(&ctx, &t, dark_t > 0.5);
            self.last_dark_t = dark_t;
        }

        // atajos (no mientras se escribe un nombre)
        let mut file_cmd = None;
        let mut tool_cmd = None;
        let mut key_cmd: Option<&str> = None;
        if !ctx.egui_wants_keyboard_input() && self.rename.is_none() {
            ctx.input_mut(|i| {
                if i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::S) {
                    file_cmd = Some(2);
                }
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::S) {
                    file_cmd = Some(1);
                }
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::O) {
                    file_cmd = Some(0);
                }
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z) {
                    self.do_undo();
                }
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y) {
                    self.do_redo();
                }
                for (k, tool) in TOOL_KEYS {
                    if i.consume_key(egui::Modifiers::NONE, k) {
                        tool_cmd = Some(tool);
                    }
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::Space) {
                    self.playing = !self.playing;
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::T) {
                    self.talking = !self.talking;
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::K) {
                    key_cmd = Some("add");
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::Delete) || i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace) {
                    key_cmd = Some("delete");
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                    key_cmd = Some("prev");
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                    key_cmd = Some("next");
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::Home) {
                    key_cmd = Some("home");
                }
                if self.sel.is_some() && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                    self.sel = None;
                }
            });
        }
        if let Some(tool) = tool_cmd {
            self.set_tool(tool);
        }
        match key_cmd {
            Some("delete") => {
                if !self.delete_selection() {
                    self.delete_key();
                }
            }
            Some("add") => self.add_key_here(),
            Some("prev") => self.step_time(-1.0),
            Some("next") => self.step_time(1.0),
            Some("home") => {
                self.playing = false;
                self.phase = 0.0;
            }
            _ => {}
        }

        // reloj de la animación: avanza solo mientras se reproduce y hay capas animadas
        if self.playing && self.any_animated() {
            let dt = ctx.input(|i| i.stable_dt).min(0.1);
            self.phase = (self.phase + dt).rem_euclid(self.timeline.cycle().max(1e-3));
            ctx.request_repaint();
        }
        self.persist_settings(&ctx, now);

        // entrada escalonada: primero llega el contenedor, después el resto
        let intro = |delay: f32| since(&ctx, start, delay, 0.7, Curve::Content);

        match file_cmd {
            Some(0) => self.open(&ctx, now),
            Some(1) => self.save(&ctx, false),
            Some(2) => self.save(&ctx, true),
            _ => {}
        }
        if self.flyout != Some(panels::Flyout::Canvas) {
            self.canvas_pending = self.canvas_size;
        }
        self.poll_refs(&ctx, now);
        self.poll_project(&ctx, now);
        self.guard_close(&ctx, now);
        self.sync_title(&ctx);

        self.top_bar(ui, &t, now, intro(0.0));
        self.tool_dock(ui, &t, intro(0.08));
        self.layers_panel(ui, &t, now, intro(0.16));
        self.rail(ui, &t, intro(0.2));
        self.canvas(ui, &t, now, intro(0.24));

        self.poll_export(now);
        self.export_popover(&ctx, &t, now);
        self.update_notice(&ctx, &t, now);
        self.install_notice(&ctx, &t, now);
        self.shape_picker(&ctx, &t);
        self.flyout_panel(&ctx, &t, now);
        self.ref_focus(&ctx, &t);
        self.rename_modal(&ctx, &t);
        self.close_notice(&ctx, &t, now);
        self.toast_notice(&ctx, &t, now);

        // capas que terminaron de irse
        let mut i = 0;
        while i < self.layers.len() {
            if self.layers[i].dying.is_some_and(|d| now - d > 0.75) {
                self.layers.remove(i);
                if self.active > i || self.active >= self.layers.len() {
                    self.active = self.active.saturating_sub(1);
                }
            } else {
                i += 1;
            }
        }

        if let Some(next) = self.soon.iter().map(|(_, _, u)| *u).filter(|u| *u > now).reduce(f64::min) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(next - now));
        }
        // redibujar solo cuando de verdad cambia un frame del temblor (no 60 veces por segundo),
        // y solo si hay trazos visibles que tiemblen
        if self.playing {
            let next = self
                .layers
                .iter()
                .filter(|l| l.visible && l.dying.is_none() && !l.strokes.is_empty() && l.wiggle_amount > 0.0)
                .map(|l| {
                    let f = l.wiggle_fps.max(1.0) as f64;
                    ((now * f).floor() + 1.0) / f - now
                })
                .fold(f64::INFINITY, f64::min);
            if next.is_finite() {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(next.max(0.002)));
            }
        }
    }
}

// ---------------------------------------------------------------- actualización

impl App {
    /// Aviso de versión nueva: baja desde arriba con rebote; el texto cruza de
    /// "Descargando…" a "lista" y el botón Reiniciar aparece en su lugar.
    fn update_notice(&mut self, ctx: &egui::Context, t: &Tok, now: f64) {
        let state = self.update.lock().map(|s| s.clone()).unwrap_or(updater::State::Idle);
        match &state {
            updater::State::Downloading(v) => self.update_shown = Some((v.clone(), false, self.update_shown.as_ref().map_or(now, |x| x.2))),
            updater::State::Ready(v) => self.update_shown = Some((v.clone(), true, self.update_shown.as_ref().map_or(now, |x| x.2))),
            _ => {}
        }
        let Some((ver, ready, since_t)) = self.update_shown.clone() else { return };
        let k = since(ctx, since_t, 0.0, 0.7, Curve::Panel);
        let screen = ctx.content_rect();
        egui::Area::new(Id::unique("update-notice"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos2(screen.center().x, 92.0 - 30.0 * (1.0 - k)))
            .show(ctx, |ui| {
                ui.multiply_opacity(k.clamp(0.0, 1.0));
                tray_frame(t, 28, egui::Margin { left: 18, right: 8, top: 8, bottom: 8 }).show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        let text = if ready { format!("La versión {ver} está lista") } else { format!("Descargando la versión {ver}…") };
                        let w = ui.painter().layout_no_wrap(text.clone(), medium(13.5), t.ink).size().x;
                        let (r, _) = ui.allocate_exact_size(vec2(w.max(230.0), 40.0), Sense::hover());
                        paint_swap(ui, ui.painter(), Id::unique("upd-text"), &text, r.left_center(), Align2::LEFT_CENTER, medium(13.5), t.ink);
                        let label = if ready { "Reiniciar" } else { "Espera" };
                        if pill(ui, t, Id::unique("upd-btn"), None, label, Kind::Primary, ready).clicked() {
                            updater::restart();
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
            });
    }
}

/// Tarjeta «Instálalo en tu PC».
#[derive(Clone, PartialEq)]
enum InstallCard {
    Hidden,
    /// desde cuándo se ve (se fija al primer frame)
    Ask(Option<f64>),
    Working(f64),
    Done(f64, String),
}

impl App {
    fn install_notice(&mut self, ctx: &egui::Context, t: &Tok, now: f64) {
        if let Some(rx) = &self.install_job {
            if let Ok(res) = rx.try_recv() {
                self.install_job = None;
                let since_t = match self.install_card { InstallCard::Working(s) => s, _ => now };
                let msg = match res {
                    Ok(()) => "Listo: ya está en tu escritorio y en el menú Inicio".to_string(),
                    Err(e) => e,
                };
                self.install_card = InstallCard::Done(since_t, msg);
                let _ = now;
                self.install_done_at = Some(now);
            }
        }
        if let InstallCard::Ask(None) = self.install_card {
            self.install_card = InstallCard::Ask(Some(now + 1.2));
        }
        let (since_t, text, sub, buttons) = match &self.install_card {
            InstallCard::Hidden => (None, String::new(), "", 0),
            InstallCard::Ask(s) => (*s, "Instálalo en tu PC".to_string(), "Así lo abres desde el escritorio o buscándolo en Inicio", 2),
            InstallCard::Working(s) => (Some(*s), "Instalando…".to_string(), "Un momento", 0),
            InstallCard::Done(s, m) => (Some(*s), m.clone(), "", 1),
        };
        let open = since_t.is_some();
        // se va sola un rato después de terminar
        if let Some(d) = self.install_done_at {
            if now - d > 5.0 {
                self.install_card = InstallCard::Hidden;
                self.install_done_at = None;
            }
        }
        let k_open = anim_bool(ctx, Id::unique("inst-open"), open && since_t.is_some_and(|s| now >= s), (0.7, Curve::Panel), (0.3, Curve::EaseIn));
        if since_t.is_some_and(|s| now < s) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(since_t.unwrap() - now));
        }
        if k_open <= 0.005 {
            return;
        }
        let screen = ctx.content_rect();
        let y = if self.update_shown.is_some() { 150.0 } else { 92.0 };
        egui::Area::new(Id::unique("install-notice"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos2(screen.center().x, y - 30.0 * (1.0 - k_open)))
            .show(ctx, |ui| {
                ui.multiply_opacity(k_open.clamp(0.0, 1.0));
                tray_frame(t, 28, egui::Margin { left: 14, right: 8, top: 8, bottom: 8 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_height(44.0);
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (ir, _) = ui.allocate_exact_size(vec2(36.0, 44.0), Sense::hover());
                        ui.painter().circle_filled(ir.center(), 18.0, t.fill);
                        icon(ui.painter(), Icon::Download, ir.center(), 18.0, t.ink);
                        let w = ui.painter().layout_no_wrap(text.clone(), medium(13.5), t.ink).size().x
                            .max(ui.painter().layout_no_wrap(sub.to_string(), regular(12.0), t.mut_).size().x);
                        let (r, _) = ui.allocate_exact_size(vec2(w.max(200.0) + 8.0, 44.0), Sense::hover());
                        let ty = if sub.is_empty() { r.center().y } else { r.center().y - 8.0 };
                        paint_swap(ui, ui.painter(), Id::unique("inst-t"), &text, pos2(r.left() + 4.0, ty), Align2::LEFT_CENTER, medium(13.5), t.ink);
                        if !sub.is_empty() {
                            paint_swap(ui, ui.painter(), Id::unique("inst-s"), sub, pos2(r.left() + 4.0, r.center().y + 10.0), Align2::LEFT_CENTER, regular(12.0), t.mut_);
                        }
                        if buttons == 2 {
                            if pill(ui, t, Id::unique("inst-no"), None, "Ahora no", Kind::Ghost, true).clicked() {
                                self.install_card = InstallCard::Hidden;
                                self.mark_install_asked();
                            }
                            if pill(ui, t, Id::unique("inst-yes"), Some(Icon::Download), "Instalar", Kind::Primary, true).clicked() {
                                self.install_card = InstallCard::Working(now);
                                self.mark_install_asked();
                                let (tx, rx) = std::sync::mpsc::channel();
                                let c = ctx.clone();
                                std::thread::spawn(move || {
                                    let _ = tx.send(install::install());
                                    c.request_repaint();
                                });
                                self.install_job = Some(rx);
                            }
                        } else if buttons == 1 && pill(ui, t, Id::unique("inst-ok"), None, "Cerrar", Kind::Soft, true).clicked() {
                            self.install_card = InstallCard::Hidden;
                            self.install_done_at = None;
                        }
                    });
                });
            });
    }

    fn mark_install_asked(&mut self) {
        let mut s = settings::load();
        s.install_asked = true;
        settings::save(&s);
        self.saved_settings.install_asked = true;
    }

    /// "Tienes cambios sin guardar": baja con rebote cuando se intenta cerrar.
    fn close_notice(&mut self, ctx: &egui::Context, t: &Tok, now: f64) {
        let open = self.closing.is_some();
        let k = anim_bool(ctx, Id::unique("close-n"), open, (0.6, Curve::Panel), (0.25, Curve::EaseIn));
        if k <= 0.005 {
            return;
        }
        let screen = ctx.content_rect();
        // velo suave detrás
        ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, Id::unique("close-veil")))
            .rect_filled(screen, 0.0, Color32::BLACK.gamma_multiply(0.18 * k.clamp(0.0, 1.0)));
        egui::Area::new(Id::unique("close-notice"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos2(screen.center().x, 96.0 - 30.0 * (1.0 - k)))
            .show(ctx, |ui| {
                ui.multiply_opacity(k.clamp(0.0, 1.0));
                tray_frame(t, 28, egui::Margin { left: 20, right: 8, top: 8, bottom: 8 }).show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let busy = self.io.busy && self.io_kind == "guardar";
                        let text = if busy { "Guardando…" } else { "Tienes cambios sin guardar" };
                        let (r, _) = ui.allocate_exact_size(vec2(210.0, 40.0), Sense::hover());
                        paint_swap(ui, ui.painter(), Id::unique("close-t"), text, r.left_center(), Align2::LEFT_CENTER, medium(13.5), t.ink);
                        if pill(ui, t, Id::unique("close-cancel"), None, "Seguir", Kind::Ghost, open && !busy).clicked() {
                            self.closing = None;
                        }
                        if pill(ui, t, Id::unique("close-discard"), None, "Salir sin guardar", Kind::Soft, open && !busy).clicked() {
                            self.allow_close = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if pill(ui, t, Id::unique("close-save"), Some(Icon::Save), "Guardar y salir", Kind::Primary, open && !busy)
                            .clicked()
                        {
                            self.close_after_save = true;
                            self.closing = None;
                            self.save(ctx, false);
                        }
                    });
                });
            });
        if open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.closing = None;
        }
        let _ = now;
    }

    /// Aviso corto (errores al abrir/guardar); se va solo.
    fn toast_notice(&mut self, ctx: &egui::Context, t: &Tok, now: f64) {
        let Some((text, at)) = self.toast.clone() else { return };
        let k_in = since(ctx, at, 0.0, 0.6, Curve::Panel);
        let k_out = since(ctx, at + 4.5, 0.0, 0.3, Curve::EaseIn);
        if now > at + 4.8 {
            self.toast = None;
            return;
        }
        let k = k_in * (1.0 - k_out);
        let screen = ctx.content_rect();
        egui::Area::new(Id::unique("toast"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos2(screen.center().x, 96.0 - 30.0 * (1.0 - k)))
            .show(ctx, |ui| {
                ui.multiply_opacity(k.clamp(0.0, 1.0));
                tray_frame(t, 24, egui::Margin::symmetric(20, 14)).show(ui, |ui| {
                    ui.label(egui::RichText::new(text).font(medium(13.5)).color(t.ink));
                });
            });
    }
}

// ---------------------------------------------------------------- barras

/// Fila con título, ayuda e interruptor (la perilla rebota).
fn switch_row(ui: &mut egui::Ui, t: &Tok, id: Id, title: &str, sub: &str, value: &mut bool) {
    let ctx = ui.ctx().clone();
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 58.0), Sense::click());
    let hov = anim_bool(&ctx, id.with("h"), resp.hovered(), (0.3, Curve::Ease), (0.3, Curve::Ease));
    let p = ui.painter();
    p.rect_filled(r, 18.0, t.fill.lerp_to_gamma(t.ink_on_tray(0.12), hov * 0.6));
    p.text(r.left_center() + vec2(16.0, -9.0), Align2::LEFT_CENTER, title, medium(13.5), t.ink);
    p.text(r.left_center() + vec2(16.0, 10.0), Align2::LEFT_CENTER, sub, regular(12.0), t.mut_);
    let sw = Rect::from_center_size(pos2(r.right() - 36.0, r.center().y), vec2(46.0, 28.0));
    let k = anim(&ctx, id.with("k"), if *value { 1.0 } else { 0.0 }, 0.55, Curve::Bounce);
    let kc = k.clamp(0.0, 1.0);
    p.rect_filled(sw, 14.0, t.ink_on_tray(0.18).lerp_to_gamma(t.ink, kc));
    let kx = sw.left() + 14.0 + k * (sw.width() - 28.0);
    p.circle_filled(pos2(kx, sw.center().y), 10.5, t.tray);
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        *value = !*value;
    }
}

/// Contenedor cuya altura se anima cuando cambia lo de adentro (nada aparece de golpe).
fn grow(ui: &mut egui::Ui, id: Id, add: impl FnOnce(&mut egui::Ui)) {
    let ctx = ui.ctx().clone();
    let w = ui.available_width();
    let top = ui.cursor().min;
    let prev: Option<f32> = ctx.data(|d| d.get_temp(id));
    let shown = prev.map(|h| anim(&ctx, id.with("h"), h, 0.5, Curve::Height));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(top, vec2(w, 4000.0)))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    if let Some(sh) = shown {
        let clip = Rect::from_min_max(pos2(top.x - 12.0, top.y - 12.0), pos2(top.x + w + 12.0, top.y + sh + 14.0));
        child.set_clip_rect(clip.intersect(ui.clip_rect()));
    }
    add(&mut child);
    let h = child.min_rect().height();
    ctx.data_mut(|d| d.insert_temp(id, h));
    ui.allocate_exact_size(vec2(w, shown.unwrap_or(h)), Sense::hover());
}

fn tray_frame(t: &Tok, radius: u8, margin: egui::Margin) -> egui::Frame {
    egui::Frame::new()
        .fill(t.tray)
        .stroke(Stroke::new(1.0, t.rule))
        .corner_radius(radius)
        .shadow(t.soft_shadow(0.0))
        .inner_margin(margin)
}

impl App {
    fn top_bar(&mut self, root: &mut egui::Ui, t: &Tok, now: f64, intro: f32) {
        egui::Panel::top("top")
            .show_separator_line(false)
            .exact_size(84.0)
            .frame(egui::Frame::new().fill(t.bg).inner_margin(egui::Margin { left: 22, right: 22, top: 16, bottom: 12 }))
            .show(root, |ui| {
                ui.multiply_opacity(intro);
                let full = ui.max_rect();

                // marca
                ui.horizontal_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                    ui.painter().add(t.knob_shadow().as_shape(r, 10.0));
                    if let Some(logo) = &self.logo {
                        ui.painter().image(
                            logo.id(),
                            r,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new("DrawAnimate").font(semi(17.0)).color(t.ink));
                        ui.add_space(-8.0);
                        ui.label(egui::RichText::new(concat!("by niocat · v", env!("CARGO_PKG_VERSION"))).font(regular(12.5)).color(t.mut_));
                    });
                });

                // bandeja central (archivo + historial)
                let tray_rect = Rect::from_center_size(full.center(), vec2(self.tray_w, 56.0));
                let resp = ui.scope_builder(UiBuilder::new().max_rect(tray_rect), |ui| {
                    tray_frame(t, 28, egui::Margin::symmetric(8, 8)).show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let l = self.label_for("nuevo", "Nuevo", now);
                            if pill(ui, t, Id::unique("b-nuevo"), Some(Icon::FileNew), l, Kind::Ghost, true)
                                .on_hover_text("Borra el dibujo (se puede deshacer)")
                                .clicked()
                            {
                                self.clear_all();
                            }
                            let busy_open = self.io.busy && self.io_kind == "abrir";
                            let l = if busy_open { "Abriendo…" } else { self.label_for("abrir", "Abrir", now) };
                            if pill(ui, t, Id::unique(("b", "abrir")), Some(Icon::Folder), l, Kind::Ghost, true)
                                .on_hover_text("Abrir un proyecto .dan · Ctrl+O")
                                .clicked()
                            {
                                self.open(ui.ctx(), now);
                            }
                            let busy_save = self.io.busy && self.io_kind == "guardar";
                            let l = if busy_save { "Guardando…" } else { self.label_for("guardar", "Guardar", now) };
                            let tip = match &self.file_path {
                                Some(p) => format!("Guardar en {} · Ctrl+S\nGuardar como… · Ctrl+Shift+S", p.display()),
                                None => "Guardar el proyecto (.dan) · Ctrl+S".to_owned(),
                            };
                            let r = pill(ui, t, Id::unique(("b", "guardar")), Some(Icon::Save), l, Kind::Ghost, true).on_hover_text(tip);
                            if r.clicked() {
                                self.save(ui.ctx(), false);
                            }
                            if r.secondary_clicked() {
                                self.save(ui.ctx(), true);
                            }
                            let l = match self.ref_loader.pending {
                                0 => self.label_for("ref", "Referencia", now),
                                usize::MAX => "Eligiendo…",
                                _ => "Cargando…",
                            };
                            if pill(ui, t, Id::unique(("b", "ref")), Some(Icon::Image), l, Kind::Ghost, true)
                                .on_hover_text("Imágenes para calcar encima (no se exportan).\nTambién puedes arrastrarlas a la ventana.")
                                .clicked()
                            {
                                self.ref_loader.pick(ui.ctx());
                            }
                            vdivider(ui, t, 40.0);
                            let (cu, cr) = (!self.undo.is_empty(), !self.redo.is_empty());
                            if round_icon(ui, t, Id::unique("b-undo"), Icon::Undo, 40.0, cu)
                                .on_hover_text("Deshacer · Ctrl+Z")
                                .clicked()
                            {
                                self.do_undo();
                            }
                            if round_icon(ui, t, Id::unique("b-redo"), Icon::Redo, 40.0, cr)
                                .on_hover_text("Rehacer · Ctrl+Y")
                                .clicked()
                            {
                                self.do_redo();
                            }
                        });
                    })
                });
                let measured = resp.response.rect.width();
                if (measured - self.tray_w).abs() > 0.5 {
                    self.tray_w = measured;
                    ui.ctx().request_repaint();
                }

                // derecha: tema + exportar
                let right = Rect::from_min_max(pos2(full.right() - 320.0, full.top()), full.max);
                ui.scope_builder(
                    UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(egui::Align::Center)),
                    |ui| {
                        let l = if self.exporter.busy { "Exportando…" } else { self.label_for("export", "Exportar", now) };
                        let r = pill(ui, t, Id::unique("b-export"), Some(Icon::Download), l, Kind::Primary, true)
                            .on_hover_text("Secuencia PNG, tira, GIF, APNG o MP4");
                        self.export_btn = r.rect;
                        if r.clicked() {
                            self.export_open = !self.export_open;
                        }
                        ui.add_space(6.0);
                        theme_switch(ui, t, Id::unique("theme-switch"), &mut self.dark).on_hover_text("Claro / oscuro");
                    },
                );
            });
    }

    /// Al elegir Formas, sale a la derecha del botón una bandejita con línea / rectángulo / círculo.
    fn shape_picker(&mut self, ctx: &egui::Context, t: &Tok) {
        let open = self.tool == Tool::Shape;
        let k = anim_bool(ctx, Id::unique("shape-pick"), open, (0.5, Curve::Bounce), (0.2, Curve::EaseIn));
        if k <= 0.01 || self.shape_btn == Rect::NOTHING {
            return;
        }
        let pos = pos2(self.shape_btn.right() + 22.0 - 10.0 * (1.0 - k), self.shape_btn.center().y);
        egui::Area::new(Id::unique("shape-pick-area"))
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_CENTER)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                ui.multiply_opacity(k.clamp(0.0, 1.0));
                tray_frame(t, 26, egui::Margin::same(6)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let sel = tools::ShapeKind::ALL.iter().position(|s| s.0 == self.shape).unwrap_or(0) as f32;
                        let x = anim(ctx, Id::unique("shape-ind"), sel, 0.45, Curve::BounceSoft);
                        let top = ui.cursor().min;
                        ui.painter().rect_filled(Rect::from_min_size(pos2(top.x + x * 44.0, top.y), vec2(40.0, 40.0)), 20.0, t.ink);
                        for (i, (kind, ic, tip)) in tools::ShapeKind::ALL.iter().enumerate() {
                            let (r, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
                            let close = (1.0 - (x - i as f32).abs()).clamp(0.0, 1.0);
                            icon(ui.painter(), *ic, r.center(), 19.0, t.ink.lerp_to_gamma(t.tray, close));
                            if resp.on_hover_text(*tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                self.shape = *kind;
                            }
                        }
                    });
                });
            });
    }

    fn tool_dock(&mut self, root: &mut egui::Ui, t: &Tok, intro: f32) {
        egui::Panel::left("dock")
            .show_separator_line(false)
            .exact_size(98.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(t.bg).inner_margin(egui::Margin { left: 22, right: 8, top: 8, bottom: 22 }))
            .show(root, |ui| {
                ui.multiply_opacity(intro);
                tray_frame(t, 34, egui::Margin::symmetric(8, 10)).show(ui, |ui| {
                    ui.set_width(52.0);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let ctx = ui.ctx().clone();
                    let shape_ic = tools::ShapeKind::ALL.iter().find(|s| s.0 == self.shape).map_or(Icon::Ellipse, |s| s.1);
                    let tools = [
                        (Tool::Brush, Icon::Pencil, "Pincel · B\nShift = línea recta · Ctrl + rueda = grosor\nAlt + clic = tomar color"),
                        (Tool::Eraser, Icon::Eraser, "Borrador · E\nCtrl + rueda = tamaño"),
                        (Tool::Shape, shape_ic, "Formas · U\nlínea, rectángulo o círculo"),
                        (Tool::Fill, Icon::Bucket, "Relleno · G\nclic dentro de un área cerrada"),
                        (Tool::Lasso, Icon::Lasso, "Lazo · L\nrodea trazos para moverlos, girarlos o escalarlos"),
                        (Tool::Pose, Icon::Pose, "Animar · P\nmueve o gira la capa: crea fotogramas clave"),
                        (Tool::Hand, Icon::Move, "Mover vista · H"),
                    ];
                    let sel = tools.iter().position(|x| x.0 == self.tool).unwrap_or(0) as f32;
                    let y = anim(&ctx, Id::unique("dock-ind"), sel, 0.5, Curve::BounceSoft);
                    let top = ui.cursor().min;
                    let step = 52.0 + 6.0;
                    // indicador invertido que se desliza
                    let ind = Rect::from_min_size(pos2(top.x, top.y + y * step), vec2(52.0, 52.0));
                    ui.painter().rect_filled(ind, 26.0, t.ink);
                    for (i, (tool, ic, tip)) in tools.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::click());
                        let id = Id::unique(("tool", i));
                        let hov = anim_bool(&ctx, id.with("h"), resp.hovered(), (0.3, Curve::Ease), (0.3, Curve::Ease));
                        let press = anim_bool(
                            &ctx,
                            id.with("p"),
                            resp.is_pointer_button_down_on(),
                            (0.15, Curve::Bounce),
                            (0.45, Curve::Bounce),
                        );
                        let close = (1.0 - (y - i as f32).abs()).clamp(0.0, 1.0);
                        if close < 0.6 {
                            ui.painter().rect_filled(r.shrink(2.0), 24.0, t.ink.gamma_multiply(0.07 * hov * (1.0 - close)));
                        }
                        let col = t.ink.lerp_to_gamma(t.tray, close);
                        icon(ui.painter(), *ic, r.center(), 22.0 * (1.0 - 0.08 * press), col);
                        if *tool == Tool::Shape {
                            self.shape_btn = r;
                        }
                        if resp.on_hover_text(*tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.set_tool(*tool);
                        }
                    }
                    ui.add_space(6.0);
                    let (r, _) = ui.allocate_exact_size(vec2(52.0, 1.0), Sense::hover());
                    ui.painter().line_segment(
                        [r.left_center() + vec2(10.0, 0.0), r.right_center() - vec2(10.0, 0.0)],
                        Stroke::new(1.0, t.rule),
                    );
                    ui.add_space(6.0);

                    // color y grosor actuales
                    let (r, sresp) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::click());
                    self.dock_swatch = r;
                    if sresp.on_hover_text("Color y grosor").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.flyout =
                            if self.flyout == Some(panels::Flyout::Brush) { None } else { Some(panels::Flyout::Brush) };
                    }
                    let c = r.center();
                    ui.painter().circle_filled(c, 19.0, t.fill);
                    let dot = (self.width * 0.5).clamp(2.0, 15.0);
                    let dr = anim(&ctx, Id::unique("dock-dot"), dot, 0.45, Curve::Bounce);
                    ui.painter().circle_filled(c, dr, self.color);
                    ui.painter().circle_stroke(c, dr, Stroke::new(1.0, t.ink.gamma_multiply(0.25)));
                    let (r2, _) = ui.allocate_exact_size(vec2(52.0, 14.0), Sense::hover());
                    ui.painter().text(r2.center(), Align2::CENTER_CENTER, format!("{:.0} px", self.width), regular(11.5), t.mut_);
                });
            });
    }

    // ------------------------------------------------------------ exportar

    fn export_job(&self) -> export::Job {
        let layers = self
            .layers
            .iter()
            .filter(|l| l.visible && l.dying.is_none())
            .map(|l| export::LayerSnap {
                strokes: l.strokes.clone(),
                fills: l.fills.iter().map(|f| fill::FillData { tex: None, ..f.clone() }).collect(),
                amount: l.wiggle_amount,
                fps: l.wiggle_fps,
                variants: l.variants(),
                opacity: l.opacity,
                keys: l.keys.clone(),
                pivot: l.pivot_or(self.canvas_center()),
                talk: l.talk,
            })
            .collect();
        export::Job {
            layers,
            format: self.export_format,
            scale: [1.0, 0.5, 0.25][self.export_scale],
            transparent: self.export_transparent,
            crop: self.export_crop,
            canvas: self.canvas_size,
            video_secs: self.export_secs,
            anim: self.any_animated().then_some(self.timeline),
            states: self.export_states,
            talking: self.talking,
        }
    }

    fn poll_export(&mut self, now: f64) {
        while let Ok(m) = self.exporter.rx.try_recv() {
            match m {
                export::Msg::Cancelled => self.exporter.busy = false,
                export::Msg::Progress(i, n) => self.export_progress = (i, n),
                export::Msg::Done(p) => {
                    self.exporter.busy = false;
                    self.export_done = Some(p);
                    self.mark("export", "Exportado", now);
                    self.mark("export-go", "Exportado", now);
                }
                export::Msg::Failed(e) => {
                    self.exporter.busy = false;
                    self.export_msg = Some((e, now));
                    self.mark("export-go", "No se pudo exportar", now);
                }
            }
        }
    }

    /// Panel que baja desde el botón Exportar (con rebote); se cierra al hacer clic fuera o con Esc.
    fn export_popover(&mut self, ctx: &egui::Context, t: &Tok, now: f64) {
        let k = anim_bool(ctx, Id::unique("exp-open"), self.export_open, (0.5, Curve::Bounce), (0.22, Curve::EaseIn));
        if k <= 0.005 {
            return;
        }
        let pos = pos2(self.export_btn.right(), self.export_btn.bottom() + 10.0 - 12.0 * (1.0 - k));
        let resp = egui::Area::new(Id::unique("export-pop"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                ui.multiply_opacity(k.clamp(0.0, 1.0));
                let w = 380.0;
                egui::Frame::new()
                    .fill(t.tray)
                    .corner_radius(26)
                    .shadow(t.soft_shadow(1.0))
                    .stroke(Stroke::new(1.0, t.rule))
                    .inner_margin(egui::Margin::same(20))
                    .show(ui, |ui| {
                        ui.set_width(w);
                        self.export_body(ui, t, now);
                    });
            });
        if self.export_open {
            let rect = resp.response.rect;
            let clicked_out = ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p) && !self.export_btn.contains(p))
            });
            if clicked_out || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.export_open = false;
            }
        }
    }

    fn export_body(&mut self, ui: &mut egui::Ui, t: &Tok, now: f64) {
        let job = self.export_job();
        let has_ink = job.layers.iter().any(|l| !l.strokes.is_empty() || !l.fills.is_empty());
        let (fps, frames) = export::timing(&job.layers, job.anim);
        let help = if has_ink {
            let secs = format!("{:.1}", frames as f32 / fps.max(1) as f32).replace('.', ",");
            format!("{frames} frames · {fps} fps · {secs} s · bucle perfecto")
        } else {
            "Dibuja algo primero".to_owned()
        };
        section(ui, t, "Exportar", &help);
        ui.add_space(4.0);
        let names: Vec<&str> = export::Format::ALL.iter().map(|f| f.label()).collect();
        let cur = export::Format::ALL.iter().position(|f| *f == self.export_format);
        if let Some(i) = segmented(ui, t, Id::unique("exp-fmt"), &names, cur) {
            self.export_format = export::Format::ALL[i];
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        paint_swap(ui, ui.painter(), Id::unique("exp-fmt-help"), self.export_format.help(), r.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, regular(12.5), t.mut_);
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Tamaño").font(medium(13.5)).color(t.ink));
        ui.add_space(2.0);
        if let Some(i) = segmented(ui, t, Id::unique("exp-scale"), &["100 %", "50 %", "25 %"], Some(self.export_scale)) {
            self.export_scale = i;
        }
        // Duración: solo para MP4 (aparece desplegándose; al irse primero se apaga)
        let ctx_d = ui.ctx().clone();
        let dur_k = anim_bool(&ctx_d, Id::unique("exp-dur"), self.export_format == export::Format::Mp4, (0.45, Curve::Content), (0.2, Curve::EaseIn));
        grow(ui, Id::unique("exp-dur-grow"), |ui| {
            if dur_k <= 0.01 {
                return;
            }
            ui.multiply_opacity(dur_k.clamp(0.0, 1.0));
            ui.add_space(10.0);
            ui.label(egui::RichText::new("Duración").font(medium(13.5)).color(t.ink));
            ui.add_space(2.0);
            let names: Vec<String> = export::VIDEO_SECS.iter().map(|s| format!("{s} s")).collect();
            let names: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
            let cur = export::VIDEO_SECS.iter().position(|s| *s == self.export_secs);
            if let Some(i) = segmented(ui, t, Id::unique("exp-secs"), &names, cur) {
                self.export_secs = export::VIDEO_SECS[i];
            }
            // lo que dura de verdad: vueltas completas para que el final empalme con el inicio
            let loops = export::video_loops(frames, fps, self.export_secs);
            let real = (frames * loops) as f32 / fps.max(1) as f32;
            let txt = if has_ink {
                format!("{:.1} s · el bucle se repite {loops} {}", real, if loops == 1 { "vez" } else { "veces" }).replace('.', ",")
            } else {
                String::new()
            };
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
            paint_swap(ui, ui.painter(), Id::unique("exp-secs-help"), &txt, r.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, regular(12.5), t.mut_);
        });
        ui.add_space(10.0);
        switch_row(ui, t, Id::unique("exp-tr"), "Sin fondo", "Transparente (si no, blanco)", &mut self.export_transparent);
        ui.add_space(6.0);
        switch_row(ui, t, Id::unique("exp-crop"), "Recortar al dibujo", "Quita el espacio vacío alrededor", &mut self.export_crop);
        // PNGTuber: solo si hay capas de boca
        let ctx_s = ui.ctx().clone();
        let st_k = anim_bool(&ctx_s, Id::unique("exp-states"), job.has_states(), (0.45, Curve::Content), (0.2, Curve::EaseIn));
        grow(ui, Id::unique("exp-states-grow"), |ui| {
            if st_k <= 0.01 {
                return;
            }
            ui.multiply_opacity(st_k.clamp(0.0, 1.0));
            ui.add_space(6.0);
            switch_row(ui, t, Id::unique("exp-st"), "Callado y hablando", "Dos archivos para PNGTuber Plus", &mut self.export_states);
        });
        ui.add_space(14.0);

        let busy = self.exporter.busy;
        let label = if busy {
            let (i, n) = self.export_progress;
            if n == 0 { "Eligiendo dónde…".to_owned() } else { format!("Exportando {i}/{n}") }
        } else {
            self.label_for("export-go", "Guardar…", now).to_owned()
        };
        let w = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(vec2(w, 46.0), if has_ink && !busy { Sense::click() } else { Sense::hover() });
        let ctx = ui.ctx().clone();
        let id = Id::unique("exp-go");
        let hov = anim_bool(&ctx, id.with("h"), resp.hovered() && has_ink, (0.3, Curve::Ease), (0.3, Curve::Ease));
        let press = anim_bool(&ctx, id.with("p"), resp.is_pointer_button_down_on(), (0.15, Curve::Bounce), (0.45, Curve::Bounce));
        let en = anim_bool(&ctx, id.with("e"), has_ink, (0.3, Curve::Ease), (0.3, Curve::Ease));
        let rr = Rect::from_center_size(r.center() - vec2(0.0, 1.5 * hov * (1.0 - press)), r.size() * (1.0 - 0.03 * press));
        let p = ui.painter();
        p.add(t.soft_shadow(hov).as_shape(rr, 23.0));
        p.rect_filled(rr, 23.0, t.ink.gamma_multiply(0.35 + 0.65 * en));
        // barra de progreso dentro del botón
        let (i, n) = self.export_progress;
        let target = if busy && n > 0 { i as f32 / n as f32 } else if busy { 0.0 } else { 1.0 };
        let shown = glide(&ctx, id.with("prog"), target, 0.08);
        let pa = anim_bool(&ctx, id.with("pa"), busy, (0.25, Curve::Ease), (0.6, Curve::Ease));
        if pa > 0.01 {
            let bar = Rect::from_min_max(rr.min, pos2(rr.left() + rr.width() * shown, rr.bottom()));
            p.with_clip_rect(bar).rect_filled(rr, 23.0, t.tray.gamma_multiply(0.18 * pa));
        }
        paint_swap(ui, p, id.with("t"), &label, rr.center(), Align2::CENTER_CENTER, medium(14.5), t.tray);
        if resp.on_hover_cursor(if has_ink && !busy { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default }).clicked() {
            self.export_progress = (0, 0);
            self.export_done = None;
            self.exporter.start(&ctx, job);
        }

        // después de exportar: mostrar en el Explorador
        let done_a = anim_bool(&ctx, Id::unique("exp-done"), self.export_done.is_some() && !busy, (0.45, Curve::Content), (0.2, Curve::EaseIn));
        if done_a > 0.01 {
            ui.add_space(8.0 * done_a);
            ui.scope(|ui| {
                ui.multiply_opacity(done_a);
                ui.horizontal(|ui| {
                    let name = self
                        .export_done
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if pill(ui, t, Id::unique("exp-show"), Some(Icon::Folder), "Mostrar en carpeta", Kind::Soft, true)
                        .on_hover_text(name)
                        .clicked()
                    {
                        if let Some(p) = &self.export_done {
                            let _ = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
                        }
                    }
                });
            });
        }
        if let Some((e, at)) = &self.export_msg {
            let a = 1.0 - since(&ctx, *at + 4.0, 0.0, 0.5, Curve::EaseIn);
            if a <= 0.0 {
                self.export_msg = None;
            } else {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(e.as_str()).font(regular(12.0)).color(t.mut_.gamma_multiply(a)));
                ctx.request_repaint();
            }
        }
    }

    // ------------------------------------------------------------ lienzo

    fn canvas(&mut self, root: &mut egui::Ui, t: &Tok, now: f64, intro: f32) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t.bg).inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 22 }))
            .show(root, |ui| {
                let ctx = ui.ctx().clone();
                let (area, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());

                // ajustar al abrir (y con el botón): anima zoom y posición
                self.canvas_area = area;
                let cs = self.canvas_size;
                // con la línea de tiempo abierta el papel se acomoda arriba de ella
                let extra = if self.timeline_open { self.timeline_height() + 10.0 } else { 0.0 };
                let fit_zoom = ((area.width() - 80.0) / cs.x).min((area.height() - 140.0 - extra) / cs.y).clamp(0.05, 6.0);
                let fit_pan = vec2(0.0, -30.0 - extra * 0.5);
                if self.timeline_open != self.tl_was_open {
                    self.tl_was_open = self.timeline_open;
                    self.refit = true;
                }
                if self.fit_pending {
                    self.zoom = fit_zoom;
                    self.pan = fit_pan;
                    self.fit_pending = false;
                }
                if std::mem::take(&mut self.refit) {
                    self.animate_view(fit_zoom, fit_pan, now);
                }
                if let Some(va) = &self.view_anim {
                    let k = since(&ctx, va.start, 0.0, 0.6, Curve::Content);
                    self.zoom = va.from_zoom + (va.to_zoom - va.from_zoom) * k;
                    self.pan = va.from_pan + (va.to_pan - va.from_pan) * k;
                    if k >= 1.0 {
                        self.view_anim = None;
                    }
                }

                // zoom con rueda hacia el cursor (moviendo la referencia, la rueda cambia su tamaño)
                let moving_ref = self.ref_moving && self.live_refs() > 0;
                let ctrl = ui.input(|i| i.modifiers.command);
                if resp.hovered() && ctrl && !moving_ref {
                    // Ctrl + rueda: tamaño del pincel (o del borrador)
                    let zd = ui.input(|i| i.zoom_delta());
                    let wheel: f32 = ui.input(|i| {
                        i.raw
                            .events
                            .iter()
                            .filter_map(|e| if let egui::Event::MouseWheel { delta, .. } = e { Some(delta.y) } else { None })
                            .sum()
                    });
                    let f: f32 = if zd != 1.0 { zd } else if wheel != 0.0 { (1.0 + wheel.signum() * 0.1).clamp(0.8, 1.25) } else { 1.0 };
                    if f != 1.0 {
                        if self.tool == Tool::Eraser {
                            self.eraser = (self.eraser * f).clamp(4.0, 80.0);
                        } else {
                            self.width = (self.width * f).clamp(1.0, 60.0);
                        }
                    }
                } else if resp.hovered() && moving_ref {
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    if scroll != 0.0 {
                        self.ref_scale = (self.ref_scale * (1.0 + scroll * 0.0015)).clamp(0.2, 3.0);
                    }
                } else if resp.hovered() {
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    if scroll != 0.0 {
                        self.view_anim = None;
                        let old = self.zoom;
                        self.zoom = (self.zoom * (1.0 + scroll * 0.0015)).clamp(0.1, 6.0);
                        if let Some(m) = resp.hover_pos() {
                            let center = area.center() + self.pan;
                            let rel = m - center;
                            self.pan += rel - rel * (self.zoom / old);
                        }
                    }
                }

                let painter = ui.painter_at(area);
                // puntitos de fondo, como el hero de Niocat
                let spacing = 24.0;
                let dot = t.ink.gamma_multiply(0.09);
                let ox = self.pan.x.rem_euclid(spacing);
                let oy = self.pan.y.rem_euclid(spacing);
                let mut y = area.top() + oy;
                while y < area.bottom() {
                    let mut x = area.left() + ox;
                    while x < area.right() {
                        painter.circle_filled(pos2(x, y), 1.1, dot);
                        x += spacing;
                    }
                    y += spacing;
                }

                let center = area.center() + self.pan;
                // el dibujo se ubica con el tamaño real; el papel crece/encoge animado
                // (el dibujo ya está recentrado, así que no salta)
                let doc = Rect::from_center_size(center, cs * self.zoom);
                let shown = vec2(
                    glide(&ctx, Id::unique("cv-sw"), cs.x, 0.09),
                    glide(&ctx, Id::unique("cv-sh"), cs.y, 0.09),
                );
                let paper = Rect::from_center_size(center, shown * self.zoom);
                let zoom = self.zoom;
                let to_screen = move |p: Pos2| doc.min + p.to_vec2() * zoom;
                let to_doc = move |p: Pos2| pos2((p.x - doc.min.x) / zoom, (p.y - doc.min.y) / zoom);

                // papel blanco con sombra suave
                painter.add(t.soft_shadow(1.0).as_shape(paper, 10.0));
                painter.rect_filled(paper, 10.0, PAPER.gamma_multiply(intro.max(0.0)));
                painter.rect_stroke(paper, 10.0, Stroke::new(1.0, t.rule), egui::StrokeKind::Outside);

                // entrada del ratón (mover la referencia va primero: manda sobre la mano)
                let view = tools::View { min: doc.min, zoom };
                let middle = resp.dragged_by(egui::PointerButton::Middle);
                if self.closing.is_some() || self.rename.is_some() {
                    // con un aviso o ventanita abierta no se dibuja
                } else if moving_ref && !middle {
                    if resp.dragged_by(egui::PointerButton::Primary) {
                        self.ref_offset += resp.drag_delta() / self.zoom;
                    }
                } else if (self.tool == Tool::Hand && resp.dragged_by(egui::PointerButton::Primary)) || middle {
                    self.view_anim = None;
                    self.pan += resp.drag_delta();
                } else {
                    self.canvas_input(ui, &resp, view, now);
                }
                self.finish_input(&ctx);
                let _ = to_doc;

                let doc_painter = painter.with_clip_rect(paper.intersect(area));

                // referencias (calco): debajo de los trazos; cambiar de imagen cruza suave
                let ref_on = anim_bool(&ctx, Id::unique("ref-on"), self.ref_visible, (0.35, Curve::Ease), (0.3, Curve::Ease));
                let ref_op = anim(&ctx, Id::unique("ref-op"), self.ref_opacity, 0.3, Curve::Ease);
                let dragging_ref = moving_ref && resp.dragged_by(egui::PointerButton::Primary);
                let tau = if dragging_ref { 0.02 } else { 0.09 };
                let rs = glide(&ctx, Id::unique("ref-s"), self.ref_scale, 0.09);
                let ro = vec2(
                    glide(&ctx, Id::unique("ref-ox"), self.ref_offset.x, tau),
                    glide(&ctx, Id::unique("ref-oy"), self.ref_offset.y, tau),
                );
                let mut outline = None;
                for (i, r) in self.refs.iter().enumerate() {
                    let id = Id::unique(("ref", r.uid));
                    let sel = anim_bool(
                        &ctx,
                        id.with("cv"),
                        i == self.ref_current && r.dying.is_none(),
                        (0.4, Curve::Ease),
                        (0.4, Curve::Ease),
                    );
                    let born = since(&ctx, r.born, 0.0, 0.5, Curve::Content);
                    let a = ref_op * ref_on * sel * born * intro;
                    if a < 0.003 {
                        continue;
                    }
                    let rr = reference::fit_rect(r.size, cs, rs, ro);
                    let sr = Rect::from_min_max(to_screen(rr.min), to_screen(rr.max));
                    doc_painter.image(r.tex.id(), sr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(a));
                    if i == self.ref_current {
                        outline = Some(sr);
                    }
                }
                // contorno mientras se mueve la referencia
                let mv = anim_bool(&ctx, Id::unique("ref-mv"), moving_ref, (0.3, Curve::Ease), (0.25, Curve::Ease));
                if let Some(sr) = outline.filter(|_| mv > 0.01) {
                    painter.rect_stroke(sr, 4.0, Stroke::new(1.5, INK_FIXED.gamma_multiply(0.55 * mv)), egui::StrokeKind::Outside);
                    painter.rect_stroke(sr.expand(1.5), 5.0, Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.7 * mv)), egui::StrokeKind::Outside);
                }

                // texturas de los rellenos (se crean una vez)
                for l in &mut self.layers {
                    for f in &mut l.fills {
                        let uid = Arc::as_ptr(&f.mask) as u64;
                        f.texture(&ctx, uid);
                    }
                }
                // capas (la visibilidad y la opacidad se animan; cada una con su pose)
                let anim_now = self.anim_t();
                let center_doc = self.canvas_center();
                let onion = self.onion && !self.playing;
                for (li, layer) in self.layers.iter().enumerate() {
                    let id = Id::unique(("layer", layer.uid));
                    let vis = anim_bool(
                        &ctx,
                        id.with("cv"),
                        layer.visible && layer.dying.is_none() && layer.talk.shows(self.talking),
                        (0.35, Curve::Ease),
                        (0.3, Curve::Ease),
                    );
                    if vis <= 0.001 {
                        continue;
                    }
                    let n = layer.variants();
                    let variant = if self.playing { (now * layer.wiggle_fps as f64) as usize % n } else { 0 };
                    let op = anim(&ctx, id.with("op"), layer.opacity, 0.3, Curve::Ease);
                    let paint_with = |m: geom::Affine, alpha: f32, variant: usize, amount: f32, with_current: bool| {
                        let k = m.scale_factor();
                        for f in &layer.fills {
                            if let Some(tex) = &f.tex {
                                let corners = f.corners().map(|p| view.s(m.apply(p)));
                                fill::paint(&doc_painter, tex.id(), corners, f.color.gamma_multiply(alpha));
                            }
                        }
                        let draw = |s: &StrokeData| {
                            let pts: Vec<Pos2> = wiggle_points(s, variant, amount).into_iter().map(|p| view.s(m.apply(p))).collect();
                            paint_stroke(&doc_painter, &pts, s.width * zoom * k, s.color.gamma_multiply(alpha));
                        };
                        for s in &layer.strokes {
                            draw(s);
                        }
                        if with_current {
                            if let Some(cur) = &self.current {
                                draw(cur);
                            }
                        }
                    };
                    // papel cebolla: la pose de la clave anterior y la siguiente, tenues
                    if onion && layer.animated() {
                        let pivot = layer.pivot_or(center_doc);
                        let prev = layer.keys.iter().rev().find(|k| k.t < anim_now - keys::SAME_KEY);
                        let next = layer.keys.iter().find(|k| k.t > anim_now + keys::SAME_KEY);
                        let ok = anim_bool(&ctx, id.with("onion"), true, (0.4, Curve::Ease), (0.3, Curve::Ease));
                        for (k, a) in [(prev, 0.22), (next, 0.12)] {
                            if let Some(k) = k {
                                paint_with(k.pose.matrix(pivot), a * op * vis * ok, 0, 0.0, false);
                            }
                        }
                    }
                    let m = layer.matrix(anim_now, center_doc);
                    paint_with(m, op * vis, variant, layer.wiggle_amount, li == self.active);
                }

                // pista cuando está vacío (se desvanece al empezar)
                let empty = self.layers.iter().all(|l| l.is_empty()) && self.current.is_none() && self.live_refs() == 0;
                let ha = anim_bool(&ctx, Id::unique("hint"), empty, (0.5, Curve::Content), (0.25, Curve::EaseIn)) * intro;
                if ha > 0.01 {
                    let c = doc.center() + vec2(0.0, 8.0 * (1.0 - ha));
                    icon(&painter, Icon::Pencil, c - vec2(0.0, 46.0), 28.0, Color32::from_gray(160).gamma_multiply(ha));
                    painter.text(c, Align2::CENTER_CENTER, "Dibuja aquí con el ratón", medium(20.0), INK_FIXED.gamma_multiply(ha * 0.8));
                    painter.text(
                        c + vec2(0.0, 28.0),
                        Align2::CENTER_CENTER,
                        "Los trazos tiemblan solos, como dibujo animado",
                        regular(14.0),
                        Color32::from_rgb(0x77, 0x77, 0x6F).gamma_multiply(ha),
                    );
                }

                // soltar imágenes sobre la ventana → referencia
                let over = ctx.input(|i| !i.raw.hovered_files.is_empty());
                let drop_a = anim_bool(&ctx, Id::unique("drop"), over, (0.3, Curve::Content), (0.25, Curve::EaseIn));
                if drop_a > 0.01 {
                    let box_r = area.shrink(18.0);
                    painter.rect_filled(box_r, 30.0, t.bg.gamma_multiply(0.82 * drop_a));
                    painter.rect_stroke(box_r, 30.0, Stroke::new(2.0, t.ink.gamma_multiply(0.35 * drop_a)), egui::StrokeKind::Inside);
                    let c = box_r.center() + vec2(0.0, 10.0 * (1.0 - drop_a));
                    icon(&painter, Icon::Image, c - vec2(0.0, 44.0), 34.0, t.ink.gamma_multiply(drop_a));
                    painter.text(c, Align2::CENTER_CENTER, "Suelta para usar como referencia", medium(20.0), t.ink.gamma_multiply(drop_a));
                    painter.text(
                        c + vec2(0.0, 28.0),
                        Align2::CENTER_CENTER,
                        "Se ve debajo del dibujo y no se exporta",
                        regular(14.0),
                        t.mut_.gamma_multiply(drop_a),
                    );
                }

                // asas, lazo, cuentagotas y avisos
                self.canvas_overlay(ui, &painter, &resp, view, t, now);

                // cursor
                if moving_ref {
                    if resp.hovered() {
                        ctx.set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
                    }
                } else {
                    self.canvas_cursor(ui, &painter, &resp, view);
                }

                // barra inferior flotante: sube desde abajo con rebote al abrir
                let bar_in = since(&ctx, self.start.unwrap_or(0.0), 0.3, 0.7, Curve::Panel);
                let bottom = pos2(area.center().x, area.bottom() - 4.0 + 40.0 * (1.0 - bar_in));
                egui::Area::new(Id::unique("bottom-bar"))
                    .order(egui::Order::Foreground)
                    .pivot(Align2::CENTER_BOTTOM)
                    .fixed_pos(bottom)
                    .show(&ctx, |ui| {
                        ui.multiply_opacity(bar_in.clamp(0.0, 1.0));
                        ui.vertical_centered(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let w = (area.width() - 40.0).min(940.0);
                            self.timeline_card(ui, t, w);
                            self.bottom_bar(ui, t, now, fit_zoom, fit_pan);
                        });
                    });
            });
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui, t: &Tok, now: f64, fit_zoom: f32, fit_pan: Vec2) {
        tray_frame(t, 30, egui::Margin::symmetric(8, 8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_height(44.0);
                ui.spacing_mut().item_spacing.x = 6.0;
                let ctx = ui.ctx().clone();

                // play / pausa (iconos cruzados)
                let (r, resp) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::click());
                let hov = anim_bool(&ctx, Id::unique("pp-h"), resp.hovered(), (0.3, Curve::Ease), (0.3, Curve::Ease));
                let press = anim_bool(
                    &ctx,
                    Id::unique("pp-p"),
                    resp.is_pointer_button_down_on(),
                    (0.15, Curve::Bounce),
                    (0.45, Curve::Bounce),
                );
                let k = anim(&ctx, Id::unique("pp-k"), if self.playing { 1.0 } else { 0.0 }, 0.35, Curve::Ease);
                let rad = 22.0 * (1.0 - 0.06 * press);
                let rr = Rect::from_center_size(r.center(), vec2(rad * 2.0, rad * 2.0));
                ui.painter().add(t.soft_shadow(hov).as_shape(rr, rad));
                ui.painter().circle_filled(rr.center(), rad, t.ink);
                let kk = k.clamp(0.0, 1.0);
                icon(ui.painter(), Icon::Pause, rr.center(), 18.0 * (0.8 + 0.2 * kk), t.tray.gamma_multiply(kk));
                icon(ui.painter(), Icon::Play, rr.center() + vec2(1.5, 0.0), 18.0 * (1.0 - 0.2 * kk), t.tray.gamma_multiply(1.0 - kk));
                let tip = if self.playing { "Pausar · Espacio" } else { "Animar · Espacio" };
                if resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.playing = !self.playing;
                }
                ui.add_space(6.0);

                // frames: puntos quietos (uno por variante); solo se animan si cambia la cantidad.
                // − / + quitan o agregan frames a la capa activa.
                let n = self.layers[self.active].variants();
                if round_icon(ui, t, Id::unique("fr-less"), Icon::Minus, 32.0, n > 2).on_hover_text("Quitar un frame").clicked() && n > 2 {
                    self.layers[self.active].wiggle_variants = (n - 1) as f32;
                }
                let play_k = anim_bool(&ctx, Id::unique("fd-play"), self.playing, (0.3, Curve::Ease), (0.3, Curve::Ease));
                let pres: Vec<f32> = (0..MAX_FRAMES)
                    .map(|i| anim_bool(&ctx, Id::unique(("fd-p", i)), i < n, (0.45, Curve::Bounce), (0.3, Curve::EaseIn)).max(0.0))
                    .collect();
                // la fila ocupa lo que ocupan sus puntos: al agregar uno, todo se corre suave
                let row_w = pres.iter().map(|p| 14.0 * p).sum::<f32>().max(1.0);
                let (fr, _) = ui.allocate_exact_size(vec2(row_w, 44.0), Sense::hover());
                let mut x = fr.left();
                for &pr in &pres {
                    let w = 8.0 * pr;
                    if w > 0.3 {
                        let r = Rect::from_center_size(pos2(x + w * 0.5, fr.center().y), vec2(w, w));
                        let c = t.ink_on_tray(0.25).lerp_to_gamma(t.ink.gamma_multiply(0.7), play_k);
                        ui.painter().rect_filled(r, 4.0, c.gamma_multiply(pr.min(1.0)));
                    }
                    x += w + 6.0 * pr;
                }
                if round_icon(ui, t, Id::unique("fr-more"), Icon::Plus, 32.0, n < MAX_FRAMES).on_hover_text("Agregar un frame").clicked()
                    && n < MAX_FRAMES
                {
                    self.layers[self.active].wiggle_variants = (n + 1) as f32;
                }
                let layer = &self.layers[self.active];
                let info = format!("{n} frames · {:.0} fps", layer.wiggle_fps);
                let (ir, _) = ui.allocate_exact_size(vec2(112.0, 44.0), Sense::hover());
                paint_swap(ui, ui.painter(), Id::unique("fr-info"), &info, ir.left_center(), Align2::LEFT_CENTER, regular(13.0), t.mut_);

                vdivider(ui, t, 44.0);
                // línea de tiempo (animación por claves)
                let kind = if self.timeline_open { Kind::Primary } else { Kind::Ghost };
                if pill(ui, t, Id::unique("b-anim"), Some(Icon::Clock), "Animación", kind, true)
                    .on_hover_text(if self.timeline_open { "Ocultar la línea de tiempo" } else { "Mostrar la línea de tiempo para animar con fotogramas clave" })
                    .clicked()
                {
                    self.timeline_open = !self.timeline_open;
                }
                // vista previa PNGTuber (solo si alguna capa es de boca)
                let has_talk = self.layers.iter().any(|l| l.dying.is_none() && l.talk != Talk::Always);
                let tk = anim_bool(&ctx, Id::unique("b-talk-in"), has_talk, (0.45, Curve::Bounce), (0.25, Curve::EaseIn));
                if tk > 0.01 {
                    ui.scope(|ui| {
                        ui.multiply_opacity(tk.clamp(0.0, 1.0));
                        let kind = if self.talking { Kind::Primary } else { Kind::Ghost };
                        let l = if self.talking { "Hablando" } else { "Callado" };
                        if pill(ui, t, Id::unique("b-talk"), Some(Icon::Mouth), l, kind, has_talk)
                            .on_hover_text("Vista previa PNGTuber · T")
                            .clicked()
                        {
                            self.talking = !self.talking;
                        }
                    });
                }

                vdivider(ui, t, 44.0);

                // zoom
                if round_icon(ui, t, Id::unique("z-out"), Icon::Minus, 40.0, true).on_hover_text("Alejar").clicked() {
                    let z = (self.zoom / 1.25).clamp(0.1, 6.0);
                    let pan = self.pan * (z / self.zoom);
                    self.animate_view(z, pan, now);
                }
                let (zr, _) = ui.allocate_exact_size(vec2(52.0, 44.0), Sense::hover());
                ui.painter().text(zr.center(), Align2::CENTER_CENTER, format!("{:.0}%", self.zoom * 100.0), medium(13.5), t.ink);
                if round_icon(ui, t, Id::unique("z-in"), Icon::Plus, 40.0, true).on_hover_text("Acercar").clicked() {
                    let z = (self.zoom * 1.25).clamp(0.1, 6.0);
                    let pan = self.pan * (z / self.zoom);
                    self.animate_view(z, pan, now);
                }
                if pill(ui, t, Id::unique("z-fit"), Some(Icon::Fit), "Ajustar", Kind::Soft, true).clicked() {
                    self.animate_view(fit_zoom, fit_pan, now);
                }
            });
        });
    }
}
