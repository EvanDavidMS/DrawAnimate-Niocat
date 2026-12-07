//! Widgets con el estilo Niocat: píldoras, rebote al pasar el mouse, press que encoge,
//! sliders que se deslizan solos y textos que cruzan en lugar de cambiar de golpe.

use egui::{Align2, Color32, Id, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

use crate::anim::{Curve, anim, anim_bool, glide, swap_text};
use crate::icons::{Icon, icon};
use crate::theme::{Tok, medium, regular, semi};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// negro sobre claro (lo principal)
    Primary,
    /// relleno suave
    Soft,
    /// transparente, fondo al pasar
    Ghost,
}

const HOVER: (f32, Curve) = (0.3, Curve::Ease);
const PRESS_IN: (f32, Curve) = (0.15, Curve::Bounce);
const PRESS_OUT: (f32, Curve) = (0.45, Curve::Bounce);

fn text_w(ui: &Ui, text: &str, font: egui::FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
        .size()
        .x
}

/// Pinta un texto que cruza (sale el viejo, entra el nuevo) centrado en `center`.
pub fn paint_swap(
    ui: &Ui,
    painter: &egui::Painter,
    id: Id,
    text: &str,
    pos: egui::Pos2,
    align: Align2,
    font: egui::FontId,
    color: Color32,
) {
    for (t, a, dy) in swap_text(ui.ctx(), id, text) {
        painter.text(pos + vec2(0.0, dy), align, t, font.clone(), color.gamma_multiply(a));
    }
}

