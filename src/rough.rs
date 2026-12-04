//! Dibujo de figuras al estilo Excalidraw: trazo limpio o «a mano» (inspirado en rough.js),
//! relleno rayado, cruzado o sólido, líneas discontinuas/punteadas y flechas.

use crate::model::{Dash, Fill, Shape, ShapeKind};
use eframe::egui::{
    emath::TSTransform, pos2, vec2, Color32, Painter, Pos2, Rect, Shape as EShape, Stroke, Vec2,
};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::f32::consts::TAU;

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
        ShapeKind::Diamond => Some(vec![
            pos2(c.x, min.y),
            pos2(max.x, c.y),
            pos2(c.x, max.y),
            pos2(min.x, c.y),
        ]),
        ShapeKind::Ellipse => {
            let (rx, ry) = ((max.x - min.x) / 2.0, (max.y - min.y) / 2.0);
            Some(
                (0..64)
                    .map(|i| {
                        let t = i as f32 / 64.0 * TAU;
                        pos2(c.x + rx * t.cos(), c.y + ry * t.sin())
                    })
                    .collect(),
            )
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
    vec![
        rough_line(rng, a, b, roughness, false),
        rough_line(rng, a, b, roughness, true),
    ]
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

/// Busca una ruta ortogonal corta alrededor de los obstáculos y penaliza giros innecesarios.
pub fn route_orthogonal(a: Pos2, b: Pos2, obstacles: &[Rect], clearance: f32) -> Vec<Pos2> {
    let corridor = Rect::from_two_pos(a, b).expand(220.0);
    let relevant: Vec<Rect> = obstacles
        .iter()
        .copied()
        .filter(|r| r.expand(clearance).intersects(corridor))
        .map(|r| r.expand(clearance))
        .collect();
    let min_x = relevant
        .iter()
        .map(|r| r.left())
        .fold(a.x.min(b.x), f32::min)
        - 40.0;
    let max_x = relevant
        .iter()
        .map(|r| r.right())
        .fold(a.x.max(b.x), f32::max)
        + 40.0;
    let min_y = relevant
        .iter()
        .map(|r| r.top())
        .fold(a.y.min(b.y), f32::min)
        - 40.0;
    let max_y = relevant
        .iter()
        .map(|r| r.bottom())
        .fold(a.y.max(b.y), f32::max)
        + 40.0;
    let mut xs = vec![a.x, b.x, min_x, max_x];
    let mut ys = vec![a.y, b.y, min_y, max_y];
    for r in &relevant {
        xs.extend([r.left(), r.right()]);
        ys.extend([r.top(), r.bottom()]);
    }
    xs.sort_by(f32::total_cmp);
    ys.sort_by(f32::total_cmp);
    xs.dedup_by(|x, y| (*x - *y).abs() < 0.1);
    ys.dedup_by(|x, y| (*x - *y).abs() < 0.1);
    let (nx, ny) = (xs.len(), ys.len());
    let node = |ix: usize, iy: usize| ix * ny + iy;
    let points: Vec<Pos2> = xs
        .iter()
        .flat_map(|x| ys.iter().map(move |y| pos2(*x, *y)))
        .collect();
    let blocked: Vec<bool> = points
        .iter()
        .map(|p| {
            relevant.iter().any(|r| {
                p.x > r.left() + 0.01
                    && p.x < r.right() - 0.01
                    && p.y > r.top() + 0.01
                    && p.y < r.bottom() - 0.01
            })
        })
        .collect();
    let find = |coords: &[f32], v: f32| coords.iter().position(|x| (*x - v).abs() < 0.1).unwrap();
    let (start, goal) = (
        node(find(&xs, a.x), find(&ys, a.y)),
        node(find(&xs, b.x), find(&ys, b.y)),
    );
    let clear = |p: Pos2, q: Pos2| {
        !relevant.iter().any(|r| {
            if (p.y - q.y).abs() < 0.01 {
                p.y > r.top() + 0.01
                    && p.y < r.bottom() - 0.01
                    && p.x.max(q.x) > r.left() + 0.01
                    && p.x.min(q.x) < r.right() - 0.01
            } else {
                p.x > r.left() + 0.01
                    && p.x < r.right() - 0.01
                    && p.y.max(q.y) > r.top() + 0.01
                    && p.y.min(q.y) < r.bottom() - 0.01
            }
        })
    };
    let mut costs = vec![i64::MAX; points.len() * 3];
    let mut previous = vec![None; points.len() * 3];
    let initial = start * 3;
    costs[initial] = 0;
    let start_h = ((a.x - b.x).abs() + (a.y - b.y).abs()) as i64 * 100;
    let mut heap = BinaryHeap::from([Reverse((start_h, 0_i64, initial))]);
    let mut finish = None;
    while let Some(Reverse((_estimate, cost, state))) = heap.pop() {
        if cost != costs[state] {
            continue;
        }
        let (idx, last_dir) = (state / 3, state % 3);
        if idx == goal {
            finish = Some(state);
            break;
        }
        let (ix, iy) = (idx / ny, idx % ny);
        let mut neighbors = Vec::with_capacity(4);
        if ix > 0 {
            neighbors.push((node(ix - 1, iy), 1));
        }
        if ix + 1 < nx {
            neighbors.push((node(ix + 1, iy), 1));
        }
        if iy > 0 {
            neighbors.push((node(ix, iy - 1), 2));
        }
        if iy + 1 < ny {
            neighbors.push((node(ix, iy + 1), 2));
        }
        for (next, dir) in neighbors {
            if (blocked[next] && next != goal) || !clear(points[idx], points[next]) {
                continue;
            }
            let step = (points[idx].distance(points[next]) * 100.0).round() as i64;
            let turn = if last_dir != 0 && last_dir != dir {
                2400
            } else {
                0
            };
            let next_cost = cost + step + turn;
            let next_state = next * 3 + dir;
            if next_cost < costs[next_state] {
                costs[next_state] = next_cost;
                previous[next_state] = Some(state);
                let h = (points[next].x - b.x).abs() + (points[next].y - b.y).abs();
                heap.push(Reverse((
                    next_cost + (h * 100.0) as i64,
                    next_cost,
                    next_state,
                )));
            }
        }
    }
    let Some(mut state) = finish else {
        return vec![a, pos2(a.x, b.y), b];
    };
    let mut path = Vec::new();
    loop {
        path.push(points[state / 3]);
        if state == initial {
            break;
        }
        let Some(prev) = previous[state] else {
            break;
        };
        state = prev;
    }
    path.reverse();
    let mut compact: Vec<Pos2> = Vec::new();
    for p in path {
        if compact.len() >= 2 {
            let n = compact.len();
            let u = compact[n - 1] - compact[n - 2];
            let v = p - compact[n - 1];
            if (u.x * v.y - u.y * v.x).abs() < 0.01 {
                compact.pop();
            }
        }
        compact.push(p);
    }
    compact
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
    let (min_y, max_y) = r
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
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

fn stroke_path(out: &mut Vec<EShape>, pts: Vec<Pos2>, stroke: Stroke, dash: Dash) {
    if pts.len() < 2 {
        return;
    }
    match dash {
        Dash::Solid => {
            out.push(EShape::line(pts, stroke));
        }
        Dash::Dashed => {
            let w = stroke.width;
            out.extend(EShape::dashed_line(
                &pts,
                stroke,
                6.0 + w * 3.0,
                5.0 + w * 2.5,
            ));
        }
        Dash::Dotted => {
            let w = stroke.width;
            out.extend(EShape::dotted_line(
                &pts,
                stroke.color,
                4.0 + w * 2.5,
                (w * 0.75).max(0.9),
            ));
        }
    }
}

/// Punta de flecha: vértice, esquinas de la base, dirección del último tramo y largo.
pub struct ArrowHead {
    pub tip: Pos2,
    pub left: Pos2,
    pub right: Pos2,
    pub dir: Vec2,
    pub len: f32,
}

/// Punta proporcional al grosor del trazo, alineada con el último tramo de `pts` y sin pasar
/// de la mayor parte de ese tramo.
pub fn arrow_head(pts: &[Pos2], width: f32) -> ArrowHead {
    let (tip, prev) = (pts[pts.len() - 1], pts[pts.len() - 2]);
    let dir = (tip - prev).normalized();
    let len = (9.0 + width * 2.8).min(tip.distance(prev) * 0.7).max(3.0);
    let half = len * 0.55;
    let perp = vec2(-dir.y, dir.x);
    let base = tip - dir * len;
    ArrowHead { tip, left: base + perp * half, right: base - perp * half, dir, len }
}

/// Recorrido de una línea o flecha: su ruta (conectores) o el segmento de `a` a `b`.
pub fn path_points(s: &Shape) -> Vec<Pos2> {
    if s.route.len() >= 2 {
        s.route.iter().map(|p| pos2(p[0], p[1])).collect()
    } else {
        vec![pos2(s.a[0], s.a[1]), pos2(s.b[0], s.b[1])]
    }
}

/// Punto a mitad del recorrido (por longitud), donde va el texto de una flecha.
pub fn path_midpoint(s: &Shape) -> Pos2 {
    let pts = path_points(s);
    let total: f32 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = total / 2.0;
    for w in pts.windows(2) {
        let d = w[0].distance(w[1]);
        if left <= d && d > 0.0 {
            return w[0] + (w[1] - w[0]) * (left / d);
        }
        left -= d;
    }
    pts[pts.len() - 1]
}

/// Tramo `[t0, t1]` (de 0 a 1) del segmento `p→q` que queda dentro de `r` (Liang–Barsky).
fn clip_segment(p: Pos2, q: Pos2, r: Rect) -> Option<(f32, f32)> {
    let d = q - p;
    let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
    for (pk, qk) in [(-d.x, p.x - r.min.x), (d.x, r.max.x - p.x), (-d.y, p.y - r.min.y), (d.y, r.max.y - p.y)] {
        if pk.abs() < 1e-9 {
            if qk < 0.0 {
                return None;
            }
        } else {
            let t = qk / pk;
            if pk < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    (t0 < t1).then_some((t0, t1))
}

/// Parte una polilínea quitando lo que cae dentro de `hole`.
pub fn cut_path(pts: &[Pos2], hole: Rect) -> Vec<Vec<Pos2>> {
    let mut out = Vec::new();
    let mut cur: Vec<Pos2> = Vec::new();
    for w in pts.windows(2) {
        let (p, q) = (w[0], w[1]);
        match clip_segment(p, q, hole) {
            None => {
                if cur.is_empty() {
                    cur.push(p);
                }
                cur.push(q);
            }
            Some((t0, t1)) => {
                if t0 > 0.0 {
                    if cur.is_empty() {
                        cur.push(p);
                    }
                    cur.push(p + d_at(p, q, t0));
                }
                if cur.len() >= 2 {
                    out.push(std::mem::take(&mut cur));
                } else {
                    cur.clear();
                }
                if t1 < 1.0 {
                    cur = vec![p + d_at(p, q, t1), q];
                }
            }
        }
    }
    if cur.len() >= 2 {
        out.push(cur);
    }
    out
}

fn d_at(p: Pos2, q: Pos2, t: f32) -> Vec2 {
    (q - p) * t
}

/// Radio de las esquinas de los conectores en ángulo recto.
const CORNER_RADIUS: f32 = 12.0;

/// Redondea las esquinas de una polilínea con curvas suaves (bezier cuadrática en cada vértice).
/// El radio se reduce en tramos cortos para que las curvas no se monten.
pub fn rounded_path(pts: &[Pos2], radius: f32) -> Vec<Pos2> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    for i in 1..pts.len() - 1 {
        let (prev, p, next) = (pts[i - 1], pts[i], pts[i + 1]);
        let (u, v) = (prev - p, next - p);
        let r = radius.min(u.length() / 2.0).min(v.length() / 2.0);
        if r < 0.5 {
            out.push(p);
            continue;
        }
        let (s, e) = (p + u.normalized() * r, p + v.normalized() * r);
        const STEPS: usize = 8;
        for k in 0..=STEPS {
            let t = k as f32 / STEPS as f32;
            let mt = 1.0 - t;
            out.push(pos2(
                mt * mt * s.x + 2.0 * mt * t * p.x + t * t * e.x,
                mt * mt * s.y + 2.0 * mt * t * p.y + t * t * e.y,
            ));
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}

/// Pinta una figura; `ts` lleva de coordenadas de página a pantalla (desplazamiento y zoom).
/// `hole` (en coordenadas de página) es la zona del texto de una flecha o línea: el trazo se
/// interrumpe ahí para que la línea no pase por encima del texto.
pub fn paint_shape(painter: &Painter, s: &Shape, ts: TSTransform, hole: Option<Rect>) {
    let mut shapes = shape_outline(s, hole);
    for sh in &mut shapes {
        sh.transform(ts);
    }
    painter.extend(shapes);
}

/// Formas de una figura en coordenadas de página.
fn shape_outline(s: &Shape, hole: Option<Rect>) -> Vec<EShape> {
    let mut out = Vec::new();
    let st = s.style;
    let a = pos2(s.a[0], s.a[1]);
    let b = pos2(s.b[0], s.b[1]);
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
                out.push(EShape::convex_polygon(poly.clone(), fill_col, Stroke::NONE));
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
                        out.push(EShape::line(pts, Stroke::new(line_w, fill_col)));
                    }
                }
            }
        }
    }

    // Líneas y flechas: recorrido (ruta de conector o segmento) y, en flechas, la punta. La
    // línea se acorta para terminar bajo la punta y no asomar por delante.
    let line_pts = path_points(s);
    let head = (s.kind == ShapeKind::Arrow && a.distance(b) > 1.0).then(|| arrow_head(&line_pts, st.width));

    // Contorno.
    let mut paths: Vec<Vec<Pos2>> = Vec::new();
    if s.kind.is_linear() {
        let mut pts = line_pts.clone();
        if let (Some(h), Some(last)) = (&head, pts.last_mut()) {
            *last = h.tip - h.dir * h.len * 0.6;
        }
        if s.route.len() >= 2 {
            paths.push(rounded_path(&pts, CORNER_RADIUS));
        } else if roughness == 0.0 {
            paths.push(pts);
        } else {
            paths.extend(rough_segment(&mut rng, pts[0], pts[pts.len() - 1], roughness));
        }
    } else if roughness == 0.0 {
        if let Some(poly) = &poly {
            let mut closed = poly.clone();
            closed.push(poly[0]);
            paths.push(closed);
        }
    } else {
        match s.kind {
            ShapeKind::Ellipse => {
                let (min, max) = (a.min(b), a.max(b));
                let c = min + (max - min) / 2.0;
                paths.extend(rough_ellipse(
                    &mut rng,
                    c,
                    (max.x - min.x) / 2.0,
                    (max.y - min.y) / 2.0,
                    roughness,
                ));
            }
            _ => {
                if let Some(pts) = &poly {
                    for i in 0..pts.len() {
                        let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
                        paths.extend(rough_segment(&mut rng, p, q, roughness));
                    }
                }
            }
        }
    }
    if let (Some(hole), true) = (hole, s.kind.is_linear()) {
        paths = paths.iter().flat_map(|p| cut_path(p, hole)).collect();
    }
    for path in paths {
        stroke_path(&mut out, path, stroke, st.dash);
    }

    // Punta de flecha: triángulo relleno del color del trazo (con un temblor leve si es a mano).
    if let Some(h) = head {
        let jitter = |rng: &mut Rng, p: Pos2| {
            if roughness > 0.0 {
                let k = roughness * 0.8;
                p + vec2(rng.signed() * k, rng.signed() * k)
            } else {
                p
            }
        };
        let pts = vec![jitter(&mut rng, h.tip), jitter(&mut rng, h.left), jitter(&mut rng, h.right)];
        let edge = Stroke::new((st.width * 0.5).max(0.8), stroke_col);
        out.push(EShape::convex_polygon(pts, stroke_col, edge));
    }
    out
}

