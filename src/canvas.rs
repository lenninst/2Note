//! Lienzo de la página al estilo Excalidraw: herramientas con atajos de teclado, figuras,
//! selección múltiple, mover/redimensionar, historial (deshacer/rehacer), copiar/pegar,
//! orden de capas, panel de propiedades y fondo de hoja.

use crate::model::{Background, Body, Dash, Element, Fill, Page, Shape, ShapeKind, Style, BLOCK_WIDTH, TEXT_PAD};
use crate::richtext::{self, Fmt, TEXT_SIZE};
use crate::theme::{self, font, icon_button, Icon, W, ACCENT, LABEL, SECONDARY, SEPARATOR, TERTIARY};
use crate::{rough, TwoNote};
use eframe::egui::{
    self, pos2, vec2, Color32, CursorIcon, Key, Margin, Modifiers, Pos2, Rect, Response, RichText, Sense, Vec2,
};
use std::collections::HashMap;
use std::sync::Arc;

// ---------- Herramientas ----------

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Tool {
    Select,
    Hand,
    Rect,
    Diamond,
    Ellipse,
    Arrow,
    Line,
    Pen,
    Highlighter,
    Text,
    Eraser,
}

impl Tool {
    fn shape_kind(self) -> Option<ShapeKind> {
        Some(match self {
            Tool::Rect => ShapeKind::Rectangle,
            Tool::Diamond => ShapeKind::Diamond,
            Tool::Ellipse => ShapeKind::Ellipse,
            Tool::Arrow => ShapeKind::Arrow,
            Tool::Line => ShapeKind::Line,
            _ => return None,
        })
    }

    fn uses_style(self) -> bool {
        self.shape_kind().is_some() || matches!(self, Tool::Pen | Tool::Highlighter)
    }
}

/// (herramienta, icono, atajos, descripción) en el orden de la paleta.
const TOOLS: [(Tool, Icon, &str, &str); 11] = [
    (Tool::Select, Icon::Cursor, "1", "Selección — V o 1"),
    (Tool::Hand, Icon::Hand, "H", "Mano: mover la hoja — H (o Espacio + arrastrar)"),
    (Tool::Rect, Icon::Rect, "2", "Rectángulo — R o 2"),
    (Tool::Diamond, Icon::Diamond, "3", "Rombo — D o 3"),
    (Tool::Ellipse, Icon::Ellipse, "4", "Elipse — O o 4"),
    (Tool::Arrow, Icon::Arrow, "5", "Flecha — A o 5"),
    (Tool::Line, Icon::Line, "6", "Línea — L o 6"),
    (Tool::Pen, Icon::Pen, "7", "Lápiz — P o 7"),
    (Tool::Highlighter, Icon::Highlighter, "M", "Resaltador — M"),
    (Tool::Text, Icon::TextTool, "8", "Texto — T u 8 (o doble clic en la hoja)"),
    (Tool::Eraser, Icon::Eraser, "0", "Borrador — E o 0"),
];

const TOOL_KEYS: [(Key, Tool); 19] = [
    (Key::V, Tool::Select),
    (Key::Num1, Tool::Select),
    (Key::H, Tool::Hand),
    (Key::R, Tool::Rect),
    (Key::Num2, Tool::Rect),
    (Key::D, Tool::Diamond),
    (Key::Num3, Tool::Diamond),
    (Key::O, Tool::Ellipse),
    (Key::Num4, Tool::Ellipse),
    (Key::A, Tool::Arrow),
    (Key::Num5, Tool::Arrow),
    (Key::L, Tool::Line),
    (Key::Num6, Tool::Line),
    (Key::P, Tool::Pen),
    (Key::Num7, Tool::Pen),
    (Key::M, Tool::Highlighter),
    (Key::T, Tool::Text),
    (Key::Num8, Tool::Text),
    (Key::E, Tool::Eraser),
];

/// Colores de Excalidraw.
const STROKE_COLORS: [[u8; 4]; 5] = [
    [30, 30, 30, 255],
    [224, 49, 49, 255],
    [47, 158, 68, 255],
    [25, 113, 194, 255],
    [240, 140, 0, 255],
];
const BG_COLORS: [[u8; 4]; 4] = [
    [255, 201, 201, 255],
    [178, 242, 187, 255],
    [165, 216, 255, 255],
    [255, 236, 153, 255],
];
const WIDTHS: [f32; 3] = [1.5, 3.0, 5.5];
const HIGHLIGHT_ALPHA: u8 = 90;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Handle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
    Start,
    End,
}

impl Handle {
    fn cursor(self) -> CursorIcon {
        match self {
            Handle::Nw | Handle::Se => CursorIcon::ResizeNwSe,
            Handle::Ne | Handle::Sw => CursorIcon::ResizeNeSw,
            Handle::N | Handle::S => CursorIcon::ResizeVertical,
            Handle::E | Handle::W => CursorIcon::ResizeHorizontal,
            Handle::Start | Handle::End => CursorIcon::Crosshair,
        }
    }

    fn is_corner(self) -> bool {
        matches!(self, Handle::Nw | Handle::Ne | Handle::Se | Handle::Sw)
    }
}

pub enum Drag {
    None,
    Create { id: u64, start: Pos2 },
    Ink,
    Move { last: Pos2, moved: bool },
    Resize { handle: Handle, start_box: Rect, orig: Element },
    Marquee { start: Pos2, base: Vec<u64> },
    Erase,
    Pan,
}

/// Vista de un texto pintado (para colocar el cursor al hacer clic y marcar casillas).
struct TextView {
    galley: Arc<egui::Galley>,
    /// Esquina del texto en coordenadas de página.
    text_pos: Pos2,
    map: Vec<usize>,
}

/// Estado del lienzo que no se guarda en disco.
pub struct CanvasState {
    pub tool: Tool,
    /// Mantener la herramienta tras dibujar (Q), como en Excalidraw.
    pub locked: bool,
    pub style: Style,
    pub selection: Vec<u64>,
    pub drag: Drag,
    /// Trazo a mano en curso (coordenadas de página).
    pub current: Vec<Pos2>,
    pub undo: Vec<Page>,
    pub redo: Vec<Page>,
    clip: Vec<Element>,
    clip_marker: String,
    /// Alto de cada texto en el último fotograma.
    text_h: HashMap<u64, f32>,
    views: HashMap<u64, TextView>,
    /// Casillas visibles: (rect en página, id del texto, índice crudo, marcada).
    boxes: Vec<(Rect, u64, usize, bool)>,
    /// Esquina del lienzo en pantalla.
    pub origin: Pos2,
    pub scroll: Vec2,
    pub pan: Vec2,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            tool: Tool::Select,
            locked: false,
            style: Style::default(),
            selection: Vec::new(),
            drag: Drag::None,
            current: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            clip: Vec::new(),
            clip_marker: String::new(),
            text_h: HashMap::new(),
            views: HashMap::new(),
            boxes: Vec::new(),
            origin: Pos2::ZERO,
            scroll: Vec2::ZERO,
            pan: Vec2::ZERO,
        }
    }
}

impl CanvasState {
    pub fn idle(&self) -> bool {
        matches!(self.drag, Drag::None)
    }

    pub fn reset_for_page(&mut self) {
        self.selection.clear();
        self.drag = Drag::None;
        self.current.clear();
        self.undo.clear();
        self.redo.clear();
        self.boxes.clear();
        self.views.clear();
    }

    fn th(&self, id: u64) -> f32 {
        self.text_h.get(&id).copied().unwrap_or(26.0)
    }
}

pub fn te_id(id: u64) -> egui::Id {
    egui::Id::unique(("block", id))
}

fn to_color(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn random_seed(id: u64) -> u32 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(7);
    (t ^ (id as u32).wrapping_mul(2_654_435_761)).max(1)
}

// ---------- Geometría ----------

pub fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    let t = if len_sq > 0.0 { ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t).distance(p)
}

