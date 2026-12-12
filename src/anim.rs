//! Motor de animaciones con las curvas de Niocat (HANDOFF de Components, sección 3.2).
//! Regla: ningún cambio visual es instantáneo.

use std::collections::HashMap;

use egui::{Context, Id};

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Curve {
    /// Rebote suave (hover, ensanchar, mover) .45–.7s
    Bounce,
    /// Rebote leve (indicadores, deslizar) .45–.6s
    BounceSoft,
    /// Entrada de modal / panel desde abajo .7s
    Panel,
    /// Entrada de contenido .45–.7s
    Content,
    /// Despliegue de altura .55–.7s
    Height,
    /// Estirar / recoger (ease-in-out)
    InOut,
    /// Colores, opacidad y tema .3–.5s
    #[default]
    Ease,
    /// Salida de contenido .2–.3s
    EaseIn,
}

impl Curve {
    fn points(self) -> (f32, f32, f32, f32) {
        match self {
            Curve::Bounce => (0.34, 1.56, 0.64, 1.0),
            Curve::BounceSoft => (0.34, 1.3, 0.5, 1.0),
            Curve::Panel => (0.34, 1.22, 0.5, 1.0),
            Curve::Content => (0.2, 0.8, 0.3, 1.0),
            Curve::Height => (0.3, 1.0, 0.4, 1.0),
            Curve::InOut => (0.65, 0.0, 0.35, 1.0),
            Curve::Ease => (0.25, 0.1, 0.25, 1.0),
            Curve::EaseIn => (0.42, 0.0, 1.0, 1.0),
        }
    }

    pub fn eval(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 || t >= 1.0 {
            return t;
        }
        let (x1, y1, x2, y2) = self.points();
        bezier_y_for_x(x1, y1, x2, y2, t)
    }
}

fn bez(s: f32, a: f32, b: f32) -> f32 {
    let u = 1.0 - s;
    3.0 * a * s * u * u + 3.0 * b * s * s * u + s * s * s
}

fn dbez(s: f32, a: f32, b: f32) -> f32 {
    let u = 1.0 - s;
    3.0 * a * u * u + 6.0 * (b - a) * s * u + 3.0 * (1.0 - b) * s * s
}

fn bezier_y_for_x(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let mut s = x;
    for _ in 0..8 {
        let d = dbez(s, x1, x2);
        if d.abs() < 1e-6 {
            break;
        }
        s = (s - (bez(s, x1, x2) - x) / d).clamp(0.0, 1.0);
    }
    if (bez(s, x1, x2) - x).abs() > 1e-3 {
        // respaldo: bisección
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..30 {
            s = (lo + hi) * 0.5;
            if bez(s, x1, x2) < x {
                lo = s;
            } else {
                hi = s;
            }
        }
    }
    bez(s, y1, y2)
}

#[derive(Clone, Default)]
struct Track {
    from: f32,
    to: f32,
    start: f64,
    dur: f32,
    curve: Curve,
}

impl Track {
    fn value(&self, now: f64) -> (f32, bool) {
        let t = ((now - self.start) as f32 / self.dur.max(1e-3)).clamp(0.0, 1.0);
        (self.from + (self.to - self.from) * self.curve.eval(t), t < 1.0)
    }
}

#[derive(Clone, Default)]
struct Store {
    tracks: HashMap<Id, Track>,
    glides: HashMap<Id, f32>,
    texts: HashMap<Id, Swap>,
}

fn store_id() -> Id {
    Id::unique("niocat-anim-store")
}

