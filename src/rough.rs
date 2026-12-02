//! Dibujo de figuras al estilo Excalidraw: trazo limpio o «a mano» (inspirado en rough.js),
//! relleno rayado, cruzado o sólido, líneas discontinuas/punteadas y flechas.

use crate::model::{Dash, Fill, Shape, ShapeKind};
use eframe::egui::{pos2, vec2, Color32, Painter, Pos2, Shape as EShape, Stroke, Vec2};
use std::f32::consts::{PI, TAU};

/// Generador pseudoaleatorio determinista (xorshift) para que el trazo no «tiemble».
struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32) / (u32::MAX as f32)
    }
    /// Valor uniforme en [-1, 1].
    fn signed(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }
}

pub fn rgba(c: [u8; 4], opacity: u8) -> Color32 {
    let a = (c[3] as f32 * opacity as f32 / 100.0).round() as u8;
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a)
}

/// Contorno cerrado de la figura (sin irregularidad), si la figura es cerrada.
pub fn outline_polygon(kind: ShapeKind, a: Pos2, b: Pos2) -> Option<Vec<Pos2>> {
    let (min, max) = (a.min(b), a.max(b));
    let c = min + (max - min) / 2.0;
    match kind {
        ShapeKind::Rectangle => Some(vec![min, pos2(max.x, min.y), max, pos2(min.x, max.y)]),
        ShapeKind::Diamond => Some(vec![pos2(c.x, min.y), pos2(max.x, c.y), pos2(c.x, max.y), pos2(min.x, c.y)]),
        ShapeKind::Ellipse => {
            let (rx, ry) = ((max.x - min.x) / 2.0, (max.y - min.y) / 2.0);
            Some((0..64).map(|i| {
                let t = i as f32 / 64.0 * TAU;
                pos2(c.x + rx * t.cos(), c.y + ry * t.sin())
            }).collect())
        }
        ShapeKind::Line | ShapeKind::Arrow => None,
    }
}

/// Curva cúbica muestreada.
fn bezier(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, steps: usize) -> Vec<Pos2> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            let v = p0.to_vec2() * (u * u * u)
                + p1.to_vec2() * (3.0 * u * u * t)
                + p2.to_vec2() * (3.0 * u * t * t)
                + p3.to_vec2() * (t * t * t);
            v.to_pos2()
        })
        .collect()
}

/// Una pasada de línea «a mano» entre dos puntos (como `_line` de rough.js).
fn rough_line(rng: &mut Rng, a: Pos2, b: Pos2, roughness: f32, overlay: bool) -> Vec<Pos2> {
    let len = a.distance(b);
    let scale = if len < 200.0 {
        1.0
    } else if len > 500.0 {
        0.4
    } else {
        -0.001_666_8 * len + 1.233_334
    };
    let mut off = 2.0 * roughness * scale;
    if off * off * 100.0 > len * len {
        off = len / 10.0;
    }
    let half = off / 2.0;
    let d = b - a;
    let normal = vec2(-d.y, d.x).normalized();
    let bow = rng.signed() * roughness * len / 200.0 * 1.0;
    let mut jitter = |amount: f32| vec2(rng.signed() * amount, rng.signed() * amount);
    let o = if overlay { half } else { off };
    let start = a + jitter(o);
    let c1 = a + d * (0.5 + 0.0) + normal * bow + jitter(o);
    let c2 = a + d * 0.75 + normal * bow + jitter(o);
    let end = b + jitter(o);
    let steps = ((len / 12.0) as usize).clamp(6, 40);
    bezier(start, c1, c2, end, steps)
}

/// Dos pasadas por segmento, como el doble trazo característico de Excalidraw.
fn rough_segment(rng: &mut Rng, a: Pos2, b: Pos2, roughness: f32) -> Vec<Vec<Pos2>> {
    vec![rough_line(rng, a, b, roughness, false), rough_line(rng, a, b, roughness, true)]
}

fn rough_ellipse(rng: &mut Rng, c: Pos2, rx: f32, ry: f32, roughness: f32) -> Vec<Vec<Pos2>> {
    let mut passes = Vec::new();
    for pass in 0..2 {
        let n = 18;
        let start = rng.next() * TAU;
        let overlap = 0.35 * (1.0 + rng.next());
        let mut pts = Vec::new();
        for i in 0..=n {
            let t = start + (TAU + overlap) * i as f32 / n as f32;
            let k = 1.0 + rng.signed() * 0.04 * roughness * if pass == 0 { 1.0 } else { 0.6 };
            pts.push(pos2(
                c.x + rx * k * t.cos() + rng.signed() * roughness,
                c.y + ry * k * t.sin() + rng.signed() * roughness,
            ));
        }
        passes.push(smooth(&pts, 3));
    }
    passes
}