fn ink_hit(points: &[[f32; 2]], width: f32, p: Pos2, tol: f32) -> bool {
    let r = tol + width / 2.0;
    let pts: Vec<Pos2> = points.iter().map(|q| pos2(q[0], q[1])).collect();
    match pts.len() {
        0 => false,
        1 => pts[0].distance(p) <= r,
        _ => pts.windows(2).any(|w| dist_to_segment(p, w[0], w[1]) <= r),
    }
}

fn element_hit(e: &Element, h: f32, p: Pos2, tol: f32) -> bool {
    match &e.body {
        Body::Text { .. } | Body::Image { .. } => e.bbox(h).expand(2.0).contains(p),
        Body::Ink { points, width, .. } => ink_hit(points, *width, p, tol),
        Body::Shape(s) => {
            let near = rough::distance_to_outline(s, p) <= tol + s.style.width;
            near || (s.style.background.is_some() && !s.kind.is_linear() && rough::contains(s, p))
        }
    }
}

fn handles(e: &Element, h: f32) -> Vec<(Handle, Pos2)> {
    match &e.body {
        Body::Shape(s) if s.kind.is_linear() => {
            vec![(Handle::Start, pos2(s.a[0], s.a[1])), (Handle::End, pos2(s.b[0], s.b[1]))]
        }
        _ => {
            let r = e.bbox(h).expand(5.0);
            let c = r.center();
            let all = [
                (Handle::Nw, r.left_top()),
                (Handle::N, pos2(c.x, r.top())),
                (Handle::Ne, r.right_top()),
                (Handle::E, pos2(r.right(), c.y)),
                (Handle::Se, r.right_bottom()),
                (Handle::S, pos2(c.x, r.bottom())),
                (Handle::Sw, r.left_bottom()),
                (Handle::W, pos2(r.left(), c.y)),
            ];
            all.into_iter()
                .filter(|(hd, _)| match &e.body {
                    Body::Text { .. } => matches!(hd, Handle::E | Handle::W),
                    Body::Image { .. } => hd.is_corner(),
                    _ => true,
                })
                .collect()
        }
    }
}

/// Restringe el punto final con Shift: cuadrado/círculo, o ángulos de 15°.
fn constrain(kind: ShapeKind, start: Pos2, p: Pos2) -> Pos2 {
    let d = p - start;
    if kind.is_linear() {
        let ang = d.y.atan2(d.x);
        let step = 15.0_f32.to_radians();
        let snapped = (ang / step).round() * step;
        start + vec2(snapped.cos(), snapped.sin()) * d.length()
    } else {
        let m = d.x.abs().max(d.y.abs());
        start + vec2(m * d.x.signum(), m * d.y.signum())
    }
}

fn resize_box(start: Rect, handle: Handle, p: Pos2, keep_aspect: bool) -> Rect {
    let mut r = start;
    match handle {
        Handle::Nw => r.min = p,
        Handle::N => r.min.y = p.y,
        Handle::Ne => {
            r.max.x = p.x;
            r.min.y = p.y;
        }
        Handle::E => r.max.x = p.x,
        Handle::Se => r.max = p,
        Handle::S => r.max.y = p.y,
        Handle::Sw => {
            r.min.x = p.x;
            r.max.y = p.y;
        }
        Handle::W => r.min.x = p.x,
        Handle::Start | Handle::End => {}
    }
    if keep_aspect && handle.is_corner() && start.width() > 0.0 && start.height() > 0.0 {
        let anchor = match handle {
            Handle::Nw => start.right_bottom(),
            Handle::Ne => start.left_bottom(),
            Handle::Se => start.left_top(),
            _ => start.right_top(),
        };
        let d = p - anchor;
        let s = (d.x.abs() / start.width()).max(d.y.abs() / start.height()).max(0.02);
        let corner = anchor + vec2(start.width() * s * d.x.signum(), start.height() * s * d.y.signum());
        return Rect::from_two_pos(anchor, corner);
    }
    Rect::from_two_pos(r.min, r.max)
}

// ---------- Fondo de hoja ----------

fn paint_background(painter: &egui::Painter, bg: Background, rect: Rect, clip: Rect) {
    let vis = rect.intersect(clip);
    if !vis.is_positive() {
        return;
    }
    let first = |step: f32, from: f32, start: f32| start + ((from - start) / step).floor().max(0.0) * step;
    match bg {
        Background::None => {}
        Background::Lines => {
            let step = 30.0;
            let col = Color32::from_rgb(222, 230, 240);
            let mut y = first(step, vis.top(), rect.top() + 14.0);
            while y <= vis.bottom() {
                painter.hline(vis.x_range(), y, egui::Stroke::new(1.0, col));
                y += step;
            }
        }
        Background::Dots => {
            let step = 22.0;
            let col = Color32::from_rgb(198, 200, 208);
            let mut y = first(step, vis.top(), rect.top() + 11.0);
            while y <= vis.bottom() {
                let mut x = first(step, vis.left(), rect.left() + 11.0);
                while x <= vis.right() {
                    painter.circle_filled(pos2(x, y), 1.1, col);
                    x += step;
                }
                y += step;
            }
        }
        Background::Grid => {
            let step = 22.0;
            let col = Color32::from_rgb(236, 239, 244);
            let mut y = first(step, vis.top(), rect.top());
            while y <= vis.bottom() {
                painter.hline(vis.x_range(), y, egui::Stroke::new(1.0, col));
                y += step;
            }
            let mut x = first(step, vis.left(), rect.left());
            while x <= vis.right() {
                painter.vline(x, vis.y_range(), egui::Stroke::new(1.0, col));
                x += step;
            }
        }
    }
}

// ---------- Texto en modo lectura ----------

/// Pinta un texto sin marcas (con casillas redondas) y devuelve su vista y sus casillas.
fn paint_text(
    ui: &egui::Ui,
    painter: &egui::Painter,
    text: &str,
    width: f32,
    top_left: Pos2,
) -> (Arc<egui::Galley>, Vec<usize>, Vec<(Rect, usize, bool)>) {
    let composed = richtext::compose(text, true);
    let mut job = composed.job;
    job.wrap.max_width = width - 2.0 * TEXT_PAD.x;
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let text_pos = top_left + TEXT_PAD;
    painter.galley(text_pos, galley.clone(), richtext::INK);

    let mut boxes = Vec::new();
    for (pc, raw, done) in composed.boxes {
        let r = galley
            .pos_from_cursor(egui::text::CCursor::new(pc))
            .translate(text_pos.to_vec2());
        let center = pos2(r.left() + 8.0, r.center().y);
        if done {
            painter.circle_filled(center, 8.0, ACCENT);
            let pts = vec![center + vec2(-3.5, 0.2), center + vec2(-1.0, 2.8), center + vec2(3.8, -2.6)];
            painter.add(egui::Shape::line(pts, egui::Stroke::new(1.8, Color32::WHITE)));
        } else {
            painter.circle_stroke(center, 7.5, egui::Stroke::new(1.3, TERTIARY));
        }
        boxes.push((Rect::from_center_size(center, vec2(18.0, 18.0)), raw, done));
    }
    (galley, composed.map, boxes)
}

fn paint_ink(painter: &egui::Painter, points: &[[f32; 2]], color: [u8; 4], width: f32, origin: Vec2) {
    let pts: Vec<Pos2> = points.iter().map(|p| pos2(p[0], p[1]) + origin).collect();
    paint_polyline(painter, pts, to_color(color), width);
}

fn paint_polyline(painter: &egui::Painter, pts: Vec<Pos2>, color: Color32, width: f32) {
    match pts.len() {
        0 => {}
        1 => {
            painter.circle_filled(pts[0], width / 2.0, color);
        }
        _ => {
            painter.add(egui::Shape::line(pts, egui::Stroke::new(width, color)));
        }
    }
}