/// Distancia aproximada de `p` al trazo de la figura (para seleccionarla con el ratón).
pub fn distance_to_outline(s: &Shape, p: Pos2) -> f32 {
    let a = pos2(s.a[0], s.a[1]);
    let b = pos2(s.b[0], s.b[1]);
    match outline_polygon(s.kind, a, b) {
        Some(poly) => (0..poly.len())
            .map(|i| crate::canvas::dist_to_segment(p, poly[i], poly[(i + 1) % poly.len()]))
            .fold(f32::MAX, f32::min),
        None => {
            let pts = if s.route.len() >= 2 {
                s.route.iter().map(|p| pos2(p[0], p[1])).collect::<Vec<_>>()
            } else {
                vec![a, b]
            };
            pts.windows(2)
                .map(|w| crate::canvas::dist_to_segment(p, w[0], w[1]))
                .fold(f32::MAX, f32::min)
        }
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
        if (pi.y > p.y) != (pj.y > p.y) && p.x < (pj.x - pi.x) * (p.y - pi.y) / (pj.y - pi.y) + pi.x
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrow(rough: u8, route: Vec<[f32; 2]>) -> Shape {
        Shape {
            kind: ShapeKind::Arrow,
            a: [0.0, 0.0],
            b: [100.0, 0.0],
            style: crate::model::Style { rough, ..Default::default() },
            seed: 3,
            bind_a: None,
            bind_b: None,
            route,
            label: String::new(),
        }
    }

    #[test]
    fn arrow_head_points_along_last_segment() {
        let h = arrow_head(&[pos2(0.0, 0.0), pos2(0.0, 50.0), pos2(80.0, 50.0)], 2.0);
        assert_eq!(h.tip, pos2(80.0, 50.0));
        assert!((h.dir - vec2(1.0, 0.0)).length() < 1e-4);
        // Base perpendicular al tramo, detrás de la punta y simétrica.
        assert!(h.left.x < h.tip.x && (h.left.x - h.right.x).abs() < 1e-4);
        assert!((h.left.y - 50.0 + (h.right.y - 50.0)).abs() < 1e-4);
    }

    #[test]
    fn midpoint_follows_route_length() {
        let s = arrow(0, vec![[0.0, 0.0], [0.0, 100.0], [100.0, 100.0]]);
        assert_eq!(path_midpoint(&s), pos2(0.0, 100.0));
        assert_eq!(path_midpoint(&arrow(0, Vec::new())), pos2(50.0, 0.0));
    }

    #[test]
    fn line_is_cut_around_the_label() {
        let hole = Rect::from_center_size(pos2(50.0, 0.0), vec2(20.0, 10.0));
        let parts = cut_path(&[pos2(0.0, 0.0), pos2(100.0, 0.0)], hole);
        let expected = [[pos2(0.0, 0.0), pos2(40.0, 0.0)], [pos2(60.0, 0.0), pos2(100.0, 0.0)]];
        assert_eq!(parts.len(), 2);
        for (part, exp) in parts.iter().zip(expected) {
            assert!(part.len() == 2 && part.iter().zip(exp).all(|(a, b)| a.distance(b) < 1e-3), "{parts:?}");
        }
        // Un trazo que no toca el hueco queda igual.
        let far = cut_path(&[pos2(0.0, 30.0), pos2(100.0, 30.0)], hole);
        assert_eq!(far, vec![vec![pos2(0.0, 30.0), pos2(100.0, 30.0)]]);
    }

    #[test]
    fn loose_hand_drawn_arrow_draws_its_line() {
        // Antes, una flecha suelta con estilo «a mano» solo pintaba la punta.
        let shapes = shape_outline(&arrow(1, Vec::new()), None);
        assert!(shapes.len() >= 2, "{} formas", shapes.len());
    }

    #[test]
    fn rounded_path_keeps_ends_and_softens_corner() {
        let pts = [pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(100.0, 100.0)];
        let out = rounded_path(&pts, 12.0);
        assert_eq!((out[0], *out.last().unwrap()), (pts[0], pts[2]));
        assert!(!out.contains(&pts[1]), "la esquina no debe quedar en ángulo recto");
    }

    #[test]
    fn hachure_stays_inside_square() {
        let sq = vec![
            pos2(0.0, 0.0),
            pos2(100.0, 0.0),
            pos2(100.0, 100.0),
            pos2(0.0, 100.0),
        ];
        let lines = hachure(&sq, -41.0_f32.to_radians(), 10.0);
        assert!(lines.len() > 5);
        for (p, q) in lines {
            for pt in [p, q] {
                assert!(
                    pt.x > -0.5 && pt.x < 100.5 && pt.y > -0.5 && pt.y < 100.5,
                    "{pt:?}"
                );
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
