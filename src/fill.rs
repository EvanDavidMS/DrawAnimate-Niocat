//! Relleno de áreas cerradas (bote de pintura). Los trazos son vectoriales, pero el relleno se
//! guarda como una **máscara** (imagen en escala de grises) con una transformación afín que la
//! ubica en la capa: así se puede mover, girar y animar igual que los trazos. La máscara se
//! agranda un poco para quedar debajo de las líneas y no dejar bordes blancos.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use egui::{Color32, Pos2, Rect, pos2, vec2};

use crate::geom::Affine;
use crate::StrokeData;

#[derive(Clone)]
pub struct FillData {
    pub color: Color32,
    pub w: u32,
    pub h: u32,
    /// alfa por píxel (0 = vacío)
    pub mask: Arc<Vec<u8>>,
    /// de píxel de la máscara a coordenadas de la capa
    pub xf: Affine,
    /// textura blanca con la máscara como alfa (se tiñe con el color al pintar)
    pub tex: Option<egui::TextureHandle>,
}

impl FillData {
    /// Caja en coordenadas de la capa.
    pub fn bounds(&self) -> Rect {
        self.xf.bounds(Rect::from_min_size(Pos2::ZERO, vec2(self.w as f32, self.h as f32)))
    }

    /// ¿Hay relleno en el punto `p` (coordenadas de la capa)?
    pub fn hit(&self, p: Pos2) -> bool {
        let q = self.xf.inverse().apply(p);
        if q.x < 0.0 || q.y < 0.0 {
            return false;
        }
        let (x, y) = (q.x as u32, q.y as u32);
        x < self.w && y < self.h && self.mask[(y * self.w + x) as usize] > 0
    }

    pub fn texture(&mut self, ctx: &egui::Context, uid: u64) -> egui::TextureId {
        if self.tex.is_none() {
            let mut px = Vec::with_capacity(self.mask.len());
            for &a in self.mask.iter() {
                px.push(Color32::from_rgba_unmultiplied(255, 255, 255, a));
            }
            let img = egui::ColorImage::new([self.w as usize, self.h as usize], px);
            self.tex = Some(ctx.load_texture(format!("fill-{uid}"), img, egui::TextureOptions::LINEAR));
        }
        self.tex.as_ref().map(|t| t.id()).unwrap_or_default()
    }

    /// Las 4 esquinas en coordenadas de la capa (para pintar la textura como un cuadrilátero).
    pub fn corners(&self) -> [Pos2; 4] {
        let (w, h) = (self.w as f32, self.h as f32);
        [pos2(0.0, 0.0), pos2(w, 0.0), pos2(w, h), pos2(0.0, h)].map(|p| self.xf.apply(p))
    }
}

/// Pinta un relleno con una transformación de capa a pantalla.
pub fn paint(painter: &egui::Painter, tex: egui::TextureId, corners: [Pos2; 4], color: Color32) {
    let mut mesh = egui::Mesh::with_texture(tex);
    let uvs = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
    for (p, uv) in corners.iter().zip(uvs) {
        mesh.vertices.push(egui::epaint::Vertex { pos: *p, uv, color });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
}

/// Lo que limita el relleno: trazos ya ubicados en el lienzo.
pub struct Wall<'a> {
    pub strokes: &'a [StrokeData],
    pub m: Affine,
}

