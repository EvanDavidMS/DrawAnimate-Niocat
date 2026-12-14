//! Línea de tiempo al estilo de los programas de animación: una fila de **cuadros** por capa
//! (12 por segundo), los **fotogramas clave** como puntos y entre ellos una barra con flecha
//! (ahí la app hace el movimiento sola). Arriba siempre dice el siguiente paso:
//! ① fotograma clave → ② avanzar en la línea → ③ mover o girar el dibujo → ④ play.

use egui::{Align2, Color32, Id, Rect, Sense, Stroke, UiBuilder, pos2, vec2};

use crate::anim::{Curve, anim_bool};
use crate::icons::{Icon, icon};
use crate::keys::{self, Ease, Mode};
use crate::theme::{Tok, medium, regular, semi};
use crate::widgets::{Kind, paint_swap, pill, pill_sized, round_icon, segmented};
use crate::{AnimState, App, Tool};

/// Fotograma clave que se está arrastrando a otro cuadro.
pub struct KeyDrag {
    uid: u64,
    layer: u64,
    before: AnimState,
    moved: bool,
}

/// Cuadros por segundo de la cuadrícula (las claves caen en un cuadro).
pub const GRID: f32 = 12.0;
const SNAP: f32 = 1.0 / GRID;
const ROW_H: f32 = 30.0;
const MAX_ROWS: usize = 5;
const NAME_W: f32 = 116.0;

fn frame_of(t: f32) -> i32 {
    (t * GRID).round() as i32
}

impl App {
    fn set_time(&mut self, t: f32) {
        self.phase = t.clamp(0.0, self.timeline.len);
    }

    /// Alto de la tarjeta (depende de cuántas capas hay).
    pub(crate) fn timeline_height(&self) -> f32 {
        let rows = self.live_layers().clamp(1, MAX_ROWS) as f32;
        14.0 + 44.0 + 10.0 + 18.0 + rows * ROW_H + 12.0 + 40.0 + 14.0
    }

    /// ← / →: un cuadro atrás o adelante.
    pub(crate) fn step_time(&mut self, dir: f32) {
        self.playing = false;
        let t = ((self.anim_t() / SNAP).round() + dir) * SNAP;
        self.set_time(t);
    }

    fn key_here(&self, li: usize) -> Option<keys::Key> {
        let f = frame_of(self.anim_t());
        self.layers[li].keys.iter().find(|k| frame_of(k.t) == f).copied()
    }

    /// Botón «Fotograma clave» (o K): pone una clave en el cuadro actual con la pose que tiene
    /// ahí, y deja lista la herramienta Animar para mover el dibujo.
    pub(crate) fn add_key_here(&mut self) {
        let li = self.active;
        if self.layers[li].is_empty() {
            self.tool_hint = Some(("Esta capa está vacía: dibuja algo primero", self.now));
            return;
        }
        if let Some(k) = self.key_here(li) {
            self.sel_key = Some(k.uid);
            self.set_tool(Tool::Pose);
            return;
        }
        let t = (self.anim_t() / SNAP).round() * SNAP;
        let center = self.canvas_center();
        let l = &mut self.layers[li];
        let before = l.anim_state();
        let pose = keys::pose_at(&l.keys, t);
        let pivot = l.pivot_or(center);
        l.pivot.get_or_insert(pivot);
        // la primera clave va donde está el cabezal (sin crear otra en 0)
        let uid = if l.keys.is_empty() {
            let uid = self.next_uid;
            self.next_uid += 1;
            l.keys.push(keys::Key { uid, t, pose, ease: Ease::Smooth });
            uid
        } else {
            keys::set_pose(&mut l.keys, t, pose, &mut self.next_uid)
        };
        self.sel_key = Some(uid);
        self.timeline_open = true;
        self.playing = false;
        self.set_tool(Tool::Pose);
        let luid = self.layers[li].uid;
        self.push_anim(luid, before);
        let n = self.layers[li].keys.len();
        let msg = if n == 1 { "Listo. Ahora avanza en la línea y pon otro fotograma clave" } else { "Ahora mueve o gira el dibujo" };
        self.tool_hint = Some((msg, self.now));
    }

