//! Herramientas del lienzo: pincel (con estabilizador y línea recta con Shift), borrador,
//! formas, relleno, lazo (seleccionar y mover/girar/escalar trazos), **Animar** (pose de la capa
//! con pivote → fotogramas clave) y el cuentagotas (Alt + clic).
//!
//! Todo lo que se dibuja se guarda en coordenadas de la capa: si la capa está movida o girada
//! por la animación, el puntero se convierte con la inversa de su transformación.

use egui::{Align2, Color32, Id, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

use crate::anim::{Curve, anim_bool, glide};
use crate::fill::{self, FillData, Wall};
use crate::geom::{Affine, Pose, point_in_poly};
use crate::icons::{Icon, icon};
use crate::keys;
use crate::theme::{Tok, medium};
use crate::{AnimState, App, Content, INK_FIXED, StrokeData, Tool, hash, stroke_hit};

#[derive(Clone, Copy, PartialEq)]
pub enum ShapeKind {
    Line,
    Rect,
    Ellipse,
}

impl ShapeKind {
    pub const ALL: [(ShapeKind, Icon, &'static str); 3] = [
        (ShapeKind::Line, Icon::Line, "Línea · Shift = ángulos de 45°"),
        (ShapeKind::Rect, Icon::Rect, "Rectángulo · Shift = cuadrado"),
        (ShapeKind::Ellipse, Icon::Ellipse, "Círculo · Shift = perfecto"),
    ];
}

/// Trazos y rellenos elegidos con el lazo (índices en la capa).
pub struct Selection {
    pub layer: u64,
    pub strokes: Vec<usize>,
    pub fills: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Grab {
    Move,
    Rotate,
    Scale,
    Pivot,
}

pub struct SelDrag {
    grab: Grab,
    /// puntero al empezar (coordenadas de la capa)
    start: Pos2,
    center: Pos2,
    before: Content,
    /// ángulo acumulado (para girar más de media vuelta sin saltos)
    last_angle: f32,
    turned: f32,
}

pub struct PoseDrag {
    grab: Grab,
    start: Pos2,
    start_pose: Pose,
    pivot_world: Pos2,
    m_start: Affine,
    before: AnimState,
    t: f32,
    last_angle: f32,
    turned: f32,
}

/// De documento a pantalla y al revés.
#[derive(Clone, Copy)]
pub struct View {
    pub min: Pos2,
    pub zoom: f32,
}

impl View {
    pub fn s(&self, p: Pos2) -> Pos2 {
        self.min + p.to_vec2() * self.zoom
    }
    pub fn d(&self, p: Pos2) -> Pos2 {
        pos2((p.x - self.min.x) / self.zoom, (p.y - self.min.y) / self.zoom)
    }
}

/// Puntos de una forma entre `a` y `b` (con Shift: proporciones fijas).
pub fn shape_points(kind: ShapeKind, a: Pos2, mut b: Pos2, shift: bool) -> Vec<Pos2> {
    let d = b - a;
    match kind {
        ShapeKind::Line => {
            if shift {
                // ángulos de 45°
                let ang = (d.y.atan2(d.x) / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4;
                b = a + Vec2::angled(ang) * d.length();
            }
            line_points(a, b)
        }
        ShapeKind::Rect => {
            if shift {
                let m = d.x.abs().max(d.y.abs());
                b = a + vec2(m * d.x.signum(), m * d.y.signum());
            }
            let c = [a, pos2(b.x, a.y), b, pos2(a.x, b.y), a];
            let mut out = Vec::new();
            for w in c.windows(2) {
                let seg = line_points(w[0], w[1]);
                out.extend_from_slice(&seg[..seg.len() - 1]);
            }
            out.push(a);
            out
        }
        ShapeKind::Ellipse => {
            if shift {
                let m = d.x.abs().max(d.y.abs());
                b = a + vec2(m * d.x.signum(), m * d.y.signum());
            }
            let r = Rect::from_two_pos(a, b);
            let (rx, ry) = (r.width() * 0.5, r.height() * 0.5);
            let per = std::f32::consts::TAU * ((rx * rx + ry * ry) * 0.5).sqrt();
            let n = ((per / 3.0) as usize).clamp(24, 720);
            let mut out: Vec<Pos2> = (0..n)
                .map(|i| {
                    let t = i as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                    r.center() + vec2(rx * t.cos(), ry * t.sin())
                })
                .collect();
            out.push(out[0]);
            out
        }
    }
}

/// Recta con puntos cada ~3 px (así tiembla igual que un trazo a mano).
pub fn line_points(a: Pos2, b: Pos2) -> Vec<Pos2> {
    let n = (((b - a).length() / 3.0) as usize).max(1);
    (0..=n).map(|i| a + (b - a) * (i as f32 / n as f32)).collect()
}

fn angle(v: Vec2) -> f32 {
    v.y.atan2(v.x)
}

/// Diferencia de ángulos en (-π, π].
fn wrap(a: f32) -> f32 {
    let t = std::f32::consts::TAU;
    let mut a = a.rem_euclid(t);
    if a > std::f32::consts::PI {
        a -= t;
    }
    a
}

const HANDLE: f32 = 11.0;
const ROT_OFF: f32 = 30.0;

/// Asas de una caja transformada (en pantalla): esquinas y la de girar.
struct Gizmo {
    poly: [Pos2; 4],
    rot: Pos2,
    top_mid: Pos2,
}

fn gizmo(local: Rect, m: Affine, view: View) -> Gizmo {
    let poly = [local.left_top(), local.right_top(), local.right_bottom(), local.left_bottom()].map(|p| view.s(m.apply(p)));
    let top_mid = pos2((poly[0].x + poly[1].x) * 0.5, (poly[0].y + poly[1].y) * 0.5);
    let center = pos2(poly.iter().map(|p| p.x).sum::<f32>() / 4.0, poly.iter().map(|p| p.y).sum::<f32>() / 4.0);
    let out = (top_mid - center).normalized();
    let out = if out.is_finite() && out.length() > 0.5 { out } else { vec2(0.0, -1.0) };
    Gizmo { poly, rot: top_mid + out * ROT_OFF, top_mid }
}

fn hit_gizmo(g: &Gizmo, p: Pos2) -> Option<Grab> {
    if (p - g.rot).length() <= HANDLE + 2.0 {
        return Some(Grab::Rotate);
    }
    if g.poly.iter().any(|c| (p - *c).length() <= HANDLE) {
        return Some(Grab::Scale);
    }
    if point_in_poly(p, &g.poly) {
        return Some(Grab::Move);
    }
    None
}

fn paint_gizmo(p: &egui::Painter, g: &Gizmo, a: f32) {
    let ink = INK_FIXED.gamma_multiply(0.85 * a);
    let white = Color32::WHITE.gamma_multiply(0.9 * a);
    p.add(egui::Shape::closed_line(g.poly.to_vec(), Stroke::new(3.0, white)));
    p.add(egui::Shape::closed_line(g.poly.to_vec(), Stroke::new(1.2, ink)));
    p.line_segment([g.top_mid, g.rot], Stroke::new(1.2, ink));
    for c in g.poly {
        let r = Rect::from_center_size(c, vec2(9.0, 9.0));
        p.rect_filled(r, 2.5, white);
        p.rect_stroke(r, 2.5, Stroke::new(1.3, ink), egui::StrokeKind::Middle);
    }
    p.circle_filled(g.rot, 6.0, white);
    p.circle_stroke(g.rot, 6.0, Stroke::new(1.3, ink));
}

impl App {
    /// Color en un punto del lienzo: trazos y rellenos (de la capa de arriba hacia abajo),
    /// luego la referencia y, si no hay nada, el papel blanco.
    pub(crate) fn sample(&self, world: Pos2) -> Color32 {
        let tol = 1.5 / self.zoom.max(0.05);
        for li in (0..self.layers.len()).rev() {
            let l = &self.layers[li];
            if !l.visible || l.dying.is_some() || !l.talk.shows(self.talking) {
                continue;
            }
            let p = self.layer_m(li).inverse().apply(world);
            if let Some(s) = l.strokes.iter().rev().find(|s| stroke_hit(s, p, tol)) {
                return s.color;
            }
            if let Some(f) = l.fills.iter().rev().find(|f| f.hit(p)) {
                return f.color;
            }
        }
        if self.ref_visible {
            if let Some(r) = self.refs.get(self.ref_current).filter(|r| r.dying.is_none()) {
                let rr = crate::reference::fit_rect(r.size, self.canvas_size, self.ref_scale, self.ref_offset);
                if rr.contains(world) {
                    let u = ((world.x - rr.left()) / rr.width() * r.size.x) as usize;
                    let v = ((world.y - rr.top()) / rr.height() * r.size.y) as usize;
                    let (w, h) = (r.size.x as usize, r.size.y as usize);
                    if u < w && v < h {
                        let i = (v * w + u) * 4;
                        let px = &r.rgba[i..i + 4];
                        if px[3] > 8 {
                            return Color32::from_rgb(px[0], px[1], px[2]);
                        }
                    }
                }
            }
        }
        Color32::WHITE
    }

    fn hint(&mut self, text: &'static str, now: f64) {
        self.tool_hint = Some((text, now));
    }

    /// Entrada del ratón en el lienzo según la herramienta.
    pub(crate) fn canvas_input(&mut self, ui: &egui::Ui, resp: &egui::Response, view: View, now: f64) {
        let ctx = ui.ctx().clone();
        let (alt, shift) = ctx.input(|i| (i.modifiers.alt, i.modifiers.shift));
        let busy = self.current.is_some() || self.sel_drag.is_some() || self.pose_drag.is_some() || !self.lasso.is_empty();
        let ptr = resp.interact_pointer_pos();

        // cuentagotas: Alt + clic (o arrastrar) toma el color
        if alt && !busy {
            if let Some(mp) = ptr {
                if resp.is_pointer_button_down_on() && ctx.input(|i| i.pointer.primary_down()) {
                    self.color = self.sample(view.d(mp));
                }
            }
            return;
        }
        let Some(mp) = ptr else { return };
        let world = view.d(mp);
        let li = self.active;
        let m = self.layer_m(li);
        let inv = m.inverse();
        let dp = inv.apply(world);
        let k = m.scale_factor().max(1e-3);
        let pressed = resp.drag_started_by(egui::PointerButton::Primary)
            || (resp.clicked_by(egui::PointerButton::Primary) && !busy);
        let down = resp.is_pointer_button_down_on() && ctx.input(|i| i.pointer.primary_down());

        match self.tool {
            Tool::Brush => {
                if pressed && self.current.is_none() {
                    let origin = ctx.input(|i| i.pointer.press_origin()).map(|p| inv.apply(view.d(p))).unwrap_or(dp);
                    let mut points = vec![origin];
                    if (dp - origin).length() > 0.5 && self.stabilizer < 0.05 {
                        points.push(dp);
                    }
                    self.smooth = Some(origin);
                    self.current = Some(StrokeData { points, color: self.color, width: self.width / k, seed: hash(self.next_seed) });
                    self.next_seed += 1;
                } else if let Some(cur) = &mut self.current {
                    if shift {
                        // Shift: línea recta desde donde empezó el trazo
                        cur.points = line_points(cur.points[0], dp);
                        self.smooth = Some(dp);
                    } else {
                        // estabilizador: el trazo persigue al puntero (suaviza el pulso del ratón)
                        let follow = 1.0 - self.stabilizer * 0.93;
                        let sm = self.smooth.get_or_insert(dp);
                        *sm += (dp - *sm) * follow;
                        let q = *sm;
                        if (*cur.points.last().unwrap() - q).length() > 1.5 / (self.zoom * k).max(0.5) {
                            cur.points.push(q);
                        }
                        if self.stabilizer > 0.05 && (q - dp).length() > 0.3 {
                            ctx.request_repaint();
                        }
                    }
                }
            }
            Tool::Eraser => {
                if down {
                    if self.erase_before.is_none() {
                        self.erase_before = Some(self.layers[li].content());
                    }
                    let radius = self.eraser / self.zoom / k;
                    let layer = &mut self.layers[li];
                    layer.strokes.retain(|s| !stroke_hit(s, dp, radius));
                    // un clic dentro de un relleno lo quita
                    if resp.drag_started() || resp.clicked() || ctx.input(|i| i.pointer.any_pressed()) {
                        if let Some(i) = layer.fills.iter().rposition(|f| f.hit(dp)) {
                            layer.fills.remove(i);
                        }
                    }
                }
            }
            Tool::Shape => {
                if resp.drag_started_by(egui::PointerButton::Primary) && self.current.is_none() {
                    let origin = ctx.input(|i| i.pointer.press_origin()).map(|p| inv.apply(view.d(p))).unwrap_or(dp);
                    self.smooth = Some(origin);
                    self.current = Some(StrokeData { points: vec![origin], color: self.color, width: self.width / k, seed: hash(self.next_seed) });
                    self.next_seed += 1;
                }
                if let (Some(cur), Some(o)) = (&mut self.current, self.smooth) {
                    cur.points = shape_points(self.shape, o, dp, shift);
                }
            }
            Tool::Fill => {
                if resp.clicked_by(egui::PointerButton::Primary) {
                    self.fill_at(world, now);
                }
            }
            Tool::Lasso => self.lasso_input(&ctx, resp, view, world, now),
            Tool::Pose => self.pose_input(&ctx, resp, view, world, now),
            Tool::Hand => {}
        }
        let _ = now;
    }

    /// Al soltar el botón: termina lo que estaba en curso y lo guarda en el historial.
    pub(crate) fn finish_input(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.primary_down()) {
            return;
        }
        let uid = self.layers[self.active].uid;
        if let Some(mut s) = self.current.take() {
            // con estabilizador: el final alcanza al puntero
            if self.tool == Tool::Brush && s.points.len() == 1 && self.stabilizer > 0.05 {
                if let Some(p) = self.smooth {
                    if (p - s.points[0]).length() > 0.5 {
                        s.points.push(p);
                    }
                }
            }
            let ok = self.tool != Tool::Shape || s.points.len() > 2;
            if ok {
                self.layers[self.active].strokes.push(s.clone());
                self.undo.push(crate::Action::Added { layer: uid, stroke: s });
                self.redo.clear();
            }
        }
        self.smooth = None;
        if let Some(before) = self.erase_before.take() {
            self.push_content(uid, before);
        }
        if let Some(d) = self.sel_drag.take() {
            if let Some(layer) = self.sel.as_ref().map(|s| s.layer) {
                self.push_content(layer, d.before);
            }
        }
        if let Some(d) = self.pose_drag.take() {
            self.push_anim(uid, d.before);
        }
        if self.lasso.len() >= 3 {
            let poly = std::mem::take(&mut self.lasso);
            self.select_in(&poly);
        } else {
            self.lasso.clear();
        }
    }

    // ------------------------------------------------------------ relleno

    fn fill_at(&mut self, world: Pos2, now: f64) {
        let walls: Vec<(usize, Affine)> = (0..self.layers.len())
            .filter(|&i| {
                let l = &self.layers[i];
                l.visible && l.dying.is_none() && l.talk.shows(self.talking) && !l.strokes.is_empty()
            })
            .map(|i| (i, self.layer_m(i)))
            .collect();
        let walls: Vec<Wall> = walls.iter().map(|(i, m)| Wall { strokes: &self.layers[*i].strokes, m: *m }).collect();
        match fill::flood(&walls, self.canvas_size, world) {
            None => self.hint("Haz clic dentro de un área (no sobre la línea)", now),
            Some((mask, w, h, xf)) => {
                let li = self.active;
                let before = self.layers[li].content();
                let xf = self.layer_m(li).inverse().then_after(xf);
                self.layers[li].fills.push(FillData { color: self.color, w, h, mask: std::sync::Arc::new(mask), xf, tex: None });
                let uid = self.layers[li].uid;
                self.push_content(uid, before);
            }
        }
    }

    // ------------------------------------------------------------ lazo

    fn sel_bounds(&self) -> Option<Rect> {
        let sel = self.sel.as_ref()?;
        let l = &self.layers[self.layer_idx(sel.layer)?];
        let mut r = Rect::NOTHING;
        for &i in &sel.strokes {
            if let Some(s) = l.strokes.get(i) {
                for p in &s.points {
                    r.extend_with(*p);
                }
                r = r.expand(0.0);
            }
        }
        for &i in &sel.fills {
            if let Some(f) = l.fills.get(i) {
                r = r.union(f.bounds());
            }
        }
        (r.min.x <= r.max.x).then_some(r.expand(4.0))
    }

    fn select_in(&mut self, poly: &[Pos2]) {
        let li = self.active;
        let m = self.layer_m(li);
        let l = &self.layers[li];
        let strokes: Vec<usize> = l
            .strokes
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                let inside = s.points.iter().filter(|p| point_in_poly(m.apply(**p), poly)).count();
                inside * 2 >= s.points.len().max(1)
            })
            .map(|(i, _)| i)
            .collect();
        let fills: Vec<usize> = l
            .fills
            .iter()
            .enumerate()
            .filter(|(_, f)| point_in_poly(m.apply(f.bounds().center()), poly))
            .map(|(i, _)| i)
            .collect();
        self.sel = (!strokes.is_empty() || !fills.is_empty()).then(|| Selection { layer: l.uid, strokes, fills });
    }

    /// Borra lo seleccionado con el lazo (Supr).
    pub(crate) fn delete_selection(&mut self) -> bool {
        let Some(sel) = self.sel.take() else { return false };
        let Some(li) = self.layer_idx(sel.layer) else { return false };
        let before = self.layers[li].content();
        let l = &mut self.layers[li];
        let mut i = 0;
        l.strokes.retain(|_| {
            i += 1;
            !sel.strokes.contains(&(i - 1))
        });
        let mut j = 0;
        l.fills.retain(|_| {
            j += 1;
            !sel.fills.contains(&(j - 1))
        });
        self.push_content(sel.layer, before);
        true
    }

    fn lasso_input(&mut self, ctx: &egui::Context, resp: &egui::Response, view: View, world: Pos2, _now: f64) {
        // la selección es de la capa activa; si cambió de capa, se suelta
        if self.sel.as_ref().is_some_and(|s| s.layer != self.layers[self.active].uid) {
            self.sel = None;
        }
        let li = self.active;
        let m = self.layer_m(li);
        let inv = m.inverse();
        let local = inv.apply(world);
        let screen = view.s(world);
        let started = resp.drag_started_by(egui::PointerButton::Primary);
        if started {
            let origin_s = ctx.input(|i| i.pointer.press_origin()).unwrap_or(screen);
            let grab = self.sel_bounds().and_then(|b| hit_gizmo(&gizmo(b, m, view), origin_s));
            match (grab, self.sel_bounds()) {
                (Some(g), Some(b)) => {
                    let start = inv.apply(view.d(origin_s));
                    self.sel_drag = Some(SelDrag {
                        grab: g,
                        start,
                        center: b.center(),
                        before: self.layers[li].content(),
                        last_angle: angle(start - b.center()),
                        turned: 0.0,
                    });
                }
                _ => {
                    self.sel = None;
                    self.lasso = vec![view.d(origin_s)];
                }
            }
        } else if resp.clicked_by(egui::PointerButton::Primary) {
            // clic fuera de la selección: soltarla
            let inside = self.sel_bounds().is_some_and(|b| hit_gizmo(&gizmo(b, m, view), screen).is_some());
            if !inside {
                self.sel = None;
            }
        }
        if !self.lasso.is_empty() && resp.dragged() {
            if (*self.lasso.last().unwrap() - world).length() * self.zoom > 3.0 {
                self.lasso.push(world);
            }
        }
        let shift = ctx.input(|i| i.modifiers.shift);
        if let (Some(d), Some(sel)) = (&mut self.sel_drag, &self.sel) {
            let xf = match d.grab {
                Grab::Move | Grab::Pivot => Affine::translate(local - d.start),
                Grab::Scale => {
                    let f = (local - d.center).length() / (d.start - d.center).length().max(1e-3);
                    Affine::around(d.center, 0.0, f.clamp(0.02, 50.0))
                }
                Grab::Rotate => {
                    let a = angle(local - d.center);
                    d.turned += wrap(a - d.last_angle);
                    d.last_angle = a;
                    let mut r = d.turned;
                    if shift {
                        r = (r / 15f32.to_radians()).round() * 15f32.to_radians();
                    }
                    Affine::around(d.center, r, 1.0)
                }
            };
            let kf = xf.scale_factor();
            let layer = &mut self.layers[li];
            for &i in &sel.strokes {
                if let (Some(dst), Some(src)) = (layer.strokes.get_mut(i), d.before.strokes.get(i)) {
                    dst.points = src.points.iter().map(|p| xf.apply(*p)).collect();
                    dst.width = src.width * kf;
                }
            }
            for &i in &sel.fills {
                if let (Some(dst), Some(src)) = (layer.fills.get_mut(i), d.before.fills.get(i)) {
                    dst.xf = xf.then_after(src.xf);
                }
            }
        }
    }

    // ------------------------------------------------------------ animar (pose de la capa)

    fn pose_input(&mut self, ctx: &egui::Context, resp: &egui::Response, view: View, world: Pos2, now: f64) {
        let li = self.active;
        let g = crate::timeline::GRID;
        let t = (self.anim_t() * g).round() / g;
        if resp.drag_started_by(egui::PointerButton::Primary) || resp.clicked_by(egui::PointerButton::Primary) {
            if self.layers[li].is_empty() {
                self.hint("Esta capa está vacía: dibuja algo primero", now);
                return;
            }
        }
        if resp.drag_started_by(egui::PointerButton::Primary) && self.pose_drag.is_none() {
            let center = self.canvas_center();
            let m = self.layer_m(li);
            let l = &self.layers[li];
            let Some(b) = l.local_bounds() else { return };
            let pivot_local = l.pivot_or(center);
            let pivot_world = m.apply(pivot_local);
            let origin_s = ctx.input(|i| i.pointer.press_origin()).unwrap_or(view.s(world));
            let g = gizmo(b.expand(6.0), m, view);
            let grab = if (origin_s - view.s(pivot_world)).length() <= HANDLE + 2.0 {
                Grab::Pivot
            } else {
                hit_gizmo(&g, origin_s).unwrap_or(Grab::Rotate)
            };
            let start = view.d(origin_s);
            let before = l.anim_state();
            let start_pose = keys::pose_at(&l.keys, t);
            // fijar el pivote: si no, cambiaría al dibujar más en la capa
            self.layers[li].pivot.get_or_insert(pivot_local);
            self.playing = false;
            self.timeline_open = true;
            self.pose_drag = Some(PoseDrag {
                grab,
                start,
                start_pose,
                pivot_world,
                m_start: m,
                before,
                t,
                last_angle: angle(start - pivot_world),
                turned: 0.0,
            });
        }
        let shift = ctx.input(|i| i.modifiers.shift);
        let Some(d) = &mut self.pose_drag else { return };
        let mut pose = d.start_pose;
        match d.grab {
            Grab::Move => {
                let mut dv = world - d.start;
                if shift {
                    // Shift: solo horizontal o vertical
                    if dv.x.abs() > dv.y.abs() { dv.y = 0.0 } else { dv.x = 0.0 }
                }
                pose.pos += dv;
            }
            Grab::Rotate => {
                let a = angle(world - d.pivot_world);
                d.turned += wrap(a - d.last_angle);
                d.last_angle = a;
                let mut r = d.start_pose.rot + d.turned;
                if shift {
                    r = (r / 15f32.to_radians()).round() * 15f32.to_radians();
                }
                pose.rot = r;
            }
            Grab::Scale => {
                let f = (world - d.pivot_world).length() / (d.start - d.pivot_world).length().max(1e-3);
                pose.scale = (d.start_pose.scale * f).clamp(0.05, 20.0);
            }
            Grab::Pivot => {
                // mover el pivote no mueve el dibujo: se compensa cada clave
                let new = d.m_start.inverse().apply(world);
                let l = &mut self.layers[li];
                let old = d.before.pivot.unwrap_or(l.pivot.unwrap_or(new));
                let delta = old - new;
                l.keys = d.before.keys.clone();
                for k in &mut l.keys {
                    let a = Affine::around(Pos2::ZERO, k.pose.rot, k.pose.scale);
                    k.pose.pos += delta - a.apply_vec(delta);
                }
                l.pivot = Some(new);
                return;
            }
        }
        let t = d.t;
        let uid = keys::set_pose(&mut self.layers[li].keys, t, pose, &mut self.next_uid);
        self.sel_key = Some(uid);
    }

    // ------------------------------------------------------------ lo que se pinta encima

    /// Asas de Animar y del lazo, el lazo en curso, el cuentagotas y los avisos.
    pub(crate) fn canvas_overlay(&mut self, ui: &egui::Ui, painter: &egui::Painter, resp: &egui::Response, view: View, t: &Tok, now: f64) {
        let ctx = ui.ctx().clone();
        let li = self.active;
        let m = self.layer_m(li);

        // Animar: caja, asas, pivote y el camino que recorre el pivote
        let pose_on = anim_bool(&ctx, Id::unique("ov-pose"), self.tool == Tool::Pose && !self.layers[li].is_empty(), (0.35, Curve::Content), (0.2, Curve::EaseIn));
        if pose_on > 0.01 {
            let l = &self.layers[li];
            if let Some(b) = l.local_bounds() {
                let center = self.canvas_center();
                let pivot = l.pivot_or(center);
                if l.animated() {
                    let len = self.timeline.len;
                    let pts: Vec<Pos2> = (0..=48)
                        .map(|i| view.s(l.matrix(len * i as f32 / 48.0, center).apply(pivot)))
                        .collect();
                    for (i, p) in pts.iter().enumerate() {
                        if i % 2 == 0 {
                            painter.circle_filled(*p, 1.6, INK_FIXED.gamma_multiply(0.35 * pose_on));
                        }
                    }
                    for k in &l.keys {
                        let p = view.s(keys::pose_at(&l.keys, k.t).matrix(pivot).apply(pivot));
                        let sel = self.sel_key == Some(k.uid);
                        diamond(painter, p, if sel { 5.5 } else { 4.0 }, INK_FIXED.gamma_multiply(pose_on * if sel { 0.9 } else { 0.45 }));
                    }
                }
                let g = gizmo(b.expand(6.0), m, view);
                paint_gizmo(painter, &g, pose_on);
                let pw = view.s(m.apply(pivot));
                painter.circle_filled(pw, 7.5, Color32::WHITE.gamma_multiply(0.9 * pose_on));
                painter.circle_stroke(pw, 7.5, Stroke::new(1.5, INK_FIXED.gamma_multiply(pose_on)));
                for dv in [vec2(1.0, 0.0), vec2(0.0, 1.0)] {
                    painter.line_segment([pw - dv * 11.0, pw + dv * 11.0], Stroke::new(1.2, INK_FIXED.gamma_multiply(pose_on)));
                }
            }
        }

        // lazo en curso
        if self.lasso.len() >= 2 {
            let pts: Vec<Pos2> = self.lasso.iter().map(|p| view.s(*p)).collect();
            painter.add(egui::Shape::closed_line(pts.clone(), Stroke::new(3.0, Color32::WHITE.gamma_multiply(0.9))));
            painter.add(egui::Shape::closed_line(pts, Stroke::new(1.3, INK_FIXED.gamma_multiply(0.85))));
        }
        // selección
        let has_sel = self.tool == Tool::Lasso && self.sel.is_some();
        let sel_on = anim_bool(&ctx, Id::unique("ov-sel"), has_sel, (0.35, Curve::Bounce), (0.2, Curve::EaseIn));
        if sel_on > 0.01 {
            if let Some(b) = self.sel_bounds() {
                let g = gizmo(b, m, view);
                paint_gizmo(painter, &g, sel_on.clamp(0.0, 1.0));
            }
        }

        // cuentagotas: muestra el color bajo el cursor (arriba) y el actual (abajo)
        let alt = ctx.input(|i| i.modifiers.alt);
        let picking = alt && resp.hovered() && self.current.is_none();
        let pk = anim_bool(&ctx, Id::unique("ov-pick"), picking, (0.35, Curve::Bounce), (0.2, Curve::EaseIn));
        if let Some(hp) = resp.hover_pos().filter(|_| pk > 0.01) {
            let c = self.sample(view.d(hp));
            let center = hp + vec2(34.0, -34.0);
            let r = 20.0 * pk.clamp(0.0, 1.2);
            painter.add(t.knob_shadow().as_shape(Rect::from_center_size(center, Vec2::splat(r * 2.0)), r));
            painter.circle_filled(center, r + 3.0, Color32::WHITE);
            let top = egui::epaint::PathShape::convex_polygon(half_disc(center, r, true), c, Stroke::NONE);
            let bot = egui::epaint::PathShape::convex_polygon(half_disc(center, r, false), self.color, Stroke::NONE);
            painter.add(top);
            painter.add(bot);
            painter.circle_stroke(center, r + 3.0, Stroke::new(1.0, INK_FIXED.gamma_multiply(0.3)));
        }

        // aviso corto arriba del lienzo
        if let Some((text, at)) = self.tool_hint {
            let k_in = crate::anim::since(&ctx, at, 0.0, 0.45, Curve::Bounce);
            let k_out = crate::anim::since(&ctx, at + 2.2, 0.0, 0.3, Curve::EaseIn);
            if now > at + 2.6 {
                self.tool_hint = None;
            } else {
                let a = (k_in * (1.0 - k_out)).clamp(0.0, 1.0);
                let area = painter.clip_rect();
                let pos = pos2(area.center().x, area.top() + 26.0 - 10.0 * (1.0 - k_in));
                let galley = painter.layout_no_wrap(text.to_owned(), medium(13.5), t.tray);
                let r = Rect::from_center_size(pos, galley.size() + vec2(36.0, 20.0));
                painter.rect_filled(r, r.height() / 2.0, t.ink.gamma_multiply(a));
                painter.galley(r.center() - galley.size() * 0.5, galley, t.tray.gamma_multiply(a));
            }
        }
    }

    /// Cursor del lienzo según la herramienta.
    pub(crate) fn canvas_cursor(&self, ui: &egui::Ui, painter: &egui::Painter, resp: &egui::Response, view: View) {
        let ctx = ui.ctx().clone();
        let Some(hp) = resp.hover_pos() else { return };
        let alt = ctx.input(|i| i.modifiers.alt);
        // tamaños que crecen suave (Ctrl + rueda)
        let brush_r = glide(&ctx, Id::unique("cur-br"), (self.width * self.zoom * 0.5).max(2.5), 0.06);
        let eraser_r = glide(&ctx, Id::unique("cur-er"), self.eraser, 0.06);
        if alt && self.current.is_none() {
            icon(painter, Icon::Dropper, hp + vec2(9.0, -9.0), 20.0, INK_FIXED);
            painter.circle_filled(hp, 2.0, INK_FIXED);
            ctx.set_cursor_icon(egui::CursorIcon::None);
            return;
        }
        let ring = |r: f32| {
            painter.circle_stroke(hp, r + 1.0, Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.85)));
            painter.circle_stroke(hp, r, Stroke::new(1.2, INK_FIXED.gamma_multiply(0.75)));
        };
        match self.tool {
            Tool::Brush => {
                ring(brush_r);
                ctx.set_cursor_icon(egui::CursorIcon::None);
            }
            Tool::Shape => {
                ring(brush_r);
                for dv in [vec2(1.0, 0.0), vec2(0.0, 1.0)] {
                    painter.line_segment([hp - dv * 7.0, hp + dv * 7.0], Stroke::new(1.0, INK_FIXED.gamma_multiply(0.7)));
                }
                ctx.set_cursor_icon(egui::CursorIcon::None);
            }
            Tool::Eraser => {
                painter.circle_filled(hp, eraser_r, INK_FIXED.gamma_multiply(0.06));
                painter.circle_stroke(hp, eraser_r, Stroke::new(1.5, INK_FIXED.gamma_multiply(0.8)));
                ctx.set_cursor_icon(egui::CursorIcon::None);
            }
            Tool::Fill => {
                icon(painter, Icon::Bucket, hp + vec2(10.0, -10.0), 20.0, INK_FIXED);
                painter.circle_filled(hp, 3.0, self.color);
                painter.circle_stroke(hp, 3.0, Stroke::new(1.0, INK_FIXED));
                ctx.set_cursor_icon(egui::CursorIcon::None);
            }
            Tool::Lasso => {
                let m = self.layer_m(self.active);
                let grab = self.sel_bounds().and_then(|b| hit_gizmo(&gizmo(b, m, view), hp));
                ctx.set_cursor_icon(match (self.sel_drag.as_ref().map(|d| d.grab), grab) {
                    (Some(Grab::Move), _) => egui::CursorIcon::Grabbing,
                    (_, Some(Grab::Move)) => egui::CursorIcon::Move,
                    (_, Some(Grab::Scale)) | (Some(Grab::Scale), _) => egui::CursorIcon::ResizeNwSe,
                    (_, Some(Grab::Rotate)) | (Some(Grab::Rotate), _) => egui::CursorIcon::Alias,
                    _ => egui::CursorIcon::Crosshair,
                });
            }
            Tool::Pose => {
                let li = self.active;
                let l = &self.layers[li];
                let m = self.layer_m(li);
                let grab = self.pose_drag.as_ref().map(|d| d.grab).or_else(|| {
                    let b = l.local_bounds()?;
                    let pw = view.s(m.apply(l.pivot_or(self.canvas_center())));
                    if (hp - pw).length() <= HANDLE + 2.0 {
                        return Some(Grab::Pivot);
                    }
                    Some(hit_gizmo(&gizmo(b.expand(6.0), m, view), hp).unwrap_or(Grab::Rotate))
                });
                match grab {
                    Some(Grab::Move) => ctx.set_cursor_icon(egui::CursorIcon::Move),
                    Some(Grab::Scale) => ctx.set_cursor_icon(egui::CursorIcon::ResizeNwSe),
                    Some(Grab::Pivot) => ctx.set_cursor_icon(egui::CursorIcon::Crosshair),
                    Some(Grab::Rotate) => {
                        ctx.set_cursor_icon(egui::CursorIcon::Default);
                        icon(painter, Icon::Rotate, hp + vec2(16.0, 14.0), 18.0, INK_FIXED);
                    }
                    None => {}
                }
            }
            Tool::Hand => ctx.set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab }),
        }
        let _ = Sense::hover();
        let _ = Align2::CENTER_CENTER;
    }
}