/// Suavizado de Chaikin para que las curvas no parezcan poligonales.
fn smooth(pts: &[Pos2], iterations: usize) -> Vec<Pos2> {
    let mut cur = pts.to_vec();
    for _ in 0..iterations {
        if cur.len() < 3 {
            break;
        }
        let mut next = vec![cur[0]];
        for w in cur.windows(2) {
            next.push(w[0] + (w[1] - w[0]) * 0.25);
            next.push(w[0] + (w[1] - w[0]) * 0.75);
        }
        next.push(*cur.last().unwrap());
        cur = next;
    }
    cur
}

/// Líneas de rayado (a `angle` radianes, separadas `gap`) recortadas a un polígono convexo.
fn hachure(poly: &[Pos2], angle: f32, gap: f32) -> Vec<(Pos2, Pos2)> {
    let c = poly.iter().fold(Vec2::ZERO, |acc, p| acc + p.to_vec2()) / poly.len() as f32;
    let rot = |p: Pos2, a: f32| {
        let v = p.to_vec2() - c;
        let (s, co) = a.sin_cos();
        pos2(v.x * co - v.y * s + c.x, v.x * s + v.y * co + c.y)
    };
    let r: Vec<Pos2> = poly.iter().map(|p| rot(*p, -angle)).collect();
    let (min_y, max_y) = r.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
    let mut out = Vec::new();
    let mut y = min_y + gap / 2.0;
    while y < max_y {
        let mut xs: Vec<f32> = Vec::new();
        for i in 0..r.len() {
            let (p, q) = (r[i], r[(i + 1) % r.len()]);
            if (p.y <= y && q.y > y) || (q.y <= y && p.y > y) {
                xs.push(p.x + (y - p.y) / (q.y - p.y) * (q.x - p.x));
            }
        }
        xs.sort_by(f32::total_cmp);
        for pair in xs.chunks(2) {
            if let [x0, x1] = pair {
                out.push((rot(pos2(*x0, y), angle), rot(pos2(*x1, y), angle)));
            }
        }
        y += gap;
    }
    out
}

fn stroke_path(painter: &Painter, pts: Vec<Pos2>, stroke: Stroke, dash: Dash) {
    if pts.len() < 2 {
        return;
    }
    match dash {
        Dash::Solid => {
            painter.add(EShape::line(pts, stroke));
        }
        Dash::Dashed => {
            let w = stroke.width;
            painter.extend(EShape::dashed_line(&pts, stroke, 6.0 + w * 3.0, 5.0 + w * 2.5));
        }
        Dash::Dotted => {
            let w = stroke.width;
            painter.extend(EShape::dotted_line(&pts, stroke.color, 4.0 + w * 2.5, (w * 0.75).max(0.9)));
        }
    }
}

