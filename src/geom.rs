//! Geometría: transformaciones afines (mover, rotar, escalar) y la **pose** de una capa
//! (posición, rotación y escala alrededor de un pivote), que es lo que animan los fotogramas clave.

use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// Transformación afín 2D: `p' = (a·x + c·y + tx, b·x + d·y + ty)`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Default for Affine {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine {
    pub const IDENTITY: Affine = Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };

    pub fn translate(v: Vec2) -> Self {
        Self { tx: v.x, ty: v.y, ..Self::IDENTITY }
    }

    pub fn scale(s: f32) -> Self {
        Self { a: s, d: s, ..Self::IDENTITY }
    }

    pub fn rotate(r: f32) -> Self {
        let (s, c) = r.sin_cos();
        Self { a: c, b: s, c: -s, d: c, tx: 0.0, ty: 0.0 }
    }

    /// Rotar y escalar alrededor de `center`.
    pub fn around(center: Pos2, rot: f32, scale: f32) -> Self {
        Self::translate(center.to_vec2())
            .then_after(Self::rotate(rot))
            .then_after(Self::scale(scale))
            .then_after(Self::translate(-center.to_vec2()))
    }

    /// `self ∘ inner`: primero `inner`, después `self`.
    pub fn then_after(self, inner: Affine) -> Affine {
        Affine {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            tx: self.a * inner.tx + self.c * inner.ty + self.tx,
            ty: self.b * inner.tx + self.d * inner.ty + self.ty,
        }
    }

    pub fn apply(&self, p: Pos2) -> Pos2 {
        pos2(self.a * p.x + self.c * p.y + self.tx, self.b * p.x + self.d * p.y + self.ty)
    }

    pub fn apply_vec(&self, v: Vec2) -> Vec2 {
        vec2(self.a * v.x + self.c * v.y, self.b * v.x + self.d * v.y)
    }

    pub fn inverse(&self) -> Affine {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-12 {
            return Self::IDENTITY;
        }
        let inv = 1.0 / det;
        let a = self.d * inv;
        let b = -self.b * inv;
        let c = -self.c * inv;
        let d = self.a * inv;
        Affine { a, b, c, d, tx: -(a * self.tx + c * self.ty), ty: -(b * self.tx + d * self.ty) }
    }

    /// Cuánto agranda las longitudes (para el grosor de los trazos).
    pub fn scale_factor(&self) -> f32 {
        (self.a * self.d - self.b * self.c).abs().sqrt()
    }

    pub fn is_identity(&self) -> bool {
        (self.a - 1.0).abs() < 1e-6
            && self.b.abs() < 1e-6
            && self.c.abs() < 1e-6
            && (self.d - 1.0).abs() < 1e-6
            && self.tx.abs() < 1e-4
            && self.ty.abs() < 1e-4
    }

    /// Caja de un rectángulo transformado.
    pub fn bounds(&self, r: Rect) -> Rect {
        let mut out = Rect::NOTHING;
        for p in [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()] {
            out.extend_with(self.apply(p));
        }
        out
    }

    pub fn to_array(self) -> [f32; 6] {
        [self.a, self.b, self.c, self.d, self.tx, self.ty]
    }

    pub fn from_array(v: [f32; 6]) -> Self {
        Affine { a: v[0], b: v[1], c: v[2], d: v[3], tx: v[4], ty: v[5] }
    }
}

/// Pose de una capa en un momento: desplazamiento, giro (radianes) y escala alrededor del pivote.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub pos: Vec2,
    pub rot: f32,
    pub scale: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Self::REST
    }
}

impl Pose {
    pub const REST: Pose = Pose { pos: Vec2::ZERO, rot: 0.0, scale: 1.0 };

    /// De coordenadas de la capa a coordenadas del lienzo.
    pub fn matrix(&self, pivot: Pos2) -> Affine {
        Affine::translate(self.pos).then_after(Affine::around(pivot, self.rot, self.scale))
    }

    pub fn lerp(&self, o: &Pose, t: f32) -> Pose {
        Pose {
            pos: self.pos + (o.pos - self.pos) * t,
            rot: self.rot + (o.rot - self.rot) * t,
            // la escala se mezcla en logaritmo: 0,5 → 2 pasa por 1 a mitad de camino
            scale: (self.scale.max(1e-3).ln() * (1.0 - t) + o.scale.max(1e-3).ln() * t).exp(),
        }
    }

    pub fn is_rest(&self) -> bool {
        self.pos.length() < 1e-3 && self.rot.abs() < 1e-5 && (self.scale - 1.0).abs() < 1e-5
    }
}

/// ¿Está `p` dentro del polígono (regla par-impar)?
pub fn point_in_poly(p: Pos2, poly: &[Pos2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Pos2, b: Pos2) -> bool {
        (a - b).length() < 1e-3
    }

    #[test]
    fn pose_rotates_around_pivot() {
        let pivot = pos2(100.0, 100.0);
        let m = Pose { pos: vec2(10.0, 0.0), rot: std::f32::consts::FRAC_PI_2, scale: 2.0 }.matrix(pivot);
        // el pivote solo se desplaza
        assert!(close(m.apply(pivot), pos2(110.0, 100.0)));
        // un punto a la derecha del pivote gira 90° (hacia abajo en pantalla) y se duplica
        assert!(close(m.apply(pos2(110.0, 100.0)), pos2(110.0, 120.0)));
        let back = m.inverse().apply(m.apply(pos2(37.0, -4.0)));
        assert!(close(back, pos2(37.0, -4.0)));
        assert!((m.scale_factor() - 2.0).abs() < 1e-4);
    }

    #[test]
    fn polygon() {
        let sq = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0), pos2(0.0, 10.0)];
        assert!(point_in_poly(pos2(5.0, 5.0), &sq));
        assert!(!point_in_poly(pos2(15.0, 5.0), &sq));
    }
}
