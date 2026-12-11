#![windows_subsystem = "windows"]

mod anim;
mod export;
mod icons;
mod project;
mod reference;
mod theme;
mod updater;
mod widgets;

use std::sync::Arc;

use eframe::egui;
use egui::{Align2, Color32, Id, Pos2, Rect, Sense, Stroke, UiBuilder, Vec2, pos2, vec2};

use anim::{Curve, anim, anim_bool, glide, since};
use icons::{Icon, icon};
use theme::{PAPER, Tok, medium, regular, semi};
use widgets::{Kind, paint_swap, pill, pill_sized, round_icon, section, segmented, slider, theme_switch, vdivider};

const CANVAS_W: f32 = 1000.0;
const CANVAS_H: f32 = 1000.0;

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
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("DrawAnimate · Niocat")
        .with_inner_size([1400.0, 860.0])
        .with_min_inner_size([1080.0, 680.0]);
    if let Ok(img) = image::load_from_memory(include_bytes!("../assets/icon-192.png")) {
        let img = img.to_rgba8();
        let (w, h) = img.dimensions();
        viewport = viewport.with_icon(Arc::new(egui::IconData { rgba: img.into_raw(), width: w, height: h }));
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    eframe::run_native("DrawAnimate-Niocat", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

// ---------------------------------------------------------------- datos

#[derive(Clone)]
struct StrokeData {
    points: Vec<Pos2>,
    color: Color32,
    width: f32,
    seed: u32,
}

struct Layer {
    uid: u64,
    name: String,
    visible: bool,
    opacity: f32,
    strokes: Vec<StrokeData>,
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
}

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Brush,
    Eraser,
    Hand,
}

/// Imagen de calco: se ve semitransparente debajo del dibujo y nunca se exporta.
struct RefImage {
    uid: u64,
    name: String,
    tex: egui::TextureHandle,
    /// archivo original, para guardarlo dentro del proyecto
    bytes: Arc<Vec<u8>>,
    size: Vec2,
    born: f64,
    dying: Option<f64>,
}

enum Action {
    Added { layer: usize, stroke: StrokeData },
    Erased { layer: usize, strokes: Vec<(usize, StrokeData)> },
    Cleared { strokes: Vec<Vec<StrokeData>> },
}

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
    erasing: Vec<(usize, StrokeData)>,
    next_seed: u32,
    undo: Vec<Action>,
    redo: Vec<Action>,
    export_transparent: bool,
    dark: bool,
    last_dark_t: f32,
    more_colors: bool,
    more_colors_h: f32,
    renaming: Option<u64>,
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
    tray_w: f32,
    update: updater::Shared,
    update_shown: Option<(String, bool, f64)>,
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
        let mut app = Self {
            layers: vec![Layer::new(1, "Cuerpo", -10.0), ojos, Layer::new(3, "Boca", -10.0)],
            active: 0,
            next_uid: 4,
            tool: Tool::Brush,
            color: PALETTE[0],
            width: 6.0,
            playing: true,
            zoom: 0.7,
            pan: Vec2::ZERO,
            view_anim: None,
            fit_pending: true,
            current: None,
            erasing: Vec::new(),
            next_seed: 1,
            undo: Vec::new(),
            redo: Vec::new(),
            export_transparent: true,
            dark: false,
            last_dark_t: 0.0,
            more_colors: false,
            more_colors_h: 0.0,
            renaming: None,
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
            tray_w: 470.0,
            update: updater::start(cc.egui_ctx.clone()),
            update_shown: None,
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
            }
        }
        for r in self.refs.iter().filter(|r| r.dying.is_none()) {
            r.uid.hash(&mut h);
        }
        self.ref_visible.hash(&mut h);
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
            },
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
            l.wiggle_variants = lf.wiggle_variants.clamp(2.0, 6.0);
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

        self.current = None;
        self.erasing.clear();
        self.undo.clear();
        self.redo.clear();
        self.renaming = None;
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

    fn live_layers(&self) -> usize {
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
        if !dropped.is_empty() {
            self.ref_loader.load_paths(ctx, dropped);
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

    fn do_undo(&mut self) {
        if let Some(a) = self.undo.pop() {
            match &a {
                Action::Added { layer, .. } => {
                    self.layers[*layer].strokes.pop();
                }
                Action::Erased { layer, strokes } => {
                    for (idx, s) in strokes.iter().rev() {
                        let v = &mut self.layers[*layer].strokes;
                        let i = (*idx).min(v.len());
                        v.insert(i, s.clone());
                    }
                }
                Action::Cleared { strokes } => {
                    for (l, s) in self.layers.iter_mut().zip(strokes.iter()) {
                        l.strokes = s.clone();
                    }
                }
            }
            self.redo.push(a);
        }
    }

    fn do_redo(&mut self) {
        if let Some(a) = self.redo.pop() {
            match &a {
                Action::Added { layer, stroke } => {
                    self.layers[*layer].strokes.push(stroke.clone());
                }
                Action::Erased { layer, strokes } => {
                    for (idx, _) in strokes.iter() {
                        let v = &mut self.layers[*layer].strokes;
                        if *idx < v.len() {
                            v.remove(*idx);
                        }
                    }
                }
                Action::Cleared { .. } => {
                    for l in &mut self.layers {
                        l.strokes.clear();
                    }
                }
            }
            self.undo.push(a);
        }
    }

    fn clear_all(&mut self) {
        let snapshot: Vec<Vec<StrokeData>> = self.layers.iter().map(|l| l.strokes.clone()).collect();
        if snapshot.iter().all(|s| s.is_empty()) {
            return;
        }
        for l in &mut self.layers {
            l.strokes.clear();
        }
        self.file_path = None;
        self.undo.push(Action::Cleared { strokes: snapshot });
        self.redo.clear();
    }

    fn animate_view(&mut self, to_zoom: f32, to_pan: Vec2, now: f64) {
        self.view_anim = Some(ViewAnim { from_zoom: self.zoom, from_pan: self.pan, to_zoom, to_pan, start: now });
    }
}

// ---------------------------------------------------------------- temblor

fn hash(mut x: u32) -> u32 {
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
fn wiggle_points(s: &StrokeData, variant: usize, amount: f32) -> Vec<Pos2> {
    if amount <= 0.0 {
        return s.points.clone();
    }
    const SPACING: f32 = 14.0;
    let v = variant as u32;
    let mut out = Vec::with_capacity(s.points.len());
    let mut dist = 0.0;
    for (i, p) in s.points.iter().enumerate() {
        if i > 0 {
            dist += (*p - s.points[i - 1]).length();
        }
        let t = dist / SPACING;
        let k = t.floor() as u32;
        let f = t.fract();
        let f = f * f * (3.0 - 2.0 * f);
        let dx = rnd(s.seed, v, k, 0) * (1.0 - f) + rnd(s.seed, v, k + 1, 0) * f;
        let dy = rnd(s.seed, v, k, 1) * (1.0 - f) + rnd(s.seed, v, k + 1, 1) * f;
        out.push(*p + vec2(dx, dy) * amount);
    }
    out
}

fn paint_stroke(painter: &egui::Painter, pts: &[Pos2], width: f32, color: Color32) {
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

fn stroke_hit(s: &StrokeData, p: Pos2, radius: f32) -> bool {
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
        if !ctx.egui_wants_keyboard_input() {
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
                for (k, tool) in [(egui::Key::B, Tool::Brush), (egui::Key::E, Tool::Eraser), (egui::Key::H, Tool::Hand)] {
                    if i.consume_key(egui::Modifiers::NONE, k) {
                        self.tool = tool;
                        self.ref_moving = false;
                    }
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::Space) {
                    self.playing = !self.playing;
                }
            });
        }

        // entrada escalonada: primero llega el contenedor, después el resto
        let intro = |delay: f32| since(&ctx, start, delay, 0.7, Curve::Content);

        match file_cmd {
            Some(0) => self.open(&ctx, now),
            Some(1) => self.save(&ctx, false),
            Some(2) => self.save(&ctx, true),
            _ => {}
        }
        self.poll_refs(&ctx, now);
        self.poll_project(&ctx, now);
        self.guard_close(&ctx, now);
        self.sync_title(&ctx);

        self.top_bar(ui, &t, now, intro(0.0));
        self.tool_dock(ui, &t, intro(0.08));
        self.right_panel(ui, &t, now, intro(0.16));
        self.canvas(ui, &t, now, intro(0.24));

        self.poll_export(now);
        self.export_popover(&ctx, &t, now);
        self.update_notice(&ctx, &t, now);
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
                self.undo.clear();
                self.redo.clear();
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

impl App {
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
                            .on_hover_text("Secuencia PNG, tira, GIF o APNG");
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
                    let tools = [
                        (Tool::Brush, Icon::Pencil, "Pincel · B"),
                        (Tool::Eraser, Icon::Eraser, "Borrador · E"),
                        (Tool::Hand, Icon::Move, "Mover · H"),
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
                        if resp.on_hover_text(*tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.tool = *tool;
                            self.ref_moving = false;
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
                    let (r, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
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

    fn right_panel(&mut self, root: &mut egui::Ui, t: &Tok, now: f64, intro: f32) {
        egui::Panel::right("props")
            .show_separator_line(false)
            .exact_size(362.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(t.bg).inner_margin(egui::Margin { left: 8, right: 22, top: 8, bottom: 22 }))
            .show(root, |ui| {
                ui.multiply_opacity(intro);
                let h = ui.available_height();
                tray_frame(t, 30, egui::Margin { left: 22, right: 14, top: 22, bottom: 22 }).show(ui, |ui| {
                    ui.set_min_height(h - 44.0);
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_max_width(ui.available_width() - 8.0);
                        self.brush_section(ui, t);
                        ui.add_space(18.0);
                        self.wiggle_section(ui, t);
                        ui.add_space(18.0);
                        self.layers_section(ui, t, now);
                        ui.add_space(18.0);
                        self.reference_section(ui, t, now);
                        ui.add_space(18.0);
                        self.canvas_section(ui, t);
                    });
                });
            });
    }

    fn brush_section(&mut self, ui: &mut egui::Ui, t: &Tok) {
        section(ui, t, "Pincel", "Color y grosor del trazo");
        let ctx = ui.ctx().clone();
        let cols = 8;
        let cell = (ui.available_width() / cols as f32).floor();
        for row in PALETTE.chunks(cols) {
            let (rr, _) = ui.allocate_exact_size(vec2(cell * cols as f32, cell), Sense::hover());
            for (i, c) in row.iter().enumerate() {
                let center = pos2(rr.left() + cell * (i as f32 + 0.5), rr.center().y);
                let r = Rect::from_center_size(center, vec2(cell, cell));
                let id = Id::unique(("sw", c.to_array()));
                let resp = ui.interact(r, id, Sense::click());
                let sel = *c == self.color;
                let hov = anim_bool(&ctx, id.with("h"), resp.hovered(), (0.45, Curve::Bounce), (0.3, Curve::Ease));
                let s = anim_bool(&ctx, id.with("s"), sel, (0.5, Curve::Bounce), (0.3, Curve::Ease));
                let rad = 11.0 + 1.5 * hov - 1.5 * s;
                let p = ui.painter();
                if s > 0.01 {
                    p.circle_stroke(center, 11.0 + 3.0 * s, Stroke::new(2.0, t.ink.gamma_multiply(s.clamp(0.0, 1.0))));
                }
                p.circle_filled(center, rad, *c);
                p.circle_stroke(center, rad, Stroke::new(1.0, t.ink.gamma_multiply(0.18)));
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.color = *c;
                }
            }
        }
        ui.add_space(4.0);

        // más colores: se despliega (alto animado) en vez de abrir una ventana
        let label = if self.more_colors { "Ocultar" } else { "Más colores" };
        let mut toggle = false;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(22.0, 40.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 10.0, self.color);
            ui.painter().circle_stroke(r.center(), 10.0, Stroke::new(1.0, t.ink.gamma_multiply(0.25)));
            let hex = format!("#{:02X}{:02X}{:02X}", self.color.r(), self.color.g(), self.color.b());
            let (hr, _) = ui.allocate_exact_size(vec2(70.0, 40.0), Sense::hover());
            paint_swap(ui, ui.painter(), Id::unique("hex"), &hex, hr.left_center(), Align2::LEFT_CENTER, medium(13.0), t.mut_);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pill(ui, t, Id::unique("more-colors"), None, label, Kind::Soft, true).clicked() {
                    toggle = true;
                }
            });
        });
        if toggle {
            self.more_colors = !self.more_colors;
        }
        let target = if self.more_colors { self.more_colors_h.max(1.0) } else { 0.0 };
        let curve = if self.more_colors { (0.6, Curve::Height) } else { (0.45, Curve::InOut) };
        let hh = anim(&ctx, Id::unique("more-h"), target, curve.0, curve.1);
        let fade = anim_bool(&ctx, Id::unique("more-f"), self.more_colors, (0.45, Curve::Content), (0.2, Curve::EaseIn));
        if self.more_colors || hh > 0.5 {
            let w = ui.available_width();
            let top = ui.cursor().min;
            let clip = Rect::from_min_size(top, vec2(w, hh.max(0.0)));
            let inner = ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_size(top, vec2(w, 400.0))), |ui| {
                ui.set_clip_rect(clip.intersect(ui.clip_rect()));
                ui.multiply_opacity(fade);
                ui.add_space(6.0);
                ui.spacing_mut().slider_width = w - 40.0;
                egui::widgets::color_picker::color_picker_color32(ui, &mut self.color, egui::color_picker::Alpha::Opaque);
                ui.add_space(4.0);
            });
            self.more_colors_h = inner.response.rect.height();
            ui.allocate_exact_size(vec2(w, hh.max(0.0)), Sense::hover());
        }

        ui.add_space(6.0);
        slider(ui, t, Id::unique("sl-width"), "Grosor", &mut self.width, 1.0..=60.0, 1.0, |v| format!("{v:.0} px"));
    }

    fn wiggle_section(&mut self, ui: &mut egui::Ui, t: &Tok) {
        let name = self.layers[self.active].name.clone();
        section(ui, t, "Temblor", &format!("Se aplica a la capa «{name}»"));
        let layer = &mut self.layers[self.active];
        let current = PRESETS
            .iter()
            .position(|(_, a, f)| (layer.wiggle_amount - a).abs() < 0.05 && (layer.wiggle_fps - f).abs() < 0.05);
        let names: Vec<&str> = PRESETS.iter().map(|p| p.0).collect();
        if let Some(i) = segmented(ui, t, Id::unique("presets"), &names, current) {
            layer.wiggle_amount = PRESETS[i].1;
            layer.wiggle_fps = PRESETS[i].2;
        }
        ui.add_space(8.0);
        slider(ui, t, Id::unique("sl-amt"), "Intensidad", &mut layer.wiggle_amount, 0.0..=8.0, 0.1, |v| format!("{v:.1} px"));
        ui.add_space(4.0);
        slider(ui, t, Id::unique("sl-fps"), "Velocidad", &mut layer.wiggle_fps, 2.0..=24.0, 1.0, |v| format!("{v:.0} fps"));
        ui.add_space(4.0);
        slider(ui, t, Id::unique("sl-var"), "Variantes", &mut layer.wiggle_variants, 2.0..=6.0, 1.0, |v| format!("{v:.0} frames"));
    }

    fn layers_section(&mut self, ui: &mut egui::Ui, t: &Tok, now: f64) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - 48.0);
                section(ui, t, "Capas", "Doble clic en el nombre para cambiarlo");
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if pill_sized(ui, t, Id::unique("add-layer"), Icon::Plus, 38.0, true, Kind::Soft)
                    .on_hover_text("Nueva capa")
                    .clicked()
                {
                    let n = self.layers.len() + 1;
                    let uid = self.next_uid;
                    self.next_uid += 1;
                    self.layers.push(Layer::new(uid, &format!("Capa {n}"), now));
                    self.active = self.layers.len() - 1;
                }
            });
        });

        const ROW: f32 = 50.0;
        const GAP: f32 = 6.0;
        // alto de cada fila (nace desplegándose, se va plegándose)
        let heights: Vec<f32> = self
            .layers
            .iter()
            .map(|l| {
                let born = since(&ctx, l.born, 0.0, 0.6, Curve::Height);
                let gone = l.dying.map_or(0.0, |d| since(&ctx, d, 0.25, 0.5, Curve::InOut));
                born * (1.0 - gone)
            })
            .collect();
        let total: f32 = heights.iter().map(|h| h * (ROW + GAP)).sum();
        let w = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(w, total), Sense::hover());

        let mut y_acc = 0.0;
        let mut toggle_vis = None;
        let mut select = None;
        let mut delete = None;
        let mut move_up = None;
        let mut start_rename = None;
        let n = self.layers.len();
        let live = self.live_layers();
        for i in (0..n).rev() {
            let l = &self.layers[i];
            let uid = l.uid;
            let id = Id::unique(("layer", uid));
            let y = anim(&ctx, id.with("y"), y_acc, 0.5, Curve::BounceSoft);
            let hf = heights[i];
            y_acc += hf * (ROW + GAP);
            if hf <= 0.01 {
                continue;
            }
            let row = Rect::from_min_size(pos2(area.left(), area.top() + y), vec2(w, ROW * hf));
            let fade_in = since(&ctx, l.born, 0.2, 0.45, Curve::Content);
            let fade_out = l.dying.map_or(1.0, |d| 1.0 - since(&ctx, d, 0.0, 0.25, Curve::EaseIn));
            let alpha = fade_in * fade_out;
            let alive = l.dying.is_none();

            let resp = ui.interact(row, id, if alive { Sense::click() } else { Sense::hover() });
            let sel = i == self.active && alive;
            let s = anim_bool(&ctx, id.with("s"), sel, (0.4, Curve::Ease), (0.4, Curve::Ease));
            let over = resp.contains_pointer();
            let hov = anim_bool(&ctx, id.with("h"), over, (0.3, Curve::Ease), (0.3, Curve::Ease));
            let p = ui.painter().with_clip_rect(row.intersect(ui.clip_rect()));
            let bg = t.fill.gamma_multiply(hov * (1.0 - s)).lerp_to_gamma(t.ink, s);
            p.rect_filled(row, 18.0, bg.gamma_multiply(fade_out));
            let fg = t.ink.lerp_to_gamma(t.tray, s).gamma_multiply(alpha);
            let fg_mut = t.mut_.lerp_to_gamma(t.tray.gamma_multiply(0.65), s).gamma_multiply(alpha);
            let cy = row.top() + ROW * 0.5;

            // ojo
            let eye_r = Rect::from_center_size(pos2(row.left() + 26.0, cy), vec2(34.0, 34.0));
            let eye = ui.interact(eye_r, id.with("eye"), Sense::click());
            let vis_t = anim_bool(&ctx, id.with("vis"), l.visible, (0.3, Curve::Ease), (0.3, Curve::Ease));
            let eh = anim_bool(&ctx, id.with("eh"), eye.hovered(), (0.3, Curve::Ease), (0.3, Curve::Ease));
            p.circle_filled(eye_r.center(), 16.0, fg.gamma_multiply(0.12 * eh));
            icon(&p, Icon::Eye, eye_r.center(), 18.0, fg.gamma_multiply(vis_t));
            icon(&p, Icon::EyeOff, eye_r.center(), 18.0, fg_mut.gamma_multiply(1.0 - vis_t));
            if eye.on_hover_text("Mostrar / ocultar").clicked() && alive {
                toggle_vis = Some(i);
            }

            // acciones que aparecen al pasar (o fijas en la seleccionada)
            let act = anim_bool(&ctx, id.with("act"), over || sel, (0.35, Curve::Content), (0.25, Curve::EaseIn));

            // nombre (o campo para renombrar)
            let name_r = Rect::from_min_max(pos2(row.left() + 48.0, cy - 14.0), pos2(row.right() - 96.0, cy + 14.0));
            if self.renaming == Some(uid) {
                let mut name = self.layers[i].name.clone();
                let te = ui.put(
                    name_r,
                    egui::TextEdit::singleline(&mut name)
                        .font(medium(14.0))
                        .text_color(t.ink.lerp_to_gamma(t.tray, s))
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO),
                );
                if !te.lost_focus() {
                    te.request_focus();
                }
                self.layers[i].name = name;
                if te.lost_focus() {
                    self.renaming = None;
                }
            } else {
                let l = &self.layers[i];
                let name_alpha = if l.visible { 1.0 } else { 0.55 };
                p.text(name_r.left_center(), Align2::LEFT_CENTER, &l.name, medium(14.0), fg.gamma_multiply(name_alpha));
                // número de trazos: se corre a la izquierda cuando aparecen las acciones
                p.text(
                    pos2(row.right() - 22.0 - 70.0 * act, cy),
                    Align2::RIGHT_CENTER,
                    format!("{}", l.strokes.len()),
                    regular(12.0),
                    fg_mut,
                );
            }

            let up_r = Rect::from_center_size(pos2(row.right() - 62.0, cy), vec2(32.0, 32.0));
            let del_r = Rect::from_center_size(pos2(row.right() - 26.0, cy), vec2(32.0, 32.0));
            let can_up = i + 1 < n && alive;
            let can_del = live > 1 && alive;
            for (r, ic, ok, which) in [(up_r, Icon::Up, can_up, 0), (del_r, Icon::Trash, can_del, 1)] {
                let b = ui.interact(r, id.with(("btn", which)), if ok && act > 0.5 { Sense::click() } else { Sense::hover() });
                let bh = anim_bool(&ctx, id.with(("bh", which)), b.hovered() && ok, (0.3, Curve::Ease), (0.3, Curve::Ease));
                let rc = r.center() + vec2(6.0 * (1.0 - act), 0.0);
                p.circle_filled(rc, 15.0, fg.gamma_multiply(0.12 * bh * act));
                icon(&p, ic, rc, 16.0, fg.gamma_multiply(act * if ok { 1.0 } else { 0.3 }));
                let tip = if which == 0 { "Subir capa" } else { "Borrar capa" };
                if b.on_hover_text(tip).clicked() && ok {
                    if which == 0 {
                        move_up = Some(i);
                    } else {
                        delete = Some(i);
                    }
                }
            }

            if resp.double_clicked() && alive {
                start_rename = Some(uid);
            } else if resp.clicked() && alive {
                select = Some(i);
            }
            if resp.hovered() && alive {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }

        if let Some(i) = toggle_vis {
            self.layers[i].visible = !self.layers[i].visible;
        }
        if let Some(i) = select {
            self.active = i;
        }
        if let Some(uid) = start_rename {
            self.renaming = Some(uid);
            if let Some(i) = self.layers.iter().position(|l| l.uid == uid) {
                self.active = i;
            }
        }
        if let Some(i) = move_up {
            // salta capas que se están yendo
            if let Some(j) = (i + 1..self.layers.len()).find(|&j| self.layers[j].dying.is_none()) {
                self.layers.swap(i, j);
                if self.active == i {
                    self.active = j;
                } else if self.active == j {
                    self.active = i;
                }
                self.undo.clear();
                self.redo.clear();
            }
        }
        if let Some(i) = delete {
            self.layers[i].dying = Some(now);
            if self.active == i {
                let pick = (0..self.layers.len())
                    .filter(|&j| j != i && self.layers[j].dying.is_none())
                    .min_by_key(|&j| (j as i64 - i as i64).abs());
                if let Some(j) = pick {
                    self.active = j;
                }
            }
        }

        ui.add_space(4.0);
        let l = &mut self.layers[self.active];
        slider(ui, t, Id::unique("sl-op"), "Opacidad de la capa", &mut l.opacity, 0.0..=1.0, 0.01, |v| {
            format!("{:.0}%", v * 100.0)
        });
    }

    fn reference_section(&mut self, ui: &mut egui::Ui, t: &Tok, now: f64) {
        let ctx = ui.ctx().clone();
        let live = self.live_refs();
        let help = match self.refs.get(self.ref_current).filter(|r| r.dying.is_none()) {
            Some(r) => {
                let name: String = if r.name.chars().count() > 21 {
                    r.name.chars().take(20).collect::<String>() + "…"
                } else {
                    r.name.clone()
                };
                format!("«{name}» · no se exporta")
            }
            None => "Imagen para calcar · no se exporta".to_owned(),
        };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - 48.0);
                section(ui, t, "Referencia", &help);
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                let ic = if self.ref_visible { Icon::Eye } else { Icon::EyeOff };
                if pill_sized(ui, t, Id::unique("ref-eye"), ic, 38.0, live > 0, Kind::Soft)
                    .on_hover_text("Mostrar / ocultar la referencia")
                    .clicked()
                {
                    self.ref_visible = !self.ref_visible;
                }
            });
        });

        let has = anim_bool(&ctx, Id::unique("ref-has"), live > 0, (0.45, Curve::Content), (0.3, Curve::Ease));
        grow(ui, Id::unique("ref-grow"), |ui| {
            if live == 0 && self.refs.is_empty() {
                ui.multiply_opacity(1.0 - has);
                self.ref_empty_card(ui, t);
            } else {
                ui.multiply_opacity(has.max(0.0));
                self.ref_thumbs(ui, t, now);
                ui.add_space(10.0);
                slider(ui, t, Id::unique("sl-ref-op"), "Opacidad", &mut self.ref_opacity, 0.05..=1.0, 0.01, |v| {
                    format!("{:.0}%", v * 100.0)
                });
                ui.add_space(4.0);
                slider(ui, t, Id::unique("sl-ref-s"), "Tamaño", &mut self.ref_scale, 0.2..=3.0, 0.01, |v| {
                    format!("{:.0}%", v * 100.0)
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (kind, l) =
                        if self.ref_moving { (Kind::Primary, "Listo") } else { (Kind::Soft, "Mover") };
                    if pill(ui, t, Id::unique("ref-move"), Some(Icon::Move), l, kind, live > 0)
                        .on_hover_text("Arrastra la referencia en el lienzo")
                        .clicked()
                    {
                        self.ref_moving = !self.ref_moving;
                    }
                    let off = self.ref_offset.length() > 0.5 || (self.ref_scale - 1.0).abs() > 0.005;
                    if pill(ui, t, Id::unique("ref-center"), Some(Icon::Fit), "Centrar", Kind::Soft, off)
                        .on_hover_text("Vuelve a su tamaño y posición")
                        .clicked()
                    {
                        self.ref_offset = Vec2::ZERO;
                        self.ref_scale = 1.0;
                    }
                });
            }
        });
        if let Some((e, at)) = &self.ref_error {
            let a = 1.0 - since(&ctx, *at + 3.0, 0.0, 0.5, Curve::EaseIn);
            if a <= 0.0 {
                self.ref_error = None;
            } else {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(format!("No se pudo abrir {e}")).font(regular(12.0)).color(t.mut_.gamma_multiply(a)));
                ctx.request_repaint();
            }
        }
    }

    /// Tarjeta vacía: clic para elegir imágenes (o arrastrarlas a la ventana).
    fn ref_empty_card(&mut self, ui: &mut egui::Ui, t: &Tok) {
        let ctx = ui.ctx().clone();
        let w = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(vec2(w, 84.0), Sense::click());
        let hov = anim_bool(&ctx, Id::unique("ref-empty-h"), resp.hovered(), (0.3, Curve::Ease), (0.3, Curve::Ease));
        let press = anim_bool(&ctx, Id::unique("ref-empty-p"), resp.is_pointer_button_down_on(), (0.15, Curve::Bounce), (0.45, Curve::Bounce));
        let r2 = Rect::from_center_size(r.center(), r.size() * (1.0 - 0.02 * press));
        let p = ui.painter();
        p.rect_filled(r2, 20.0, t.fill.lerp_to_gamma(t.ink_on_tray(0.12), hov * 0.6));
        icon(p, Icon::Image, pos2(r2.left() + 34.0, r2.center().y - 1.5 * hov), 22.0, t.ink);
        let busy = self.ref_loader.busy();
        let title = if busy { "Cargando…" } else { "Añadir imágenes" };
        paint_swap(ui, p, Id::unique("ref-empty-t"), title, pos2(r2.left() + 62.0, r2.center().y - 9.0), Align2::LEFT_CENTER, medium(13.5), t.ink);
        p.text(r2.left_center() + vec2(62.0, 10.0), Align2::LEFT_CENTER, "o arrástralas a la ventana", regular(12.0), t.mut_);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.ref_loader.pick(&ctx);
        }
    }

    /// Miniaturas: clic para elegir cuál se ve, × para quitarla, + para añadir más.
    fn ref_thumbs(&mut self, ui: &mut egui::Ui, t: &Tok, now: f64) {
        let ctx = ui.ctx().clone();
        const S: f32 = 64.0;
        const GAP: f32 = 8.0;
        let w = ui.available_width();
        let cols = (((w + GAP) / (S + GAP)).floor() as usize).max(1);
        // las que se van no ocupan lugar (las demás se deslizan a su sitio)
        let slots: Vec<Option<usize>> = {
            let mut k = 0;
            self.refs
                .iter()
                .map(|r| {
                    if r.dying.is_none() {
                        k += 1;
                        Some(k - 1)
                    } else {
                        None
                    }
                })
                .collect()
        };
        let n_tiles = self.live_refs() + 1;
        let rows = n_tiles.div_ceil(cols);
        let target_h = rows as f32 * (S + GAP) - GAP;
        let h = anim(&ctx, Id::unique("ref-thumbs-h"), target_h, 0.5, Curve::Height);
        let (area, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let pos_of = |k: usize| area.min + vec2((k % cols) as f32 * (S + GAP), (k / cols) as f32 * (S + GAP));

        let mut select = None;
        let mut remove = None;
        for (i, r) in self.refs.iter().enumerate() {
            let id = Id::unique(("ref-th", r.uid));
            let slot = slots[i].unwrap_or(0);
            let target = pos_of(slot);
            let x = anim(&ctx, id.with("x"), target.x, 0.5, Curve::BounceSoft);
            let y = anim(&ctx, id.with("y"), target.y, 0.5, Curve::BounceSoft);
            let born = since(&ctx, r.born, 0.0, 0.5, Curve::Bounce);
            let gone = r.dying.map_or(0.0, |d| since(&ctx, d, 0.0, 0.35, Curve::EaseIn));
            let k = (born * (1.0 - gone)).max(0.0);
            if k <= 0.01 {
                continue;
            }
            let alive = r.dying.is_none();
            let rect = Rect::from_min_size(pos2(x, y), vec2(S, S));
            let resp = ui.interact(rect, id, if alive { Sense::click() } else { Sense::hover() });
            let sel = anim_bool(&ctx, id.with("s"), alive && i == self.ref_current, (0.4, Curve::Bounce), (0.3, Curve::Ease));
            let hov = anim_bool(&ctx, id.with("h"), alive && resp.hovered(), (0.3, Curve::Ease), (0.3, Curve::Ease));
            let vr = Rect::from_center_size(rect.center() - vec2(0.0, 2.0 * hov), rect.size() * (0.6 + 0.4 * k));
            let p = ui.painter().with_clip_rect(ui.clip_rect());
            let a = k.min(1.0);
            p.add(t.knob_shadow().as_shape(vr, 16.0));
            p.rect_filled(vr, 16.0, PAPER.gamma_multiply(a));
            // imagen entera dentro de la miniatura
            let inner = vr.shrink(6.0);
            let f = (inner.width() / r.size.x).min(inner.height() / r.size.y);
            let ir = Rect::from_center_size(inner.center(), r.size * f);
            egui::Image::new((r.tex.id(), ir.size()))
                .corner_radius(6)
                .tint(Color32::WHITE.gamma_multiply(a))
                .paint_at(ui, ir);
            // anillo de la seleccionada (invertido, como el resto de la interfaz)
            if sel > 0.01 {
                p.rect_stroke(vr.expand(1.0 + 1.5 * sel), 17.0, Stroke::new(2.5 * sel, t.ink.gamma_multiply(a)), egui::StrokeKind::Outside);
            }
            // botón quitar (aparece al pasar)
            let xr = Rect::from_center_size(vr.right_top() + vec2(-12.0, 12.0), vec2(22.0, 22.0));
            let xb = ui.interact(xr, id.with("x-btn"), if alive && hov > 0.5 { Sense::click() } else { Sense::hover() });
            let xh = anim_bool(&ctx, id.with("xh"), xb.hovered(), (0.25, Curve::Ease), (0.25, Curve::Ease));
            if hov > 0.01 {
                p.circle_filled(xr.center(), 10.0 + 1.0 * xh, t.ink.gamma_multiply(hov * (0.85 + 0.15 * xh) * a));
                let c = xr.center();
                let d = 3.5;
                let st = Stroke::new(1.6, t.tray.gamma_multiply(hov * a));
                p.line_segment([c - vec2(d, d), c + vec2(d, d)], st);
                p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], st);
            }
            if xb.on_hover_text("Quitar").clicked() {
                remove = Some(i);
            } else if resp.clicked() {
                select = Some(i);
            }
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }

        // casilla "+" al final
        let k_add = n_tiles - 1;
        let target = pos_of(k_add);
        let id = Id::unique("ref-add-tile");
        let x = anim(&ctx, id.with("x"), target.x, 0.5, Curve::BounceSoft);
        let y = anim(&ctx, id.with("y"), target.y, 0.5, Curve::BounceSoft);
        let rect = Rect::from_min_size(pos2(x, y), vec2(S, S));
        let resp = ui.interact(rect, id, Sense::click());
        let hov = anim_bool(&ctx, id.with("h"), resp.hovered(), (0.3, Curve::Ease), (0.3, Curve::Ease));
        let press = anim_bool(&ctx, id.with("p"), resp.is_pointer_button_down_on(), (0.15, Curve::Bounce), (0.45, Curve::Bounce));
        let vr = Rect::from_center_size(rect.center() - vec2(0.0, 2.0 * hov * (1.0 - press)), rect.size() * (1.0 - 0.05 * press));
        let p = ui.painter();
        p.rect_filled(vr, 16.0, t.fill.lerp_to_gamma(t.ink_on_tray(0.12), hov * 0.6));
        let busy = self.ref_loader.busy();
        let spin = anim_bool(&ctx, id.with("busy"), busy, (0.3, Curve::Ease), (0.3, Curve::Ease));
        icon(p, Icon::Plus, vr.center(), 20.0, t.ink.gamma_multiply(1.0 - spin));
        if spin > 0.01 {
            // tres puntos que laten mientras carga
            for j in 0..3 {
                let ph = ((now * 4.0) as f32 - j as f32 * 0.7).sin() * 0.5 + 0.5;
                p.circle_filled(vr.center() + vec2((j as f32 - 1.0) * 9.0, 0.0), 2.5 + 1.0 * ph, t.ink.gamma_multiply(spin * (0.4 + 0.6 * ph)));
            }
            ctx.request_repaint();
        }
        if resp.on_hover_text("Añadir imágenes").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.ref_loader.pick(&ctx);
        }

        if let Some(i) = select {
            self.ref_current = i;
            self.ref_visible = true;
        }
        if let Some(i) = remove {
            self.remove_ref(i, now);
        }
    }

    fn canvas_section(&mut self, ui: &mut egui::Ui, t: &Tok) {
        section(ui, t, "Lienzo", "1000 × 1000 px");
        switch_row(ui, t, Id::unique("tr"), "Exportar sin fondo", "Ideal para PNGTuber", &mut self.export_transparent);
    }

    // ------------------------------------------------------------ exportar

    fn export_job(&self) -> export::Job {
        let layers = self
            .layers
            .iter()
            .filter(|l| l.visible && l.dying.is_none())
            .map(|l| export::LayerSnap {
                strokes: l.strokes.clone(),
                amount: l.wiggle_amount,
                fps: l.wiggle_fps,
                variants: l.variants(),
                opacity: l.opacity,
            })
            .collect();
        export::Job {
            layers,
            format: self.export_format,
            scale: [1.0, 0.5, 0.25][self.export_scale],
            transparent: self.export_transparent,
            crop: self.export_crop,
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
                let w = 340.0;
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
        let has_ink = job.layers.iter().any(|l| !l.strokes.is_empty());
        let (fps, frames) = export::timing(&job.layers);
        let help = if has_ink {
            format!("{frames} frames · {fps} fps · bucle perfecto")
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
        ui.add_space(10.0);
        switch_row(ui, t, Id::unique("exp-tr"), "Sin fondo", "Transparente (si no, blanco)", &mut self.export_transparent);
        ui.add_space(6.0);
        switch_row(ui, t, Id::unique("exp-crop"), "Recortar al dibujo", "Quita el espacio vacío alrededor", &mut self.export_crop);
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
                let fit_zoom = ((area.width() - 80.0) / CANVAS_W).min((area.height() - 140.0) / CANVAS_H).max(0.1);
                let fit_pan = vec2(0.0, -30.0);
                if self.fit_pending {
                    self.zoom = fit_zoom;
                    self.pan = fit_pan;
                    self.fit_pending = false;
                }
                if let Some(va) = &self.view_anim {
                    let k = since(&ctx, va.start, 0.0, 0.6, Curve::Content);
                    self.zoom = va.from_zoom + (va.to_zoom - va.from_zoom) * k;
                    self.pan = va.from_pan + (va.to_pan - va.from_pan) * k;
                    if k >= 1.0 {
                        self.view_anim = None;
                    }
                }

                // zoom con rueda hacia el cursor
                if resp.hovered() {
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
                let doc = Rect::from_center_size(center, vec2(CANVAS_W, CANVAS_H) * self.zoom);
                let zoom = self.zoom;
                let to_screen = move |p: Pos2| doc.min + p.to_vec2() * zoom;
                let to_doc = move |p: Pos2| pos2((p.x - doc.min.x) / zoom, (p.y - doc.min.y) / zoom);

                // papel blanco con sombra suave
                painter.add(t.soft_shadow(1.0).as_shape(doc, 10.0));
                painter.rect_filled(doc, 10.0, PAPER.gamma_multiply(intro.max(0.0)));
                painter.rect_stroke(doc, 10.0, Stroke::new(1.0, t.rule), egui::StrokeKind::Outside);

                // entrada del ratón
                let moving_ref = self.ref_moving && self.live_refs() > 0;
                let middle = resp.dragged_by(egui::PointerButton::Middle);
                if (self.tool == Tool::Hand && resp.dragged_by(egui::PointerButton::Primary)) || middle {
                    self.view_anim = None;
                    self.pan += resp.drag_delta();
                } else if self.closing.is_some() {
                    // con el aviso de cerrar abierto no se dibuja
                } else if moving_ref {
                    if resp.dragged_by(egui::PointerButton::Primary) {
                        self.ref_offset += resp.drag_delta() / self.zoom;
                    }
                } else if let Some(mp) = resp.interact_pointer_pos() {
                    let dp = to_doc(mp);
                    match self.tool {
                        Tool::Brush => {
                            if resp.drag_started_by(egui::PointerButton::Primary)
                                || (resp.clicked_by(egui::PointerButton::Primary) && self.current.is_none())
                            {
                                let origin = ui.input(|i| i.pointer.press_origin()).map(to_doc).unwrap_or(dp);
                                let mut points = vec![origin];
                                if (dp - origin).length() > 0.5 {
                                    points.push(dp);
                                }
                                self.current =
                                    Some(StrokeData { points, color: self.color, width: self.width, seed: hash(self.next_seed) });
                                self.next_seed += 1;
                            } else if let Some(cur) = &mut self.current {
                                if (*cur.points.last().unwrap() - dp).length() > 1.5 / self.zoom.max(0.5) {
                                    cur.points.push(dp);
                                }
                            }
                        }
                        Tool::Eraser => {
                            if resp.is_pointer_button_down_on() {
                                let radius = 12.0 / self.zoom;
                                let layer = &mut self.layers[self.active];
                                let mut i = 0;
                                while i < layer.strokes.len() {
                                    if stroke_hit(&layer.strokes[i], dp, radius) {
                                        let s = layer.strokes.remove(i);
                                        self.erasing.push((i, s));
                                    } else {
                                        i += 1;
                                    }
                                }
                            }
                        }
                        Tool::Hand => {}
                    }
                }
                if !ui.input(|i| i.pointer.primary_down()) {
                    if let Some(s) = self.current.take() {
                        self.layers[self.active].strokes.push(s.clone());
                        self.undo.push(Action::Added { layer: self.active, stroke: s });
                        self.redo.clear();
                    }
                    if !self.erasing.is_empty() {
                        let strokes = std::mem::take(&mut self.erasing);
                        self.undo.push(Action::Erased { layer: self.active, strokes });
                        self.redo.clear();
                    }
                }

                let doc_painter = painter.with_clip_rect(doc.intersect(area));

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
                    let rr = reference::fit_rect(r.size, vec2(CANVAS_W, CANVAS_H), rs, ro);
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

                // capas (la visibilidad y la opacidad se animan)
                for (li, layer) in self.layers.iter().enumerate() {
                    let id = Id::unique(("layer", layer.uid));
                    let vis = anim_bool(
                        &ctx,
                        id.with("cv"),
                        layer.visible && layer.dying.is_none(),
                        (0.35, Curve::Ease),
                        (0.3, Curve::Ease),
                    );
                    if vis <= 0.001 {
                        continue;
                    }
                    let n = layer.variants();
                    let variant = if self.playing { (now * layer.wiggle_fps as f64) as usize % n } else { 0 };
                    let op = anim(&ctx, id.with("op"), layer.opacity, 0.3, Curve::Ease);
                    let draw = |s: &StrokeData| {
                        let pts: Vec<Pos2> =
                            wiggle_points(s, variant, layer.wiggle_amount).into_iter().map(to_screen).collect();
                        paint_stroke(&doc_painter, &pts, s.width * zoom, s.color.gamma_multiply(op * vis));
                    };
                    for s in &layer.strokes {
                        draw(s);
                    }
                    if li == self.active {
                        if let Some(cur) = &self.current {
                            draw(cur);
                        }
                    }
                }

                // pista cuando está vacío (se desvanece al empezar)
                let empty =
                    self.layers.iter().all(|l| l.strokes.is_empty()) && self.current.is_none() && self.live_refs() == 0;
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

                // cursor
                if moving_ref {
                    if resp.hovered() {
                        ctx.set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
                    }
                } else if let Some(hp) = resp.hover_pos() {
                    match self.tool {
                        Tool::Brush => {
                            // solo la bolita del tamaño del pincel (sin la cruz del sistema)
                            let r = (self.width * self.zoom * 0.5).max(2.5);
                            painter.circle_stroke(hp, r + 1.0, Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.85)));
                            painter.circle_stroke(hp, r, Stroke::new(1.2, INK_FIXED.gamma_multiply(0.75)));
                            ctx.set_cursor_icon(egui::CursorIcon::None);
                        }
                        Tool::Eraser => {
                            painter.circle_filled(hp, 12.0, INK_FIXED.gamma_multiply(0.06));
                            painter.circle_stroke(hp, 12.0, Stroke::new(1.5, INK_FIXED.gamma_multiply(0.8)));
                            ctx.set_cursor_icon(egui::CursorIcon::None);
                        }
                        Tool::Hand => ctx.set_cursor_icon(if resp.dragged() {
                            egui::CursorIcon::Grabbing
                        } else {
                            egui::CursorIcon::Grab
                        }),
                    }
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
                        self.bottom_bar(ui, t, now, fit_zoom, fit_pan);
                    });
            });
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui, t: &Tok, now: f64, fit_zoom: f32, fit_pan: Vec2) {
        tray_frame(t, 30, egui::Margin::symmetric(8, 8)).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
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

                // frames: puntos quietos (uno por variante); solo se animan si cambia la cantidad
                let layer = &self.layers[self.active];
                let n = layer.variants();
                let (fr, _) = ui.allocate_exact_size(vec2(6.0 * 14.0, 44.0), Sense::hover());
                let play_k = anim_bool(&ctx, Id::unique("fd-play"), self.playing, (0.3, Curve::Ease), (0.3, Curve::Ease));
                let mut x = fr.left();
                for i in 0..6 {
                    let present = anim_bool(&ctx, Id::unique(("fd-p", i)), i < n, (0.45, Curve::Bounce), (0.3, Curve::EaseIn));
                    let pr = present.max(0.0);
                    let w = 8.0 * pr;
                    if w > 0.3 {
                        let r = Rect::from_center_size(pos2(x + w * 0.5, fr.center().y), vec2(w, w));
                        let c = t.ink_on_tray(0.25).lerp_to_gamma(t.ink.gamma_multiply(0.7), play_k);
                        ui.painter().rect_filled(r, 4.0, c.gamma_multiply(pr.min(1.0)));
                    }
                    x += w + 6.0 * pr;
                }
                let info = format!("{n} frames · {:.0} fps", layer.wiggle_fps);
                let (ir, _) = ui.allocate_exact_size(vec2(112.0, 44.0), Sense::hover());
                paint_swap(ui, ui.painter(), Id::unique("fr-info"), &info, ir.left_center(), Align2::LEFT_CENTER, regular(13.0), t.mut_);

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