/// Atajos de formato de texto al estilo OneNote. Consume la tecla si coincide.
fn shortcut_fmt(ctx: &egui::Context) -> Option<Fmt> {
    use egui::{KeyboardShortcut as Ks, Modifiers as M};
    let cmd = M::COMMAND;
    let table = [
        (Ks::new(cmd | M::ALT, Key::Num1), Fmt::Heading(1)),
        (Ks::new(cmd | M::ALT, Key::Num2), Fmt::Heading(2)),
        (Ks::new(cmd | M::ALT, Key::Num3), Fmt::Heading(3)),
        (Ks::new(cmd | M::SHIFT, Key::N), Fmt::Paragraph),
        (Ks::new(cmd | M::SHIFT, Key::H), Fmt::Mark),
        (Ks::new(cmd | M::SHIFT, Key::X), Fmt::Strike),
        (Ks::new(cmd | M::SHIFT, Key::C), Fmt::Code),
        (Ks::new(cmd, Key::B), Fmt::Bold),
        (Ks::new(cmd, Key::I), Fmt::Italic),
        (Ks::new(cmd, Key::U), Fmt::Underline),
        (Ks::new(cmd, Key::Period), Fmt::Bullet),
        (Ks::new(cmd, Key::Slash), Fmt::Numbered),
        (Ks::new(cmd, Key::Num1), Fmt::TaskCycle),
        (Ks::new(M::SHIFT, Key::Tab), Fmt::Outdent),
        (Ks::new(M::NONE, Key::Tab), Fmt::Indent),
    ];
    ctx.input_mut(|i| table.iter().find(|(k, _)| i.consume_shortcut(k)).map(|(_, f)| *f))
}

enum StyleChange {
    Stroke([u8; 4]),
    Background(Option<[u8; 4]>),
    Fill(Fill),
    Width(f32),
    Dash(Dash),
    Rough(u8),
    Opacity(u8),
}

// ---------- Lógica del lienzo ----------

impl TwoNote {
    pub fn page(&self) -> &Page {
        &self.books[self.nb].sections[self.sec].pages[self.pg]
    }