    /// Quita la clave elegida (o la del cuadro actual).
    pub(crate) fn delete_key(&mut self) {
        let li = self.active;
        let uid = match self.sel_key.filter(|u| self.layers[li].keys.iter().any(|k| k.uid == *u)) {
            Some(u) => u,
            None => match self.key_here(li) {
                Some(k) => k.uid,
                None => return,
            },
        };
        let l = &mut self.layers[li];
        let Some(i) = l.keys.iter().position(|k| k.uid == uid) else { return };
        let before = l.anim_state();
        l.keys.remove(i);
        self.sel_key = None;
        let luid = l.uid;
        self.push_anim(luid, before);
    }

    fn set_ease(&mut self, uid: u64, e: Ease) {
        let li = self.active;
        let before = self.layers[li].anim_state();
        if let Some(k) = self.layers[li].keys.iter_mut().find(|k| k.uid == uid) {
            k.ease = e;
        }
        let luid = self.layers[li].uid;
        self.push_anim(luid, before);
    }

    /// El siguiente paso, en palabras.
    fn guide(&self) -> &'static str {
        let l = &self.layers[self.active];
        if l.is_empty() {
            return "Elige una capa con dibujo (clic en su nombre)";
        }
        let on_key = self.key_here(self.active).is_some();
        match l.keys.len() {
            0 => "Paso 1: pon un fotograma clave donde empieza el movimiento",
            1 if on_key => "Paso 2: haz clic más adelante en la línea",
            1 => "Paso 3: pon otro fotograma clave aquí y mueve o gira el dibujo",
            _ if self.playing => "Así se ve · pausa para seguir editando",
            _ if on_key => "Mueve o gira el dibujo con Animar · o dale ▶ para verlo",
            _ => "Dale ▶ para verlo · o pon más fotogramas clave",
        }
    }

    /// La tarjeta de la línea de tiempo; su alto se anima al abrir y cerrar.
    pub(crate) fn timeline_card(&mut self, ui: &mut egui::Ui, t: &Tok, width: f32) {
        let ctx = ui.ctx().clone();
        let k = anim_bool(&ctx, Id::unique("tl-open"), self.timeline_open, (0.55, Curve::Panel), (0.3, Curve::InOut));
        if k <= 0.005 {
            return;
        }
        let kc = k.clamp(0.0, 1.0);
        let card_h = self.timeline_height();
        let shown_h = crate::anim::anim(&ctx, Id::unique("tl-h"), card_h, 0.45, Curve::Height);
        let (slot, _) = ui.allocate_exact_size(vec2(width, (shown_h + 10.0) * k.max(0.0)), Sense::hover());
        let card = Rect::from_min_size(pos2(slot.left(), slot.bottom() - 10.0 - shown_h + 18.0 * (1.0 - kc)), vec2(width, shown_h));
        let mut child = ui.new_child(UiBuilder::new().max_rect(card).layout(egui::Layout::top_down(egui::Align::Min)));
        child.multiply_opacity(kc);
        child.set_clip_rect(card.expand(20.0));
        if !self.timeline_open {
            child.disable();
        }
        let ui = &mut child;
        let p = ui.painter().clone();
        p.add(t.soft_shadow(0.0).as_shape(card, 26.0));
        p.rect_filled(card, 26.0, t.tray);
        p.rect_stroke(card, 26.0, Stroke::new(1.0, t.rule), egui::StrokeKind::Inside);
        let inner = card.shrink2(vec2(18.0, 14.0));
        let len = self.timeline.len;
        let now_t = self.anim_t();

        // ---- encabezado: título + siguiente paso · duración, modo, cebolla, minimizar
        let row_a = Rect::from_min_size(inner.min, vec2(inner.width(), 44.0));
        let cy = row_a.center().y;
        icon(&p, Icon::Clock, pos2(row_a.left() + 12.0, cy), 20.0, t.ink);
        p.text(pos2(row_a.left() + 32.0, cy - 9.0), Align2::LEFT_CENTER, "Animación", semi(15.0), t.ink);
        paint_swap(ui, &p, Id::unique("tl-guide"), self.guide(), pos2(row_a.left() + 32.0, cy + 10.0), Align2::LEFT_CENTER, regular(12.5), t.mut_);

        let at = |right: f32, w: f32, h: f32| Rect::from_min_size(pos2(right - w, cy - h / 2.0), vec2(w, h));
        let min_r = at(row_a.right(), 36.0, 36.0);
        let onion_r = at(min_r.left() - 6.0, 36.0, 36.0);
        let mode_r = at(onion_r.left() - 10.0, 210.0, 38.0);
        let plus_r = at(mode_r.left() - 12.0, 30.0, 30.0);
        let len_r = at(plus_r.left(), 54.0, 30.0);
        let minus_r = at(len_r.left(), 30.0, 30.0);
        let place = |ui: &mut egui::Ui, r: Rect, add: &mut dyn FnMut(&mut egui::Ui)| {
            ui.scope_builder(UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| add(ui));
        };
        place(ui, min_r, &mut |ui| {
            if round_icon(ui, t, Id::unique("tl-min"), Icon::ChevronDown, 36.0, true).on_hover_text("Ocultar la línea de tiempo").clicked() {
                self.timeline_open = false;
            }
        });
        place(ui, onion_r, &mut |ui| {
            let kind = if self.onion { Kind::Primary } else { Kind::Soft };
            if pill_sized(ui, t, Id::unique("tl-onion"), Icon::Onion, 36.0, true, kind)
                .on_hover_text("Papel cebolla: en pausa se ve tenue la pose anterior y la siguiente")
                .clicked()
            {
                self.onion = !self.onion;
            }
        });
        place(ui, mode_r, &mut |ui| {
            let cur = if self.timeline.mode == Mode::Loop { 0 } else { 1 };
            if let Some(i) = segmented(ui, t, Id::unique("tl-mode"), &["Repetir", "Ida y vuelta"], Some(cur)) {
                self.timeline.mode = if i == 0 { Mode::Loop } else { Mode::PingPong };
            }
        });
        place(ui, plus_r, &mut |ui| {
            if round_icon(ui, t, Id::unique("tl-len+"), Icon::Plus, 30.0, len < keys::LEN_MAX).on_hover_text("Animación más larga").clicked() {
                self.timeline.len = (len + 0.5).min(keys::LEN_MAX);
            }
        });
        paint_swap(ui, &p, Id::unique("tl-len"), &format!("{len:.1} s").replace('.', ","), len_r.center(), Align2::CENTER_CENTER, medium(13.5), t.ink);
        place(ui, minus_r, &mut |ui| {
            if round_icon(ui, t, Id::unique("tl-len-"), Icon::Minus, 30.0, len > keys::LEN_MIN).on_hover_text("Animación más corta").clicked() {
                self.timeline.len = (len - 0.5).max(keys::LEN_MIN);
                self.phase = self.phase.min(self.timeline.len);
            }
        });

        // ---- cuadrícula: regla + una fila por capa
        let n = (len * GRID).round().max(1.0) as i32;
        let grid_top = row_a.bottom() + 10.0;
        let x0 = inner.left() + NAME_W;
        let x1 = inner.right();
        let cw = (x1 - x0) / n as f32;
        let cell_x = |f: i32| x0 + f as f32 * cw;
        let f_of_x = |x: f32| (((x - x0) / cw).floor() as i32).clamp(0, n - 1);
        let ruler = Rect::from_min_max(pos2(x0, grid_top), pos2(x1, grid_top + 18.0));
        let cur_f = frame_of(now_t).clamp(0, n - 1);
        for f in 0..=n {
            if f % GRID as i32 == 0 {
                let x = cell_x(f);
                p.line_segment([pos2(x, ruler.bottom() - 6.0), pos2(x, ruler.bottom())], Stroke::new(1.0, t.ink.gamma_multiply(0.35)));
                if f < n && f > 0 {
                    p.text(pos2(x + 3.0, ruler.center().y - 2.0), Align2::LEFT_CENTER, format!("{} s", f / GRID as i32), regular(10.5), t.mut_);
                }
            }
        }

        // filas: de arriba hacia abajo, como en Capas
        let order: Vec<usize> = (0..self.layers.len()).rev().filter(|&i| self.layers[i].dying.is_none()).collect();
        let max_scroll = order.len().saturating_sub(MAX_ROWS);
        self.tl_scroll = self.tl_scroll.min(max_scroll);
        let rows_rect = Rect::from_min_size(pos2(inner.left(), ruler.bottom()), vec2(inner.width(), ROW_H * order.len().min(MAX_ROWS) as f32));
        if max_scroll > 0 && ui.rect_contains_pointer(rows_rect) {
            let d = ctx.input(|i| i.smooth_scroll_delta.y);
            if d < -8.0 {
                self.tl_scroll = (self.tl_scroll + 1).min(max_scroll);
            } else if d > 8.0 {
                self.tl_scroll = self.tl_scroll.saturating_sub(1);
            }
        }
        let mut go: Option<(usize, i32, bool)> = None;
        let mut toggle: Option<(usize, i32)> = None;
        let mut drag_start: Option<(usize, u64)> = None;
        for (row, &li) in order.iter().skip(self.tl_scroll).take(MAX_ROWS).enumerate() {
            let l = &self.layers[li];
            let top = ruler.bottom() + row as f32 * ROW_H;
            let rr = Rect::from_min_max(pos2(inner.left(), top), pos2(x1, top + ROW_H - 3.0));
            let active = li == self.active;
            let sel = anim_bool(&ctx, Id::unique(("tl-row", l.uid)), active, (0.3, Curve::Ease), (0.3, Curve::Ease));
            // nombre
            let name_r = Rect::from_min_max(rr.min, pos2(x0 - 8.0, rr.max.y));
            p.rect_filled(name_r, 9.0, t.ink.gamma_multiply(sel));
            let name_col = t.ink.lerp_to_gamma(t.tray, sel);
            p.with_clip_rect(name_r.shrink(6.0)).text(name_r.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, &l.name, medium(12.5), name_col);
            let nresp = ui.interact(name_r, Id::unique(("tl-name", l.uid)), Sense::click());
            if nresp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                go = Some((li, cur_f, false));
            }
            // cuadros
            let cells = Rect::from_min_max(pos2(x0, rr.top()), rr.max);
            p.rect_filled(cells, 6.0, t.fill.lerp_to_gamma(t.ink_on_tray(0.1), 0.4 * sel));
            for f in 1..n {
                let x = cell_x(f);
                let a = if f % GRID as i32 == 0 { 0.22 } else { 0.07 };
                p.line_segment([pos2(x, cells.top() + 3.0), pos2(x, cells.bottom() - 3.0)], Stroke::new(1.0, t.ink.gamma_multiply(a)));
            }
            // tramos entre claves: barra con flecha (ahí se mueve solo)
            let mid = cells.center().y;
            for w in l.keys.windows(2) {
                let (fa, fb) = (frame_of(w[0].t).clamp(0, n - 1), frame_of(w[1].t).clamp(0, n - 1));
                if fb > fa {
                    let r = Rect::from_min_max(pos2(cell_x(fa) + cw * 0.5, cells.top() + 6.0), pos2(cell_x(fb) + cw * 0.5, cells.bottom() - 6.0));
                    p.rect_filled(r, 4.0, t.ink.gamma_multiply(0.12));
                    let (ax, bx) = (r.left() + 8.0, r.right() - 8.0);
                    if bx - ax > 10.0 {
                        let st = Stroke::new(1.3, t.ink.gamma_multiply(0.45));
                        p.line_segment([pos2(ax, mid), pos2(bx, mid)], st);
                        p.line_segment([pos2(bx - 4.0, mid - 3.5), pos2(bx, mid)], st);
                        p.line_segment([pos2(bx - 4.0, mid + 3.5), pos2(bx, mid)], st);
                    }
                }
            }
            // después de la última clave se queda quieto: línea suave hasta el final
            if let Some(last) = l.keys.last() {
                let fl = frame_of(last.t).clamp(0, n - 1);
                if fl < n - 1 && l.keys.len() >= 1 {
                    p.line_segment([pos2(cell_x(fl) + cw * 0.5, mid), pos2(x1 - 4.0, mid)], Stroke::new(1.0, t.ink.gamma_multiply(0.15)));
                }
            }
            // puntos de las claves
            for kk in &l.keys {
                let f = frame_of(kk.t).clamp(0, n - 1);
                let c = pos2(cell_x(f) + cw * 0.5, mid);
                let is_sel = active && self.sel_key == Some(kk.uid);
                let r = (cw * 0.32).clamp(3.5, 7.0) + if is_sel { 1.5 } else { 0.0 };
                p.circle_filled(c, r + 2.0, t.tray);
                p.circle_filled(c, r, t.ink);
                if is_sel {
                    p.circle_stroke(c, r + 3.5, Stroke::new(1.5, t.ink));
                }
            }
            // clic en un cuadro = ir ahí (y elegir la capa); doble clic = poner/quitar clave;
            // arrastrar un punto = moverlo a otro cuadro
            let resp = ui.interact(cells, Id::unique(("tl-cells", l.uid)), Sense::click_and_drag());
            if let Some(pp) = resp.interact_pointer_pos() {
                let f = f_of_x(pp.x);
                if resp.double_clicked() {
                    toggle = Some((li, f));
                } else if resp.drag_started_by(egui::PointerButton::Primary) {
                    let origin = ctx.input(|i| i.pointer.press_origin()).map_or(f, |o| f_of_x(o.x));
                    match l.keys.iter().find(|k| frame_of(k.t) == origin) {
                        Some(kk) => drag_start = Some((li, kk.uid)),
                        None => go = Some((li, f, true)),
                    }
                } else if resp.is_pointer_button_down_on() && self.key_drag.is_none() {
                    go = Some((li, f, true));
                }
            }
            if resp.hovered() {
                let over_key = resp.hover_pos().is_some_and(|hp| l.keys.iter().any(|k| frame_of(k.t) == f_of_x(hp.x)));
                ctx.set_cursor_icon(if over_key { egui::CursorIcon::Grab } else { egui::CursorIcon::PointingHand });
            }
        }
        if max_scroll > 0 {
            let txt = format!("{}–{} de {} capas · rueda para ver más", self.tl_scroll + 1, (self.tl_scroll + MAX_ROWS).min(order.len()), order.len());
            p.text(pos2(inner.left(), ruler.center().y), Align2::LEFT_CENTER, txt, regular(10.5), t.mut_);
        }

        // cabezal: columna del cuadro actual sobre todas las filas
        let ph_x = x0 + (now_t * GRID).clamp(0.0, n as f32 - 0.001) * cw;
        let head_f = ((now_t * GRID).floor() as i32).clamp(0, n - 1);
        let col = Rect::from_min_max(pos2(cell_x(head_f), ruler.top()), pos2(cell_x(head_f) + cw, rows_rect.bottom()));
        p.rect_stroke(col, 4.0, Stroke::new(1.5, t.ink.gamma_multiply(0.55)), egui::StrokeKind::Inside);
        p.line_segment([pos2(ph_x, ruler.top()), pos2(ph_x, rows_rect.bottom())], Stroke::new(1.5, t.ink));
        let tag = Rect::from_center_size(pos2(ph_x, ruler.center().y), vec2(26.0, 16.0));
        p.rect_filled(tag, 8.0, t.ink);
        p.text(tag.center(), Align2::CENTER_CENTER, format!("{}", head_f + 1), medium(10.5), t.tray);
        // la regla también mueve el cabezal
        let rresp = ui.interact(ruler, Id::unique("tl-ruler"), Sense::click_and_drag());
        if let Some(pp) = rresp.interact_pointer_pos() {
            if rresp.is_pointer_button_down_on() {
                go = Some((self.active, f_of_x(pp.x), true));
            }
        }

        if let Some((li, f, scrub)) = go {
            if li != self.active {
                self.active = li;
                self.sel = None;
            }
            if scrub {
                self.playing = false;
                self.set_time(f as f32 * SNAP);
            }
            self.sel_key = self.key_here(self.active).map(|k| k.uid);
        }
        if let Some((li, f)) = toggle {
            self.active = li;
            self.playing = false;
            self.set_time(f as f32 * SNAP);
            if self.key_here(li).is_some() {
                self.delete_key();
            } else {
                self.add_key_here();
            }
        }
        if let Some((li, uid)) = drag_start {
            self.active = li;
            self.sel_key = Some(uid);
            self.playing = false;
            self.key_drag = Some(KeyDrag { uid, layer: self.layers[li].uid, before: self.layers[li].anim_state(), moved: false });
        }
        if let Some(d) = &mut self.key_drag {
            let (uid, luid) = (d.uid, d.layer);
            if let (Some(px), Some(li)) = (ctx.input(|i| i.pointer.interact_pos()), self.layers.iter().position(|l| l.uid == luid)) {
                let nt = f_of_x(px.x) as f32 * SNAP;
                let l = &mut self.layers[li];
                if let Some(kk) = l.keys.iter_mut().find(|k| k.uid == uid) {
                    if (kk.t - nt).abs() > 1e-4 {
                        kk.t = nt;
                        d.moved = true;
                    }
                }
                keys::sort(&mut l.keys);
                self.phase = nt.clamp(0.0, len);
            }
            if !ctx.input(|i| i.pointer.primary_down()) {
                let d = self.key_drag.take().unwrap();
                if let Some(li) = self.layers.iter().position(|l| l.uid == d.layer) {
                    // dos claves en el mismo cuadro: se queda la que se arrastró
                    let l = &mut self.layers[li];
                    if let Some(kt) = l.keys.iter().find(|k| k.uid == d.uid).map(|k| k.t) {
                        l.keys.retain(|k| k.uid == d.uid || frame_of(k.t) != frame_of(kt));
                    }
                    self.push_anim(d.layer, d.before);
                }
            }
        }

        // ---- pie: fotograma clave, cuadro a cuadro, curva, tiempo
        let row_c = Rect::from_min_size(pos2(inner.left(), rows_rect.bottom() + 12.0), vec2(inner.width(), 40.0));
        let li = self.active;
        // al reproducir el cabezal pasa por las claves: el botón no cambia mientras tanto
        let here = if self.playing { None } else { self.key_here(li) };
        ui.scope_builder(UiBuilder::new().max_rect(row_c).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (label, ic, kind) = match here {
                Some(_) => ("Quitar fotograma clave", Icon::Trash, Kind::Soft),
                None => ("Fotograma clave", Icon::Key, Kind::Primary),
            };
            let tip = if here.is_some() { "Quita la clave de este cuadro · Supr" } else { "Guarda la pose del dibujo en este cuadro · K" };
            if pill(ui, t, Id::unique("tl-key"), Some(ic), label, kind, true).on_hover_text(tip).clicked() {
                if here.is_some() {
                    self.delete_key();
                } else {
                    self.add_key_here();
                }
            }
            ui.add_space(6.0);
            if round_icon(ui, t, Id::unique("tl-prev"), Icon::Prev, 34.0, now_t > 0.0).on_hover_text("Cuadro anterior · ←").clicked() {
                self.step_time(-1.0);
            }
            if round_icon(ui, t, Id::unique("tl-next"), Icon::Next, 34.0, now_t < len).on_hover_text("Cuadro siguiente · →").clicked() {
                self.step_time(1.0);
            }
            ui.add_space(10.0);
            // curva del tramo que empieza en este fotograma clave
            let has_next = here.is_some_and(|h| self.layers[li].keys.iter().any(|k| k.t > h.t));
            let ek = anim_bool(&ctx, Id::unique("tl-ease-k"), has_next, (0.35, Curve::Content), (0.2, Curve::EaseIn));
            ui.scope(|ui| {
                ui.multiply_opacity(0.35 + 0.65 * ek);
                ui.label(egui::RichText::new("Movimiento").font(regular(12.5)).color(t.mut_));
                let names: Vec<&str> = Ease::ALL.iter().map(|e| e.label()).collect();
                let seg = Rect::from_min_size(ui.cursor().min + vec2(0.0, 1.0), vec2(300.0, 38.0));
                ui.scope_builder(UiBuilder::new().max_rect(seg), |ui| {
                    let cur = here.filter(|_| has_next).map(|h| h.ease.index());
                    if let Some(i) = segmented(ui, t, Id::unique("tl-ease"), &names, cur) {
                        if let Some(h) = here.filter(|_| has_next) {
                            self.set_ease(h.uid, Ease::ALL[i]);
                        }
                    }
                });
                ui.add_space(304.0);
            });
        });
        let txt = format!("cuadro {} de {}", head_f + 1, n);
        paint_swap(ui, &p, Id::unique("tl-frame"), &txt, row_c.right_center(), Align2::RIGHT_CENTER, medium(13.0), t.ink);
        let _ = Color32::WHITE;
    }
}
