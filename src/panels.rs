//! Paneles laterales al estilo de los programas de dibujo: a la derecha el panel de **Capas**
//! (fijo, con todo el alto para muchas capas) y una barra de iconos que abre paneles flotantes
//! (Pincel, Temblor, Referencia, Lienzo). También: renombrar capa (ventanita con el resto
//! oscurecido) y el modo "mover referencia" (todo se oscurece menos el lienzo).

use egui::{Align2, Color32, Id, Rect, Sense, Stroke, UiBuilder, Vec2, pos2, vec2};

use super::anim::{Curve, anim, anim_bool, anim_set, since};
use super::icons::{Icon, icon};
use super::theme::{PAPER, Tok, medium, regular};
use super::widgets::{Kind, paint_swap, pill, pill_sized, section, segmented, slider};
use super::{App, CANVAS_MAX, CANVAS_MIN, Layer, PALETTE, PRESETS, grow, switch_row, tray_frame};

#[derive(Clone, Copy, PartialEq)]
pub enum Flyout {
    Brush,
    Wiggle,
    Reference,
    Talk,
    Canvas,
}

const RAIL: [(Flyout, Icon, &str); 5] = [
    (Flyout::Brush, Icon::Palette, "Pincel · color, grosor y estabilizador"),
    (Flyout::Wiggle, Icon::Wave, "Temblor"),
    (Flyout::Reference, Icon::Image, "Referencia"),
    (Flyout::Talk, Icon::Mouth, "PNGTuber · boca callada / hablando"),
    (Flyout::Canvas, Icon::Frame, "Lienzo · tamaño"),
];

/// Capa que se está arrastrando para reordenar.
pub struct LayerDrag {
    pub uid: u64,
    /// distancia del puntero al borde de arriba de la fila al agarrarla
    pub grab: f32,
}

/// Ventanita para renombrar capa (se queda un momento al cerrarse para irse suave).
pub struct Rename {
    pub uid: u64,
    pub text: String,
    pub open: bool,
    pub fresh: bool,
}

const ROW: f32 = 50.0;
const GAP: f32 = 6.0;

impl App {
    // ------------------------------------------------------------ capas (panel fijo)

    pub(crate) fn layers_panel(&mut self, root: &mut egui::Ui, t: &Tok, now: f64, intro: f32) {
        egui::Panel::right("layers")
            .show_separator_line(false)
            .exact_size(330.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(t.bg).inner_margin(egui::Margin { left: 0, right: 22, top: 8, bottom: 22 }))
            .show(root, |ui| {
                ui.multiply_opacity(intro);
                let h = ui.available_height();
                tray_frame(t, 30, egui::Margin { left: 18, right: 14, top: 20, bottom: 18 }).show(ui, |ui| {
                    ui.set_min_height(h - 38.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width() - 46.0);
                            section(ui, t, "Capas", "Arrastra para ordenar · doble clic = nombre");
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            if pill_sized(ui, t, Id::unique("add-layer"), Icon::Plus, 38.0, true, Kind::Soft)
                                .on_hover_text("Nueva capa")
                                .clicked()
                            {
                                let n = self.layers.len() + 1;
                                let uid = self.next_uid;
                                self.next_uid += 1;
                                // nace encima de la capa activa
                                let at = (self.active + 1).min(self.layers.len());
                                self.layers.insert(at, Layer::new(uid, &format!("Capa {n}"), now));
                                self.active = at;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    let list_h = (ui.available_height() - 64.0).max(120.0);
                    egui::ScrollArea::vertical()
                        .id_salt("layers-scroll")
                        .max_height(list_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_max_width(ui.available_width() - 8.0);
                            self.layer_list(ui, t, now);
                        });
                    ui.add_space(10.0);
                    let name = self.layers[self.active].name.clone();
                    let l = &mut self.layers[self.active];
                    slider(ui, t, Id::unique("sl-op"), &format!("Opacidad de «{name}»"), &mut l.opacity, 0.0..=1.0, 0.01, |v| {
                        format!("{:.0}%", v * 100.0)
                    });
                });
            });
    }