    /// Guarda el estado actual de la página para poder deshacer.
    pub fn checkpoint(&mut self) {
        let snap = self.page().clone();
        self.cv.undo.push(snap);
        if self.cv.undo.len() > 120 {
            self.cv.undo.remove(0);
        }
        self.cv.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.cv.undo.pop() {
            let cur = std::mem::replace(self.page_mut(), prev);
            self.cv.redo.push(cur);
            self.after_history();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.cv.redo.pop() {
            let cur = std::mem::replace(self.page_mut(), next);
            self.cv.undo.push(cur);
            self.after_history();
        }
    }

    fn after_history(&mut self) {
        let ids: Vec<u64> = self.page().elements.iter().map(|e| e.id).collect();
        self.cv.selection.retain(|id| ids.contains(id));
        self.focus_block = None;
        self.active_block = None;
        self.dirty = true;
    }

    fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn set_tool(&mut self, tool: Tool) {
        if tool != self.cv.tool {
            self.cv.tool = tool;
            self.cv.drag = Drag::None;
            self.cv.current.clear();
            if tool != Tool::Select {
                self.cv.selection.clear();
            }
        }
    }

    fn hit(&self, p: Pos2) -> Option<u64> {
        self.page()
            .elements
            .iter()
            .rev()
            .find(|e| element_hit(e, self.cv.th(e.id), p, 6.0))
            .map(|e| e.id)
    }

    fn selection_box(&self) -> Option<Rect> {
        self.page()
            .elements
            .iter()
            .filter(|e| self.cv.selection.contains(&e.id))
            .map(|e| e.bbox(self.cv.th(e.id)))
            .reduce(|a, b| a.union(b))
    }

    fn handle_at(&self, p: Pos2) -> Option<(Handle, Element)> {
        let [id] = self.cv.selection[..] else {
            return None;
        };
        let e = self.page().elements.iter().find(|e| e.id == id)?;
        handles(e, self.cv.th(id))
            .into_iter()
            .find(|(_, hp)| hp.distance(p) <= 7.0)
            .map(|(h, _)| (h, e.clone()))
    }

    /// Empieza a editar un texto, con el cursor en `raw` (índice de carácter crudo).
    fn begin_edit(&mut self, ctx: &egui::Context, id: u64, raw: usize) {
        self.checkpoint();
        let mut state = egui::text_edit::TextEditState::default();
        state.cursor.set_char_range(Some(egui::text_selection::CCursorRange::one(egui::text::CCursor::new(raw))));
        state.store(ctx, te_id(id));
        self.focus_block = Some(id);
        self.active_block = Some(id);
        self.cv.selection.clear();
    }

    fn edit_at(&mut self, ctx: &egui::Context, id: u64, p: Pos2) {
        let raw = self
            .cv
            .views
            .get(&id)
            .map(|v| {
                let c = v.galley.cursor_from_pos(p - v.text_pos).index.0;
                v.map[c.min(v.map.len() - 1)]
            })
            .unwrap_or(0);
        self.begin_edit(ctx, id, raw);
    }

    fn create_text(&mut self, ctx: &egui::Context, p: Pos2) {
        self.checkpoint();
        let id = self.new_id();
        self.page_mut().elements.push(Element {
            id,
            body: Body::Text {
                pos: [(p.x - TEXT_PAD.x).max(0.0), (p.y - TEXT_SIZE * 0.6).max(0.0)],
                width: BLOCK_WIDTH,
                text: String::new(),
            },
        });
        self.cv.undo.pop(); // `begin_edit` vuelve a guardar; el punto de deshacer es antes de crear.
        self.begin_edit(ctx, id, 0);
        self.dirty = true;
    }

    fn erase_at(&mut self, p: Pos2) {
        let r = 8.0_f32.max(self.cv.style.width * 2.0);
        let before = self.page().elements.len();
        self.page_mut().elements.retain(|e| match &e.body {
            Body::Ink { points, width, .. } => !ink_hit(points, *width, p, r),
            Body::Shape(s) => rough::distance_to_outline(s, p) > r + s.style.width,
            _ => true,
        });
        if self.page().elements.len() != before {
            self.dirty = true;
        }
    }

    pub fn delete_selection(&mut self) {
        if self.cv.selection.is_empty() {
            return;
        }
        self.checkpoint();
        let sel = std::mem::take(&mut self.cv.selection);
        self.page_mut().elements.retain(|e| !sel.contains(&e.id));
        self.dirty = true;
    }

    fn duplicate_selection(&mut self) {
        if self.cv.selection.is_empty() {
            return;
        }
        self.checkpoint();
        let copies: Vec<Element> = self
            .page()
            .elements
            .iter()
            .filter(|e| self.cv.selection.contains(&e.id))
            .cloned()
            .collect();
        self.cv.selection = self.insert_copies(copies, vec2(16.0, 16.0));
        self.dirty = true;
    }

    fn insert_copies(&mut self, copies: Vec<Element>, offset: Vec2) -> Vec<u64> {
        let mut ids = Vec::new();
        for mut e in copies {
            e.id = self.new_id();
            e.translate(offset);
            if let Body::Shape(s) = &mut e.body {
                s.seed = random_seed(e.id);
            }
            ids.push(e.id);
            self.page_mut().elements.push(e);
        }
        ids
    }

    fn reorder(&mut self, to_front: bool) {
        if self.cv.selection.is_empty() {
            return;
        }
        self.checkpoint();
        let sel = self.cv.selection.clone();
        let els = std::mem::take(&mut self.page_mut().elements);
        let (picked, rest): (Vec<Element>, Vec<Element>) = els.into_iter().partition(|e| sel.contains(&e.id));
        self.page_mut().elements = if to_front { [rest, picked].concat() } else { [picked, rest].concat() };
        self.dirty = true;
    }

    fn apply_style(&mut self, change: StyleChange) {
        let st = &mut self.cv.style;
        match change {
            StyleChange::Stroke(c) => st.stroke = c,
            StyleChange::Background(c) => st.background = c,
            StyleChange::Fill(f) => st.fill = f,
            StyleChange::Width(w) => st.width = w,
            StyleChange::Dash(d) => st.dash = d,
            StyleChange::Rough(r) => st.rough = r,
            StyleChange::Opacity(o) => st.opacity = o,
        }
        if self.cv.selection.is_empty() {
            return;
        }
        let sel = self.cv.selection.clone();
        let page = &mut self.books[self.nb].sections[self.sec].pages[self.pg];
        for e in page.elements.iter_mut().filter(|e| sel.contains(&e.id)) {
            match &mut e.body {
                Body::Shape(s) => match change {
                    StyleChange::Stroke(c) => s.style.stroke = c,
                    StyleChange::Background(c) => s.style.background = c,
                    StyleChange::Fill(f) => s.style.fill = f,
                    StyleChange::Width(w) => s.style.width = w,
                    StyleChange::Dash(d) => s.style.dash = d,
                    StyleChange::Rough(r) => s.style.rough = r,
                    StyleChange::Opacity(o) => s.style.opacity = o,
                },
                Body::Ink { color, width, .. } => match change {
                    // Se conserva la transparencia del resaltador.
                    StyleChange::Stroke(c) => *color = [c[0], c[1], c[2], color[3]],
                    StyleChange::Width(w) => *width = if color[3] < 255 { (w * 4.0).max(14.0) } else { w },
                    _ => {}
                },
                _ => {}
            }
        }
        self.dirty = true;
    }

    // ---------- Pintado e interacción ----------

    pub fn canvas(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();

        // Tamaño del lienzo: al menos la vista, y siempre con margen tras el contenido.
        let mut extent = Vec2::ZERO;
        for e in &self.page().elements {
            extent = extent.max(e.bbox(self.cv.th(e.id)).max.to_vec2());
        }
        let avail = ui.available_width();
        let avail = if avail.is_finite() { avail } else { 800.0 };
        let size = vec2(avail.max(extent.x + 240.0), ui.clip_rect().height().max(extent.y + 500.0));
        let (rect, bg) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let origin = rect.min.to_vec2();
        self.cv.origin = rect.min;

        self.pointer_input(&ctx, &bg, origin);
        self.apply_pending_format(&ctx);

        let painter = ui.painter_at(rect);
        paint_background(&painter, self.page().background, rect, ui.clip_rect());

        // Elementos en orden de capas.
        let editing = self.editing_id(&ctx);
        self.cv.boxes.clear();
        {
            let TwoNote { books, nb, sec, pg, textures, img_dir, cv, .. } = self;
            let page = &books[*nb].sections[*sec].pages[*pg];
            for e in &page.elements {
                match &e.body {
                    Body::Text { pos, width, text } => {
                        if Some(e.id) == editing {
                            continue;
                        }
                        let tl = pos2(pos[0], pos[1]) + origin;
                        let (galley, map, boxes) = paint_text(ui, &painter, text, *width, tl);
                        cv.text_h.insert(e.id, galley.size().y + 2.0 * TEXT_PAD.y);
                        for (r, raw, done) in boxes {
                            cv.boxes.push((r.translate(-origin), e.id, raw, done));
                        }
                        cv.views.insert(e.id, TextView { galley, text_pos: pos2(pos[0], pos[1]) + TEXT_PAD, map });
                    }
                    Body::Image { file, pos, size } => {
                        let r = Rect::from_min_size(pos2(pos[0], pos[1]) + origin, vec2(size[0], size[1]));
                        match textures.get(&ctx, img_dir, file) {
                            Some(tex) => egui::Image::new((tex.id(), r.size())).corner_radius(6).paint_at(ui, r),
                            None => {
                                painter.rect_filled(r, 6.0, theme::FIELD);
                                painter.text(r.center(), egui::Align2::CENTER_CENTER, "Imagen no encontrada", font(13.0, W::Regular), SECONDARY);
                            }
                        }
                    }
                    Body::Ink { points, color, width } => paint_ink(&painter, points, *color, *width, origin),
                    Body::Shape(s) => rough::paint_shape(&painter, s, origin),
                }
            }
        }

        self.text_editor(ui, &ctx, origin, size);
        self.paint_overlays_canvas(&painter, &ctx, &bg, origin);
    }

    fn editing_id(&self, ctx: &egui::Context) -> Option<u64> {
        self.page()
            .elements
            .iter()
            .filter(|e| e.is_text())
            .map(|e| e.id)
            .find(|id| self.focus_block == Some(*id) || ctx.memory(|m| m.has_focus(te_id(*id))))
    }

    fn pointer_input(&mut self, ctx: &egui::Context, bg: &Response, origin: Vec2) {
        let typing = ctx.memory(|m| m.focused().is_some());
        let (pressed, down, released, pos, shift, delta, middle, space) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.modifiers.shift,
                i.pointer.delta(),
                i.pointer.middle_down(),
                i.key_down(Key::Space),
            )
        });
        let Some(screen) = pos else {
            return;
        };
        let l = screen - origin;

        // Desplazar la hoja: herramienta mano, Espacio + arrastrar o botón central.
        let pan_gesture = middle || (down && (self.cv.tool == Tool::Hand || (space && !typing)));
        if matches!(self.cv.drag, Drag::Pan) || (pan_gesture && bg.hovered() && self.cv.idle()) {
            if pan_gesture {
                self.cv.drag = Drag::Pan;
                self.cv.pan += delta;
                ctx.set_cursor_icon(CursorIcon::Grabbing);
                return;
            }
            self.cv.drag = Drag::None;
        }

        if pressed && bg.hovered() {
            self.active_block = None;
            self.on_press(ctx, l, shift);
        } else if bg.double_clicked() && self.cv.tool == Tool::Select {
            match self.hit(l) {
                Some(id) if self.page().elements.iter().any(|e| e.id == id && e.is_text()) => self.edit_at(ctx, id, l),
                None => self.create_text(ctx, l),
                _ => {}
            }
        }
        if down && !pressed {
            self.on_drag(l, shift);
        }
        if released {
            self.on_release();
        }
    }

    fn on_press(&mut self, ctx: &egui::Context, l: Pos2, shift: bool) {
        // Casillas de tareas: se marcan con un clic en selección o texto.
        if matches!(self.cv.tool, Tool::Select | Tool::Text) {
            if let Some(&(_, id, raw, done)) = self.cv.boxes.iter().find(|(r, ..)| r.contains(l)) {
                self.checkpoint();
                if let Some(Element { body: Body::Text { text, .. }, .. }) = self.page_mut().get_mut(id) {
                    richtext::toggle_box(text, raw, done);
                }
                self.dirty = true;
                return;
            }
        }

        match self.cv.tool {
            Tool::Select => {
                if let Some((handle, orig)) = self.handle_at(l) {
                    self.checkpoint();
                    let start_box = orig.bbox(self.cv.th(orig.id));
                    self.cv.drag = Drag::Resize { handle, start_box, orig };
                    return;
                }
                match self.hit(l) {
                    Some(id) if shift => {
                        if let Some(i) = self.cv.selection.iter().position(|s| *s == id) {
                            self.cv.selection.remove(i);
                        } else {
                            self.cv.selection.push(id);
                        }
                    }
                    Some(id) => {
                        if !self.cv.selection.contains(&id) {
                            self.cv.selection = vec![id];
                        }
                        self.cv.drag = Drag::Move { last: l, moved: false };
                    }
                    None => {
                        let inside_group = self.cv.selection.len() > 1
                            && self.selection_box().is_some_and(|r| r.contains(l));
                        if inside_group && !shift {
                            self.cv.drag = Drag::Move { last: l, moved: false };
                        } else {
                            if !shift {
                                self.cv.selection.clear();
                            }
                            self.cv.drag = Drag::Marquee { start: l, base: self.cv.selection.clone() };
                        }
                    }
                }
            }
            Tool::Text => {
                match self.hit(l) {
                    Some(id) if self.page().elements.iter().any(|e| e.id == id && e.is_text()) => self.edit_at(ctx, id, l),
                    _ => self.create_text(ctx, l),
                }
                if !self.cv.locked {
                    self.cv.tool = Tool::Select;
                }
            }
            Tool::Pen | Tool::Highlighter => {
                self.cv.current = vec![l];
                self.cv.drag = Drag::Ink;
            }
            Tool::Eraser => {
                self.checkpoint();
                self.erase_at(l);
                self.cv.drag = Drag::Erase;
            }
            Tool::Hand => {}
            tool => {
                let Some(kind) = tool.shape_kind() else { return };
                self.checkpoint();
                let id = self.new_id();
                let shape = Shape { kind, a: [l.x, l.y], b: [l.x, l.y], style: self.cv.style, seed: random_seed(id) };
                self.page_mut().elements.push(Element { id, body: Body::Shape(shape) });
                self.cv.selection = vec![id];
                self.cv.drag = Drag::Create { id, start: l };
            }
        }
    }

    fn on_drag(&mut self, l: Pos2, shift: bool) {
        match std::mem::replace(&mut self.cv.drag, Drag::None) {
            Drag::Create { id, start } => {
                if let Some(Element { body: Body::Shape(s), .. }) = self.page_mut().get_mut(id) {
                    let b = if shift { constrain(s.kind, start, l) } else { l };
                    s.b = [b.x, b.y];
                }
                self.cv.drag = Drag::Create { id, start };
            }
            Drag::Ink => {
                if self.cv.current.last().is_none_or(|q| q.distance(l) > 0.6) {
                    self.cv.current.push(l);
                }
                self.cv.drag = Drag::Ink;
            }
            Drag::Move { last, mut moved } => {
                let d = l - last;
                if d != Vec2::ZERO {
                    if !moved {
                        self.checkpoint();
                        moved = true;
                    }
                    let sel = self.cv.selection.clone();
                    for e in self.page_mut().elements.iter_mut().filter(|e| sel.contains(&e.id)) {
                        e.translate(d);
                    }
                    self.dirty = true;
                }
                self.cv.drag = Drag::Move { last: l, moved };
            }
            Drag::Resize { handle, start_box, orig } => {
                let mut e = orig.clone();
                match (&mut e.body, handle) {
                    (Body::Shape(s), Handle::Start | Handle::End) => {
                        let other = if handle == Handle::Start { s.b } else { s.a };
                        let other = pos2(other[0], other[1]);
                        let p = if shift { constrain(s.kind, other, l) } else { l };
                        if handle == Handle::Start {
                            s.a = [p.x, p.y];
                        } else {
                            s.b = [p.x, p.y];
                        }
                    }
                    _ => {
                        let keep = shift || matches!(e.body, Body::Image { .. });
                        let to = resize_box(start_box, handle, l, keep);
                        e.map_box(start_box, to);
                    }
                }
                if let Some(slot) = self.page_mut().get_mut(orig.id) {
                    *slot = e;
                }
                self.dirty = true;
                self.cv.drag = Drag::Resize { handle, start_box, orig };
            }
            Drag::Marquee { start, base } => {
                let r = Rect::from_two_pos(start, l);
                let mut sel = base.clone();
                for e in &self.page().elements {
                    if r.contains_rect(e.bbox(self.cv.th(e.id))) && !sel.contains(&e.id) {
                        sel.push(e.id);
                    }
                }
                self.cv.selection = sel;
                self.cv.drag = Drag::Marquee { start, base };
            }
            Drag::Erase => {
                self.erase_at(l);
                self.cv.drag = Drag::Erase;
            }
            other => self.cv.drag = other,
        }
    }

    fn on_release(&mut self) {
        match std::mem::replace(&mut self.cv.drag, Drag::None) {
            Drag::Create { id, .. } => {
                let tiny = self
                    .page()
                    .elements
                    .iter()
                    .find(|e| e.id == id)
                    .is_none_or(|e| {
                        let r = e.bbox(0.0);
                        r.width() < 3.0 && r.height() < 3.0
                    });
                if tiny {
                    // Un clic sin arrastrar no crea nada.
                    self.page_mut().elements.retain(|e| e.id != id);
                    self.cv.undo.pop();
                    self.cv.selection.clear();
                } else {
                    self.dirty = true;
                    if !self.cv.locked {
                        self.cv.tool = Tool::Select;
                    }
                }
            }
            Drag::Ink => {
                let pts = std::mem::take(&mut self.cv.current);
                if !pts.is_empty() {
                    self.checkpoint();
                    let (color, width) = self.ink_paint();
                    let id = self.new_id();
                    self.page_mut().elements.push(Element {
                        id,
                        body: Body::Ink { points: pts.iter().map(|p| [p.x, p.y]).collect(), color, width },
                    });
                    self.dirty = true;
                }
            }
            _ => {}
        }
    }

    /// Color y grosor de la tinta según la herramienta actual.
    fn ink_paint(&self) -> ([u8; 4], f32) {
        let st = self.cv.style;
        if self.cv.tool == Tool::Highlighter {
            ([st.stroke[0], st.stroke[1], st.stroke[2], HIGHLIGHT_ALPHA], (st.width * 4.0).max(14.0))
        } else {
            (st.stroke, st.width)
        }
    }

    /// Aplica el formato pedido desde el menú «Aa» al último texto editado.
    fn apply_pending_format(&mut self, ctx: &egui::Context) {
        let (Some(f), Some(id)) = (self.pending_fmt, self.active_block) else {
            self.pending_fmt = None;
            return;
        };
        self.pending_fmt = None;
        let state = egui::text_edit::TextEditState::load(ctx, te_id(id)).unwrap_or_default();
        let Some(Element { body: Body::Text { text, .. }, .. }) = self.page_mut().get_mut(id) else {
            return;
        };
        let n = text.chars().count();
        let [c0, c1] = state
            .cursor
            .char_range()
            .map(|r| r.sorted_cursors().map(|c| c.index.0.min(n)))
            .unwrap_or([n; 2]);
        let (a, z) = richtext::apply(text, c0, c1, f);
        let mut state = state;
        state.cursor.set_char_range(Some(egui::text_selection::CCursorRange::two(
            egui::text::CCursor::new(a),
            egui::text::CCursor::new(z),
        )));
        state.store(ctx, te_id(id));
        self.focus_block = Some(id);
        self.dirty = true;
    }

    /// Editor del texto en edición (solo uno a la vez), con atajos de formato y listas.
    fn text_editor(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, origin: Vec2, size: Vec2) {
        let Some(id) = self.editing_id(ctx) else {
            return;
        };
        let tid = te_id(id);
        let has_focus = ctx.memory(|m| m.has_focus(tid));
        if has_focus {
            self.active_block = Some(id);
        }

        let mut new_cursor = None;
        if has_focus {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                // Como en Excalidraw: Esc sale de la edición y deja el texto seleccionado.
                ctx.memory_mut(|m| m.surrender_focus(tid));
                self.cv.selection = vec![id];
            }
            let state = egui::text_edit::TextEditState::load(ctx, tid).unwrap_or_default();
            let Some(Element { body: Body::Text { text, .. }, .. }) = self.page_mut().get_mut(id) else {
                return;
            };
            let [c0, c1] = state
                .cursor
                .char_range()
                .map(|r| r.sorted_cursors().map(|c| c.index.0))
                .unwrap_or([text.chars().count(); 2]);
            let enter = ctx.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none());
            if enter && c0 == c1 {
                if let Some(c) = richtext::enter_in_list(text, c0) {
                    ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
                    new_cursor = Some((c, c));
                }
            }
            if let Some(f) = shortcut_fmt(ctx) {
                let n = text.chars().count();
                new_cursor = Some(richtext::apply(text, c0.min(n), c1.min(n), f));
            }
        }
        if let Some((a, z)) = new_cursor {
            let mut state = egui::text_edit::TextEditState::load(ctx, tid).unwrap_or_default();
            state.cursor.set_char_range(Some(egui::text_selection::CCursorRange::two(
                egui::text::CCursor::new(a),
                egui::text::CCursor::new(z),
            )));
            state.store(ctx, tid);
            self.dirty = true;
        }

        let focus_now = self.focus_block == Some(id);
        let Some(Element { body: Body::Text { pos, width, text }, .. }) = self.page_mut().get_mut(id) else {
            return;
        };
        let top_left = pos2(pos[0], pos[1]) + origin;
        let max_rect = Rect::from_min_size(top_left, vec2(*width, size.y));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(max_rect));
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
            let mut job = richtext::compose(buf.as_str(), false).job;
            job.wrap.max_width = wrap;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let resp = child.add(
            egui::TextEdit::multiline(text)
                .id(tid)
                .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(TEXT_PAD.x as i8, TEXT_PAD.y as i8)))
                .font(font(TEXT_SIZE, W::Regular))
                .desired_width(*width)
                .desired_rows(1)
                .lock_focus(true)
                .layouter(&mut layouter),
        );
        let empty = text.trim().is_empty();
        let changed = resp.changed();
        ui.painter().rect_stroke(resp.rect.expand(3.0), 6.0, egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.35)), egui::StrokeKind::Outside);
        self.cv.text_h.insert(id, resp.rect.height());
        if changed {
            self.dirty = true;
        }
        if focus_now {
            resp.request_focus();
            self.focus_block = None;
        }
        if resp.lost_focus() && empty {
            self.page_mut().elements.retain(|e| e.id != id);
            self.active_block = None;
            self.cv.selection.retain(|s| *s != id);
            self.dirty = true;
        }
    }

    /// Selección, recuadro de selección, trazo en curso y cursores.
    fn paint_overlays_canvas(&mut self, painter: &egui::Painter, ctx: &egui::Context, bg: &Response, origin: Vec2) {
        let dashed = |r: Rect, col: Color32| {
            let pts = vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            painter.extend(egui::Shape::dashed_line(&pts, egui::Stroke::new(1.0, col), 4.0, 3.0));
        };

        // Selección.
        let selected: Vec<Element> = self
            .page()
            .elements
            .iter()
            .filter(|e| self.cv.selection.contains(&e.id))
            .cloned()
            .collect();
        for e in &selected {
            let r = e.bbox(self.cv.th(e.id)).translate(origin).expand(5.0);
            if !matches!(&e.body, Body::Shape(s) if s.kind.is_linear()) {
                dashed(r, ACCENT);
            }
        }
        if selected.len() > 1 {
            if let Some(r) = self.selection_box() {
                dashed(r.translate(origin).expand(9.0), ACCENT.gamma_multiply(0.6));
            }
        }
        if let [e] = &selected[..] {
            if self.cv.idle() || matches!(self.cv.drag, Drag::Resize { .. }) {
                for (h, p) in handles(e, self.cv.th(e.id)) {
                    let c = p + origin;
                    if matches!(h, Handle::Start | Handle::End) {
                        painter.circle_filled(c, 5.0, Color32::WHITE);
                        painter.circle_stroke(c, 5.0, egui::Stroke::new(1.5, ACCENT));
                    } else {
                        let r = Rect::from_center_size(c, vec2(8.0, 8.0));
                        painter.rect_filled(r, 2.0, Color32::WHITE);
                        painter.rect_stroke(r, 2.0, egui::Stroke::new(1.3, ACCENT), egui::StrokeKind::Middle);
                    }
                }
            }
        }

        // Recuadro de selección.
        if let (Drag::Marquee { start, .. }, Some(p)) = (&self.cv.drag, ctx.input(|i| i.pointer.interact_pos())) {
            let r = Rect::from_two_pos(*start + origin, p);
            painter.rect_filled(r, 2.0, ACCENT.gamma_multiply(0.07));
            painter.rect_stroke(r, 2.0, egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.7)), egui::StrokeKind::Middle);
        }

        // Trazo en curso.
        if !self.cv.current.is_empty() {
            let (color, width) = self.ink_paint();
            paint_polyline(painter, self.cv.current.iter().map(|p| *p + origin).collect(), to_color(color), width);
        }

        // Cursores.
        if !bg.hovered() {
            return;
        }
        let hover = ctx.input(|i| i.pointer.hover_pos()).map(|p| p - origin);
        let cursor = match self.cv.tool {
            Tool::Hand => Some(CursorIcon::Grab),
            Tool::Text => Some(CursorIcon::Text),
            Tool::Pen | Tool::Highlighter => Some(CursorIcon::Crosshair),
            Tool::Eraser => {
                if let Some(p) = hover {
                    let r = 8.0_f32.max(self.cv.style.width * 2.0);
                    painter.circle_stroke(p + origin, r, egui::Stroke::new(1.0, SECONDARY));
                }
                Some(CursorIcon::None)
            }
            Tool::Select => hover.and_then(|p| {
                if let Some((h, _)) = self.handle_at(p) {
                    Some(h.cursor())
                } else if self.cv.boxes.iter().any(|(r, ..)| r.contains(p)) {
                    Some(CursorIcon::PointingHand)
                } else if self.hit(p).is_some() {
                    Some(CursorIcon::Move)
                } else {
                    None
                }
            }),
            _ => Some(CursorIcon::Crosshair),
        };
        if let Some(c) = cursor {
            ctx.set_cursor_icon(c);
        }
    }

    // ---------- Teclado ----------

    /// Atajos del lienzo (solo cuando no se está escribiendo).
    pub fn canvas_keys(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused().is_some()) || !self.cv.idle() {
            return;
        }
        use egui::KeyboardShortcut as Ks;
        let cmd = Modifiers::COMMAND;
        let pressed = |ks: Ks| ctx.input_mut(|i| i.consume_shortcut(&ks));

        if pressed(Ks::new(cmd | Modifiers::SHIFT, Key::Z)) || pressed(Ks::new(cmd, Key::Y)) {
            self.redo();
        } else if pressed(Ks::new(cmd, Key::Z)) {
            self.undo();
        }
        if pressed(Ks::new(cmd, Key::A)) {
            self.set_tool(Tool::Select);
            self.cv.selection = self.page().elements.iter().map(|e| e.id).collect();
        }
        if pressed(Ks::new(cmd, Key::D)) {
            self.duplicate_selection();
        }
        if pressed(Ks::new(cmd | Modifiers::SHIFT, Key::CloseBracket)) {
            self.reorder(true);
        }
        if pressed(Ks::new(cmd | Modifiers::SHIFT, Key::OpenBracket)) {
            self.reorder(false);
        }
        if pressed(Ks::new(cmd, Key::Quote)) {
            let next = self.page().background.next();
            self.page_mut().background = next;
            self.dirty = true;
        }

        // Herramientas (sin modificadores).
        let plain = ctx.input(|i| i.modifiers.is_none());
        if plain {
            for (key, tool) in TOOL_KEYS {
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                    self.set_tool(tool);
                }
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Num0)) {
                self.set_tool(Tool::Eraser);
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Num9)) {
                self.pick_images();
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Q)) {
                self.cv.locked = !self.cv.locked;
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                if let [id] = self.cv.selection[..] {
                    if let Some(Element { body: Body::Text { text, .. }, .. }) = self.page().elements.iter().find(|e| e.id == id) {
                        let end = text.chars().count();
                        self.begin_edit(ctx, id, end);
                    }
                }
            }
        }
        if ctx.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) {
            self.delete_selection();
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.cv.selection.is_empty() {
                self.set_tool(Tool::Select);
            }
            self.cv.selection.clear();
        }

        // Flechas: mover la selección (Shift = 10 px).
        let (step, nudge) = ctx.input(|i| {
            let s = if i.modifiers.shift { 10.0 } else { 1.0 };
            let mut d = Vec2::ZERO;
            if i.key_pressed(Key::ArrowLeft) {
                d.x -= s;
            }
            if i.key_pressed(Key::ArrowRight) {
                d.x += s;
            }
            if i.key_pressed(Key::ArrowUp) {
                d.y -= s;
            }
            if i.key_pressed(Key::ArrowDown) {
                d.y += s;
            }
            (s, d)
        });
        let _ = step;
        if nudge != Vec2::ZERO && !self.cv.selection.is_empty() {
            self.checkpoint();
            let sel = self.cv.selection.clone();
            for e in self.page_mut().elements.iter_mut().filter(|e| sel.contains(&e.id)) {
                e.translate(nudge);
            }
            self.dirty = true;
        }

        // Copiar / cortar / pegar elementos.
        let events: Vec<egui::Event> = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::Copy | egui::Event::Cut if !self.cv.selection.is_empty() => {
                    self.cv.clip = self
                        .page()
                        .elements
                        .iter()
                        .filter(|e| self.cv.selection.contains(&e.id))
                        .cloned()
                        .collect();
                    // En el portapapeles del sistema queda el texto de lo copiado (útil en otras apps).
                    let text: Vec<&str> = self.cv.clip.iter().filter_map(|e| match &e.body {
                        Body::Text { text, .. } => Some(text.as_str()),
                        _ => None,
                    }).collect();
                    let marker = if text.is_empty() {
                        format!("[TwoNote: {} elementos]", self.cv.clip.len())
                    } else {
                        text.join("\n\n")
                    };
                    ctx.copy_text(marker.clone());
                    self.cv.clip_marker = marker;
                    if matches!(ev, egui::Event::Cut) {
                        self.delete_selection();
                    }
                }
                egui::Event::Paste(text) => {
                    if !self.cv.clip.is_empty() && text == self.cv.clip_marker {
                        self.checkpoint();
                        let copies = self.cv.clip.clone();
                        let offset = self.paste_offset(ctx, &copies);
                        self.cv.selection = self.insert_copies(copies, offset);
                        self.set_tool(Tool::Select);
                        self.dirty = true;
                    } else if !text.trim().is_empty() {
                        // Texto de otra app: un cuadro de texto nuevo, como en Excalidraw.
                        self.checkpoint();
                        let at = self.pointer_on_page(ctx).unwrap_or(pos2(0.0, crate::content_bottom(self.page()) + 16.0));
                        let id = self.new_id();
                        self.page_mut().elements.push(Element {
                            id,
                            body: Body::Text { pos: [at.x.max(0.0), at.y.max(0.0)], width: BLOCK_WIDTH, text },
                        });
                        self.set_tool(Tool::Select);
                        self.cv.selection = vec![id];
                        self.dirty = true;
                    }
                }
                _ => {}
            }
        }
    }

    /// Desplazamiento al pegar: bajo el puntero si está en la hoja; si no, un poco desplazado.
    fn paste_offset(&self, ctx: &egui::Context, copies: &[Element]) -> Vec2 {
        let bbox = copies.iter().map(|e| e.bbox(self.cv.th(e.id))).reduce(|a, b| a.union(b));
        match (self.pointer_on_page(ctx), bbox) {
            (Some(p), Some(b)) => p - b.center(),
            _ => vec2(20.0, 20.0),
        }
    }

    // ---------- Paneles flotantes ----------

    /// Paleta de herramientas flotante, abajo en el centro (como la barra de Excalidraw).
    pub fn tool_palette(&mut self, ctx: &egui::Context, view: Rect) {
        egui::Area::new(egui::Id::unique("tool_palette"))
            .order(egui::Order::Foreground)
            .fixed_pos(view.center_bottom() - vec2(0.0, 18.0))
            .pivot(egui::Align2::CENTER_BOTTOM)
            .show(ctx, |ui| {
                floating_frame().show(ui, |ui| {
                    // Si no cabe en una fila, se reparte en dos.
                    ui.set_max_width((view.width() - 40.0).max(200.0));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                        let tip = if self.cv.locked { "Herramienta fijada (Q)" } else { "Fijar herramienta tras dibujar (Q)" };
                        if icon_button(ui, Icon::Lock { locked: self.cv.locked }, self.cv.locked, tip).clicked() {
                            self.cv.locked = !self.cv.locked;
                        }
                        divider(ui);
                        for (tool, icon, key, tip) in TOOLS {
                            let r = tool_button(ui, icon, self.cv.tool == tool, key, tip);
                            if r.clicked() {
                                self.set_tool(tool);
                            }
                            if tool == Tool::Text {
                                if tool_button(ui, Icon::Photo, false, "9", "Insertar imagen — 9").clicked() {
                                    self.pick_images();
                                }
                            }
                        }
                        divider(ui);
                        let can_undo = !self.cv.undo.is_empty();
                        let can_redo = !self.cv.redo.is_empty();
                        if ui.add_enabled_ui(can_undo, |ui| icon_button(ui, Icon::Undo, false, "Deshacer (Ctrl+Z)")).inner.clicked() {
                            self.undo();
                        }
                        if ui.add_enabled_ui(can_redo, |ui| icon_button(ui, Icon::Redo, false, "Rehacer (Ctrl+Shift+Z)")).inner.clicked() {
                            self.redo();
                        }
                    });
                });
            });
    }

    /// Panel de propiedades (derecha), visible al dibujar o con figuras/tinta seleccionadas.
    pub fn properties_panel(&mut self, ctx: &egui::Context, view: Rect) {
        let sel_kinds: Vec<&Body> = self
            .page()
            .elements
            .iter()
            .filter(|e| self.cv.selection.contains(&e.id))
            .map(|e| &e.body)
            .collect();
        let has_shapes = sel_kinds.iter().any(|b| matches!(b, Body::Shape(_)));
        let has_ink = sel_kinds.iter().any(|b| matches!(b, Body::Ink { .. }));
        let has_sel = !self.cv.selection.is_empty();
        let tool = self.cv.tool;
        let shape_ui = has_shapes || tool.shape_kind().is_some();
        if !(shape_ui || has_ink || tool.uses_style() || has_sel) {
            return;
        }
        let closed = sel_kinds.iter().any(|b| matches!(b, Body::Shape(s) if !s.kind.is_linear()))
            || matches!(tool, Tool::Rect | Tool::Diamond | Tool::Ellipse);
        let style_ui = shape_ui || has_ink || tool.uses_style();

        // Si hay una figura seleccionada, el panel muestra su estilo.
        let st = sel_kinds
            .iter()
            .find_map(|b| match b {
                Body::Shape(s) => Some(s.style),
                _ => None,
            })
            .unwrap_or(self.cv.style);

        let mut change = None;
        let mut action = None;
        egui::Area::new(egui::Id::unique("properties"))
            .order(egui::Order::Foreground)
            .fixed_pos(view.right_top() + vec2(-14.0, 14.0))
            .pivot(egui::Align2::RIGHT_TOP)
            .show(ctx, |ui| {
                floating_frame().show(ui, |ui| {
                    ui.set_width(196.0);
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    if style_ui {
                        section_label(ui, "Trazo");
                        ui.horizontal(|ui| {
                            for c in STROKE_COLORS {
                                if swatch(ui, Some(to_color(c)), st.stroke == c).clicked() {
                                    change = Some(StyleChange::Stroke(c));
                                }
                            }
                            let mut col = to_color(st.stroke);
                            if ui.color_edit_button_srgba(&mut col).changed() {
                                change = Some(StyleChange::Stroke(col.to_srgba_unmultiplied()));
                            }
                        });
                    }
                    if closed {
                        section_label(ui, "Fondo");
                        ui.horizontal(|ui| {
                            if swatch(ui, None, st.background.is_none()).on_hover_text("Transparente").clicked() {
                                change = Some(StyleChange::Background(None));
                            }
                            for c in BG_COLORS {
                                if swatch(ui, Some(to_color(c)), st.background == Some(c)).clicked() {
                                    change = Some(StyleChange::Background(Some(c)));
                                }
                            }
                            let mut col = st.background.map_or(Color32::WHITE, to_color);
                            if ui.color_edit_button_srgba(&mut col).changed() {
                                change = Some(StyleChange::Background(Some(col.to_srgba_unmultiplied())));
                            }
                        });
                        if st.background.is_some() {
                            section_label(ui, "Relleno");
                            ui.horizontal(|ui| {
                                for (f, tip) in [(Fill::Hachure, "Rayado"), (Fill::CrossHatch, "Cruzado"), (Fill::Solid, "Sólido")] {
                                    let r = option_button(ui, st.fill == f, tip, |p, r, col| {
                                        let sq = r.shrink(7.0);
                                        match f {
                                            Fill::Solid => {
                                                p.rect_filled(sq, 2.0, col);
                                            }
                                            _ => {
                                                p.rect_stroke(sq, 2.0, egui::Stroke::new(1.2, col), egui::StrokeKind::Middle);
                                                for k in 0..4 {
                                                    let x = sq.left() + 3.0 + k as f32 * 4.0;
                                                    p.line_segment([pos2(x, sq.bottom() - 1.0), pos2(x + 5.0, sq.top() + 1.0)], egui::Stroke::new(1.0, col));
                                                    if f == Fill::CrossHatch {
                                                        p.line_segment([pos2(x, sq.top() + 1.0), pos2(x + 5.0, sq.bottom() - 1.0)], egui::Stroke::new(1.0, col));
                                                    }
                                                }
                                            }
                                        }
                                    });
                                    if r.clicked() {
                                        change = Some(StyleChange::Fill(f));
                                    }
                                }
                            });
                        }
                    }
                    if style_ui {
                        section_label(ui, "Grosor");
                        ui.horizontal(|ui| {
                            for (w, tip) in WIDTHS.iter().zip(["Fino", "Grueso", "Muy grueso"]) {
                                let r = option_button(ui, (st.width - w).abs() < 0.01, tip, |p, r, col| {
                                    p.line_segment([r.left_center() + vec2(7.0, 0.0), r.right_center() - vec2(7.0, 0.0)], egui::Stroke::new(*w, col));
                                });
                                if r.clicked() {
                                    change = Some(StyleChange::Width(*w));
                                }
                            }
                        });
                    }
                    if shape_ui {
                        section_label(ui, "Tipo de línea");
                        ui.horizontal(|ui| {
                            for (d, tip) in [(Dash::Solid, "Continua"), (Dash::Dashed, "Discontinua"), (Dash::Dotted, "Punteada")] {
                                let r = option_button(ui, st.dash == d, tip, |p, r, col| {
                                    let pts = [r.left_center() + vec2(6.0, 0.0), r.right_center() - vec2(6.0, 0.0)];
                                    let stroke = egui::Stroke::new(1.6, col);
                                    match d {
                                        Dash::Solid => {
                                            p.line_segment(pts, stroke);
                                        }
                                        Dash::Dashed => p.extend(egui::Shape::dashed_line(&pts, stroke, 4.0, 3.0)),
                                        Dash::Dotted => p.extend(egui::Shape::dotted_line(&pts, col, 4.0, 1.0)),
                                    }
                                });
                                if r.clicked() {
                                    change = Some(StyleChange::Dash(d));
                                }
                            }
                        });
                        section_label(ui, "Estilo");
                        ui.horizontal(|ui| {
                            for (lvl, tip) in [(0u8, "Limpio"), (1, "A mano"), (2, "Muy a mano")] {
                                let r = option_button(ui, st.rough == lvl, tip, |p, r, col| {
                                    let n = 10;
                                    let pts: Vec<Pos2> = (0..=n)
                                        .map(|k| {
                                            let t = k as f32 / n as f32;
                                            let x = r.left() + 6.0 + t * (r.width() - 12.0);
                                            let y = r.center().y + (t * 9.0).sin() * lvl as f32 * 1.6;
                                            pos2(x, y)
                                        })
                                        .collect();
                                    p.add(egui::Shape::line(pts, egui::Stroke::new(1.6, col)));
                                });
                                if r.clicked() {
                                    change = Some(StyleChange::Rough(lvl));
                                }
                            }
                        });
                        section_label(ui, "Opacidad");
                        let mut op = st.opacity;
                        let r = ui.add(egui::Slider::new(&mut op, 10..=100).show_value(true).suffix(" %"));
                        if r.changed() {
                            change = Some(StyleChange::Opacity(op));
                        }
                    }
                    if has_sel {
                        section_label(ui, "Capas y acciones");
                        ui.horizontal(|ui| {
                            for (a, label, tip) in [
                                (0, "Al frente", "Ctrl+Shift+]"),
                                (1, "Atrás", "Ctrl+Shift+["),
                            ] {
                                if ui.add(egui::Button::new(label).fill(theme::FIELD)).on_hover_text(tip).clicked() {
                                    action = Some(a);
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.add(egui::Button::new("Duplicar").fill(theme::FIELD)).on_hover_text("Ctrl+D").clicked() {
                                action = Some(2);
                            }
                            let del = RichText::new("Borrar").color(Color32::from_rgb(224, 49, 49));
                            if ui.add(egui::Button::new(del).fill(theme::FIELD)).on_hover_text("Supr").clicked() {
                                action = Some(3);
                            }
                        });
                    }
                });
            });

        if let Some(ch) = change {
            if has_sel {
                self.checkpoint();
            }
            self.apply_style(ch);
        }
        match action {
            Some(0) => self.reorder(true),
            Some(1) => self.reorder(false),
            Some(2) => self.duplicate_selection(),
            Some(3) => self.delete_selection(),
            _ => {}
        }
    }
}

// ---------- Piezas de interfaz ----------

fn floating_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .corner_radius(14)
        .stroke(egui::Stroke::new(1.0, SEPARATOR))
        .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 22, spread: 0, color: Color32::from_black_alpha(34) })
        .inner_margin(Margin::symmetric(8, 6))
}