/// Botón píldora con icono opcional. El ancho se anima si cambia el texto.
pub fn pill(
    ui: &mut Ui,
    t: &Tok,
    id: Id,
    ic: Option<Icon>,
    label: &str,
    kind: Kind,
    enabled: bool,
) -> Response {
    let h = 40.0;
    let font = medium(14.0);
    let pad = if label.is_empty() { 0.0 } else { 16.0 };
    let icon_w = if ic.is_some() { 18.0 + if label.is_empty() { 0.0 } else { 8.0 } } else { 0.0 };
    let target_w = if label.is_empty() {
        h
    } else {
        pad * 2.0 + icon_w + text_w(ui, label, font.clone())
    };
    let w = anim(ui.ctx(), id.with("w"), target_w, 0.5, Curve::Bounce);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), sense);
    let ctx = ui.ctx().clone();
    let hov = anim_bool(&ctx, id.with("h"), enabled && resp.hovered(), HOVER, HOVER);
    let press = anim_bool(&ctx, id.with("p"), enabled && resp.is_pointer_button_down_on(), PRESS_IN, PRESS_OUT);
    let en = anim_bool(&ctx, id.with("e"), enabled, (0.3, Curve::Ease), (0.3, Curve::Ease));

    let scale = 1.0 - 0.04 * press;
    let r = Rect::from_center_size(rect.center() - vec2(0.0, 1.5 * hov * (1.0 - press)), rect.size() * scale);
    let p = ui.painter();
    let (bg, fg) = match kind {
        Kind::Primary => (t.ink, t.tray),
        Kind::Soft => (t.fill.lerp_to_gamma(t.ink_on_tray(0.12), hov), t.ink),
        Kind::Ghost => (t.ink.gamma_multiply(0.07 * hov), t.ink),
    };
    if kind == Kind::Primary {
        p.add(t.soft_shadow(hov).as_shape(r, h / 2.0));
    }
    p.rect_filled(r, h / 2.0, bg);
    let fg = fg.gamma_multiply(0.35 + 0.65 * en);

    let p = p.with_clip_rect(r);
    if label.is_empty() {
        if let Some(ic) = ic {
            icon(&p, ic, r.center(), 18.0, fg);
        }
    } else {
        let mut x = r.left() + pad * scale;
        if let Some(ic) = ic {
            icon(&p, ic, pos2(x + 9.0, r.center().y), 18.0, fg);
            x += icon_w;
        }
        paint_swap(ui, &p, id.with("t"), label, pos2(x, r.center().y), Align2::LEFT_CENTER, font, fg);
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Encabezado de sección: título en semibold y una línea de ayuda en gris.
pub fn section(ui: &mut Ui, t: &Tok, title: &str, help: &str) {
    ui.label(egui::RichText::new(title).font(semi(16.0)).color(t.ink));
    if !help.is_empty() {
        ui.add_space(-4.0);
        let id = Id::unique(("section-help", title));
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        paint_swap(ui, ui.painter(), id, help, rect.left_center(), Align2::LEFT_CENTER, regular(12.5), t.mut_);
    }
    ui.add_space(4.0);
}

/// Slider en píldora con nombre y valor. El relleno y la perilla persiguen al valor (glide).
#[allow(clippy::too_many_arguments)]
pub fn slider(
    ui: &mut Ui,
    t: &Tok,
    id: Id,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    fmt: impl Fn(f32) -> String,
) -> bool {
    let (lo, hi) = (*range.start(), *range.end());
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, label, medium(13.5), t.ink);

    let (track_rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click_and_drag());
    let ctx = ui.ctx().clone();
    let mut changed = false;
    let dragging = resp.dragged();
    if let Some(p) = resp.interact_pointer_pos() {
        if resp.is_pointer_button_down_on() {
            let f = ((p.x - track_rect.left() - 9.0) / (track_rect.width() - 18.0)).clamp(0.0, 1.0);
            let mut v = lo + (hi - lo) * f;
            if step > 0.0 {
                v = (v / step).round() * step;
            }
            v = v.clamp(lo, hi);
            if (v - *value).abs() > f32::EPSILON {
                *value = v;
                changed = true;
            }
        }
    }
    let tau = if dragging { 0.04 } else { 0.09 };
    let shown = glide(&ctx, id.with("g"), *value, tau);
    let f = ((shown - lo) / (hi - lo)).clamp(0.0, 1.0);

    // valor a la derecha (sigue al valor mostrado)
    ui.painter().text(rect.right_center(), Align2::RIGHT_CENTER, fmt(shown), regular(13.0), t.mut_);

    let hov = anim_bool(&ctx, id.with("h"), resp.hovered() || dragging, (0.45, Curve::Bounce), (0.3, Curve::Ease));
    let p = ui.painter();
    let cy = track_rect.center().y;
    let bar = Rect::from_min_max(pos2(track_rect.left(), cy - 3.0), pos2(track_rect.right(), cy + 3.0));
    p.rect_filled(bar, 3.0, t.fill.lerp_to_gamma(t.ink_on_tray(0.1), 0.5));
    let kx = track_rect.left() + 9.0 + f * (track_rect.width() - 18.0);
    let filled = Rect::from_min_max(bar.min, pos2(kx, bar.max.y));
    p.rect_filled(filled, 3.0, t.ink);
    let kr = 8.5 + 1.8 * hov;
    let knob = Rect::from_center_size(pos2(kx, cy), vec2(kr * 2.0, kr * 2.0));
    p.add(t.knob_shadow().as_shape(knob, kr));
    p.circle_filled(pos2(kx, cy), kr, t.tray);
    p.circle_stroke(pos2(kx, cy), kr, Stroke::new(1.5, t.ink));
    if resp.hovered() || dragging {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    changed
}

/// Control segmentado: la píldora invertida se desliza con rebote leve.
/// `selected = None` la desvanece (ningún preset coincide).
pub fn segmented(ui: &mut Ui, t: &Tok, id: Id, options: &[&str], selected: Option<usize>) -> Option<usize> {
    let h = 38.0;
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let ctx = ui.ctx().clone();
    let p = ui.painter();
    p.rect_filled(rect, h / 2.0, t.fill);
    let n = options.len() as f32;
    let cw = (w - 8.0) / n;
    let sel_f = anim(&ctx, id.with("x"), selected.unwrap_or(0) as f32, 0.5, Curve::BounceSoft);
    let vis = anim_bool(&ctx, id.with("v"), selected.is_some(), (0.4, Curve::Ease), (0.3, Curve::Ease));
    let pill = Rect::from_min_size(pos2(rect.left() + 4.0 + sel_f * cw, rect.top() + 4.0), vec2(cw, h - 8.0));
    if vis > 0.01 {
        p.rect_filled(pill, (h - 8.0) / 2.0, t.ink.gamma_multiply(vis));
    }
    let mut clicked = None;
    for (i, opt) in options.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + 4.0 + i as f32 * cw, rect.top() + 4.0), vec2(cw, h - 8.0));
        let resp = ui.interact(r, id.with(i), Sense::click());
        let hov = anim_bool(&ctx, id.with(("h", i)), resp.hovered(), HOVER, HOVER);
        let closeness = (1.0 - (sel_f - i as f32).abs()).clamp(0.0, 1.0) * vis;
        if closeness < 0.5 {
            p.rect_filled(r.shrink(1.0), (h - 8.0) / 2.0, t.ink.gamma_multiply(0.06 * hov * (1.0 - closeness)));
        }
        let col = t.ink.lerp_to_gamma(t.tray, closeness);
        p.text(r.center(), Align2::CENTER_CENTER, *opt, medium(13.5), col);
        if resp.clicked() {
            clicked = Some(i);
        }
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    clicked
}