/// Medio círculo (arriba o abajo) para la muestra del cuentagotas.
fn half_disc(c: Pos2, r: f32, top: bool) -> Vec<Pos2> {
    let n = 24;
    let (a0, a1) = if top { (std::f32::consts::PI, std::f32::consts::TAU) } else { (0.0, std::f32::consts::PI) };
    (0..=n).map(|i| c + Vec2::angled(a0 + (a1 - a0) * i as f32 / n as f32) * r).collect()
}

/// Rombo (fotograma clave).
pub fn diamond(p: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)], col, Stroke::NONE));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_close_and_constrain() {
        let e = shape_points(ShapeKind::Ellipse, pos2(0.0, 0.0), pos2(100.0, 40.0), true);
        assert_eq!(e.first(), e.last());
        // con Shift es un círculo: ancho = alto
        let r = e.iter().fold(Rect::NOTHING, |r, p| r.union(Rect::from_min_max(*p, *p)));
        assert!((r.width() - r.height()).abs() < 1.0);
        let l = shape_points(ShapeKind::Line, pos2(0.0, 0.0), pos2(100.0, 10.0), true);
        assert!((l.last().unwrap().y).abs() < 1e-3, "Shift deja la línea horizontal");
        let rc = shape_points(ShapeKind::Rect, pos2(0.0, 0.0), pos2(50.0, 20.0), false);
        assert_eq!(rc.first(), rc.last());
    }
}