/// Anima hacia `target`. Si el objetivo cambia a mitad de camino, parte del valor actual.
pub fn anim(ctx: &Context, id: Id, target: f32, dur: f32, curve: Curve) -> f32 {
    let now = ctx.input(|i| i.time);
    let (v, running) = ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Store>(store_id());
        match s.tracks.get_mut(&id) {
            None => {
                s.tracks.insert(
                    id,
                    Track { from: target, to: target, start: now, dur, curve },
                );
                (target, false)
            }
            Some(tr) => {
                if (tr.to - target).abs() > f32::EPSILON {
                    let (cur, _) = tr.value(now);
                    *tr = Track { from: cur, to: target, start: now, dur, curve };
                }
                tr.value(now)
            }
        }
    });
    if running {
        ctx.request_repaint();
    }
    v
}

/// Coloca una animación en `value` al instante (la siguiente llamada a `anim` parte de ahí).
pub fn anim_set(ctx: &Context, id: Id, value: f32) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Store>(store_id());
        s.tracks.insert(id, Track { from: value, to: value, start: now, dur: 0.0, curve: Curve::Ease });
    });
}

/// 0 → 1 con curva/tiempo de ida, y otra de vuelta (cada estado define su transición).
pub fn anim_bool(
    ctx: &Context,
    id: Id,
    on: bool,
    (dur_on, curve_on): (f32, Curve),
    (dur_off, curve_off): (f32, Curve),
) -> f32 {
    if on {
        anim(ctx, id, 1.0, dur_on, curve_on)
    } else {
        anim(ctx, id, 0.0, dur_off, curve_off)
    }
}

/// El valor mostrado persigue al real (suavizado exponencial), como `useGlide`.
pub fn glide(ctx: &Context, id: Id, target: f32, tau: f32) -> f32 {
    let dt = ctx.input(|i| i.stable_dt).min(0.05);
    let (v, moving) = ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Store>(store_id());
        let v = s.glides.entry(id).or_insert(target);
        let k = 1.0 - (-dt / tau.max(1e-3)).exp();
        *v += (target - *v) * k;
        let moving = (target - *v).abs() > (target.abs() * 1e-4).max(1e-3);
        if !moving {
            *v = target;
        }
        (*v, moving)
    });
    if moving {
        ctx.request_repaint();
    }
    v
}

/// Progreso 0..1 de algo que arrancó en `start` (segundos), con retraso y curva.
pub fn since(ctx: &Context, start: f64, delay: f32, dur: f32, curve: Curve) -> f32 {
    let now = ctx.input(|i| i.time);
    let t = ((now - start) as f32 - delay) / dur;
    if t < 1.0 {
        ctx.request_repaint();
    }
    curve.eval(t.clamp(0.0, 1.0))
}

// ------------------------------------------------------------ texto que cruza

#[derive(Clone, Default)]
struct Swap {
    cur: String,
    prev: Option<String>,
    t0: f64,
}

/// Un texto que cambia: el viejo sale (fade + sube) y el nuevo entra (fade + baja a su sitio).
/// Devuelve (texto, opacidad, desplazamiento y) para pintar.
pub fn swap_text(ctx: &Context, id: Id, text: &str) -> Vec<(String, f32, f32)> {
    let now = ctx.input(|i| i.time);
    let sw = ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Store>(store_id());
        let e = s.texts.entry(id).or_insert_with(|| Swap {
            cur: text.to_owned(),
            prev: None,
            t0: -10.0,
        });
        if e.cur != text {
            e.prev = Some(std::mem::replace(&mut e.cur, text.to_owned()));
            e.t0 = now;
        }
        e.clone()
    });
    let el = (now - sw.t0) as f32;
    let mut out = Vec::new();
    if let Some(p) = sw.prev {
        let t = (el / 0.22).clamp(0.0, 1.0);
        if t < 1.0 {
            let e = Curve::EaseIn.eval(t);
            out.push((p, 1.0 - e, -5.0 * e));
        }
    }
    let t = ((el - 0.1) / 0.45).clamp(0.0, 1.0);
    let e = Curve::Content.eval(t);
    out.push((sw.cur, e, 6.0 * (1.0 - e)));
    if el < 0.6 {
        ctx.request_repaint();
    }
    out
}