/// Interruptor de tema: la perilla se desliza (sol → luna) con rebote.
pub fn theme_switch(ui: &mut Ui, t: &Tok, id: Id, dark: &mut bool) -> Response {
    let size = vec2(64.0, 36.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *dark = !*dark;
    }
    let ctx = ui.ctx().clone();
    let k = anim(&ctx, id.with("k"), if *dark { 1.0 } else { 0.0 }, 0.6, Curve::Bounce);
    let hov = anim_bool(&ctx, id.with("h"), resp.hovered(), HOVER, HOVER);
    let p = ui.painter();
    p.rect_filled(rect, 18.0, t.bg.lerp_to_gamma(t.ink, 0.1 + 0.06 * hov));
    let kr = 14.0;
    let kx = rect.left() + 4.0 + kr + k * (rect.width() - 8.0 - kr * 2.0);
    let kc = pos2(kx, rect.center().y);
    p.add(t.knob_shadow().as_shape(Rect::from_center_size(kc, vec2(kr * 2.0, kr * 2.0)), kr));
    p.circle_filled(kc, kr, t.tray);
    let kk = k.clamp(0.0, 1.0);
    icon(p, Icon::Sun, kc, 16.0, t.ink.gamma_multiply(1.0 - kk));
    icon(p, Icon::Moon, kc, 16.0, t.ink.gamma_multiply(kk));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Botón redondo solo con icono (para barras), con fondo al pasar.
pub fn round_icon(ui: &mut Ui, t: &Tok, id: Id, ic: Icon, size: f32, enabled: bool) -> Response {
    pill_sized(ui, t, id, ic, size, enabled, Kind::Ghost)
}

pub fn pill_sized(ui: &mut Ui, t: &Tok, id: Id, ic: Icon, size: f32, enabled: bool, kind: Kind) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), sense);
    let ctx = ui.ctx().clone();
    let hov = anim_bool(&ctx, id.with("h"), enabled && resp.hovered(), HOVER, HOVER);
    let press = anim_bool(&ctx, id.with("p"), enabled && resp.is_pointer_button_down_on(), PRESS_IN, PRESS_OUT);
    let en = anim_bool(&ctx, id.with("e"), enabled, (0.3, Curve::Ease), (0.3, Curve::Ease));
    let r = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.06 * press));
    let p = ui.painter();
    let (bg, fg) = match kind {
        Kind::Primary => (t.ink, t.tray),
        Kind::Soft => (t.fill.lerp_to_gamma(t.ink_on_tray(0.12), hov), t.ink),
        Kind::Ghost => (t.ink.gamma_multiply(0.07 * hov), t.ink),
    };
    if kind == Kind::Primary {
        p.add(t.soft_shadow(hov).as_shape(r, size / 2.0));
    }
    p.rect_filled(r, size / 2.0, bg);
    icon(p, ic, r.center(), size * 0.45, fg.gamma_multiply(0.3 + 0.7 * en));
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Línea divisoria vertical para barras.
pub fn vdivider(ui: &mut Ui, t: &Tok, h: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, h), Sense::hover());
    ui.painter().line_segment(
        [pos2(r.center().x, r.top() + h * 0.2), pos2(r.center().x, r.bottom() - h * 0.2)],
        Stroke::new(1.0, t.rule),
    );
}