    fn layer_list(&mut self, ui: &mut egui::Ui, t: &Tok, now: f64) {
        let ctx = ui.ctx().clone();
        let n = self.layers.len();
        // la de arriba del dibujo va primero en la lista
        let order: Vec<usize> = (0..n).rev().collect();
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
        let (area, _) = ui.allocate_exact_size(vec2(w, total.max(ROW)), Sense::hover());

        // arrastre: dónde quedaría la fila (por la posición del puntero)
        let pointer = ctx.input(|i| i.pointer.interact_pos());
        let drag_uid = self.layer_drag.as_ref().map(|d| d.uid);
        let drag_y = match (&self.layer_drag, pointer) {
            (Some(d), Some(p)) => Some((p.y - d.grab - area.top()).clamp(-ROW * 0.5, total - ROW * 0.5)),
            _ => None,
        };
        // el hueco va en la ranura más cercana a donde está la fila arrastrada
        let others = self.layers.iter().filter(|l| l.dying.is_none() && Some(l.uid) != drag_uid).count();
        let ins = drag_y.map_or(0, |dy| ((dy / (ROW + GAP)).round().max(0.0) as usize).min(others));

        let live = self.live_layers();
        let mut out = RowOut::default();
        let mut y_acc = 0.0;
        let mut k = 0usize;
        let mut dragged: Option<(usize, f32)> = None;
        for &i in &order {
            let l = &self.layers[i];
            let is_drag = Some(l.uid) == drag_uid;
            if is_drag {
                dragged = Some((i, drag_y.unwrap_or(y_acc)));
                continue;
            }
            if drag_y.is_some() && l.dying.is_none() && k == ins {
                y_acc += ROW + GAP; // hueco donde caería la capa arrastrada
            }
            if l.dying.is_none() {
                k += 1;
            }
            let id = Id::unique(("layer", l.uid));
            let y = anim(&ctx, id.with("y"), y_acc, 0.45, Curve::BounceSoft);
            y_acc += heights[i] * (ROW + GAP);
            if heights[i] <= 0.01 {
                continue;
            }
            let row = Rect::from_min_size(pos2(area.left(), area.top() + y), vec2(w, ROW * heights[i]));
            self.layer_row(ui, t, i, row, 0.0, live, &mut out);
        }
        // la arrastrada se dibuja al final (encima), levantada y con sombra
        if let Some((i, y)) = dragged {
            let id = Id::unique(("layer", self.layers[i].uid));
            let row = Rect::from_min_size(pos2(area.left(), area.top() + y), vec2(w, ROW));
            self.layer_row(ui, t, i, row, 1.0, live, &mut out);
            // al soltarla, se desliza desde donde quedó hasta su lugar
            anim_set(&ctx, id.with("y"), y);
        }

        // soltar: reordenar
        if self.layer_drag.is_some() && !ctx.input(|i| i.pointer.primary_down()) {
            let uid = self.layer_drag.take().map(|d| d.uid).unwrap_or(0);
            let active_uid = self.layers[self.active].uid;
            if let Some(from) = self.layer_idx(uid) {
                let mut display: Vec<Layer> = std::mem::take(&mut self.layers).into_iter().rev().collect();
                let from_d = n - 1 - from;
                let item = display.remove(from_d);
                // `ins` cuenta capas vivas; convertirlo a posición contando también las que se van
                let mut pos = 0;
                let mut seen = 0;
                while pos < display.len() && (seen < ins || display[pos].dying.is_some()) {
                    if display[pos].dying.is_none() {
                        seen += 1;
                    }
                    pos += 1;
                }
                display.insert(pos, item);
                self.layers = display.into_iter().rev().collect();
                self.active = self.layer_idx(active_uid).unwrap_or(0);
            }
        }

        if let Some((uid, grab)) = out.drag_start {
            self.layer_drag = Some(LayerDrag { uid, grab });
            if let Some(i) = self.layer_idx(uid) {
                self.active = i;
            }
        }
        if let Some(i) = out.toggle_vis {
            self.layers[i].visible = !self.layers[i].visible;
        }
        if let Some(i) = out.select {
            self.active = i;
        }
        if let Some(i) = out.rename {
            self.active = i;
            self.rename = Some(Rename { uid: self.layers[i].uid, text: self.layers[i].name.clone(), open: true, fresh: true });
        }
        if let Some((i, up)) = out.step {
            self.step_layer(i, up);
        }
        if let Some(i) = out.delete {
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
    }

    /// Sube (hacia arriba del dibujo) o baja una capa, saltando las que se están yendo.
    fn step_layer(&mut self, i: usize, up: bool) {
        let j = if up {
            (i + 1..self.layers.len()).find(|&j| self.layers[j].dying.is_none())
        } else {
            (0..i).rev().find(|&j| self.layers[j].dying.is_none())
        };
        if let Some(j) = j {
            let active_uid = self.layers[self.active].uid;
            self.layers.swap(i, j);
            self.active = self.layer_idx(active_uid).unwrap_or(0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn layer_row(&self, ui: &mut egui::Ui, t: &Tok, i: usize, row: Rect, lifted: f32, live: usize, out: &mut RowOut) {
        let ctx = ui.ctx().clone();
        let l = &self.layers[i];
        let uid = l.uid;
        let id = Id::unique(("layer", uid));
        let n = self.layers.len();
        let fade_in = since(&ctx, l.born, 0.2, 0.45, Curve::Content);
        let fade_out = l.dying.map_or(1.0, |d| 1.0 - since(&ctx, d, 0.0, 0.25, Curve::EaseIn));
        let alpha = fade_in * fade_out;
        let alive = l.dying.is_none();
        let dragging_any = self.layer_drag.is_some();

        let resp = ui.interact(row, id, if alive { Sense::click_and_drag() } else { Sense::hover() });
        let sel = i == self.active && alive;
        let s = anim_bool(&ctx, id.with("s"), sel, (0.4, Curve::Ease), (0.4, Curve::Ease));
        let over = resp.contains_pointer() && !dragging_any;
        let hov = anim_bool(&ctx, id.with("h"), over, (0.3, Curve::Ease), (0.3, Curve::Ease));
        let lift = anim_bool(&ctx, id.with("lift"), lifted > 0.5, (0.35, Curve::Bounce), (0.3, Curve::Ease));
        let row = Rect::from_center_size(row.center(), row.size() * (1.0 + 0.03 * lift));
        let p = ui.painter().with_clip_rect(ui.clip_rect().expand(12.0 * lift));
        if lift > 0.01 {
            p.add(t.soft_shadow(lift).as_shape(row, 18.0));
        }
        let bg = t.fill.gamma_multiply(hov * (1.0 - s)).lerp_to_gamma(t.ink, s);
        let bg = bg.lerp_to_gamma(if s > 0.5 { t.ink } else { t.tray }, lift);
        p.rect_filled(row, 18.0, bg.gamma_multiply(fade_out));
        if lift > 0.01 && s < 0.5 {
            p.rect_stroke(row, 18.0, Stroke::new(1.0, t.rule.gamma_multiply(lift)), egui::StrokeKind::Inside);
        }
        let fg = t.ink.lerp_to_gamma(t.tray, s).gamma_multiply(alpha);
        let fg_mut = t.mut_.lerp_to_gamma(t.tray.gamma_multiply(0.65), s).gamma_multiply(alpha);
        let cy = row.center().y;
        let act = anim_bool(&ctx, id.with("act"), (over || sel) && !dragging_any, (0.35, Curve::Content), (0.25, Curve::EaseIn));

        // asa para arrastrar
        let grip_c = pos2(row.left() + 16.0, cy);
        icon(&p, Icon::Grip, grip_c, 16.0, fg_mut.gamma_multiply(0.5 + 0.5 * hov.max(lift)));

        // ojo
        let eye_r = Rect::from_center_size(pos2(row.left() + 42.0, cy), vec2(32.0, 32.0));
        let eye = ui.interact(eye_r, id.with("eye"), Sense::click());
        let vis_t = anim_bool(&ctx, id.with("vis"), l.visible, (0.3, Curve::Ease), (0.3, Curve::Ease));
        let eh = anim_bool(&ctx, id.with("eh"), eye.hovered(), (0.3, Curve::Ease), (0.3, Curve::Ease));
        p.circle_filled(eye_r.center(), 15.0, fg.gamma_multiply(0.12 * eh));
        icon(&p, Icon::Eye, eye_r.center(), 18.0, fg.gamma_multiply(vis_t));
        icon(&p, Icon::EyeOff, eye_r.center(), 18.0, fg_mut.gamma_multiply(1.0 - vis_t));
        if eye.on_hover_text("Mostrar / ocultar").clicked() && alive {
            out.toggle_vis = Some(i);
        }

        // nombre (recortado si es largo) y número de trazos
        let name_right = row.right() - 14.0 - 104.0 * act;
        let name_r = Rect::from_min_max(pos2(row.left() + 64.0, cy - 14.0), pos2(name_right.max(row.left() + 80.0), cy + 14.0));
        let name_alpha = if l.visible { 1.0 } else { 0.55 };
        p.with_clip_rect(name_r.intersect(p.clip_rect())).text(
            name_r.left_center(),
            Align2::LEFT_CENTER,
            &l.name,
            medium(14.0),
            fg.gamma_multiply(name_alpha),
        );
        let count = p.text(
            pos2(row.right() - 16.0 - 100.0 * act, cy),
            Align2::RIGHT_CENTER,
            format!("{}", l.strokes.len() + l.fills.len()),
            regular(12.0),
            fg_mut.gamma_multiply(1.0 - act),
        );
        // marcas: animada (rombo) y boca (PNGTuber)
        let mut mx = count.left() - 12.0;
        if l.animated() {
            icon(&p, Icon::Key, pos2(mx, cy), 12.0, fg_mut.gamma_multiply(1.0 - act));
            mx -= 18.0;
        }
        if l.talk != crate::Talk::Always {
            icon(&p, Icon::Mouth, pos2(mx, cy), 14.0, fg_mut.gamma_multiply(1.0 - act));
        }

        // acciones: subir, bajar, borrar (aparecen al pasar o en la seleccionada)
        let can_up = alive && (i + 1..n).any(|j| self.layers[j].dying.is_none());
        let can_down = alive && (0..i).any(|j| self.layers[j].dying.is_none());
        let can_del = live > 1 && alive;
        let btns = [
            (row.right() - 88.0, Icon::Up, can_up, "Subir capa"),
            (row.right() - 56.0, Icon::Down, can_down, "Bajar capa"),
            (row.right() - 22.0, Icon::Trash, can_del, "Borrar capa"),
        ];
        for (k, (x, ic, ok, tip)) in btns.into_iter().enumerate() {
            let r = Rect::from_center_size(pos2(x, cy), vec2(30.0, 30.0));
            let b = ui.interact(r, id.with(("btn", k)), if ok && act > 0.5 { Sense::click() } else { Sense::hover() });
            let bh = anim_bool(&ctx, id.with(("bh", k)), b.hovered() && ok, (0.3, Curve::Ease), (0.3, Curve::Ease));
            let rc = r.center() + vec2(6.0 * (1.0 - act), 0.0);
            p.circle_filled(rc, 14.0, fg.gamma_multiply(0.12 * bh * act));
            icon(&p, ic, rc, 16.0, fg.gamma_multiply(act * if ok { 1.0 } else { 0.3 }));
            if b.on_hover_text(tip).clicked() && ok {
                match k {
                    0 => out.step = Some((i, true)),
                    1 => out.step = Some((i, false)),
                    _ => out.delete = Some(i),
                }
            }
        }

        if alive && !dragging_any {
            if resp.drag_started_by(egui::PointerButton::Primary) {
                if let Some(pp) = resp.interact_pointer_pos() {
                    out.drag_start = Some((uid, pp.y - row.top()));
                }
            } else if resp.double_clicked() {
                out.rename = Some(i);
            } else if resp.clicked() {
                out.select = Some(i);
            }
        }
        if alive && (resp.hovered() || lifted > 0.5) {
            ctx.set_cursor_icon(if lifted > 0.5 { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        }
    }

    // ------------------------------------------------------------ renombrar capa

    /// Ventanita centrada para renombrar; todo lo demás se oscurece y no responde.
    pub(crate) fn rename_modal(&mut self, ctx: &egui::Context, t: &Tok) {
        let open = self.rename.as_ref().is_some_and(|r| r.open);
        let k = anim_bool(ctx, Id::unique("rename-k"), open, (0.5, Curve::Bounce), (0.22, Curve::EaseIn));
        if k <= 0.005 {
            if !open {
                self.rename = None;
            }
            return;
        }
        let Some(rn) = self.rename.as_mut() else { return };
        let screen = ctx.content_rect();
        let kc = k.clamp(0.0, 1.0);
        // velo: oscurece y se traga los clics (clic fuera = cancelar)
        let veil = egui::Area::new(Id::unique("rename-veil"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(r, 0.0, Color32::BLACK.gamma_multiply(0.38 * kc));
                resp
            });
        let mut cancel = veil.inner.clicked();
        let mut accept = false;
        let card = egui::Area::new(Id::unique("rename-card"))
            .order(egui::Order::Tooltip)
            .pivot(Align2::CENTER_CENTER)
            .fixed_pos(screen.center() + vec2(0.0, 14.0 * (1.0 - k)))
            .show(ctx, |ui| {
                ui.multiply_opacity(kc);
                egui::Frame::new()
                    .fill(t.tray)
                    .corner_radius(26)
                    .shadow(t.soft_shadow(1.0))
                    .inner_margin(egui::Margin::same(22))
                    .show(ui, |ui| {
                        ui.set_width(340.0);
                        section(ui, t, "Renombrar capa", "Enter para guardar · Esc para cancelar");
                        ui.add_space(6.0);
                        let te_id = Id::unique("rename-te");
                        let te = egui::Frame::new()
                            .fill(t.fill)
                            .corner_radius(14)
                            .stroke(Stroke::new(1.5, t.ink))
                            .inner_margin(egui::Margin::symmetric(14, 11))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut rn.text)
                                        .id(te_id)
                                        .font(medium(15.0))
                                        .text_color(t.ink)
                                        .frame(egui::Frame::NONE)
                                        .margin(egui::Margin::ZERO)
                                        .desired_width(f32::INFINITY)
                                        .char_limit(40),
                                )
                            })
                            .inner;
                        if rn.fresh {
                            rn.fresh = false;
                            te.request_focus();
                            // todo el nombre seleccionado, para escribir encima
                            if let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), te_id) {
                                let len = rn.text.chars().count();
                                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    egui::text::CCursor::new(len),
                                )));
                                st.store(ui.ctx(), te_id);
                            }
                        } else if open && !te.has_focus() && !te.lost_focus() {
                            te.request_focus();
                        }
                        if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            accept = true;
                        }
                        ui.add_space(14.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if pill(ui, t, Id::unique("rename-ok"), None, "Listo", Kind::Primary, open).clicked() {
                                accept = true;
                            }
                            if pill(ui, t, Id::unique("rename-cancel"), None, "Cancelar", Kind::Ghost, open).clicked() {
                                cancel = true;
                            }
                        });
                    });
            });
        ctx.move_to_top(card.response.layer_id);
        if open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }
        if open && accept {
            let name = rn.text.trim().to_owned();
            let uid = rn.uid;
            rn.open = false;
            if !name.is_empty() {
                if let Some(i) = self.layer_idx(uid) {
                    self.layers[i].name = name;
                }
            }
        } else if open && cancel {
            rn.open = false;
        }
    }

    // ------------------------------------------------------------ mover referencia (enfoque)

    /// Mientras se mueve la referencia: todo menos el lienzo se oscurece y arriba hay un aviso
    /// con "Listo". Clic fuera del lienzo, Esc o Enter terminan.
    pub(crate) fn ref_focus(&mut self, ctx: &egui::Context, t: &Tok) {
        let on = self.ref_moving && self.live_refs() > 0;
        if self.ref_moving && !on {
            self.ref_moving = false;
        }
        let k = anim_bool(ctx, Id::unique("refmv-k"), on, (0.45, Curve::Content), (0.25, Curve::EaseIn));
        if k <= 0.005 {
            return;
        }
        let kc = k.clamp(0.0, 1.0);
        let screen = ctx.content_rect();
        let a = self.canvas_area;
        let veil = Color32::BLACK.gamma_multiply(0.38 * kc);
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("refmv-veil")));
        // cuatro franjas alrededor del lienzo (el lienzo queda claro)
        for r in [
            Rect::from_min_max(screen.min, pos2(screen.right(), a.top())),
            Rect::from_min_max(pos2(screen.left(), a.bottom()), screen.max),
            Rect::from_min_max(pos2(screen.left(), a.top()), pos2(a.left(), a.bottom())),
            Rect::from_min_max(pos2(a.right(), a.top()), pos2(screen.right(), a.bottom())),
        ] {
            p.rect_filled(r, 0.0, veil);
        }
        let mut done = false;
        let bar = egui::Area::new(Id::unique("refmv-bar"))
            .order(egui::Order::Tooltip)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos2(a.center().x, a.top() + 14.0 - 20.0 * (1.0 - k)))
            .show(ctx, |ui| {
                ui.multiply_opacity(kc);
                tray_frame(t, 28, egui::Margin { left: 18, right: 8, top: 8, bottom: 8 }).show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let (r, _) = ui.allocate_exact_size(vec2(20.0, 40.0), Sense::hover());
                        icon(ui.painter(), Icon::Move, r.center(), 18.0, t.ink);
                        ui.label(egui::RichText::new("Arrastra la referencia · rueda = tamaño").font(medium(13.5)).color(t.ink));
                        if pill(ui, t, Id::unique("refmv-done"), None, "Listo", Kind::Primary, on).clicked() {
                            done = true;
                        }
                    });
                });
            });
        if on {
            let bar_r = bar.response.rect;
            let out_click = ctx.input(|i| {
                i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !a.contains(q) && !bar_r.contains(q))
            });
            let keys = ctx.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter));
            if done || out_click || keys {
                self.ref_moving = false;
            }
        }
    }

    // ------------------------------------------------------------ barra de iconos + paneles flotantes

    pub(crate) fn rail(&mut self, root: &mut egui::Ui, t: &Tok, intro: f32) {
        egui::Panel::right("rail")
            .show_separator_line(false)
            .exact_size(84.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(t.bg).inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 22 }))
            .show(root, |ui| {
                ui.multiply_opacity(intro);
                tray_frame(t, 34, egui::Margin::symmetric(8, 10)).show(ui, |ui| {
                    ui.set_width(52.0);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let ctx = ui.ctx().clone();
                    self.rail_rects.clear();
                    for (i, (fly, ic, tip)) in RAIL.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::click());
                        self.rail_rects.push(r);
                        let id = Id::unique(("rail", i));
                        let on = anim_bool(&ctx, id.with("on"), self.flyout == Some(*fly), (0.4, Curve::Bounce), (0.3, Curve::Ease));
                        let hov = anim_bool(&ctx, id.with("h"), resp.hovered(), (0.3, Curve::Ease), (0.3, Curve::Ease));
                        let press = anim_bool(&ctx, id.with("p"), resp.is_pointer_button_down_on(), (0.15, Curve::Bounce), (0.45, Curve::Bounce));
                        let p = ui.painter();
                        if on > 0.01 {
                            p.rect_filled(Rect::from_center_size(r.center(), r.size() * (0.7 + 0.3 * on)), 26.0, t.ink.gamma_multiply(on.clamp(0.0, 1.0)));
                        }
                        p.rect_filled(r.shrink(2.0), 24.0, t.ink.gamma_multiply(0.07 * hov * (1.0 - on.clamp(0.0, 1.0))));
                        let col = t.ink.lerp_to_gamma(t.tray, on.clamp(0.0, 1.0));
                        icon(p, *ic, r.center(), 22.0 * (1.0 - 0.08 * press), col);
                        // el de pincel muestra el color actual
                        if *fly == Flyout::Brush {
                            let c = r.center() + vec2(12.0, 12.0);
                            p.circle_filled(c, 6.5, t.tray.lerp_to_gamma(t.ink, on.clamp(0.0, 1.0)));
                            p.circle_filled(c, 5.0, self.color);
                        }
                        if *fly == Flyout::Reference && self.live_refs() > 0 {
                            p.circle_filled(r.right_top() + vec2(-11.0, 11.0), 3.5, col);
                        }
                        if resp.on_hover_text(*tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.flyout = if self.flyout == Some(*fly) { None } else { Some(*fly) };
                            self.ref_moving = false;
                        }
                    }
                });
            });
    }

    /// Panel flotante del icono elegido: sale de la barra con rebote; clic fuera o Esc lo cierra.
    pub(crate) fn flyout_panel(&mut self, ctx: &egui::Context, t: &Tok, now: f64) {
        if let Some(f) = self.flyout {
            self.flyout_shown = Some(f);
        }
        let k = anim_bool(ctx, Id::unique("fly-k"), self.flyout.is_some(), (0.5, Curve::Bounce), (0.2, Curve::EaseIn));
        let Some(shown) = self.flyout_shown else { return };
        if k <= 0.005 {
            if self.flyout.is_none() {
                self.flyout_shown = None;
            }
            return;
        }
        let idx = RAIL.iter().position(|r| r.0 == shown).unwrap_or(0);
        let Some(anchor) = self.rail_rects.get(idx).copied() else { return };
        // si cambia de icono, el panel se desliza a la altura nueva
        let top = anim(ctx, Id::unique("fly-top"), anchor.top() - 10.0, 0.45, Curve::BounceSoft);
        let pos = pos2(anchor.left() - 14.0 + 16.0 * (1.0 - k), top);
        let resp = egui::Area::new(Id::unique("flyout"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(pos)
            .constrain(true)
            .show(ctx, |ui| {
                ui.multiply_opacity(k.clamp(0.0, 1.0));
                egui::Frame::new()
                    .fill(t.tray)
                    .corner_radius(26)
                    .shadow(t.soft_shadow(1.0))
                    .stroke(Stroke::new(1.0, t.rule))
                    .inner_margin(egui::Margin::same(20))
                    .show(ui, |ui| {
                        ui.set_width(300.0);
                        // al cambiar de panel el contenido cruza (fade) en vez de saltar
                        let swap = anim(ctx, Id::unique(("fly-swap", idx)), 1.0, 0.3, Curve::Content);
                        ui.multiply_opacity(swap);
                        match shown {
                            Flyout::Brush => self.brush_section(ui, t),
                            Flyout::Wiggle => self.wiggle_section(ui, t),
                            Flyout::Reference => self.reference_section(ui, t, now),
                            Flyout::Talk => self.talk_section(ui, t),
                            Flyout::Canvas => self.canvas_section(ui, t),
                        }
                    });
            });
        // al cambiar de panel, reiniciar el fade del contenido nuevo
        for (i, _) in RAIL.iter().enumerate() {
            if i != idx {
                anim_set(ctx, Id::unique(("fly-swap", i)), 0.0);
            }
        }
        if self.flyout.is_some() {
            let rect = resp.response.rect;
            let rail = self.rail_rects.iter().fold(Rect::NOTHING, |a, r| a.union(*r));
            let out = ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q) && !rail.contains(q) && !self.dock_swatch.contains(q))
            });
            // los diálogos (elegir imagen) y el rename no cierran el panel
            if (out && self.rename.is_none()) || (ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.rename.is_none()) {
                self.flyout = None;
            }
        }
    }

    // ------------------------------------------------------------ lienzo

    fn canvas_section(&mut self, ui: &mut egui::Ui, t: &Tok) {
        let ctx = ui.ctx().clone();
        let cur = self.canvas_size;
        section(ui, t, "Lienzo", &format!("{:.0} × {:.0} px · el dibujo queda centrado", cur.x, cur.y));
        ui.add_space(2.0);
        const PRESETS_C: [(&str, f32, f32); 6] = [
            ("500²", 500.0, 500.0),
            ("1000²", 1000.0, 1000.0),
            ("2000²", 2000.0, 2000.0),
            ("16:9", 1920.0, 1080.0),
            ("9:16", 1080.0, 1920.0),
            ("4:3", 1600.0, 1200.0),
        ];
        // dos filas de 3: tamaños cuadrados y formatos
        for row in PRESETS_C.chunks(3) {
            let names: Vec<&str> = row.iter().map(|p| p.0).collect();
            let sel = row.iter().position(|p| vec2(p.1, p.2) == self.canvas_pending);
            if let Some(i) = segmented(ui, t, Id::unique(("cv-pre", row[0].0)), &names, sel) {
                self.canvas_pending = vec2(row[i].1, row[i].2);
            }
            ui.add_space(6.0);
        }
        ui.add_space(4.0);
        slider(ui, t, Id::unique("cv-w"), "Ancho", &mut self.canvas_pending.x, CANVAS_MIN..=CANVAS_MAX, 10.0, |v| format!("{v:.0} px"));
        ui.add_space(4.0);
        slider(ui, t, Id::unique("cv-h"), "Alto", &mut self.canvas_pending.y, CANVAS_MIN..=CANVAS_MAX, 10.0, |v| format!("{v:.0} px"));
        ui.add_space(12.0);
        let changed = self.canvas_pending != cur;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if pill(ui, t, Id::unique("cv-apply"), Some(Icon::Frame), "Aplicar tamaño", Kind::Primary, changed)
                .on_hover_text("Se puede deshacer con Ctrl+Z")
                .clicked()
            {
                let to = self.canvas_pending;
                self.resize_canvas(to);
            }
            if pill(ui, t, Id::unique("cv-reset"), None, "Descartar", Kind::Ghost, changed).clicked() {
                self.canvas_pending = cur;
            }
        });
        ui.add_space(14.0);
        switch_row(ui, t, Id::unique("tr"), "Exportar sin fondo", "Ideal para PNGTuber", &mut self.export_transparent);
        let _ = ctx;
    }
}

