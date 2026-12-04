//! Modelo de datos: cuadernos → secciones → páginas → elementos.
//!
//! Una página es un lienzo libre con elementos en orden de capas (el último, encima):
//! texto, imagen, trazo a mano y figura. Las versiones anteriores guardaban texto,
//! tinta e imágenes en listas separadas; `Page::migrate` las convierte.

use chrono::Local;
use eframe::egui::{pos2, vec2, Pos2, Rect, Vec2};
use serde::{Deserialize, Serialize};

pub const TEXT_PAD: Vec2 = vec2(4.0, 2.0);
pub const BLOCK_WIDTH: f32 = 560.0;

/// Colores de sección (paleta de sistema de Apple).
pub const SECTION_COLORS: [[u8; 3]; 8] = [
    [0, 122, 255],
    [255, 149, 0],
    [52, 199, 89],
    [255, 59, 48],
    [175, 82, 222],
    [255, 204, 0],
    [0, 199, 190],
    [142, 142, 147],
];

pub fn now_ts() -> i64 {
    Local::now().timestamp()
}

// ---------- Formato antiguo (se sigue usando como paso intermedio al importar) ----------

#[derive(Serialize, Deserialize, Clone)]
pub struct Stroke {
    pub points: Vec<[f32; 2]>,
    /// RGBA sin premultiplicar.
    pub color: [u8; 4],
    pub width: f32,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct TextBlock {
    #[serde(default)]
    pub id: u64,
    pub pos: [f32; 2],
    pub width: f32,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ImageItem {
    pub id: u64,
    /// Nombre del archivo dentro de la carpeta de imágenes.
    pub file: String,
    pub pos: [f32; 2],
    /// Tamaño mostrado en la página.
    pub size: [f32; 2],
}

// ---------- Figuras ----------

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    Rectangle,
    Diamond,
    Ellipse,
    Line,
    Arrow,
}

impl ShapeKind {
    pub fn is_linear(self) -> bool {
        matches!(self, ShapeKind::Line | ShapeKind::Arrow)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Fill {
    #[default]
    Hachure,
    CrossHatch,
    Solid,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Dash {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

/// Estilo de una figura (y, en parte, de la tinta), como el panel de propiedades de Excalidraw.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Style {
    /// Color del trazo, RGBA sin premultiplicar.
    pub stroke: [u8; 4],
    /// Color de fondo; `None` = transparente.
    pub background: Option<[u8; 4]>,
    pub fill: Fill,
    pub width: f32,
    pub dash: Dash,
    /// 0 = limpio, 1 = a mano, 2 = muy a mano.
    pub rough: u8,
    /// 0–100.
    pub opacity: u8,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            stroke: [30, 30, 46, 255],
            background: None,
            fill: Fill::Hachure,
            width: 2.0,
            dash: Dash::Solid,
            rough: 1,
            opacity: 100,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Shape {
    pub kind: ShapeKind,
    /// Punto inicial y final (esquinas opuestas, o extremos de línea/flecha).
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub style: Style,
    /// Semilla para que el trazo «a mano» sea estable entre fotogramas.
    pub seed: u32,
    /// Conectores (línea o flecha, como en FigJam): elemento al que está pegado cada extremo.
    /// El extremo se recalcula para que siga al elemento cuando este se mueve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bind_a: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bind_b: Option<u64>,
    /// Ruta ortogonal recalculada para conectores enlazados (incluye los dos extremos).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub route: Vec<[f32; 2]>,
    /// Texto de la figura (doble clic): dentro si es cerrada, a mitad del recorrido si es flecha o
    /// línea. Va con la figura al moverla,
    /// redimensionarla, copiarla o borrarla.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

// ---------- Elementos ----------

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Body {
    Text {
        pos: [f32; 2],
        width: f32,
        text: String,
        /// Color del texto; `None` = tinta por defecto.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<[u8; 4]>,
    },
    Image {
        file: String,
        pos: [f32; 2],
        size: [f32; 2],
    },
    Ink {
        points: Vec<[f32; 2]>,
        color: [u8; 4],
        width: f32,
    },
    Shape(Shape),
    /// Texto artístico (como en Affinity): una sola tipografía a un tamaño libre, sin ajuste
    /// de línea. Al redimensionarlo escala la letra en vez de cambiar el ancho.
    Artistic {
        pos: [f32; 2],
        /// Tamaño de la letra en puntos.
        size: f32,
        text: String,
        color: [u8; 4],
        #[serde(default)]
        bold: bool,
    },
    /// Marco de sección del lienzo. `members` guarda los IDs de elementos cuyo centro está dentro.
    Section {
        rect: [f32; 4],
        title: String,
        color: [u8; 4],
        #[serde(default)]
        members: Vec<u64>,
    },
    /// Documento Markdown integrado en el lienzo, inspirado en Figma Specs.
    Spec {
        pos: [f32; 2],
        size: [f32; 2],
        title: String,
        markdown: String,
        #[serde(default)]
        vim_mode: bool,
    },
    /// Nota adhesiva (como los stickies de FigJam): un cuadrado de color con texto que se ajusta
    /// solo a su tamaño.
    Sticky {
        pos: [f32; 2],
        /// Lado del cuadrado.
        size: f32,
        text: String,
        color: [u8; 4],
    },
}

pub const STICKY_SIZE: f32 = 220.0;
pub const STICKY_MIN: f32 = 80.0;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Element {
    #[serde(default)]
    pub id: u64,
    pub body: Body,
}

pub const ARTISTIC_MIN: f32 = 6.0;
pub const ARTISTIC_MAX: f32 = 600.0;
pub const ARTISTIC_DEFAULT: f32 = 48.0;

/// Tamaño aproximado de un texto artístico antes de pintarlo.
pub fn artistic_estimate(text: &str, size: f32) -> Vec2 {
    let cols = text
        .lines()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0)
        .max(1);
    let rows = text.split('\n').count().max(1);
    vec2(cols as f32 * size * 0.55, rows as f32 * size * 1.25) + 2.0 * TEXT_PAD
}

fn p(a: [f32; 2]) -> Pos2 {
    pos2(a[0], a[1])
}

impl Element {
    pub fn is_text(&self) -> bool {
        matches!(self.body, Body::Text { .. })
    }

    pub fn is_artistic(&self) -> bool {
        matches!(self.body, Body::Artistic { .. })
    }

    pub fn is_spec(&self) -> bool {
        matches!(self.body, Body::Spec { .. })
    }

    /// Elementos que se editan escribiendo (texto normal y artístico).
    pub fn is_sticky(&self) -> bool {
        matches!(self.body, Body::Sticky { .. })
    }

    /// Figura con etiqueta de texto: dentro de las cerradas, a mitad del recorrido en flechas y líneas.
    pub fn is_labelable(&self) -> bool {
        matches!(&self.body, Body::Shape(_))
    }

    pub fn is_editable(&self) -> bool {
        self.is_text() || self.is_artistic()
    }

    /// Caja envolvente en coordenadas de página. `measured` es el tamaño del texto pintado en
    /// el último fotograma (para el texto normal solo cuenta el alto); si es cero, se estima.
    pub fn bbox(&self, measured: Vec2) -> Rect {
        match &self.body {
            Body::Text { pos, width, .. } => Rect::from_min_size(p(*pos), vec2(*width, measured.y)),
            Body::Artistic {
                pos, size, text, ..
            } => {
                let sz = if measured.x > 0.0 {
                    measured
                } else {
                    artistic_estimate(text, *size)
                };
                Rect::from_min_size(p(*pos), sz)
            }
            Body::Section { rect, .. } => {
                Rect::from_min_size(p([rect[0], rect[1]]), vec2(rect[2], rect[3]))
            }
            Body::Spec { pos, size, .. } => Rect::from_min_size(p(*pos), vec2(size[0], size[1])),
            Body::Sticky { pos, size, .. } => Rect::from_min_size(p(*pos), vec2(*size, *size)),
            Body::Image { pos, size, .. } => Rect::from_min_size(p(*pos), vec2(size[0], size[1])),
            Body::Ink { points, width, .. } => {
                let r = Rect::from_points(&points.iter().map(|q| p(*q)).collect::<Vec<_>>());
                r.expand(width / 2.0)
            }
            Body::Shape(s) => Rect::from_two_pos(p(s.a), p(s.b)),
        }
    }

    pub fn translate(&mut self, d: Vec2) {
        let mv = |q: &mut [f32; 2]| *q = [q[0] + d.x, q[1] + d.y];
        match &mut self.body {
            Body::Text { pos, .. }
            | Body::Image { pos, .. }
            | Body::Artistic { pos, .. }
            | Body::Spec { pos, .. }
            | Body::Sticky { pos, .. } => mv(pos),
            Body::Section { rect, .. } => {
                rect[0] += d.x;
                rect[1] += d.y;
            }
            Body::Ink { points, .. } => points.iter_mut().for_each(mv),
            Body::Shape(s) => {
                mv(&mut s.a);
                mv(&mut s.b);
            }
        }
    }

    /// Lleva el elemento de la caja `from` a la caja `to` (escalado). El texto solo cambia de ancho;
    /// el texto artístico cambia el tamaño de la letra según el alto.
    pub fn map_box(&mut self, from: Rect, to: Rect) {
        let sx = if from.width() > 0.01 {
            to.width() / from.width()
        } else {
            1.0
        };
        let sy = if from.height() > 0.01 {
            to.height() / from.height()
        } else {
            1.0
        };
        let map = |q: &mut [f32; 2]| {
            *q = [
                to.min.x + (q[0] - from.min.x) * sx,
                to.min.y + (q[1] - from.min.y) * sy,
            ];
        };
        match &mut self.body {
            Body::Text { pos, width, .. } => {
                *pos = [to.min.x, to.min.y];
                *width = to.width().max(60.0);
            }
            Body::Image { pos, size, .. } => {
                *pos = [to.min.x, to.min.y];
                *size = [to.width().max(8.0), to.height().max(8.0)];
            }
            Body::Artistic { pos, size, .. } => {
                *pos = [to.min.x, to.min.y];
                *size = (*size * sy).clamp(ARTISTIC_MIN, ARTISTIC_MAX);
            }
            Body::Section { rect, .. } => {
                *rect = [
                    to.min.x,
                    to.min.y,
                    to.width().max(120.0),
                    to.height().max(80.0),
                ];
            }
            Body::Spec { pos, size, .. } => {
                *pos = [to.min.x, to.min.y];
                *size = [to.width().max(280.0), to.height().max(220.0)];
            }
            Body::Sticky { pos, size, .. } => {
                // Siempre cuadrada: manda el lado mayor.
                *pos = [to.min.x, to.min.y];
                *size = to.width().max(to.height()).max(STICKY_MIN);
            }
            Body::Ink { points, .. } => points.iter_mut().for_each(map),
            Body::Shape(s) => {
                map(&mut s.a);
                map(&mut s.b);
            }
        }
    }
}

// ---------- Página, sección, cuaderno ----------

/// Fondo de la hoja, como las líneas de regla de OneNote.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Background {
    None,
    Lines,
    #[default]
    Dots,
    Grid,
}

impl Background {
    pub fn next(self) -> Self {
        match self {
            Background::None => Background::Lines,
            Background::Lines => Background::Dots,
            Background::Dots => Background::Grid,
            Background::Grid => Background::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Background::None => "Sin fondo",
            Background::Lines => "Líneas de regla",
            Background::Dots => "Puntos",
            Background::Grid => "Cuadrícula",
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Page {
    pub title: String,
    #[serde(default)]
    pub elements: Vec<Element>,
    #[serde(default)]
    pub background: Background,
    /// Última modificación (segundos Unix).
    #[serde(default)]
    pub modified: i64,
    // Campos de versiones anteriores: se leen y se pasan a `elements`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<TextBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strokes: Vec<Stroke>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ImageItem>,
}

impl Page {
    pub fn new() -> Self {
        Self {
            title: String::new(),
            elements: Vec::new(),
            background: Background::Dots,
            modified: now_ts(),
            blocks: Vec::new(),
            strokes: Vec::new(),
            images: Vec::new(),
        }
    }

    /// Pasa los campos antiguos a `elements`, manteniendo el apilado de antes:
    /// imágenes abajo, tinta en medio, texto encima.
    pub fn migrate(&mut self) {
        let images = std::mem::take(&mut self.images)
            .into_iter()
            .map(|im| Element {
                id: im.id,
                body: Body::Image {
                    file: im.file,
                    pos: im.pos,
                    size: im.size,
                },
            });
        let ink = std::mem::take(&mut self.strokes)
            .into_iter()
            .map(|s| Element {
                id: 0,
                body: Body::Ink {
                    points: s.points,
                    color: s.color,
                    width: s.width,
                },
            });
        let text = std::mem::take(&mut self.blocks)
            .into_iter()
            .map(|b| Element {
                id: b.id,
                body: Body::Text {
                    pos: b.pos,
                    width: b.width,
                    text: b.text,
                    color: None,
                },
            });
        let migrated: Vec<Element> = images.chain(ink).chain(text).collect();
        if !migrated.is_empty() {
            let mut all = migrated;
            all.append(&mut self.elements);
            self.elements = all;
        }
    }

    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.elements.iter().filter_map(|e| match &e.body {
            Body::Text { text, .. } | Body::Artistic { text, .. } => Some(text.as_str()),
            Body::Spec { markdown, .. } => Some(markdown.as_str()),
            Body::Sticky { text, .. } => Some(text.as_str()),
            Body::Shape(s) if !s.label.is_empty() => Some(s.label.as_str()),
            _ => None,
        })
    }

    pub fn image_files(&self) -> impl Iterator<Item = &str> {
        self.elements.iter().filter_map(|e| match &e.body {
            Body::Image { file, .. } => Some(file.as_str()),
            _ => None,
        })
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.elements.iter().position(|e| e.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Element> {
        self.elements.iter_mut().find(|e| e.id == id)
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Section {
    pub name: String,
    pub color: [u8; 3],
    pub pages: Vec<Page>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Notebook {
    pub name: String,
    pub sections: Vec<Section>,
    #[serde(default)]
    pub collapsed: bool,
}

impl Section {
    pub fn new(name: &str, idx: usize) -> Self {
        Self {
            name: name.into(),
            color: SECTION_COLORS[idx % SECTION_COLORS.len()],
            pages: vec![Page::new()],
        }
    }
}

impl Notebook {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            sections: vec![Section::new("Notas rápidas", 0)],
            collapsed: false,
        }
    }

    pub fn pages_mut(&mut self) -> impl Iterator<Item = &mut Page> {
        self.sections.iter_mut().flat_map(|s| s.pages.iter_mut())
    }
}

/// Migra todas las páginas y asigna ids únicos a los elementos que no lo tengan.
/// Devuelve el siguiente id libre.
pub fn prepare_books(books: &mut [Notebook]) -> u64 {
    for page in books.iter_mut().flat_map(|b| b.pages_mut()) {
        page.migrate();
    }
    let mut next = books
        .iter()
        .flat_map(|b| &b.sections)
        .flat_map(|s| &s.pages)
        .flat_map(|p| &p.elements)
        .map(|e| e.id)
        .max()
        .unwrap_or(0)
        + 1;
    let mut seen = std::collections::HashSet::new();
    for e in books
        .iter_mut()
        .flat_map(|b| b.pages_mut())
        .flat_map(|p| p.elements.iter_mut())
    {
        if e.id == 0 || !seen.insert(e.id) {
            e.id = next;
            seen.insert(next);
            next += 1;
        }
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_legacy_page() {
        let json = r#"{"title":"t","blocks":[{"id":5,"pos":[1,2],"width":300,"text":"hola"}],
            "strokes":[{"points":[[0,0],[1,1]],"color":[0,0,0,255],"width":2}],
            "images":[{"id":7,"file":"7.png","pos":[0,0],"size":[10,10]}]}"#;
        let page: Page = serde_json::from_str(json).unwrap();
        let mut books = vec![Notebook {
            name: "n".into(),
            sections: vec![Section {
                name: "s".into(),
                color: [0, 0, 0],
                pages: vec![page],
            }],
            collapsed: false,
        }];
        let next = prepare_books(&mut books);
        let page = &books[0].sections[0].pages[0];
        assert_eq!(page.elements.len(), 3);
        assert!(matches!(page.elements[0].body, Body::Image { .. }));
        assert!(matches!(page.elements[1].body, Body::Ink { .. }));
        assert!(page.elements[2].is_text());
        assert!(page.blocks.is_empty() && page.strokes.is_empty() && page.images.is_empty());
        let ids: std::collections::HashSet<u64> = page.elements.iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), 3);
        assert!(next > *ids.iter().max().unwrap());
        // Ida y vuelta: ya no se escriben los campos antiguos.
        let out = serde_json::to_string(page).unwrap();
        assert!(!out.contains("\"blocks\"") && out.contains("\"elements\""));
    }

    #[test]
    fn map_box_scales_shapes() {
        let mut e = Element {
            id: 1,
            body: Body::Shape(Shape {
                kind: ShapeKind::Rectangle,
                a: [0.0, 0.0],
                b: [10.0, 10.0],
                style: Style::default(),
                seed: 1,
                bind_a: None,
                bind_b: None,
                route: Vec::new(),
                label: String::new(),
            }),
        };
        e.map_box(
            Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 10.0)),
            Rect::from_min_max(pos2(5.0, 5.0), pos2(25.0, 15.0)),
        );
        assert_eq!(
            e.bbox(Vec2::ZERO),
            Rect::from_min_max(pos2(5.0, 5.0), pos2(25.0, 15.0))
        );
    }

    #[test]
    fn shape_label_travels_with_shape() {
        let json = r#"{"id":3,"body":{"type":"shape","kind":"rectangle","a":[0,0],"b":[100,50],
            "style":{"stroke":[0,0,0,255],"background":null,"fill":"hachure","width":2,"dash":"solid","rough":1,"opacity":100},
            "seed":1}}"#;
        let mut e: Element = serde_json::from_str(json).unwrap();
        assert!(e.is_labelable());
        if let Body::Shape(s) = &mut e.body {
            assert!(s.label.is_empty());
            s.label = "Inicio".into();
        }
        e.translate(vec2(10.0, 10.0));
        let back: Element = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert!(matches!(&back.body, Body::Shape(s) if s.label == "Inicio" && s.a == [10.0, 10.0]));
    }

    #[test]
    fn sticky_stays_square_and_roundtrips() {
        let mut e = Element {
            id: 9,
            body: Body::Sticky { pos: [0.0, 0.0], size: STICKY_SIZE, text: "Idea".into(), color: [255, 217, 102, 255] },
        };
        e.map_box(e.bbox(Vec2::ZERO), Rect::from_min_size(pos2(10.0, 10.0), vec2(300.0, 260.0)));
        assert_eq!(e.bbox(Vec2::ZERO), Rect::from_min_size(pos2(10.0, 10.0), vec2(300.0, 300.0)));
        e.map_box(e.bbox(Vec2::ZERO), Rect::from_min_size(pos2(10.0, 10.0), vec2(5.0, 5.0)));
        assert_eq!(e.bbox(Vec2::ZERO).width(), STICKY_MIN);
        let back: Element = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert!(back.is_sticky() && back == e);
    }

    #[test]
    fn artistic_resize_scales_font() {
        let mut e = Element {
            id: 1,
            body: Body::Artistic {
                pos: [0.0, 0.0],
                size: 40.0,
                text: "Hola".into(),
                color: [0, 0, 0, 255],
                bold: false,
            },
        };
        e.map_box(
            Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 50.0)),
            Rect::from_min_size(pos2(10.0, 10.0), vec2(200.0, 100.0)),
        );
        assert!(
            matches!(e.body, Body::Artistic { size, pos: [10.0, 10.0], .. } if (size - 80.0).abs() < 1e-3)
        );
        // Se lee aunque falte `bold` (campo opcional).
        let json = r#"{"id":2,"body":{"type":"artistic","pos":[0,0],"size":30,"text":"x","color":[0,0,0,255]}}"#;
        assert!(serde_json::from_str::<Element>(json).unwrap().is_artistic());
    }
}