fn divider(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 26.0), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range(), egui::Stroke::new(1.0, SEPARATOR));
}

fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text).font(font(11.5, W::Medium)).color(SECONDARY));
}

/// Botón de herramienta con su atajo en pequeño, como en Excalidraw.
fn tool_button(ui: &mut egui::Ui, icon: Icon, selected: bool, key: &str, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    let bg = if selected {
        ACCENT.gamma_multiply(0.14)
    } else if resp.hovered() {
        Color32::from_black_alpha(12)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 8.0, bg);
    let col = if selected { ACCENT } else { theme::ICON };
    theme::paint_icon(ui.painter(), rect.translate(vec2(0.0, -1.5)), icon, col);
    ui.painter().text(rect.right_bottom() - vec2(4.0, 2.0), egui::Align2::RIGHT_BOTTOM, key, font(8.5, W::Medium), TERTIARY);
    resp.on_hover_text(tip)
}

/// Muestra de color (o transparente, con la diagonal roja).
fn swatch(ui: &mut egui::Ui, color: Option<Color32>, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    let r = rect.shrink(2.0);
    match color {
        Some(c) => {
            ui.painter().rect_filled(r, 5.0, c);
        }
        None => {
            ui.painter().rect_filled(r, 5.0, Color32::WHITE);
            ui.painter().line_segment([r.left_bottom() + vec2(3.0, -3.0), r.right_top() + vec2(-3.0, 3.0)], egui::Stroke::new(1.5, Color32::from_rgb(224, 49, 49)));
        }
    }
    ui.painter().rect_stroke(r, 5.0, egui::Stroke::new(1.0, Color32::from_black_alpha(30)), egui::StrokeKind::Inside);
    if selected {
        ui.painter().rect_stroke(rect, 6.0, egui::Stroke::new(1.8, ACCENT), egui::StrokeKind::Inside);
    }
    resp
}