/// Pinta una figura; `origin` desplaza de coordenadas de página a pantalla.
pub fn paint_shape(painter: &Painter, s: &Shape, origin: Vec2) {
    let st = s.style;
    let a = pos2(s.a[0], s.a[1]) + origin;
    let b = pos2(s.b[0], s.b[1]) + origin;
    let stroke_col = rgba(st.stroke, st.opacity);
    let stroke = Stroke::new(st.width, stroke_col);
    let roughness = match st.rough {
        0 => 0.0,
        1 => 1.0,
        _ => 2.2,
    };
    let mut rng = Rng::new(s.seed);
    let poly = outline_polygon(s.kind, a, b);

    // Relleno.
    if let (Some(bg), Some(poly)) = (st.background, &poly) {
        let fill_col = rgba(bg, st.opacity);
        match st.fill {
            Fill::Solid => {
                painter.add(EShape::convex_polygon(poly.clone(), fill_col, Stroke::NONE));
            }
            Fill::Hachure | Fill::CrossHatch => {
                let gap = (st.width * 4.0).max(7.0);
                let line_w = (st.width * 0.6).max(1.0);
                let mut angles = vec![-41.0_f32.to_radians()];
                if st.fill == Fill::CrossHatch {
                    angles.push(49.0_f32.to_radians());
                }
                for ang in angles {
                    for (p, q) in hachure(poly, ang, gap) {
                        let pts = if roughness > 0.0 {
                            rough_line(&mut rng, p, q, roughness * 0.6, false)
                        } else {
                            vec![p, q]
                        };
                        painter.add(EShape::line(pts, Stroke::new(line_w, fill_col)));
                    }
                }
            }
        }
    }

    // Contorno.
    let mut paths: Vec<Vec<Pos2>> = Vec::new();
    if roughness == 0.0 {
        match &poly {
            Some(poly) => {
                let mut closed = poly.clone();
                closed.push(poly[0]);
                paths.push(closed);
            }
            None => paths.push(vec![a, b]),
        }
    } else {
        match s.kind {
            ShapeKind::Ellipse => {
                let (min, max) = (a.min(b), a.max(b));
                let c = min + (max - min) / 2.0;
                paths.extend(rough_ellipse(&mut rng, c, (max.x - min.x) / 2.0, (max.y - min.y) / 2.0, roughness));
            }
            _ => {
                let pts = poly.clone().unwrap_or_else(|| vec![a, b]);
                let n = if poly.is_some() { pts.len() } else { 1 };
                for i in 0..n {
                    let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
                    paths.extend(rough_segment(&mut rng, p, q, roughness));
                }
            }
        }
    }
    for path in paths {
        stroke_path(painter, path, stroke, st.dash);
    }

    // Punta de flecha.
    if s.kind == ShapeKind::Arrow && a.distance(b) > 1.0 {
        let dir = (b - a).normalized();
        let len = (a.distance(b) * 0.3).min(22.0) + st.width * 1.5;
        for side in [-1.0_f32, 1.0] {
            let ang = side * 25.0_f32.to_radians() + PI;
            let (sn, cs) = ang.sin_cos();
            let back = vec2(dir.x * cs - dir.y * sn, dir.x * sn + dir.y * cs);
            let tip = b + back * len;
            if roughness > 0.0 {
                for path in rough_segment(&mut rng, b, tip, roughness * 0.5) {
                    painter.add(EShape::line(path, stroke));
                }
            } else {
                painter.add(EShape::line(vec![b, tip], stroke));
            }
        }
    }
}

/// Distancia aproximada de `p` al trazo de la figura (para seleccionarla con el ratón).
pub fn distance_to_outline(s: &Shape, p: Pos2) -> f32 {
    let a = pos2(s.a[0], s.a[1]);
    let b = pos2(s.b[0], s.b[1]);
    match outline_polygon(s.kind, a, b) {
        Some(poly) => (0..poly.len())
            .map(|i| crate::canvas::dist_to_segment(p, poly[i], poly[(i + 1) % poly.len()]))
            .fold(f32::MAX, f32::min),
        None => crate::canvas::dist_to_segment(p, a, b),
    }
}

/// Si `p` está dentro de la figura cerrada.
pub fn contains(s: &Shape, p: Pos2) -> bool {
    let a = pos2(s.a[0], s.a[1]);
    let b = pos2(s.b[0], s.b[1]);
    let Some(poly) = outline_polygon(s.kind, a, b) else {
        return false;
    };
    // Regla par-impar.
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (pi, pj) = (poly[i], poly[j]);
        if (pi.y > p.y) != (pj.y > p.y) && p.x < (pj.x - pi.x) * (p.y - pi.y) / (pj.y - pi.y) + pi.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hachure_stays_inside_square() {
        let sq = vec![pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(100.0, 100.0), pos2(0.0, 100.0)];
        let lines = hachure(&sq, -41.0_f32.to_radians(), 10.0);
        assert!(lines.len() > 5);
        for (p, q) in lines {
            for pt in [p, q] {
                assert!(pt.x > -0.5 && pt.x < 100.5 && pt.y > -0.5 && pt.y < 100.5, "{pt:?}");
            }
        }
    }

    #[test]
    fn rough_is_deterministic() {
        let mut r1 = Rng::new(42);
        let mut r2 = Rng::new(42);
        let a = rough_line(&mut r1, pos2(0.0, 0.0), pos2(100.0, 0.0), 1.0, false);
        let b = rough_line(&mut r2, pos2(0.0, 0.0), pos2(100.0, 0.0), 1.0, false);
        assert_eq!(a, b);
    }
}
