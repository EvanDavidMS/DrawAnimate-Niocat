//! Fotogramas clave: cada capa puede tener claves con una pose; entre claves la app
//! interpola con una curva (lineal, suave, frenar o rebote). El tiempo de la animación es
//! común a todas las capas y se repite en bucle o en ida y vuelta.

use crate::anim::Curve;
use crate::geom::Pose;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Ease {
    Linear,
    #[default]
    Smooth,
    /// sale rápido y frena al llegar
    Out,
    Bounce,
}

impl Ease {
    pub const ALL: [Ease; 4] = [Ease::Linear, Ease::Smooth, Ease::Out, Ease::Bounce];

    pub fn label(self) -> &'static str {
        match self {
            Ease::Linear => "Lineal",
            Ease::Smooth => "Suave",
            Ease::Out => "Frenar",
            Ease::Bounce => "Rebote",
        }
    }

    pub fn eval(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Linear => t,
            Ease::Smooth => Curve::InOut.eval(t),
            Ease::Out => Curve::Content.eval(t),
            Ease::Bounce => Curve::Bounce.eval(t),
        }
    }

    pub fn index(self) -> usize {
        Ease::ALL.iter().position(|e| *e == self).unwrap_or(1)
    }

    pub fn from_index(i: usize) -> Self {
        Ease::ALL.get(i).copied().unwrap_or_default()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Key {
    pub uid: u64,
    /// segundos desde el inicio
    pub t: f32,
    pub pose: Pose,
    /// curva del tramo que empieza en esta clave
    pub ease: Ease,
}

/// Dos claves más cerca que esto se consideran la misma.
pub const SAME_KEY: f32 = 1.0 / 48.0;

/// Pose de una capa en el tiempo `t`.
pub fn pose_at(keys: &[Key], t: f32) -> Pose {
    match keys {
        [] => Pose::REST,
        [k] => k.pose,
        _ => {
            if t <= keys[0].t {
                return keys[0].pose;
            }
            let last = keys[keys.len() - 1];
            if t >= last.t {
                return last.pose;
            }
            let i = keys.windows(2).position(|w| t >= w[0].t && t < w[1].t).unwrap_or(0);
            let (a, b) = (keys[i], keys[i + 1]);
            let k = (t - a.t) / (b.t - a.t).max(1e-6);
            a.pose.lerp(&b.pose, a.ease.eval(k))
        }
    }
}

/// Pone `pose` en el tiempo `t`: cambia la clave que ya está ahí o crea una nueva.
/// La primera clave lejos del inicio también crea una clave de reposo en 0 (para que haya
/// movimiento desde la pose original). Devuelve el `uid` de la clave tocada.
pub fn set_pose(keys: &mut Vec<Key>, t: f32, pose: Pose, next_uid: &mut u64) -> u64 {
    let mut new_uid = || {
        let u = *next_uid;
        *next_uid += 1;
        u
    };
    if keys.is_empty() && t > SAME_KEY {
        keys.push(Key { uid: new_uid(), t: 0.0, pose: Pose::REST, ease: Ease::Smooth });
    }
    if let Some(k) = keys.iter_mut().find(|k| (k.t - t).abs() < SAME_KEY) {
        k.pose = pose;
        return k.uid;
    }
    let uid = new_uid();
    // la clave nueva hereda la curva del tramo donde cae
    let ease = keys.iter().rev().find(|k| k.t < t).map_or(Ease::Smooth, |k| k.ease);
    keys.push(Key { uid, t, pose, ease });
    sort(keys);
    uid
}

pub fn sort(keys: &mut [Key]) {
    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Mode {
    #[default]
    Loop,
    /// va hasta el final y vuelve (bucle perfecto sin repetir la primera pose al final)
    PingPong,
}

/// Ajustes de la línea de tiempo (comunes a todo el dibujo).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Timeline {
    /// duración en segundos
    pub len: f32,
    pub mode: Mode,
}

impl Default for Timeline {
    fn default() -> Self {
        Self { len: 2.0, mode: Mode::Loop }
    }
}

pub const LEN_MIN: f32 = 0.5;
pub const LEN_MAX: f32 = 10.0;

impl Timeline {
    /// Lo que dura una vuelta completa (ida y vuelta = el doble).
    pub fn cycle(&self) -> f32 {
        match self.mode {
            Mode::Loop => self.len,
            Mode::PingPong => self.len * 2.0,
        }
    }

    /// Tiempo dentro de la línea (0..len) para un punto de la vuelta.
    pub fn time_at(&self, phase: f32) -> f32 {
        let c = self.cycle().max(1e-3);
        let p = phase.rem_euclid(c);
        match self.mode {
            Mode::Loop => p,
            Mode::PingPong => {
                if p <= self.len {
                    p
                } else {
                    c - p
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn interpolates_and_holds() {
        let mut uid = 1;
        let mut keys = Vec::new();
        let p = Pose { pos: vec2(100.0, 0.0), rot: 1.0, scale: 1.0 };
        set_pose(&mut keys, 1.0, p, &mut uid);
        // se creó la clave de reposo en 0
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].t, 0.0);
        keys[0].ease = Ease::Linear;
        let mid = pose_at(&keys, 0.5);
        assert!((mid.pos.x - 50.0).abs() < 1e-3);
        assert!((mid.rot - 0.5).abs() < 1e-4);
        // después de la última clave se queda quieta
        assert_eq!(pose_at(&keys, 3.0), p);
        // editar en el mismo tiempo cambia la clave, no agrega otra
        set_pose(&mut keys, 1.0 + SAME_KEY * 0.5, Pose::REST, &mut uid);
        assert_eq!(keys.len(), 2);
    }

    #[test]
    fn ping_pong() {
        let tl = Timeline { len: 2.0, mode: Mode::PingPong };
        assert_eq!(tl.cycle(), 4.0);
        assert!((tl.time_at(1.0) - 1.0).abs() < 1e-5);
        assert!((tl.time_at(3.0) - 1.0).abs() < 1e-5);
        assert!((tl.time_at(4.5) - 0.5).abs() < 1e-5);
    }
}