/// Botón de opción con vista previa dibujada.
fn option_button(ui: &mut egui::Ui, selected: bool, tip: &str, paint: impl FnOnce(&egui::Painter, Rect, Color32)) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 30.0), Sense::click());
    let bg = if selected {
        ACCENT.gamma_multiply(0.14)
    } else if resp.hovered() {
        Color32::from_black_alpha(14)
    } else {
        theme::FIELD
    };
    ui.painter().rect_filled(rect, 7.0, bg);
    paint(ui.painter(), rect, if selected { ACCENT } else { LABEL });
    resp.on_hover_text(tip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_keeps_aspect_from_corner() {
        let start = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 50.0));
        let r = resize_box(start, Handle::Se, pos2(200.0, 60.0), true);
        assert!((r.width() / r.height() - 2.0).abs() < 1e-3);
        assert_eq!(r.min, pos2(0.0, 0.0));
    }

    #[test]
    fn constrain_square_and_angles() {
        let p = constrain(ShapeKind::Rectangle, pos2(0.0, 0.0), pos2(30.0, -10.0));
        assert_eq!(p, pos2(30.0, -30.0));
        let q = constrain(ShapeKind::Line, pos2(0.0, 0.0), pos2(100.0, 3.0));
        assert!(q.y.abs() < 1e-3);
    }
}
