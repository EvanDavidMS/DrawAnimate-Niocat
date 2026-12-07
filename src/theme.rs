//! Identidad visual Niocat: monocromo, táctil, tranquilo (cerámica sobre arena).
//! Colores sacados de Niocat Components (`app/globals.css`).

use std::sync::Arc;

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, epaint::Shadow};

#[derive(Clone, Copy)]
pub struct Tok {
    /// fondo de página (arena)
    pub bg: Color32,
    /// superficies: tarjetas, barras
    pub tray: Color32,
    /// relleno suave (pistas de slider, chips)
    pub fill: Color32,
    /// tinta: texto y "lo negro"
    pub ink: Color32,
    /// texto suave
    pub mut_: Color32,
    /// líneas
    pub rule: Color32,
    /// color de la sombra difusa
    pub shadow: Color32,
}

const LIGHT: Tok = Tok {
    bg: Color32::from_rgb(0xE7, 0xE7, 0xDD),
    tray: Color32::from_rgb(0xFF, 0xFF, 0xF7),
    fill: Color32::from_rgb(0xF1, 0xF1, 0xE8),
    ink: Color32::from_rgb(0x1D, 0x1D, 0x1B),
    mut_: Color32::from_rgb(0x77, 0x77, 0x6F),
    rule: Color32::from_rgba_premultiplied(3, 3, 3, 26),
    shadow: Color32::from_rgba_premultiplied(0, 0, 0, 28),
};

const DARK: Tok = Tok {
    bg: Color32::from_rgb(0x12, 0x12, 0x11),
    tray: Color32::from_rgb(0x1D, 0x1D, 0x1B),
    fill: Color32::from_rgb(0x2A, 0x2A, 0x27),
    ink: Color32::from_rgb(0xF3, 0xF3, 0xEA),
    mut_: Color32::from_rgb(0x9B, 0x9B, 0x93),
    rule: Color32::from_rgba_premultiplied(26, 26, 25, 26),
    shadow: Color32::from_rgba_premultiplied(0, 0, 0, 150),
};

/// El papel del lienzo siempre es blanco (es el dibujo, no la interfaz).
pub const PAPER: Color32 = Color32::WHITE;

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t)
}

/// Tokens del tema, mezclados entre claro (0) y oscuro (1): el cambio de tema se anima.
pub fn tokens(dark_t: f32) -> Tok {
    let t = dark_t.clamp(0.0, 1.0);
    Tok {
        bg: mix(LIGHT.bg, DARK.bg, t),
        tray: mix(LIGHT.tray, DARK.tray, t),
        fill: mix(LIGHT.fill, DARK.fill, t),
        ink: mix(LIGHT.ink, DARK.ink, t),
        mut_: mix(LIGHT.mut_, DARK.mut_, t),
        rule: mix(LIGHT.rule, DARK.rule, t),
        shadow: mix(LIGHT.shadow, DARK.shadow, t),
    }
}

impl Tok {
    /// `color-mix(in srgb, ink t, tray)`: tonos intermedios sin grises fijos.
    pub fn ink_on_tray(&self, t: f32) -> Color32 {
        mix(self.tray, self.ink, t)
    }

    /// Sombra corta para perillas pequeñas.
    pub fn knob_shadow(&self) -> Shadow {
        Shadow { offset: [0, 2], blur: 6, spread: 0, color: self.shadow.gamma_multiply(1.4) }
    }

    /// Sombra suave y difusa (`--sh`).
    pub fn soft_shadow(&self, lift: f32) -> Shadow {
        Shadow {
            offset: [0, (12.0 + lift * 4.0) as i8],
            blur: (30.0 + lift * 10.0) as u8,
            spread: 0,
            color: self.shadow,
        }
    }
}

// ------------------------------------------------------------ fuentes (Geist)

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add(&mut fonts, "geist", include_bytes!("../assets/fonts/Geist-Regular.ttf"));
    add(&mut fonts, "geist-medium", include_bytes!("../assets/fonts/Geist-Medium.ttf"));
    add(&mut fonts, "geist-semi", include_bytes!("../assets/fonts/Geist-SemiBold.ttf"));

    let fallbacks = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "geist".to_owned());
    for (fam, name) in [("medium", "geist-medium"), ("semi", "geist-semi")] {
        let mut list = vec![name.to_owned()];
        list.extend(fallbacks.iter().cloned());
        fonts.families.insert(FontFamily::Name(fam.into()), list);
    }
    ctx.set_fonts(fonts);
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}

// ------------------------------------------------------------ estilo de egui

/// Ajusta los visuales de egui (campos de texto, selector de color, tooltips) a los tokens.
pub fn apply_style(ctx: &egui::Context, t: &Tok, dark: bool) {
    ctx.all_styles_mut(|style| {
        let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.override_text_color = Some(t.ink);
        v.panel_fill = t.bg;
        v.window_fill = t.tray;
        v.window_stroke = Stroke::new(1.0, t.rule);
        v.window_shadow = t.soft_shadow(0.0);
        v.popup_shadow = t.soft_shadow(0.0);
        v.window_corner_radius = 20.into();
        v.menu_corner_radius = 16.into();
        v.extreme_bg_color = t.fill;
        v.faint_bg_color = t.fill;
        v.selection.bg_fill = t.ink.gamma_multiply(0.22);
        v.selection.stroke = Stroke::new(1.0, t.ink);
        v.text_cursor.stroke = Stroke::new(1.6, t.ink);
        v.hyperlink_color = t.ink;
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = 14.into();
            w.fg_stroke = Stroke::new(1.4, t.ink);
            w.bg_stroke = Stroke::NONE;
            w.bg_fill = t.fill;
            w.weak_bg_fill = t.fill;
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.rule);
        v.widgets.hovered.weak_bg_fill = t.ink_on_tray(0.1);
        v.widgets.hovered.bg_fill = t.ink_on_tray(0.1);
        v.widgets.active.weak_bg_fill = t.ink_on_tray(0.16);
        v.widgets.active.bg_fill = t.ink_on_tray(0.16);
        style.visuals = v;
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 8.0);
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style.spacing.scroll.bar_width = 6.0;
        style.spacing.scroll.floating_allocated_width = 0.0;
        style.spacing.tooltip_width = 260.0;
        style.animation_time = 0.3;
        style.text_styles.insert(egui::TextStyle::Body, regular(14.0));
        style.text_styles.insert(egui::TextStyle::Button, medium(14.0));
        style.text_styles.insert(egui::TextStyle::Small, regular(12.0));
    });
}