/// Calcula el relleno desde `seed` (coordenadas del lienzo). Devuelve la máscara y su
/// transformación al lienzo, o `None` si se hizo clic sobre una línea.
pub fn flood(walls: &[Wall], canvas: egui::Vec2, seed: Pos2) -> Option<(Vec<u8>, u32, u32, Affine)> {
    // en lienzos grandes se calcula a la mitad (rápido y de sobra para un relleno)
    let gs = if canvas.x.max(canvas.y) > 2000.0 { 0.5 } else { 1.0 };
    let w = (canvas.x * gs).ceil() as u32;
    let h = (canvas.y * gs).ceil() as u32;
    let sx = (seed.x * gs) as i64;
    let sy = (seed.y * gs) as i64;
    if sx < 0 || sy < 0 || sx >= w as i64 || sy >= h as i64 {
        return None;
    }
    let mut pm = tiny_skia::Pixmap::new(w, h)?;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(0, 0, 0, 255);
    paint.anti_alias = true;
    for wall in walls {
        let k = wall.m.scale_factor();
        for s in wall.strokes {
            // un poco más grueso: cierra rendijas pequeñas entre trazos
            let width = (s.width * k + 2.0) * gs;
            let pts: Vec<Pos2> = s.points.iter().map(|p| wall.m.apply(*p)).collect();
            if pts.len() == 1 {
                if let Some(path) = tiny_skia::PathBuilder::from_circle(pts[0].x * gs, pts[0].y * gs, width * 0.5) {
                    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
                }
                continue;
            }
            let mut pb = tiny_skia::PathBuilder::new();
            pb.move_to(pts[0].x * gs, pts[0].y * gs);
            for p in &pts[1..] {
                pb.line_to(p.x * gs, p.y * gs);
            }
            if let Some(path) = pb.finish() {
                let st = tiny_skia::Stroke {
                    width,
                    line_cap: tiny_skia::LineCap::Round,
                    line_join: tiny_skia::LineJoin::Round,
                    ..Default::default()
                };
                pm.stroke_path(&path, &paint, &st, tiny_skia::Transform::identity(), None);
            }
        }
    }
    let wall_px: Vec<bool> = pm.pixels().iter().map(|p| p.alpha() > 60).collect();
    let idx = |x: i64, y: i64| (y * w as i64 + x) as usize;
    if wall_px[idx(sx, sy)] {
        return None;
    }

    // relleno por líneas (scanline): rápido y sin recursión
    let mut region = vec![false; (w * h) as usize];
    let mut stack = vec![(sx, sy)];
    while let Some((x, y)) = stack.pop() {
        if region[idx(x, y)] || wall_px[idx(x, y)] {
            continue;
        }
        let mut l = x;
        while l > 0 && !wall_px[idx(l - 1, y)] && !region[idx(l - 1, y)] {
            l -= 1;
        }
        let mut r = x;
        while r + 1 < w as i64 && !wall_px[idx(r + 1, y)] && !region[idx(r + 1, y)] {
            r += 1;
        }
        for xx in l..=r {
            region[idx(xx, y)] = true;
        }
        for ny in [y - 1, y + 1] {
            if ny < 0 || ny >= h as i64 {
                continue;
            }
            let mut xx = l;
            while xx <= r {
                if !region[idx(xx, ny)] && !wall_px[idx(xx, ny)] {
                    stack.push((xx, ny));
                    // saltar el resto del tramo libre
                    while xx <= r && !region[idx(xx, ny)] && !wall_px[idx(xx, ny)] {
                        xx += 1;
                    }
                } else {
                    xx += 1;
                }
            }
        }
    }

    // agrandar para que quede debajo de las líneas (dilatación cuadrada separable)
    let grow = ((2.5 * gs).ceil() as i64).max(1);
    let dil = |src: &[bool], horiz: bool| -> Vec<bool> {
        let mut out = vec![false; src.len()];
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                if !src[idx(x, y)] {
                    continue;
                }
                for d in -grow..=grow {
                    let (nx, ny) = if horiz { (x + d, y) } else { (x, y + d) };
                    if nx >= 0 && ny >= 0 && nx < w as i64 && ny < h as i64 {
                        out[idx(nx, ny)] = true;
                    }
                }
            }
        }
        out
    };
    let region = dil(&dil(&region, true), false);

    // recortar a la caja del relleno
    let (mut x0, mut y0, mut x1, mut y1) = (w as i64, h as i64, -1i64, -1i64);
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            if region[idx(x, y)] {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x1 < x0 {
        return None;
    }
    let (cw, ch) = ((x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32);
    let mut mask = vec![0u8; (cw * ch) as usize];
    for y in 0..ch as i64 {
        for x in 0..cw as i64 {
            if region[idx(x0 + x, y0 + y)] {
                mask[(y * cw as i64 + x) as usize] = 255;
            }
        }
    }
    let xf = Affine::scale(1.0 / gs).then_after(Affine::translate(vec2(x0 as f32, y0 as f32)));
    Some((mask, cw, ch, xf))
}

/// Máscara → PNG en base64 (para el `.dan`).
pub fn encode_mask(mask: &[u8], w: u32, h: u32) -> String {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::High);
        if let Ok(mut wr) = enc.write_header() {
            let _ = wr.write_image_data(mask);
        }
    }
    STANDARD.encode(out)
}

pub fn decode_mask(data: &str, w: u32, h: u32) -> Option<Vec<u8>> {
    let bytes = STANDARD.decode(data).ok()?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok()?.to_luma8();
    (img.width() == w && img.height() == h).then(|| img.into_raw())
}

/// Pixmap de tiny-skia con el color del relleno (para exportar).
pub fn pixmap(f: &FillData) -> Option<tiny_skia::Pixmap> {
    let mut pm = tiny_skia::Pixmap::new(f.w, f.h)?;
    let c = f.color;
    for (px, &a) in pm.pixels_mut().iter_mut().zip(f.mask.iter()) {
        let a = (a as u16 * c.a() as u16 / 255) as u8;
        *px = tiny_skia::ColorU8::from_rgba(c.r(), c.g(), c.b(), a).premultiply();
    }
    Some(pm)
}

pub fn to_skia(m: Affine) -> tiny_skia::Transform {
    tiny_skia::Transform::from_row(m.a, m.b, m.c, m.d, m.tx, m.ty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_a_closed_square() {
        let sq = StrokeData {
            points: vec![pos2(100.0, 100.0), pos2(300.0, 100.0), pos2(300.0, 300.0), pos2(100.0, 300.0), pos2(100.0, 100.0)],
            color: Color32::BLACK,
            width: 6.0,
            seed: 1,
        };
        let walls = [Wall { strokes: std::slice::from_ref(&sq), m: Affine::IDENTITY }];
        let (mask, w, h, xf) = flood(&walls, vec2(1000.0, 1000.0), pos2(200.0, 200.0)).unwrap();
        // ~200 px de lado (dentro de la línea, más lo que se agranda por debajo)
        assert!(w > 185 && w < 205, "{w}");
        assert!(h > 185 && h < 205);
        let f = FillData { color: Color32::RED, w, h, mask: Arc::new(mask.clone()), xf, tex: None };
        assert!(f.hit(pos2(200.0, 200.0)));
        assert!(!f.hit(pos2(50.0, 50.0)));
        // clic sobre la línea: no rellena
        assert!(flood(&walls, vec2(1000.0, 1000.0), pos2(100.0, 200.0)).is_none());
        // ida y vuelta por PNG
        let back = decode_mask(&encode_mask(&mask, w, h), w, h).unwrap();
        assert_eq!(back, mask);
    }
}