#[derive(Default)]
struct RowOut {
    toggle_vis: Option<usize>,
    select: Option<usize>,
    rename: Option<usize>,
    step: Option<(usize, bool)>,
    delete: Option<usize>,
    drag_start: Option<(u64, f32)>,
}

// ------------------------------------------------------------------ secciones de los paneles

impl App {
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
        ui.add_space(4.0);
        slider(ui, t, Id::unique("sl-stab"), "Estabilizador", &mut self.stabilizer, 0.0..=1.0, 0.05, |v| {
            if v < 0.025 { "Apagado".to_owned() } else { format!("{:.0}%", v * 100.0) }
        });
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new("Ctrl + rueda = grosor · Shift = línea recta · Alt + clic = tomar color")
                .font(regular(11.5))
                .color(t.mut_),
        );
    }

    /// PNGTuber: cada capa se ve siempre, solo callado o solo hablando (boca cerrada / abierta).
    fn talk_section(&mut self, ui: &mut egui::Ui, t: &Tok) {
        section(ui, t, "PNGTuber", "Qué capas se ven al hablar · T = vista previa");
        ui.add_space(2.0);
        let preview = ["Callado", "Hablando"];
        if let Some(i) = segmented(ui, t, Id::unique("talk-prev"), &preview, Some(self.talking as usize)) {
            self.talking = i == 1;
        }
        ui.add_space(10.0);
        let names: Vec<&str> = crate::Talk::ALL.iter().map(|x| x.label()).collect();
        // de arriba hacia abajo, como en Capas
        let order: Vec<usize> = (0..self.layers.len()).rev().filter(|&i| self.layers[i].dying.is_none()).collect();
        egui::ScrollArea::vertical().id_salt("talk-scroll").max_height(330.0).show(ui, |ui| {
            for i in order {
                let uid = self.layers[i].uid;
                ui.label(egui::RichText::new(&self.layers[i].name).font(medium(13.0)).color(t.ink));
                ui.add_space(1.0);
                let cur = crate::Talk::ALL.iter().position(|x| *x == self.layers[i].talk);
                if let Some(k) = segmented(ui, t, Id::unique(("talk", uid)), &names, cur) {
                    self.layers[i].talk = crate::Talk::ALL[k];
                }
                ui.add_space(8.0);
            }
        });
        ui.label(
            egui::RichText::new("Al exportar salen dos archivos: _callado y _hablando.")
                .font(regular(11.5))
                .color(t.mut_),
        );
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
        slider(ui, t, Id::unique("sl-var"), "Variantes", &mut layer.wiggle_variants, 2.0..=crate::MAX_FRAMES as f32, 1.0, |v| format!("{v:.0} frames"));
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
                        // para mover hay que ver el lienzo: se cierra el panel
                        if self.ref_moving {
                            self.flyout = None;
                        }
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
        // posiciones relativas a la cuadrícula: al hacer scroll se mueven junto con ella (sin quedarse atrás)
        let pos_of = |k: usize| vec2((k % cols) as f32 * (S + GAP), (k / cols) as f32 * (S + GAP));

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
            let rect = Rect::from_min_size(area.min + vec2(x, y), vec2(S, S));
            let resp = ui.interact(rect, id, if alive { Sense::click() } else { Sense::hover() });
            // botón quitar: se registra ANTES de calcular el hover. Estar sobre la × cuenta como estar sobre
            // la miniatura (si no, al entrar a la × la miniatura "perdía" el hover, la × se escondía y
            // dejaba de aceptar clics: parpadeaba y no se podía quitar).
            let xr = Rect::from_center_size(rect.right_top() + vec2(-12.0, 12.0), vec2(24.0, 24.0));
            let xb = ui.interact(xr, id.with("x-btn"), if alive { Sense::click() } else { Sense::hover() });
            let sel = anim_bool(&ctx, id.with("s"), alive && i == self.ref_current, (0.4, Curve::Bounce), (0.3, Curve::Ease));
            let hov = anim_bool(&ctx, id.with("h"), alive && (resp.hovered() || xb.hovered()), (0.3, Curve::Ease), (0.3, Curve::Ease));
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
            // se pinta pegada a la miniatura (que sube 2 px al pasar)
            let xc = vr.right_top() + vec2(-12.0, 12.0);
            let xh = anim_bool(&ctx, id.with("xh"), xb.hovered(), (0.25, Curve::Ease), (0.25, Curve::Ease));
            if hov > 0.01 {
                p.circle_filled(xc, 10.0 + 1.0 * xh, t.ink.gamma_multiply(hov * (0.85 + 0.15 * xh) * a));
                let c = xc;
                let d = 3.5;
                let st = Stroke::new(1.6, t.tray.gamma_multiply(hov * a));
                p.line_segment([c - vec2(d, d), c + vec2(d, d)], st);
                p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], st);
            }
            let over_x = xb.hovered();
            if xb.on_hover_text("Quitar").clicked() {
                remove = Some(i);
            } else if resp.clicked() {
                select = Some(i);
            }
            if alive && (resp.hovered() || over_x) {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }

        // casilla "+" al final
        let k_add = n_tiles - 1;
        let target = pos_of(k_add);
        let id = Id::unique("ref-add-tile");
        let x = anim(&ctx, id.with("x"), target.x, 0.5, Curve::BounceSoft);
        let y = anim(&ctx, id.with("y"), target.y, 0.5, Curve::BounceSoft);
        let rect = Rect::from_min_size(area.min + vec2(x, y), vec2(S, S));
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

}
