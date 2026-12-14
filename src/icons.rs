//! Iconos vectoriales de línea (cuadrícula de 24), pintados a mano: no dependen de la fuente.

use egui::{Color32, Painter, Pos2, Shape, Stroke, vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Pencil,
    Eraser,
    Move,
    Undo,
    Redo,
    Play,
    Pause,
    Eye,
    EyeOff,
    Trash,
    Plus,
    Minus,
    Download,
    Sun,
    Moon,
    Up,
    Fit,
    FileNew,
    Folder,
    Save,
    Image,
    Down,
    Grip,
    Palette,
    Wave,
    Frame,
    Line,
    Rect,
    Ellipse,
    Bucket,
    Lasso,
    Pose,
    Dropper,
    Rotate,
    Key,
    Onion,
    Clock,
    Mouth,
    Prev,
    Next,
    ChevronDown,
}

fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32, n: usize) -> Vec<(f32, f32)> {
    (0..=n)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

pub fn icon(p: &Painter, ic: Icon, c: Pos2, size: f32, col: Color32) {
    if col.a() == 0 {
        return;
    }
    let s = size / 24.0;
    let pt = |x: f32, y: f32| c + vec2((x - 12.0) * s, (y - 12.0) * s);
    let w = (1.8 * s).max(1.15);
    let st = Stroke::new(w, col);
    let to_pts = |pts: &[(f32, f32)]| -> Vec<Pos2> { pts.iter().map(|&(x, y)| pt(x, y)).collect() };
    let joints = |v: &[Pos2]| {
        for q in v {
            p.circle_filled(*q, w * 0.5, col);
        }
    };
    let line = |pts: &[(f32, f32)]| {
        let v = to_pts(pts);
        p.add(Shape::line(v.clone(), st));
        joints(&v);
    };
    let closed = |pts: &[(f32, f32)]| {
        let v = to_pts(pts);
        p.add(Shape::closed_line(v.clone(), st));
        joints(&v);
    };
    let fill = |pts: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(to_pts(pts), col, Stroke::new(w * 0.8, col)));
    };

    match ic {
        Icon::Pencil => {
            closed(&[(15.0, 5.0), (19.0, 9.0), (8.5, 19.5), (4.0, 20.0), (4.5, 15.5)]);
            line(&[(13.0, 7.0), (17.0, 11.0)]);
        }
        Icon::Eraser => {
            fill(&[(8.0, 20.0), (3.8, 15.8), (7.6, 12.0), (14.0, 18.4), (12.4, 20.0)]);
            closed(&[(8.0, 20.0), (3.8, 15.8), (13.2, 6.4), (19.6, 12.8), (12.4, 20.0)]);
            line(&[(12.4, 20.0), (20.0, 20.0)]);
        }
        Icon::Move => {
            line(&[(12.0, 3.0), (12.0, 21.0)]);
            line(&[(3.0, 12.0), (21.0, 12.0)]);
            line(&[(9.0, 6.0), (12.0, 3.0), (15.0, 6.0)]);
            line(&[(9.0, 18.0), (12.0, 21.0), (15.0, 18.0)]);
            line(&[(6.0, 9.0), (3.0, 12.0), (6.0, 15.0)]);
            line(&[(18.0, 9.0), (21.0, 12.0), (18.0, 15.0)]);
        }
        Icon::Undo | Icon::Redo => {
            let flip = |v: Vec<(f32, f32)>| -> Vec<(f32, f32)> {
                if ic == Icon::Redo {
                    v.into_iter().map(|(x, y)| (24.0 - x, y)).collect()
                } else {
                    v
                }
            };
            line(&flip(vec![(9.0, 14.0), (4.0, 9.0), (9.0, 4.0)]));
            let mut path = vec![(4.0, 9.0)];
            path.extend(arc(14.5, 14.5, 5.5, -90.0, 90.0, 14));
            path.push((11.0, 20.0));
            line(&flip(path));
        }
        Icon::Play => fill(&[(8.0, 5.0), (19.0, 12.0), (8.0, 19.0)]),
        Icon::Pause => {
            for x in [7.0, 14.0] {
                let r = egui::Rect::from_min_max(pt(x, 5.0), pt(x + 3.0, 19.0));
                p.rect_filled(r, 1.5 * s, col);
            }
        }
        Icon::Eye | Icon::EyeOff => {
            let n = 18;
            let mut v = Vec::new();
            for i in 0..=n {
                let t = i as f32 / n as f32;
                v.push((2.0 + 20.0 * t, 12.0 - 7.0 * (std::f32::consts::PI * t).sin()));
            }
            for i in (1..n).rev() {
                let t = i as f32 / n as f32;
                v.push((2.0 + 20.0 * t, 12.0 + 7.0 * (std::f32::consts::PI * t).sin()));
            }
            let pts = to_pts(&v);
            p.add(Shape::closed_line(pts, st));
            p.circle_stroke(pt(12.0, 12.0), 3.0 * s, st);
            if ic == Icon::EyeOff {
                line(&[(3.0, 3.0), (21.0, 21.0)]);
            }
        }
        Icon::Trash => {
            line(&[(3.5, 6.0), (20.5, 6.0)]);
            line(&[(8.5, 6.0), (8.5, 3.8), (15.5, 3.8), (15.5, 6.0)]);
            closed(&[(5.5, 6.0), (18.5, 6.0), (17.5, 20.5), (6.5, 20.5)]);
            line(&[(10.0, 10.5), (10.0, 16.0)]);
            line(&[(14.0, 10.5), (14.0, 16.0)]);
        }
        Icon::Plus => {
            line(&[(12.0, 5.0), (12.0, 19.0)]);
            line(&[(5.0, 12.0), (19.0, 12.0)]);
        }
        Icon::Minus => line(&[(5.0, 12.0), (19.0, 12.0)]),
        Icon::Download => {
            line(&[(12.0, 3.5), (12.0, 15.0)]);
            line(&[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)]);
            line(&[(4.0, 15.0), (4.0, 20.0), (20.0, 20.0), (20.0, 15.0)]);
        }
        Icon::Sun => {
            p.circle_stroke(pt(12.0, 12.0), 4.0 * s, st);
            for k in 0..8 {
                let a = (k as f32 * 45.0).to_radians();
                let (cs, sn) = (a.cos(), a.sin());
                line(&[(12.0 + 7.5 * cs, 12.0 + 7.5 * sn), (12.0 + 9.8 * cs, 12.0 + 9.8 * sn)]);
            }
        }
        Icon::Moon => {
            // dos curvas sueltas (unidas en las puntas con circulitos): un contorno cerrado
            // hace picos en las puntas afiladas de la media luna
            line(&arc(12.0, 12.0, 8.5, 8.9, 261.1, 28));
            line(&arc(16.5, 7.5, 7.0, 213.9, 56.1, 22));
        }
        Icon::Up => {
            line(&[(12.0, 19.0), (12.0, 5.0)]);
            line(&[(6.0, 11.0), (12.0, 5.0), (18.0, 11.0)]);
        }
        Icon::Fit => {
            line(&[(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)]);
            line(&[(15.0, 4.0), (20.0, 4.0), (20.0, 9.0)]);
            line(&[(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)]);
            line(&[(9.0, 20.0), (4.0, 20.0), (4.0, 15.0)]);
        }
        Icon::FileNew => {
            closed(&[(6.0, 3.0), (14.0, 3.0), (19.0, 8.0), (19.0, 21.0), (6.0, 21.0)]);
            line(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
            line(&[(12.5, 11.5), (12.5, 17.5)]);
            line(&[(9.5, 14.5), (15.5, 14.5)]);
        }
        Icon::Folder => {
            closed(&[(3.0, 6.0), (9.0, 6.0), (11.0, 8.5), (21.0, 8.5), (21.0, 19.0), (3.0, 19.0)]);
        }
        Icon::Save => {
            closed(&[(4.0, 4.0), (17.0, 4.0), (20.0, 7.0), (20.0, 20.0), (4.0, 20.0)]);
            line(&[(8.0, 4.0), (8.0, 9.0), (15.0, 9.0), (15.0, 4.0)]);
            closed(&[(8.0, 20.0), (8.0, 14.0), (16.0, 14.0), (16.0, 20.0)]);
        }
        Icon::Down => {
            line(&[(12.0, 5.0), (12.0, 19.0)]);
            line(&[(6.0, 13.0), (12.0, 19.0), (18.0, 13.0)]);
        }
        Icon::Grip => {
            for (x, y) in [(9.0, 6.0), (15.0, 6.0), (9.0, 12.0), (15.0, 12.0), (9.0, 18.0), (15.0, 18.0)] {
                p.circle_filled(pt(x, y), 1.6 * s, col);
            }
        }
        Icon::Palette => {
            // paleta de pintor: contorno con muesca y cuatro manchas
            let mut v = arc(12.0, 12.0, 9.0, 25.0, 330.0, 36);
            v.push((17.5, 12.5));
            v.push((20.2, 15.8));
            line(&v);
            for (x, y) in [(8.0, 9.0), (12.5, 7.0), (16.5, 8.5), (8.0, 14.5)] {
                p.circle_filled(pt(x, y), 1.5 * s, col);
            }
        }
        Icon::Wave => {
            let v: Vec<(f32, f32)> = (0..=32)
                .map(|i| {
                    let x = 3.0 + 18.0 * i as f32 / 32.0;
                    (x, 12.0 + 4.0 * ((x - 3.0) / 18.0 * std::f32::consts::TAU * 1.5).sin())
                })
                .collect();
            line(&v);
        }
        Icon::Frame => {
            let r = egui::Rect::from_min_max(pt(5.0, 5.0), pt(19.0, 19.0));
            p.rect_stroke(r, 2.0 * s, st, egui::StrokeKind::Middle);
            line(&[(2.5, 8.0), (2.5, 2.5), (8.0, 2.5)]);
            line(&[(16.0, 21.5), (21.5, 21.5), (21.5, 16.0)]);
        }
        Icon::Image => {
            let r = egui::Rect::from_min_max(pt(3.0, 4.0), pt(21.0, 20.0));
            p.rect_stroke(r, 3.0 * s, st, egui::StrokeKind::Middle);
            p.circle_stroke(pt(8.5, 9.5), 1.8 * s, st);
            line(&[(21.0, 15.5), (16.0, 10.5), (5.0, 20.0)]);
        }
        Icon::Line => line(&[(5.0, 19.0), (19.0, 5.0)]),
        Icon::Rect => {
            let r = egui::Rect::from_min_max(pt(4.5, 6.0), pt(19.5, 18.0));
            p.rect_stroke(r, 2.0 * s, st, egui::StrokeKind::Middle);
        }
        Icon::Ellipse => {
            p.circle_stroke(pt(12.0, 12.0), 7.5 * s, st);
        }
        Icon::Bucket => {
            // cubo inclinado con una gota
            closed(&[(5.0, 11.0), (11.5, 4.5), (18.0, 11.0), (11.5, 17.5)]);
            line(&[(5.0, 11.0), (18.0, 11.0)]);
            line(&[(8.0, 6.5), (6.0, 4.5)]);
            fill(&[(19.0, 14.0), (20.6, 17.0), (19.0, 18.6), (17.4, 17.0)]);
        }
        Icon::Lasso => {
            let mut v = arc(12.0, 9.5, 8.0, 160.0, 520.0, 34);
            v.truncate(v.len() - 3);
            line(&v);
            line(&[(6.0, 14.5), (7.5, 18.0), (6.0, 21.0)]);
            p.circle_stroke(pt(6.5, 15.0), 1.6 * s, st);
        }
        Icon::Pose => {
            // brazo con articulación: pivote y un hueso girando
            p.circle_stroke(pt(7.0, 17.0), 2.4 * s, st);
            line(&[(8.8, 15.4), (17.0, 7.5)]);
            line(&arc(7.0, 17.0, 7.5, -80.0, -10.0, 10));
            p.circle_filled(pt(17.5, 7.0), 2.2 * s, col);
        }
        Icon::Dropper => {
            closed(&[(13.5, 7.5), (16.5, 10.5), (8.0, 19.0), (5.0, 19.0), (5.0, 16.0)]);
            fill(&[(14.5, 5.0), (17.0, 3.5), (20.5, 7.0), (19.0, 9.5), (16.0, 12.0), (12.0, 8.0)]);
        }
        Icon::Rotate => {
            let v = arc(12.0, 12.0, 7.5, -60.0, 220.0, 26);
            line(&v);
            let (ex, ey) = *v.last().unwrap();
            line(&[(ex - 3.5, ey - 1.0), (ex, ey), (ex + 0.8, ey - 3.6)]);
        }
        Icon::Key => {
            closed(&[(12.0, 4.0), (20.0, 12.0), (12.0, 20.0), (4.0, 12.0)]);
        }
        Icon::Onion => {
            p.circle_stroke(pt(9.0, 12.0), 6.0 * s, Stroke::new(w, col.gamma_multiply(0.45)));
            p.circle_stroke(pt(15.0, 12.0), 6.0 * s, st);
        }
        Icon::Clock => {
            // película: rectángulo con un rombo (clave) y una línea de tiempo
            let r = egui::Rect::from_min_max(pt(3.0, 5.0), pt(21.0, 19.0));
            p.rect_stroke(r, 3.0 * s, st, egui::StrokeKind::Middle);
            line(&[(6.5, 15.0), (17.5, 15.0)]);
            fill(&[(10.0, 7.5), (12.5, 10.0), (10.0, 12.5), (7.5, 10.0)]);
        }
        Icon::Mouth => {
            let top: Vec<(f32, f32)> = (0..=16).map(|i| {
                let x = 4.0 + 16.0 * i as f32 / 16.0;
                (x, 11.0 - 2.0 * (std::f32::consts::PI * (x - 4.0) / 16.0).sin())
            }).collect();
            let bot: Vec<(f32, f32)> = (0..=16).map(|i| {
                let x = 20.0 - 16.0 * i as f32 / 16.0;
                (x, 11.0 + 6.0 * (std::f32::consts::PI * (x - 4.0) / 16.0).sin())
            }).collect();
            let mut v = top;
            v.extend(bot);
            closed(&v);
            line(&[(4.0, 11.0), (20.0, 11.0)]);
        }
        Icon::Prev => {
            line(&[(14.5, 6.0), (8.5, 12.0), (14.5, 18.0)]);
        }
        Icon::Next => {
            line(&[(9.5, 6.0), (15.5, 12.0), (9.5, 18.0)]);
        }
        Icon::ChevronDown => {
            line(&[(6.0, 9.5), (12.0, 15.5), (18.0, 9.5)]);
        }
    }
}
