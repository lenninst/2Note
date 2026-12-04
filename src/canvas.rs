//! Lienzo de la página al estilo Excalidraw: herramientas con atajos de teclado, figuras,
//! selección múltiple, mover/redimensionar, historial (deshacer/rehacer), copiar/pegar,
//! orden de capas, panel de propiedades y fondo de hoja.

use crate::model::{
    STICKY_SIZE,
    artistic_estimate, Background, Body, Dash, Element, Fill, Page, Shape, ShapeKind, Style,
    ARTISTIC_DEFAULT, ARTISTIC_MAX, ARTISTIC_MIN, BLOCK_WIDTH, TEXT_PAD,
};
use crate::richtext::{self, Fmt, TEXT_SIZE};
use crate::theme::{
    self, font, icon_button, Icon, ACCENT, LABEL, SECONDARY, SEPARATOR, TERTIARY, W,
};
use crate::{rough, TwoNote};
use eframe::egui::{
    self, emath::TSTransform, pos2, vec2, Color32, CursorIcon, Key, Margin, Modifiers, Pos2, Rect,
    Response, RichText, Sense, Vec2,
};
use pulldown_cmark::{
    Event as MdEvent, HeadingLevel, Options as MdOptions, Parser as MdParser, Tag as MdTag,
    TagEnd as MdTagEnd,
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
    /// Texto artístico (Affinity): se arrastra para fijar el tamaño de la letra.
    Artistic,
    Section,
    Spec,
    /// Nota adhesiva (sticky de FigJam).
    Sticky,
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

    /// Herramientas cuyo estilo se elige en el panel de la derecha (el lápiz y el resaltador
    /// tienen su propia barra sobre la paleta).
    fn uses_style(self) -> bool {
        self.shape_kind().is_some()
    }

    fn is_ink(self) -> bool {
        matches!(self, Tool::Pen | Tool::Highlighter | Tool::Eraser)
    }
}

/// (herramienta, icono, atajos, descripción) en el orden de la paleta.
const TOOLS: [(Tool, Icon, &str, &str); 15] = [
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
    (
        Tool::Artistic,
        Icon::ArtisticText,
        "⇧T",
        "Texto artístico — Shift+T\nArrastra hacia abajo para fijar el tamaño de la letra; un clic usa el último tamaño",
    ),
    (Tool::Section, Icon::Section, "⇧S", "Sección — arrastra para crear un marco; los elementos dentro quedan asociados"),
    (Tool::Spec, Icon::Spec, "⇧D", "Spec — crea un documento Markdown en el lienzo"),
    (Tool::Sticky, Icon::Sticky, "S", "Nota adhesiva — S\nUn clic pone una nota; elige su color en la barra"),
    (Tool::Eraser, Icon::Eraser, "0", "Borrador — E o 0"),
];

const TOOL_KEYS: [(Key, Tool); 20] = [
    (Key::S, Tool::Sticky),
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

const fn rgb(hex: u32) -> [u8; 4] {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255]
}

/// Paleta Catppuccin: tonos Latte (intensos, se leen bien sobre la hoja blanca) más el Base de
/// Mocha como «negro».
const CAT_INK: [(&str, [u8; 4]); 11] = [
    ("Base", rgb(0x1e1e2e)),
    ("Overlay", rgb(0x7c7f93)),
    ("Red", rgb(0xd20f39)),
    ("Peach", rgb(0xfe640b)),
    ("Yellow", rgb(0xdf8e1d)),
    ("Green", rgb(0x40a02b)),
    ("Teal", rgb(0x179299)),
    ("Sky", rgb(0x04a5e5)),
    ("Blue", rgb(0x1e66f5)),
    ("Mauve", rgb(0x8839ef)),
    ("Pink", rgb(0xea76cb)),
];
/// Resaltador: los tonos Latte más luminosos (se pintan semitransparentes).
const CAT_HIGHLIGHT: [(&str, [u8; 4]); 7] = [
    ("Yellow", rgb(0xf9d71c)),
    ("Green", rgb(0x40a02b)),
    ("Sky", rgb(0x04a5e5)),
    ("Pink", rgb(0xea76cb)),
    ("Peach", rgb(0xfe640b)),
    ("Mauve", rgb(0x8839ef)),
    ("Red", rgb(0xd20f39)),
];
/// Trazo de figuras (Catppuccin Latte).
const STROKE_COLORS: [[u8; 4]; 5] = [
    rgb(0x1e1e2e),
    rgb(0xd20f39),
    rgb(0x40a02b),
    rgb(0x1e66f5),
    rgb(0xfe640b),
];
/// Fondo de figuras (Catppuccin Mocha, tonos pastel).
const BG_COLORS: [[u8; 4]; 4] = [rgb(0xf38ba8), rgb(0xa6e3a1), rgb(0x89b4fa), rgb(0xf9e2af)];
const PEN_WIDTHS: [f32; 3] = [2.0, 4.0, 8.0];
const HIGHLIGHT_WIDTHS: [f32; 3] = [12.0, 20.0, 32.0];
const ERASER_SIZES: [f32; 3] = [6.0, 12.0, 24.0];
const WIDTHS: [f32; 3] = [1.5, 3.0, 5.5];
const HIGHLIGHT_ALPHA: u8 = 100;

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
    Create {
        id: u64,
        start: Pos2,
    },
    Ink,
    Move {
        last: Pos2,
        moved: bool,
    },
    Resize {
        handle: Handle,
        start_box: Rect,
        orig: Element,
    },
    Marquee {
        start: Pos2,
        base: Vec<u64>,
    },
    /// Arrastre de la herramienta de texto artístico: la distancia vertical es el tamaño de letra.
    ArtCreate {
        start: Pos2,
        end: Pos2,
    },
    SectionCreate {
        start: Pos2,
        end: Pos2,
    },
    Erase,
    Pan,
}

/// Vista de un texto pintado (para colocar el cursor al hacer clic y marcar casillas).
struct TextView {
    galley: Arc<egui::Galley>,
    /// Esquina del texto en coordenadas de página.
    text_pos: Pos2,
    map: Vec<usize>,
    /// Zoom con el que se compuso `galley` (está en píxeles de pantalla).
    zoom: f32,
}

#[derive(Clone, Copy)]
pub struct InkPrefs {
    pub color: [u8; 4],
    pub width: f32,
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
    /// Tamaño de cada texto (normal o artístico) en el último fotograma.
    text_h: HashMap<u64, Vec2>,
    /// Color y grosor del lápiz y del resaltador (cada uno recuerda los suyos, como en FigJam).
    pub pen: InkPrefs,
    pub highlighter: InkPrefs,
    /// Radio del borrador (en unidades de página).
    pub eraser: f32,
    /// Rectángulo de la paleta de herramientas en el último fotograma (para colocar la barra de tinta).
    palette_rect: Rect,
    /// Tamaño de letra y peso para el próximo texto artístico.
    pub art_size: f32,
    pub art_bold: bool,
    pub section_title: String,
    pub section_color: [u8; 4],
    pub editing_spec: Option<u64>,
    spec_edit_checkpointed: bool,
    spec_focus_pending: bool,
    spec_vim_insert: bool,
    /// Momento del último Esc en el spec (para detectar Esc Esc).
    spec_last_esc: Option<f64>,
    /// Color de la próxima nota adhesiva.
    pub sticky_color: [u8; 4],
    views: HashMap<u64, TextView>,
    /// Casillas visibles: (rect en página, id del texto, índice crudo, marcada).
    boxes: Vec<(Rect, u64, usize, bool)>,
    /// Paleta de colores del dock de texto desplegada.
    text_colors_open: bool,
    /// Enlaces visibles: (rect en página, dirección). Ctrl+clic los abre.
    links: Vec<(Rect, String)>,
    /// Esquina del lienzo en pantalla.
    pub origin: Pos2,
    /// Zoom del lienzo (1 = 100 %).
    pub zoom: f32,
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
            pen: InkPrefs {
                color: CAT_INK[0].1,
                width: PEN_WIDTHS[1],
            },
            eraser: ERASER_SIZES[1],
            highlighter: InkPrefs {
                color: CAT_HIGHLIGHT[0].1,
                width: HIGHLIGHT_WIDTHS[1],
            },
            palette_rect: Rect::NOTHING,
            art_size: ARTISTIC_DEFAULT,
            art_bold: false,
            section_title: "Sección".into(),
            section_color: [30, 102, 245, 255],
            editing_spec: None,
            spec_edit_checkpointed: false,
            spec_focus_pending: false,
            spec_vim_insert: false,
            spec_last_esc: None,
            sticky_color: STICKY_COLORS[0].1,
            views: HashMap::new(),
            boxes: Vec::new(),
            links: Vec::new(),
            text_colors_open: false,
            origin: Pos2::ZERO,
            zoom: 1.0,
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

    /// De coordenadas de página a pantalla.
    pub fn ts(&self) -> TSTransform {
        TSTransform::new(self.origin.to_vec2(), self.zoom)
    }

    /// De pantalla a coordenadas de página.
    pub fn to_page(&self, screen: Pos2) -> Pos2 {
        self.ts().inverse() * screen
    }

    fn th(&self, id: u64) -> Vec2 {
        self.text_h.get(&id).copied().unwrap_or(vec2(0.0, 26.0))
    }
}

pub fn te_id(id: u64) -> egui::Id {
    egui::Id::unique(("block", id))
}

fn to_color(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

pub const ZOOM_MIN: f32 = 0.1;
pub const ZOOM_MAX: f32 = 8.0;
/// Tamaño máximo de letra que se rasteriza; por encima se escala la malla (evita desbordar el atlas).
const MAX_GLYPH_PX: f32 = 600.0;

/// Escala las letras de un texto ya compuesto (para pintarlo con zoom sin perder nitidez).
fn scale_job(job: &mut egui::text::LayoutJob, z: f32) {
    if z == 1.0 {
        return;
    }
    for sec in &mut job.sections {
        sec.format.font_id.size *= z;
        sec.format.underline.width *= z;
        sec.format.strikethrough.width *= z;
    }
}

/// Niveles de zoom para los botones y Ctrl +/− (la rueda es continua).
const ZOOM_STEPS: [f32; 15] = [
    0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0,
];

fn next_zoom_step(z: f32, up: bool) -> f32 {
    if up {
        ZOOM_STEPS
            .iter()
            .copied()
            .find(|s| *s > z + 1e-3)
            .unwrap_or(ZOOM_MAX)
    } else {
        ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|s| *s < z - 1e-3)
            .unwrap_or(ZOOM_MIN)
    }
}

fn pad_margin(z: f32) -> Margin {
    Margin::symmetric(
        (TEXT_PAD.x * z).round() as i8,
        (TEXT_PAD.y * z).round() as i8,
    )
}

fn artistic_font(size: f32, bold: bool) -> egui::FontId {
    egui::FontId::new(
        size,
        egui::FontFamily::Name(if bold { "tn-b" } else { "tn" }.into()),
    )
}

/// Compone un texto artístico: una sola tipografía, sin ajuste de línea.
fn artistic_job(text: &str, size: f32, color: Color32, bold: bool) -> egui::text::LayoutJob {
    egui::text::LayoutJob::simple(
        text.to_owned(),
        artistic_font(size, bold),
        color,
        f32::INFINITY,
    )
}

fn spec_format(
    size: f32,
    bold: bool,
    italic: bool,
    code: bool,
    quote: bool,
    link: bool,
) -> egui::TextFormat {
    let family = if code {
        egui::FontFamily::Monospace
    } else if bold {
        egui::FontFamily::Name("tn-b".into())
    } else {
        egui::FontFamily::Name("tn".into())
    };
    egui::TextFormat {
        font_id: egui::FontId::new(size, family),
        color: if link {
            ACCENT
        } else if quote {
            SECONDARY
        } else {
            LABEL
        },
        italics: italic,
        underline: if link {
            egui::Stroke::new(1.0, ACCENT)
        } else {
            egui::Stroke::NONE
        },
        background: if code {
            theme::FIELD
        } else {
            Color32::TRANSPARENT
        },
        ..Default::default()
    }
}

/// Convierte CommonMark en estilos tipográficos del documento dentro del lienzo.
fn spec_job(markdown: &str, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width.max(100.0);
    let mut heading = 0.0_f32;
    let mut bold = 0_u8;
    let mut italic = 0_u8;
    let mut code = false;
    let mut quote = 0_u8;
    let mut link = 0_u8;
    let mut list_numbers: Vec<Option<u64>> = Vec::new();
    let mut item_number = 0_u64;
    let base = 14.0;
    let append = |job: &mut egui::text::LayoutJob,
                  text: &str,
                  heading: f32,
                  bold: u8,
                  italic: u8,
                  code: bool,
                  quote: u8,
                  link: u8| {
        let size = if heading > 0.0 {
            heading
        } else if code {
            12.5
        } else {
            base
        };
        job.append(
            text,
            0.0,
            spec_format(
                size,
                bold > 0 || heading > 0.0,
                italic > 0,
                code,
                quote > 0,
                link > 0,
            ),
        );
    };
    let mut opts = MdOptions::empty();
    opts.insert(
        MdOptions::ENABLE_TABLES
            | MdOptions::ENABLE_STRIKETHROUGH
            | MdOptions::ENABLE_TASKLISTS
            | MdOptions::ENABLE_GFM,
    );
    for event in MdParser::new_ext(markdown, opts) {
        match event {
            MdEvent::Start(tag) => match tag {
                MdTag::Paragraph => {
                    if !job.text.is_empty() && !job.text.ends_with('\n') {
                        append(&mut job, "\n\n", heading, bold, italic, code, quote, link);
                    }
                }
                MdTag::Heading { level, .. } => {
                    if !job.text.is_empty() && !job.text.ends_with('\n') {
                        append(&mut job, "\n\n", heading, bold, italic, code, quote, link);
                    }
                    heading = match level {
                        HeadingLevel::H1 => 26.0,
                        HeadingLevel::H2 => 21.0,
                        HeadingLevel::H3 => 17.0,
                        _ => 15.0,
                    };
                }
                MdTag::Strong => bold += 1,
                MdTag::Emphasis => italic += 1,
                MdTag::BlockQuote(_) => quote += 1,
                MdTag::Link { .. } => link += 1,
                MdTag::CodeBlock(_) => {
                    code = true;
                    append(&mut job, "\n", heading, bold, italic, code, quote, link);
                }
                MdTag::List(start) => {
                    list_numbers.push(start);
                    item_number = start.unwrap_or(0);
                }
                MdTag::Item => {
                    let marker = if list_numbers.last().is_some_and(Option::is_some) {
                        item_number += 1;
                        format!("{item_number}.  ")
                    } else {
                        "•  ".into()
                    };
                    append(&mut job, &marker, heading, bold, italic, code, quote, link);
                }
                MdTag::TableCell => {
                    if !job.text.is_empty() && !job.text.ends_with('\n') {
                        append(&mut job, "  ·  ", heading, bold, italic, code, quote, link);
                    }
                }
                _ => {}
            },
            MdEvent::End(tag) => match tag {
                MdTagEnd::Paragraph | MdTagEnd::Item => {
                    append(&mut job, "\n", heading, bold, italic, code, quote, link)
                }
                MdTagEnd::Heading(_) => {
                    heading = 0.0;
                    append(&mut job, "\n\n", heading, bold, italic, code, quote, link);
                }
                MdTagEnd::Strong => bold = bold.saturating_sub(1),
                MdTagEnd::Emphasis => italic = italic.saturating_sub(1),
                MdTagEnd::BlockQuote(_) => quote = quote.saturating_sub(1),
                MdTagEnd::Link => link = link.saturating_sub(1),
                MdTagEnd::CodeBlock => {
                    code = false;
                    append(&mut job, "\n", heading, bold, italic, code, quote, link);
                }
                MdTagEnd::List(_) => {
                    list_numbers.pop();
                }
                _ => {}
            },
            MdEvent::Text(text) => {
                append(&mut job, &text, heading, bold, italic, code, quote, link)
            }
            MdEvent::Code(text) => {
                append(&mut job, &text, heading, bold, italic, true, quote, link)
            }
            MdEvent::SoftBreak => append(&mut job, " ", heading, bold, italic, code, quote, link),
            MdEvent::HardBreak => append(&mut job, "\n", heading, bold, italic, code, quote, link),
            MdEvent::Rule => append(
                &mut job,
                "\n────────────────────\n",
                heading,
                bold,
                italic,
                code,
                quote,
                link,
            ),
            MdEvent::TaskListMarker(done) => append(
                &mut job,
                if done { "☑  " } else { "☐  " },
                heading,
                bold,
                italic,
                code,
                quote,
                link,
            ),
            MdEvent::Html(text) | MdEvent::InlineHtml(text) => {
                append(&mut job, &text, heading, bold, italic, code, quote, link)
            }
            _ => {}
        }
    }
    job
}

/// Layout del editor WYSIWYG. Conserva un carácter por cada carácter de origen para mantener
/// correctamente el cursor de egui, mientras los delimitadores Markdown se vuelven casi invisibles.
fn spec_edit_job(markdown: &str, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width.max(120.0);
    let mut fenced = false;
    for raw_line in markdown.split_inclusive('\n') {
        let (line, newline) = raw_line
            .strip_suffix('\n')
            .map_or((raw_line, ""), |s| (s, "\n"));
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            let f = spec_format(0.1, false, false, false, false, false);
            job.append(line, 0.0, f);
            fenced = !fenced;
        } else {
            let mut start = 0;
            let mut heading = 0.0;
            let mut quote = false;
            let mut code_line = fenced;
            if !fenced {
                let hashes = line.chars().take_while(|c| *c == '#').count();
                if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
                    start = hashes + 1;
                    heading = match hashes {
                        1 => 26.0,
                        2 => 21.0,
                        3 => 17.0,
                        _ => 15.0,
                    };
                    job.append(
                        &line[..start],
                        0.0,
                        spec_format(0.1, false, false, false, false, false),
                    );
                } else if line.starts_with("> ") {
                    start = 2;
                    quote = true;
                    job.append(
                        "│ ",
                        0.0,
                        spec_format(14.0, false, false, false, true, false),
                    );
                } else if ["- [ ] ", "- [x] ", "- [X] "]
                    .iter()
                    .any(|p| line.starts_with(p))
                {
                    start = 6;
                    let checked = line.starts_with("- [x] ") || line.starts_with("- [X] ");
                    job.append(
                        if checked { "☑     " } else { "☐     " },
                        0.0,
                        spec_format(14.0, false, false, false, false, false),
                    );
                } else if ["- ", "+ ", "* "].iter().any(|p| line.starts_with(p)) {
                    start = 2;
                    job.append(
                        "• ",
                        0.0,
                        spec_format(14.0, true, false, false, false, false),
                    );
                }
            }
            code_line |= fenced;
            append_spec_inline(&mut job, &line[start..], heading, quote, code_line);
        }
        if !newline.is_empty() {
            job.append(
                newline,
                0.0,
                spec_format(
                    if fenced { 12.5 } else { 14.0 },
                    false,
                    false,
                    fenced,
                    false,
                    false,
                ),
            );
        }
    }
    job
}

fn append_spec_inline(
    job: &mut egui::text::LayoutJob,
    text: &str,
    heading: f32,
    quote: bool,
    code_line: bool,
) {
    let mut bold = false;
    let mut italic = false;
    let mut strike = false;
    let mut inline_code = code_line;
    let mut at = 0;
    while at < text.len() {
        if text[at..].starts_with('[') {
            if let Some(close_label) = text[at + 1..].find("](") {
                let label_start = at + 1;
                let label_end = label_start + close_label;
                if let Some(close_url) = text[label_end + 2..].find(')') {
                    let end = label_end + 2 + close_url + 1;
                    job.append(
                        "[",
                        0.0,
                        spec_format(0.1, false, false, false, false, false),
                    );
                    job.append(
                        &text[label_start..label_end],
                        0.0,
                        spec_format(heading.max(14.0), true, false, false, quote, true),
                    );
                    job.append(
                        &text[label_end..end],
                        0.0,
                        spec_format(0.1, false, false, false, false, false),
                    );
                    at = end;
                    continue;
                }
            }
        }
        let marker = ["**", "__", "~~", "`", "*", "_"]
            .into_iter()
            .find(|m| text[at..].starts_with(m));
        if let Some(marker) = marker {
            job.append(
                marker,
                0.0,
                spec_format(0.1, false, false, false, false, false),
            );
            match marker {
                "**" | "__" => bold = !bold,
                "~~" => strike = !strike,
                "`" => inline_code = !inline_code,
                _ => italic = !italic,
            }
            at += marker.len();
        } else {
            let next = ["**", "__", "~~", "`", "*", "_"]
                .into_iter()
                .filter_map(|m| text[at..].find(m).map(|n| at + n))
                .min()
                .unwrap_or(text.len());
            let mut f = spec_format(
                if heading > 0.0 {
                    heading
                } else if inline_code {
                    12.5
                } else {
                    14.0
                },
                bold || heading > 0.0,
                italic,
                inline_code,
                quote,
                false,
            );
            if strike {
                f.strikethrough = egui::Stroke::new(1.0, f.color);
            }
            job.append(&text[at..next], 0.0, f);
            at = next;
        }
    }
}

// ---------- Notas adhesivas ----------

/// Colores de las notas, como la paleta de stickies de FigJam.
const STICKY_COLORS: [(&str, [u8; 4]); 8] = [
    ("Amarillo", [255, 217, 102, 255]),
    ("Naranja", [255, 194, 138, 255]),
    ("Verde", [179, 239, 189, 255]),
    ("Turquesa", [181, 232, 240, 255]),
    ("Azul", [168, 218, 255, 255]),
    ("Morado", [215, 194, 255, 255]),
    ("Rosa", [255, 194, 236, 255]),
    ("Gris", [230, 230, 230, 255]),
];
const STICKY_PAD: f32 = 16.0;
/// Tamaños de letra que se prueban (de mayor a menor) hasta que el texto cabe en la nota.
const STICKY_FONT_SIZES: [f32; 9] = [22.0, 19.0, 17.0, 15.0, 14.0, 13.0, 12.0, 11.0, 10.0];
/// Tamaño de la esquina doblada, como fracción del lado de la nota.
const STICKY_FOLD: f32 = 0.13;

/// Tamaño de letra (a 100 %) con el que `text` cabe en una nota de lado `side`, como en FigJam.
fn sticky_font_size(fonts: &mut egui::epaint::text::FontsView<'_>, text: &str, side: f32) -> f32 {
    let inner = side - 2.0 * STICKY_PAD;
    for size in STICKY_FONT_SIZES {
        let job = sticky_job(text, size, inner, 1.0);
        if fonts.layout_job(job).size().y <= inner {
            return size;
        }
    }
    STICKY_FONT_SIZES[STICKY_FONT_SIZES.len() - 1]
}

fn sticky_job(text: &str, size: f32, inner: f32, z: f32) -> egui::text::LayoutJob {
    egui::text::LayoutJob::simple(text.to_owned(), font(size * z, W::Medium), LABEL, inner * z)
}

/// Pinta el papel de la nota en el rectángulo de pantalla `r`: sombra suave, color y la esquina
/// inferior derecha doblada hacia arriba, como una nota de papel real.
fn paint_sticky_paper(p: &egui::Painter, r: Rect, color: [u8; 4], z: f32, ghost: bool) {
    let fold = r.width() * STICKY_FOLD;
    let fill = to_color(color);
    let fill = if ghost { fill.gamma_multiply(0.55) } else { fill };
    if !ghost {
        let shadow = egui::epaint::Shadow {
            offset: [0, (4.0 * z).round().clamp(0.0, 127.0) as i8],
            blur: (14.0 * z).round().clamp(0.0, 255.0) as u8,
            spread: 0,
            color: Color32::from_black_alpha(32),
        };
        // La sombra no llega a la esquina doblada (el papel se levanta ahí).
        let shadow_rect = Rect::from_min_max(r.min, r.max - vec2(fold * 0.35, fold * 0.35));
        p.add(shadow.as_shape(shadow_rect, 2.0 * z));
    }
    // Papel con la esquina cortada en diagonal.
    let a = pos2(r.right(), r.bottom() - fold);
    let b = pos2(r.right() - fold, r.bottom());
    p.add(egui::Shape::convex_polygon(
        vec![r.left_top(), r.right_top(), a, b, r.left_bottom()],
        fill,
        egui::Stroke::NONE,
    ));
    // Solapa doblada: triángulo un poco más oscuro, con sombra fina bajo el pliegue.
    let inner = pos2(r.right() - fold, r.bottom() - fold);
    if !ghost {
        p.add(egui::Shape::convex_polygon(
            vec![a + vec2(-fold * 0.08, fold * 0.08), inner + vec2(fold * 0.1, fold * 0.18), b + vec2(-fold * 0.08, fold * 0.08)],
            Color32::from_black_alpha(26),
            egui::Stroke::NONE,
        ));
    }
    let flap = Color32::from_rgba_unmultiplied(
        (color[0] as f32 * 0.86) as u8,
        (color[1] as f32 * 0.86) as u8,
        (color[2] as f32 * 0.86) as u8,
        if ghost { 140 } else { 255 },
    );
    p.add(egui::Shape::convex_polygon(vec![a, inner, b], flap, egui::Stroke::NONE));
    // Brillo en el borde del pliegue.
    p.line_segment([a, b], egui::Stroke::new((0.8 * z).max(0.5), Color32::from_white_alpha(70)));
}

/// Dos Esc separados por menos de esto salen del spec.
const DOUBLE_ESC_SECS: f64 = 0.5;

/// Alto de la barra de estado del spec (a 100 %).
const SPEC_STATUS_H: f32 = 22.0;

/// Rectángulo (en pantalla) de la lualine: pegada al borde inferior del cuadro de spec `card`.
fn spec_status_rect(card: Rect, z: f32) -> Rect {
    Rect::from_min_max(
        pos2(card.left() + 12.0 * z, card.bottom() - (SPEC_STATUS_H + 10.0) * z),
        pos2(card.right() - 12.0 * z, card.bottom() - 10.0 * z),
    )
}

/// Modo que muestra la barra de estado y su color (colores del sistema de Apple).
fn spec_mode(vim: bool, insert: bool) -> (&'static str, Color32) {
    match (vim, insert) {
        (true, true) => ("INSERT", Color32::from_rgb(52, 199, 89)),
        (true, false) => ("NORMAL", ACCENT),
        (false, _) => ("EDIT", Color32::from_rgb(175, 82, 222)),
    }
}

/// Posición del cursor como en lualine: `línea:columna` (desde 1).
fn spec_position(text: &str, cursor: usize) -> String {
    let before: String = text.chars().take(cursor).collect();
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    format!("{line}:{col}")
}

/// Lualine al estilo LunarVim: plana, sin separadores de flecha. A la izquierda el bloque del
/// modo y el archivo; a la derecha el tipo de archivo, `línea:columna` y la barra de progreso.
/// `progress` va de 0 (inicio) a 1 (final). Devuelve el rectángulo del bloque del modo.
fn paint_statusline(
    p: &egui::Painter,
    bar: Rect,
    mode: &str,
    mode_color: Color32,
    title: &str,
    position: &str,
    progress: f32,
    z: f32,
) -> Rect {
    // Colores del sistema de Apple: systemGray6 de fondo, etiquetas secundaria y terciaria.
    let bg = Color32::from_rgb(242, 242, 247);
    let fg = SECONDARY;
    let dim = TERTIARY;
    let mono = egui::FontId::monospace(10.5 * z);
    let radius = 4.0 * z;
    let pad = 8.0 * z;
    p.rect_filled(bar, radius, bg);

    // Modo: bloque de color con el texto en negrita blanca.
    let mode_font = egui::FontId::new(10.5 * z, egui::FontFamily::Name("tn-b".into()));
    let mode_w = p.layout_no_wrap(mode.to_owned(), mode_font.clone(), Color32::WHITE).size().x + 2.0 * pad;
    let block = Rect::from_min_size(bar.min, vec2(mode_w, bar.height()));
    p.rect_filled(block, egui::CornerRadius { nw: radius as u8, sw: radius as u8, ne: 0, se: 0 }, mode_color);
    p.text(block.center(), egui::Align2::CENTER_CENTER, mode, mode_font, Color32::WHITE);

    // Derecha, de fuera hacia dentro: progreso, posición y tipo de archivo.
    let mut x = bar.right() - pad;
    let track = Rect::from_min_max(pos2(x - 5.0 * z, bar.top() + 4.0 * z), pos2(x, bar.bottom() - 4.0 * z));
    p.rect_filled(track, 1.5 * z, dim.gamma_multiply(0.35));
    let thumb_h = (track.height() * 0.35).max(2.0);
    let thumb_y = track.top() + (track.height() - thumb_h) * progress.clamp(0.0, 1.0);
    p.rect_filled(
        Rect::from_min_size(pos2(track.left(), thumb_y), vec2(track.width(), thumb_h)),
        1.5 * z,
        mode_color,
    );
    x = track.left() - pad;
    for (text, color) in [(position, fg), ("markdown", dim)] {
        let g = p.layout_no_wrap(text.to_owned(), mono.clone(), color);
        let w = g.size().x;
        p.galley(pos2(x - w, bar.center().y - g.size().y / 2.0), g, color);
        x -= w + 2.0 * pad;
    }

    // Archivo (título), recortado para no pisar la parte derecha.
    let name = if title.trim().is_empty() { "sin-titulo.md".to_owned() } else { format!("{}.md", title.trim()) };
    let left = block.right() + pad;
    let clip = Rect::from_min_max(pos2(left, bar.top()), pos2(x + pad, bar.bottom()));
    p.with_clip_rect(clip.intersect(p.clip_rect())).text(
        pos2(left, bar.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        mono,
        fg,
    );
    block
}

/// Posición relativa del cursor en el documento (0 = inicio, 1 = final), para la barra de progreso.
fn spec_progress(text: &str, cursor: usize) -> f32 {
    let total = text.matches('\n').count();
    if total == 0 {
        return 0.0;
    }
    let line = text.chars().take(cursor).filter(|c| *c == '\n').count();
    line as f32 / total as f32
}

fn spec_source_id(id: u64) -> egui::Id {
    egui::Id::unique(("spec_markdown_source", id))
}

fn spec_cursor(ctx: &egui::Context, id: egui::Id) -> usize {
    egui::text_edit::TextEditState::load(ctx, id)
        .and_then(|s| s.cursor.char_range())
        .and_then(|r| r.single())
        .map_or(0, |c| c.index.0)
}

fn set_spec_cursor(ctx: &egui::Context, id: egui::Id, index: usize) {
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text_selection::CCursorRange::one(
            egui::text::CCursor::new(index),
        )));
    state.store(ctx, id);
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
    let t = if len_sq > 0.0 {
        ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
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

fn element_hit(e: &Element, h: Vec2, p: Pos2, tol: f32) -> bool {
    match &e.body {
        Body::Section { .. } => e.bbox(h).contains(p),
        Body::Text { .. }
        | Body::Image { .. }
        | Body::Artistic { .. }
        | Body::Spec { .. }
        | Body::Sticky { .. } => {
            e.bbox(h).expand(2.0).contains(p)
        }
        Body::Ink { points, width, .. } => ink_hit(points, *width, p, tol),
        Body::Shape(s) => {
            let near = rough::distance_to_outline(s, p) <= tol + s.style.width;
            let on_line_label = s.kind.is_linear() && !s.label.is_empty() && rough::path_midpoint(s).distance(p) <= 18.0 + tol;
            near || on_line_label
                || ((s.style.background.is_some() || !s.label.is_empty()) && !s.kind.is_linear() && rough::contains(s, p))
        }
    }
}

/// Asas de redimensionado; `pad` separa las asas de la caja (en unidades de página).
fn handles(e: &Element, h: Vec2, pad: f32) -> Vec<(Handle, Pos2)> {
    match &e.body {
        Body::Shape(s) if s.kind.is_linear() => {
            vec![
                (Handle::Start, pos2(s.a[0], s.a[1])),
                (Handle::End, pos2(s.b[0], s.b[1])),
            ]
        }
        _ => {
            let r = e.bbox(h).expand(pad);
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
                    Body::Image { .. } | Body::Artistic { .. } | Body::Spec { .. } | Body::Sticky { .. } => {
                        hd.is_corner()
                    }
                    _ => true,
                })
                .collect()
        }
    }
}

// ---------- Etiquetas de figuras ----------

/// Mapa conceptual: separación entre un nodo y sus hijos, y ancho de los nodos nuevos.
const MIND_GAP_X: f32 = 90.0;
const MIND_GAP_Y: f32 = 24.0;
const MIND_NODE_WIDTH: f32 = 220.0;

/// Margen interior de la etiqueta respecto a la caja de la figura.
const LABEL_PAD: f32 = 10.0;

/// Ancho útil para la etiqueta: el rombo y la elipse dejan menos sitio que el rectángulo.
fn label_wrap(s: &Shape, box_w: f32, z: f32) -> f32 {
    let k = match s.kind {
        ShapeKind::Diamond => 0.55,
        ShapeKind::Ellipse => 0.72,
        _ => 1.0,
    };
    (box_w * k - 2.0 * LABEL_PAD * z).max(20.0 * z)
}

/// Ancho máximo del texto de una flecha o línea (a 100 %).
const LINE_LABEL_WIDTH: f32 = 200.0;
/// Separación entre el texto de una flecha y los extremos cortados de la línea.
const LINE_LABEL_GAP: Vec2 = vec2(6.0, 3.0);

/// Centro (en pantalla) y ancho de caja de la etiqueta de una figura: el centro de la caja en
/// figuras cerradas, y la mitad del recorrido en flechas y líneas.
fn label_anchor(e: &Element, s: &Shape, ts: TSTransform, z: f32) -> (Pos2, f32) {
    if s.kind.is_linear() {
        (ts * rough::path_midpoint(s), (LINE_LABEL_WIDTH + 2.0 * LABEL_PAD) * z)
    } else {
        let r = ts * e.bbox(Vec2::ZERO);
        (r.center(), r.width())
    }
}

fn label_color(s: &Shape) -> Color32 {
    rough::rgba(s.style.stroke, s.style.opacity)
}

/// Etiqueta centrada; `box_w` es el ancho de la figura en pantalla.
fn label_job(text: &str, s: &Shape, box_w: f32, z: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        font(TEXT_SIZE * z, W::Medium),
        label_color(s),
        label_wrap(s, box_w, z),
    );
    job.halign = egui::Align::Center;
    job
}

// ---------- Conectores ----------

/// Separación entre el extremo de un conector y el contorno del elemento al que está pegado.
const CONNECT_GAP: f32 = 6.0;
/// Distancia de los puntos de conexión al borde del elemento (en pantalla).
const DOT_OFFSET: f32 = 16.0;

/// ¿Se puede pegar un conector a este elemento? (figuras cerradas, texto e imágenes).
fn bindable(e: &Element) -> bool {
    match &e.body {
        Body::Shape(s) => !s.kind.is_linear(),
        Body::Ink { .. } | Body::Section { .. } => false,
        _ => true,
    }
}

/// Tramo recto con el que un conector sale o entra perpendicular a un lado (además de `CONNECT_GAP`).
const CONNECT_STUB: f32 = 18.0;
/// Margen que la ruta deja alrededor de los elementos que esquiva.
const CONNECT_CLEARANCE: f32 = 12.0;

/// Lados (normales hacia fuera) por los que se unen dos cajas, como en FigJam: en horizontal si
/// están más separadas a lo ancho que a lo alto, y en vertical si no. Una caja de tamaño cero
/// representa un extremo suelto.
fn pick_sides(ra: Rect, rb: Rect) -> (Vec2, Vec2) {
    let gap_x = (rb.left() - ra.right()).max(ra.left() - rb.right());
    let gap_y = (rb.top() - ra.bottom()).max(ra.top() - rb.bottom());
    let d = rb.center() - ra.center();
    let n = if gap_x >= gap_y {
        vec2(if d.x >= 0.0 { 1.0 } else { -1.0 }, 0.0)
    } else {
        vec2(0.0, if d.y >= 0.0 { 1.0 } else { -1.0 })
    };
    (n, -n)
}

/// Punto medio del lado de `r` con normal `n`, separado `gap` hacia fuera.
fn port(r: Rect, n: Vec2, gap: f32) -> Pos2 {
    r.center() + vec2(n.x * (r.width() / 2.0 + gap), n.y * (r.height() / 2.0 + gap))
}

/// Quita puntos repetidos y los intermedios de tramos rectos.
fn compact_path(pts: Vec<Pos2>) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = Vec::with_capacity(pts.len());
    for p in pts {
        if out.last().is_some_and(|q| q.distance(p) < 0.5) {
            continue;
        }
        if out.len() >= 2 {
            let n = out.len();
            let (u, v) = (out[n - 1] - out[n - 2], p - out[n - 1]);
            if (u.x * v.y - u.y * v.x).abs() < 0.01 && u.dot(v) > 0.0 {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

/// Ruta en ángulo recto de un conector. Los extremos pegados (`na`/`nb` = normal del lado) salen
/// con un tramo perpendicular, así la punta de flecha siempre apunta hacia la figura.
fn connector_route(a: Pos2, na: Option<Vec2>, b: Pos2, nb: Option<Vec2>, obstacles: &[Rect]) -> Vec<Pos2> {
    // Lados enfrentados y muy juntos: una «Z» simple entre los dos lados.
    if let (Some(na), Some(nb)) = (na, nb) {
        let along = (b - a).dot(na);
        if na == -nb && along < 2.0 * CONNECT_STUB + 2.0 * CONNECT_CLEARANCE {
            return compact_path(if na.x != 0.0 {
                let mx = (a.x + b.x) / 2.0;
                vec![a, pos2(mx, a.y), pos2(mx, b.y), b]
            } else {
                let my = (a.y + b.y) / 2.0;
                vec![a, pos2(a.x, my), pos2(b.x, my), b]
            });
        }
    }
    let sa = na.map_or(a, |n| a + n * CONNECT_STUB);
    let sb = nb.map_or(b, |n| b + n * CONNECT_STUB);
    let mut path = vec![a];
    path.extend(rough::route_orthogonal(sa, sb, obstacles, CONNECT_CLEARANCE));
    path.push(b);
    compact_path(path)
}

/// Puntos de conexión (arriba, derecha, abajo, izquierda) alrededor de una caja.
fn connection_dots(r: Rect, offset: f32) -> [Pos2; 4] {
    let c = r.center();
    [
        pos2(c.x, r.top() - offset),
        pos2(r.right() + offset, c.y),
        pos2(c.x, r.bottom() + offset),
        pos2(r.left() - offset, c.y),
    ]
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
        let s = (d.x.abs() / start.width())
            .max(d.y.abs() / start.height())
            .max(0.02);
        let corner = anchor
            + vec2(
                start.width() * s * d.x.signum(),
                start.height() * s * d.y.signum(),
            );
        return Rect::from_two_pos(anchor, corner);
    }
    Rect::from_two_pos(r.min, r.max)
}

// ---------- Fondo de hoja ----------

fn paint_background(painter: &egui::Painter, bg: Background, rect: Rect, clip: Rect, z: f32) {
    let vis = rect.intersect(clip);
    if !vis.is_positive() {
        return;
    }
    let first =
        |step: f32, from: f32, start: f32| start + ((from - start) / step).floor().max(0.0) * step;
    match bg {
        Background::None => {}
        Background::Lines => {
            let step = 30.0 * z;
            let col = Color32::from_rgb(222, 230, 240);
            let mut y = first(step, vis.top(), rect.top() + 14.0 * z);
            while y <= vis.bottom() {
                painter.hline(vis.x_range(), y, egui::Stroke::new(1.0, col));
                y += step;
            }
        }
        Background::Dots => {
            let step = 22.0 * z;
            let col = Color32::from_rgb(198, 200, 208);
            let mut y = first(step, vis.top(), rect.top() + 11.0 * z);
            while y <= vis.bottom() {
                let mut x = first(step, vis.left(), rect.left() + 11.0 * z);
                while x <= vis.right() {
                    painter.circle_filled(pos2(x, y), (1.1 * z).max(0.6), col);
                    x += step;
                }
                y += step;
            }
        }
        Background::Grid => {
            let step = 22.0 * z;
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
    z: f32,
    color: Option<[u8; 4]>,
) -> PaintedText {
    let composed = richtext::compose(text, true);
    let mut job = composed.job;
    scale_job(&mut job, z);
    recolor(&mut job, color);
    job.wrap.max_width = (width - 2.0 * TEXT_PAD.x) * z;
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let text_pos = top_left + TEXT_PAD * z;
    painter.galley(text_pos, galley.clone(), richtext::INK);

    let mut boxes = Vec::new();
    for (pc, raw, done) in composed.boxes {
        let r = galley
            .pos_from_cursor(egui::text::CCursor::new(pc))
            .translate(text_pos.to_vec2());
        let center = pos2(r.left() + 8.0 * z, r.center().y);
        if done {
            painter.circle_filled(center, 8.0 * z, ACCENT);
            let pts = vec![
                center + vec2(-3.5, 0.2) * z,
                center + vec2(-1.0, 2.8) * z,
                center + vec2(3.8, -2.6) * z,
            ];
            painter.add(egui::Shape::line(
                pts,
                egui::Stroke::new(1.8 * z, Color32::WHITE),
            ));
        } else {
            painter.circle_stroke(center, 7.5 * z, egui::Stroke::new(1.3 * z, TERTIARY));
        }
        boxes.push((
            Rect::from_center_size(center, vec2(18.0, 18.0) * z),
            raw,
            done,
        ));
    }
    // Enlaces: un rectángulo por carácter (sirve aunque el enlace ocupe varias líneas).
    let mut links = Vec::new();
    for (range, url) in composed.links {
        for k in range {
            let a = galley.pos_from_cursor(egui::text::CCursor::new(k));
            let b = galley.pos_from_cursor(egui::text::CCursor::new(k + 1));
            if (a.top() - b.top()).abs() < 0.5 && b.left() > a.left() {
                let r = Rect::from_min_max(a.min, pos2(b.left(), a.bottom()));
                links.push((r.translate(text_pos.to_vec2()), url.clone()));
            }
        }
    }
    PaintedText { galley, map: composed.map, boxes, links }
}

struct PaintedText {
    galley: Arc<egui::Galley>,
    map: Vec<usize>,
    boxes: Vec<(Rect, usize, bool)>,
    /// Rectángulos (en pantalla) de los enlaces y su dirección.
    links: Vec<(Rect, String)>,
}

/// Cambia el color de la tinta normal de un texto compuesto (los enlaces, marcas atenuadas y
/// tareas hechas conservan el suyo).
fn recolor(job: &mut egui::text::LayoutJob, color: Option<[u8; 4]>) {
    let Some(c) = color else { return };
    let c = to_color(c);
    for sec in &mut job.sections {
        let f = &mut sec.format;
        if f.color == richtext::INK {
            f.color = c;
            if f.underline.color == richtext::INK {
                f.underline.color = c;
            }
            if f.strikethrough.color == richtext::INK {
                f.strikethrough.color = c;
            }
        }
    }
}

fn paint_ink(
    painter: &egui::Painter,
    points: &[[f32; 2]],
    color: [u8; 4],
    width: f32,
    ts: TSTransform,
) {
    let pts: Vec<Pos2> = points.iter().map(|p| ts * pos2(p[0], p[1])).collect();
    paint_polyline(painter, pts, to_color(color), width * ts.scaling);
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
    ctx.input_mut(|i| {
        table
            .iter()
            .find(|(k, _)| i.consume_shortcut(k))
            .map(|(_, f)| *f)
    })
}

enum StyleChange {
    Stroke([u8; 4]),
    Background(Option<[u8; 4]>),
    Fill(Fill),
    Width(f32),
    Dash(Dash),
    Rough(u8),
    Opacity(u8),
    /// Tamaño de letra del texto artístico.
    FontSize(f32),
    Bold(bool),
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
            .filter(|e| !matches!(e.body, Body::Section { .. }))
            .find(|e| element_hit(e, self.cv.th(e.id), p, 6.0 / self.cv.zoom))
            .or_else(|| {
                self.page().elements.iter().rev().find(|e| {
                    matches!(e.body, Body::Section { .. })
                        && element_hit(e, self.cv.th(e.id), p, 0.0)
                })
            })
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

    fn expanded_selection(&self) -> Vec<u64> {
        let mut ids = self.cv.selection.clone();
        for e in &self.page().elements {
            if ids.contains(&e.id) {
                if let Body::Section { members, .. } = &e.body {
                    ids.extend(members.iter().copied());
                }
            }
        }
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    fn handle_at(&self, p: Pos2) -> Option<(Handle, Element)> {
        let [id] = self.cv.selection[..] else {
            return None;
        };
        let e = self.page().elements.iter().find(|e| e.id == id)?;
        let z = self.cv.zoom;
        handles(e, self.cv.th(id), 5.0 / z)
            .into_iter()
            .find(|(_, hp)| hp.distance(p) <= 7.0 / z)
            .map(|(h, _)| (h, e.clone()))
    }

    /// Empieza a editar un texto, con el cursor en `raw` (índice de carácter crudo).
    fn begin_edit(&mut self, ctx: &egui::Context, id: u64, raw: usize) {
        self.checkpoint();
        let mut state = egui::text_edit::TextEditState::default();
        state
            .cursor
            .set_char_range(Some(egui::text_selection::CCursorRange::one(
                egui::text::CCursor::new(raw),
            )));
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
                let c = v.galley.cursor_from_pos((p - v.text_pos) * v.zoom).index.0;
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
                pos: [
                    (p.x - TEXT_PAD.x).max(0.0),
                    (p.y - TEXT_SIZE * 0.6).max(0.0),
                ],
                width: BLOCK_WIDTH,
                text: String::new(),
                color: None,
            },
        });
        self.cv.undo.pop(); // `begin_edit` vuelve a guardar; el punto de deshacer es antes de crear.
        self.begin_edit(ctx, id, 0);
        self.dirty = true;
    }

    /// Crea un texto artístico. Si se arrastró, el alto del arrastre es el tamaño de la letra
    /// (como en Affinity); con un clic se usa el último tamaño y el clic marca la línea base.
    fn create_artistic(&mut self, ctx: &egui::Context, start: Pos2, end: Pos2) {
        let dragged = (end.y - start.y).abs();
        let (size, top) = if dragged < 6.0 {
            (self.cv.art_size, start.y - self.cv.art_size * 0.9)
        } else {
            (
                dragged.clamp(ARTISTIC_MIN, ARTISTIC_MAX),
                start.y.min(end.y),
            )
        };
        self.cv.art_size = size;
        self.checkpoint();
        let id = self.new_id();
        let (color, bold) = (self.cv.style.stroke, self.cv.art_bold);
        self.page_mut().elements.push(Element {
            id,
            body: Body::Artistic {
                pos: [(start.x - TEXT_PAD.x).max(0.0), (top - TEXT_PAD.y).max(0.0)],
                size,
                text: String::new(),
                color,
                bold,
            },
        });
        self.cv.undo.pop(); // `begin_edit` vuelve a guardar; el punto de deshacer es antes de crear.
        self.begin_edit(ctx, id, 0);
        self.dirty = true;
        if !self.cv.locked {
            self.cv.tool = Tool::Select;
        }
    }

    /// Pone una nota adhesiva centrada en `at` y la deja lista para escribir.
    fn create_sticky(&mut self, ctx: &egui::Context, at: Pos2) {
        self.checkpoint();
        let id = self.new_id();
        let half = STICKY_SIZE / 2.0;
        let color = self.cv.sticky_color;
        self.page_mut().elements.push(Element {
            id,
            body: Body::Sticky {
                pos: [(at.x - half).max(0.0), (at.y - half).max(0.0)],
                size: STICKY_SIZE,
                text: String::new(),
                color,
            },
        });
        self.cv.undo.pop(); // `begin_edit` vuelve a guardar; el punto de deshacer es antes de crear.
        self.begin_edit(ctx, id, 0);
        self.dirty = true;
        if !self.cv.locked {
            self.cv.tool = Tool::Select;
        }
    }

    fn edit_sticky(&mut self, ctx: &egui::Context, id: u64) {
        let end = match self.page().elements.iter().find(|e| e.id == id) {
            Some(Element { body: Body::Sticky { text, .. }, .. }) => text.chars().count(),
            _ => return,
        };
        self.begin_edit(ctx, id, end);
    }

    /// Editor de una nota: el texto se escribe dentro y la letra se reduce para que quepa.
    /// A diferencia del texto normal, la nota no se borra si queda vacía.
    fn sticky_editor(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, id: u64) {
        let tid = te_id(id);
        if ctx.memory(|m| m.has_focus(tid)) {
            self.active_block = Some(id);
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                ctx.memory_mut(|m| m.surrender_focus(tid));
                self.cv.selection = vec![id];
            }
        }
        let focus_now = self.focus_block == Some(id);
        let (ts, z) = (self.cv.ts(), self.cv.zoom);
        let Some(Element { body: Body::Sticky { pos, size, text, .. }, .. }) = self.page_mut().get_mut(id) else {
            return;
        };
        let side = *size;
        let r = ts * Rect::from_min_size(pos2(pos[0], pos[1]), vec2(side, side));
        let inner = side - 2.0 * STICKY_PAD;
        let fs = ui.fonts_mut(|f| sticky_font_size(f, text, side));
        let body = Rect::from_min_size(r.min + vec2(STICKY_PAD, STICKY_PAD) * z, vec2(inner, inner) * z);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        child.set_clip_rect(body.expand(STICKY_PAD * z * 0.5).intersect(ui.clip_rect()));
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
            ui.fonts_mut(|f| f.layout_job(sticky_job(buf.as_str(), fs, inner, z)))
        };
        let resp = child.add(
            egui::TextEdit::multiline(text)
                .id(tid)
                .frame(egui::Frame::NONE)
                .font(font(fs * z, W::Medium))
                .text_color(LABEL)
                .desired_width(inner * z)
                .desired_rows(1)
                .lock_focus(true)
                .layouter(&mut layouter),
        );
        if resp.changed() {
            self.dirty = true;
        }
        if focus_now {
            resp.request_focus();
            self.focus_block = None;
        }
        if resp.lost_focus() {
            self.active_block = None;
        }
    }

    /// Notas seleccionadas.
    fn selected_stickies(&self) -> Vec<u64> {
        self.page()
            .elements
            .iter()
            .filter(|e| e.is_sticky() && self.cv.selection.contains(&e.id))
            .map(|e| e.id)
            .collect()
    }

    /// Barra de colores de las notas, sobre la paleta: para la próxima nota o para las seleccionadas.
    fn sticky_bar(&mut self, ctx: &egui::Context, view: Rect) {
        let anchor = if self.cv.palette_rect.is_positive() {
            self.cv.palette_rect.center_top() - vec2(0.0, 8.0)
        } else {
            view.center_bottom() - vec2(0.0, 80.0)
        };
        let selected = self.selected_stickies();
        let current = selected
            .first()
            .and_then(|id| self.page().elements.iter().find(|e| e.id == *id))
            .and_then(|e| match &e.body {
                Body::Sticky { color, .. } => Some(*color),
                _ => None,
            })
            .unwrap_or(self.cv.sticky_color);
        let mut pick = None;
        egui::Area::new(egui::Id::unique("sticky_bar"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .show(ctx, |ui| {
                floating_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(3.0, 2.0);
                        for (name, c) in STICKY_COLORS {
                            let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                            let sq = Rect::from_center_size(rect.center(), vec2(20.0, 20.0));
                            if c == current {
                                ui.painter().rect_stroke(sq.expand(3.0), 6.0, egui::Stroke::new(2.0, ACCENT), egui::StrokeKind::Outside);
                            }
                            ui.painter().rect_filled(sq, 4.0, to_color(c));
                            ui.painter().rect_stroke(sq, 4.0, egui::Stroke::new(1.0, Color32::from_black_alpha(20)), egui::StrokeKind::Inside);
                            if resp.on_hover_text(name).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                pick = Some(c);
                            }
                        }
                    });
                });
            });
        let Some(c) = pick else { return };
        self.cv.sticky_color = c;
        if !selected.is_empty() {
            self.checkpoint();
            for id in selected {
                if let Some(Element { body: Body::Sticky { color, .. }, .. }) = self.page_mut().get_mut(id) {
                    *color = c;
                }
            }
            self.dirty = true;
        }
    }

    fn create_spec(&mut self, at: Pos2) {
        self.checkpoint();
        let id = self.new_id();
        self.page_mut().elements.push(Element {
            id,
            body: Body::Spec {
                pos: [at.x, at.y],
                size: [520.0, 620.0],
                title: "New spec".into(),
                markdown: "# Overview\n\nCapture the context and decisions for this work.\n\n## Goals\n\n- What are we trying to achieve?\n- Who is this for?\n\n## Open questions\n\n- What still needs to be decided?\n".into(),
                vim_mode: false,
            },
        });
        self.cv.selection = vec![id];
        self.cv.editing_spec = Some(id);
        self.cv.spec_edit_checkpointed = false;
        self.cv.spec_focus_pending = true;
        self.dirty = true;
        if !self.cv.locked {
            self.cv.tool = Tool::Select;
        }
    }

    pub fn insert_spec_document(&mut self, title: String, markdown: String, at: Pos2) {
        self.checkpoint();
        let id = self.new_id();
        self.page_mut().elements.push(Element {
            id,
            body: Body::Spec {
                pos: [at.x, at.y],
                size: [520.0, 620.0],
                title,
                markdown,
                vim_mode: false,
            },
        });
        self.cv.selection = vec![id];
        self.cv.tool = Tool::Select;
        self.dirty = true;
    }

    /// Texto artístico de la selección (o el último editado) cuyo estilo muestra el panel.
    fn artistic_target(&self) -> Option<u64> {
        let is_art = |id: u64| {
            self.page()
                .elements
                .iter()
                .any(|e| e.id == id && e.is_artistic())
        };
        self.cv
            .selection
            .iter()
            .copied()
            .find(|id| is_art(*id))
            .or(self.active_block.filter(|id| is_art(*id)))
    }

    /// Figura cerrada (la de más arriba) que contiene `p`, aunque no tenga relleno.
    fn label_target(&self, p: Pos2) -> Option<u64> {
        self.page()
            .elements
            .iter()
            .rev()
            .find(|e| matches!(&e.body, Body::Shape(s) if !s.kind.is_linear() && rough::contains(s, p)))
            .map(|e| e.id)
    }

    /// Empieza a escribir la etiqueta de una figura, con el cursor al final.
    fn edit_label(&mut self, ctx: &egui::Context, id: u64) {
        let end = match self.page().elements.iter().find(|e| e.id == id) {
            Some(Element { body: Body::Shape(s), .. }) => s.label.chars().count(),
            _ => return,
        };
        self.begin_edit(ctx, id, end);
    }

    /// Elemento (el de más arriba) al que se pegaría un conector soltado en `p`.
    fn bind_target(&self, p: Pos2, exclude: u64) -> Option<u64> {
        let tol = 6.0 / self.cv.zoom;
        self.page()
            .elements
            .iter()
            .rev()
            .find(|e| {
                e.id != exclude && bindable(e) && e.bbox(self.cv.th(e.id)).expand(tol).contains(p)
            })
            .map(|e| e.id)
    }

    /// Elemento cuyos puntos de conexión se muestran con el puntero en `p`, y esos puntos.
    fn dot_target(&self, p: Pos2) -> Option<(u64, [Pos2; 4])> {
        let off = DOT_OFFSET / self.cv.zoom;
        self.page()
            .elements
            .iter()
            .rev()
            .filter(|e| bindable(e))
            .map(|e| (e.id, e.bbox(self.cv.th(e.id))))
            .find(|(_, r)| r.expand(off + 8.0 / self.cv.zoom).contains(p))
            .map(|(id, r)| (id, connection_dots(r, off)))
    }

    /// Recoloca los extremos pegados de los conectores para que sigan a sus elementos.
    /// Si el elemento ya no existe, el extremo se suelta y se queda donde estaba.
    fn update_connectors(&mut self) {
        let page = self.page();
        let find = |id: u64| page.elements.iter().find(|e| e.id == id && bindable(e));
        let mut updates = Vec::new();
        for (i, e) in page.elements.iter().enumerate() {
            let Body::Shape(s) = &e.body else { continue };
            if !s.kind.is_linear() {
                continue;
            }
            if s.bind_a.is_none() && s.bind_b.is_none() {
                if !s.route.is_empty() {
                    updates.push((
                        i,
                        pos2(s.a[0], s.a[1]),
                        pos2(s.b[0], s.b[1]),
                        None,
                        None,
                        Vec::new(),
                    ));
                }
                continue;
            }
            let (ea, eb) = (s.bind_a.and_then(find), s.bind_b.and_then(find));
            let (fa, fb) = (pos2(s.a[0], s.a[1]), pos2(s.b[0], s.b[1]));
            let (ra, rb) = (
                ea.map(|x| x.bbox(self.cv.th(x.id))),
                eb.map(|x| x.bbox(self.cv.th(x.id))),
            );
            let (na, nb) = pick_sides(
                ra.unwrap_or(Rect::from_center_size(fa, Vec2::ZERO)),
                rb.unwrap_or(Rect::from_center_size(fb, Vec2::ZERO)),
            );
            let a = ra.map_or(fa, |r| port(r, na, CONNECT_GAP));
            let b = rb.map_or(fb, |r| port(r, nb, CONNECT_GAP));
            let (ba, bb) = (ea.map(|x| x.id), eb.map(|x| x.id));
            // Se esquivan todos los elementos, también los dos que une (la ruta no los cruza).
            let obstacles: Vec<Rect> = page
                .elements
                .iter()
                .filter(|other| other.id != e.id && bindable(other))
                .map(|other| other.bbox(self.cv.th(other.id)))
                .collect();
            let route: Vec<[f32; 2]> = connector_route(a, ra.map(|_| na), b, rb.map(|_| nb), &obstacles)
                .into_iter()
                .map(|p| [p.x, p.y])
                .collect();
            if a.distance(fa) > 0.01
                || b.distance(fb) > 0.01
                || ba != s.bind_a
                || bb != s.bind_b
                || route != s.route
            {
                updates.push((i, a, b, ba, bb, route));
            }
        }
        if updates.is_empty() {
            return;
        }
        let page = self.page_mut();
        for (i, a, b, ba, bb, route) in updates {
            if let Body::Shape(s) = &mut page.elements[i].body {
                s.a = [a.x, a.y];
                s.b = [b.x, b.y];
                s.bind_a = ba;
                s.bind_b = bb;
                s.route = route;
            }
        }
        self.dirty = true;
    }

    /// Empieza un conector desde un punto de conexión de `from`, como en FigJam.
    fn start_connector(&mut self, from: u64, dot: Pos2, l: Pos2) {
        self.checkpoint();
        let id = self.new_id();
        let style = Style {
            rough: 0,
            ..self.cv.style
        };
        let shape = Shape {
            kind: ShapeKind::Arrow,
            a: [dot.x, dot.y],
            b: [l.x, l.y],
            style,
            seed: random_seed(id),
            bind_a: Some(from),
            bind_b: None,
            route: Vec::new(),
            label: String::new(),
        };
        self.page_mut().elements.push(Element {
            id,
            body: Body::Shape(shape),
        });
        self.cv.selection = vec![id];
        self.cv.drag = Drag::Create { id, start: l };
    }

    fn erase_at(&mut self, p: Pos2) {
        let r = self.cv.eraser;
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
        self.update_section_membership();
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
        let new_ids: HashMap<u64, u64> = copies.iter().map(|e| (e.id, self.new_id())).collect();
        let mut ids = Vec::new();
        for mut e in copies {
            e.id = new_ids[&e.id];
            e.translate(offset);
            if let Body::Shape(s) = &mut e.body {
                s.seed = random_seed(e.id);
                // Los conectores siguen pegados solo a elementos copiados con ellos.
                s.bind_a = s.bind_a.and_then(|t| new_ids.get(&t).copied());
                s.bind_b = s.bind_b.and_then(|t| new_ids.get(&t).copied());
            }
            if let Body::Section { members, .. } = &mut e.body {
                *members = members
                    .iter()
                    .filter_map(|t| new_ids.get(t).copied())
                    .collect();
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
        let (picked, rest): (Vec<Element>, Vec<Element>) =
            els.into_iter().partition(|e| sel.contains(&e.id));
        self.page_mut().elements = if to_front {
            [rest, picked].concat()
        } else {
            [picked, rest].concat()
        };
        self.dirty = true;
    }

    /// Aplica un cambio de estilo a la herramienta, a la selección y a `extra` (el texto
    /// artístico que se está editando, que no forma parte de la selección).
    fn apply_style(&mut self, change: StyleChange, extra: Option<u64>) {
        match change {
            StyleChange::FontSize(s) => self.cv.art_size = s,
            StyleChange::Bold(b) => self.cv.art_bold = b,
            _ => {}
        }
        let st = &mut self.cv.style;
        match change {
            StyleChange::Stroke(c) => st.stroke = c,
            StyleChange::Background(c) => st.background = c,
            StyleChange::Fill(f) => st.fill = f,
            StyleChange::Width(w) => st.width = w,
            StyleChange::Dash(d) => st.dash = d,
            StyleChange::Rough(r) => st.rough = r,
            StyleChange::Opacity(o) => st.opacity = o,
            StyleChange::FontSize(_) | StyleChange::Bold(_) => {}
        }
        let mut sel = self.cv.selection.clone();
        sel.extend(extra);
        if sel.is_empty() {
            return;
        }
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
                    StyleChange::FontSize(_) | StyleChange::Bold(_) => {}
                },
                Body::Artistic {
                    size, color, bold, ..
                } => match change {
                    StyleChange::Stroke(c) => *color = c,
                    StyleChange::FontSize(s) => *size = s,
                    StyleChange::Bold(b) => *bold = b,
                    _ => {}
                },
                Body::Ink { color, width, .. } => match change {
                    // Se conserva la transparencia del resaltador.
                    StyleChange::Stroke(c) => *color = [c[0], c[1], c[2], color[3]],
                    StyleChange::Width(w) => {
                        *width = if color[3] < 255 {
                            (w * 4.0).max(14.0)
                        } else {
                            w
                        }
                    }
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
        // Con zoom, la hoja es al menos tan grande como la vista ampliada (para poder acercar en
        // cualquier punto de lo visible).
        let z = self.cv.zoom;
        let avail = ui.available_width();
        let avail = if avail.is_finite() { avail } else { 800.0 };
        let size = vec2(
            (avail * z.max(1.0)).max(extent.x * z + 240.0),
            (ui.clip_rect().height() * z.max(1.0)).max(extent.y * z + 500.0),
        );
        let (rect, bg) = ui.allocate_exact_size(size, Sense::click_and_drag());
        self.cv.origin = rect.min;
        let ts = self.cv.ts();

        self.pointer_input(&ctx, &bg);
        self.update_connectors();
        self.apply_pending_format(&ctx);

        let painter = ui.painter_at(rect);
        paint_background(&painter, self.page().background, rect, ui.clip_rect(), z);

        // Los marcos se pintan debajo de todo el contenido, aunque se hayan creado después.
        for e in &self.page().elements {
            if let Body::Section {
                rect: r,
                title,
                color,
                ..
            } = &e.body
            {
                let rr = ts * Rect::from_min_size(pos2(r[0], r[1]), vec2(r[2], r[3]));
                let col = to_color(*color);
                painter.rect_filled(rr, 8.0, col.gamma_multiply(0.07));
                painter.rect_stroke(
                    rr,
                    8.0,
                    egui::Stroke::new(1.5, col.gamma_multiply(0.75)),
                    egui::StrokeKind::Inside,
                );
                painter.rect_filled(
                    Rect::from_min_max(rr.min, pos2(rr.right(), rr.top() + 30.0 * z)),
                    7.0,
                    col.gamma_multiply(0.14),
                );
                painter.text(
                    rr.left_top() + vec2(12.0 * z, 7.0 * z),
                    egui::Align2::LEFT_TOP,
                    title,
                    font(14.0 * z, W::Semibold),
                    col,
                );
            }
        }

        // Elementos en orden de capas.
        let editing = self.editing_id(&ctx);
        self.cv.boxes.clear();
        self.cv.links.clear();
        {
            let TwoNote {
                books,
                nb,
                sec,
                pg,
                textures,
                img_dir,
                cv,
                ..
            } = self;
            let page = &books[*nb].sections[*sec].pages[*pg];
            for e in &page.elements {
                if matches!(e.body, Body::Section { .. }) {
                    continue;
                }
                match &e.body {
                    Body::Sticky { pos, size, text, color } => {
                        let r = ts * Rect::from_min_size(pos2(pos[0], pos[1]), vec2(*size, *size));
                        paint_sticky_paper(&painter, r, *color, z, false);
                        if Some(e.id) != editing && !text.is_empty() {
                            let inner = size - 2.0 * STICKY_PAD;
                            let fs = ui.fonts_mut(|f| sticky_font_size(f, text, *size));
                            let galley = ui.fonts_mut(|f| f.layout_job(sticky_job(text, fs, inner, z)));
                            let clip = r.shrink(STICKY_PAD * z * 0.5).intersect(painter.clip_rect());
                            painter.with_clip_rect(clip).galley(r.min + vec2(STICKY_PAD, STICKY_PAD) * z, galley, LABEL);
                        }
                    }
                    Body::Text { pos, width, text, color } => {
                        if Some(e.id) == editing {
                            continue;
                        }
                        let tl = ts * pos2(pos[0], pos[1]);
                        let PaintedText { galley, map, boxes, links } =
                            paint_text(ui, &painter, text, *width, tl, z, *color);
                        for (r, url) in links {
                            cv.links.push((ts.inverse() * r, url));
                        }
                        cv.text_h
                            .insert(e.id, vec2(*width, galley.size().y / z + 2.0 * TEXT_PAD.y));
                        for (r, raw, done) in boxes {
                            cv.boxes.push((ts.inverse() * r, e.id, raw, done));
                        }
                        let text_pos = pos2(pos[0], pos[1]) + TEXT_PAD;
                        cv.views.insert(
                            e.id,
                            TextView {
                                galley,
                                text_pos,
                                map,
                                zoom: z,
                            },
                        );
                    }
                    Body::Image { file, pos, size } => {
                        let r =
                            ts * Rect::from_min_size(pos2(pos[0], pos[1]), vec2(size[0], size[1]));
                        match textures.get(&ctx, img_dir, file) {
                            Some(tex) => egui::Image::new((tex.id(), r.size()))
                                .corner_radius(6)
                                .paint_at(ui, r),
                            None => {
                                painter.rect_filled(r, 6.0, theme::FIELD);
                                painter.text(
                                    r.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "Imagen no encontrada",
                                    font(13.0, W::Regular),
                                    SECONDARY,
                                );
                            }
                        }
                    }
                    Body::Artistic {
                        pos,
                        size,
                        text,
                        color,
                        bold,
                    } => {
                        if Some(e.id) == editing {
                            continue;
                        }
                        // Se compone al tamaño de pantalla (nítido); si es enorme, se escala la malla.
                        let px = (*size * z).min(MAX_GLYPH_PX);
                        let k = *size * z / px;
                        let job = artistic_job(text, px, to_color(*color), *bold);
                        let galley = ui.fonts_mut(|f| f.layout_job(job));
                        let page_pos = pos2(pos[0], pos[1]) + TEXT_PAD;
                        let at = ts * page_pos;
                        let mut shape =
                            egui::epaint::TextShape::new(at, galley.clone(), to_color(*color));
                        if k > 1.0 {
                            shape.transform(TSTransform::new(at.to_vec2() * (1.0 - k), k));
                        }
                        painter.add(shape);
                        cv.text_h
                            .insert(e.id, galley.size() * k / z + 2.0 * TEXT_PAD);
                        let map = (0..=text.chars().count()).collect();
                        cv.views.insert(
                            e.id,
                            TextView {
                                galley,
                                text_pos: page_pos,
                                map,
                                zoom: z / k,
                            },
                        );
                    }
                    Body::Spec {
                        pos,
                        size,
                        title,
                        markdown,
                        vim_mode,
                    } => {
                        // Como una figura: medidas en coordenadas de página, todo escala con el zoom.
                        let r = ts * Rect::from_min_size(pos2(pos[0], pos[1]), vec2(size[0], size[1]));
                        let radius = 12.0 * z;
                        painter.rect_filled(r.translate(vec2(0.0, 5.0 * z)), radius, Color32::from_black_alpha(18));
                        painter.rect_filled(r, radius, Color32::WHITE);
                        painter.rect_stroke(r, radius, egui::Stroke::new(1.0, SEPARATOR), egui::StrokeKind::Inside);
                        if cv.editing_spec != Some(e.id) {
                            let title_clip = Rect::from_min_max(r.min + vec2(22.0, 10.0) * z, pos2(r.right() - 22.0 * z, r.top() + 52.0 * z));
                            painter.with_clip_rect(title_clip.intersect(painter.clip_rect())).text(
                                r.min + vec2(22.0, 16.0) * z,
                                egui::Align2::LEFT_TOP,
                                title,
                                font(20.0 * z, W::Semibold),
                                LABEL,
                            );
                        }
                        painter.hline(
                            (r.left() + 20.0 * z)..=(r.right() - 20.0 * z),
                            r.top() + 58.0 * z,
                            egui::Stroke::new(1.0, SEPARATOR),
                        );
                        if cv.editing_spec != Some(e.id) {
                            let mut job = spec_job(markdown, (size[0] - 44.0).max(80.0));
                            scale_job(&mut job, z);
                            job.wrap.max_width *= z;
                            let galley = ui.fonts_mut(|f| f.layout_job(job));
                            let doc_clip = Rect::from_min_max(
                                r.min + vec2(18.0, 66.0) * z,
                                r.max - vec2(12.0, SPEC_STATUS_H + 16.0) * z,
                            );
                            painter
                                .with_clip_rect(doc_clip.intersect(painter.clip_rect()))
                                .galley(r.min + vec2(22.0, 74.0) * z, galley, LABEL);
                            let bar = spec_status_rect(r, z);
                            let (mode, mode_color) = if *vim_mode {
                                spec_mode(true, false)
                            } else {
                                ("VIEW", Color32::from_rgb(142, 142, 147))
                            };
                            let lines = markdown.split('\n').count();
                            paint_statusline(&painter, bar, mode, mode_color, title, &format!("{lines}L"), 0.0, z);
                        }
                    }
                    Body::Ink {
                        points,
                        color,
                        width,
                    } => paint_ink(&painter, points, *color, *width, ts),
                    Body::Shape(s) => {
                        let editing_label = Some(e.id) == editing;
                        let label = (!s.label.is_empty() && !editing_label).then(|| {
                            let (center, box_w) = label_anchor(e, s, ts, z);
                            let galley = ui.fonts_mut(|f| f.layout_job(label_job(&s.label, s, box_w, z)));
                            (center - galley.rect.center().to_vec2(), galley)
                        });
                        // En flechas y líneas el trazo se corta alrededor del texto (centrado a
                        // mitad del recorrido). Mientras se edita, se usa el tamaño del editor.
                        let hole = if s.kind.is_linear() {
                            let size = match &label {
                                Some((_, g)) => Some(g.size() / z),
                                None if editing_label => cv.text_h.get(&e.id).copied(),
                                None => None,
                            };
                            size.map(|sz| {
                                Rect::from_center_size(rough::path_midpoint(s), sz.max(vec2(8.0, TEXT_SIZE)) + LINE_LABEL_GAP * 2.0)
                            })
                        } else {
                            None
                        };
                        rough::paint_shape(&painter, s, ts, hole);
                        if let Some((pos, galley)) = label {
                            painter.galley(pos, galley, label_color(s));
                        }
                    }
                    Body::Section { .. } => {}
                }
            }
        }

        self.text_editor(ui, &ctx, size);
        self.spec_editor(&ctx);
        self.paint_overlays_canvas(&painter, &ctx, &bg);
    }

    fn editing_id(&self, ctx: &egui::Context) -> Option<u64> {
        self.page()
            .elements
            .iter()
            .filter(|e| e.is_editable() || e.is_labelable() || e.is_sticky())
            .map(|e| e.id)
            .find(|id| self.focus_block == Some(*id) || ctx.memory(|m| m.has_focus(te_id(*id))))
    }

    fn spec_editor(&mut self, ctx: &egui::Context) {
        let Some(id) = self.cv.editing_spec else {
            return;
        };
        let Some(Element {
            body:
                Body::Spec {
                    pos,
                    size,
                    title,
                    markdown,
                    vim_mode,
                },
            ..
        }) = self.page().elements.iter().find(|e| e.id == id)
        else {
            self.cv.editing_spec = None;
            return;
        };
        let z = self.cv.zoom;
        let (at, screen_size, mut title, mut markdown, mut vim_mode) = (
            self.cv.ts() * pos2(pos[0], pos[1]),
            vec2(size[0], size[1]) * z,
            title.clone(),
            markdown.clone(),
            *vim_mode,
        );
        // Esc Esc sale del cuadro (en vim, el primer Esc vuelve a NORMAL). Se mira antes que vim,
        // que en modo NORMAL se queda con todas las teclas.
        let (esc, now) = ctx.input(|i| (i.key_pressed(Key::Escape), i.time));
        let mut double_esc = false;
        if esc {
            double_esc = self.cv.spec_last_esc.is_some_and(|t| now - t < DOUBLE_ESC_SECS);
            self.cv.spec_last_esc = if double_esc { None } else { Some(now) };
        }
        // Antes que vim: en modo NORMAL vim se queda con todas las teclas.
        let save_shortcut = ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(Modifiers::COMMAND, Key::S)));
        let vim_text_changed = self.handle_spec_vim(ctx, id, &mut markdown, vim_mode);
        let (mut close, mut title_changed, mut source_changed, mut settings_changed) =
            (false, false, false, false);
        let mut focus = self.cv.spec_focus_pending;
        let save = save_shortcut;
        if double_esc {
            close = true;
        }
        let (mode, mode_color) = spec_mode(vim_mode, self.cv.spec_vim_insert);
        let cursor = spec_cursor(ctx, spec_source_id(id));
        // Sin modo vim, un Esc suelto no hace nada (no quita el foco); Esc Esc cierra.
        if !vim_mode && ctx.memory(|m| m.has_focus(spec_source_id(id))) {
            ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        }

        // Todo se coloca respecto al cuadro en pantalla y escala con el zoom, así nada se sale:
        // cabecera (título + Guardar), texto en medio y la lualine pegada al borde inferior.
        let card = Rect::from_min_size(at, screen_size);
        let clip = card.intersect(ctx.content_rect());
        let source_id = spec_source_id(id);

        // Título.
        egui::Area::new(egui::Id::unique(("spec_title", id)))
            .order(egui::Order::Foreground)
            .constrain(false)
            .fixed_pos(card.min + vec2(22.0, 16.0) * z)
            .show(ctx, |ui| {
                ui.set_clip_rect(clip);
                let w = (card.width() - 44.0 * z).max(40.0);
                title_changed = ui
                    .add(
                        egui::TextEdit::singleline(&mut title)
                            .font(font(20.0 * z, W::Semibold))
                            .text_color(LABEL)
                            .frame(egui::Frame::NONE)
                            .desired_width(w)
                            .hint_text("Título del documento"),
                    )
                    .changed();
            });

        // Texto, entre la línea de la cabecera y la lualine.
        let bar = spec_status_rect(card, z);
        let body = Rect::from_min_max(
            card.min + vec2(22.0, 70.0) * z,
            pos2(card.right() - 16.0 * z, bar.top() - 6.0 * z),
        );
        egui::Area::new(egui::Id::unique(("spec_editor", id)))
            .order(egui::Order::Foreground)
            .constrain(false)
            .fixed_pos(body.min)
            .show(ctx, |ui| {
                ui.set_clip_rect(body.intersect(clip));
                ui.set_width(body.width());
                egui::ScrollArea::vertical()
                    .id_salt(("spec_scroll", id))
                    .max_height(body.height().max(10.0))
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let mut layouter =
                            |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap_width: f32| {
                                let mut job = spec_edit_job(text.as_str(), wrap_width / z);
                                scale_job(&mut job, z);
                                job.wrap.max_width = wrap_width;
                                ui.fonts_mut(|fonts| fonts.layout_job(job))
                            };
                        let response = ui.add(
                            egui::TextEdit::multiline(&mut markdown)
                                .id(source_id)
                                .font(font(14.0 * z, W::Regular))
                                .text_color(LABEL)
                                .frame(egui::Frame::NONE)
                                .desired_width(body.width() - 8.0 * z)
                                .desired_rows(1)
                                .layouter(&mut layouter),
                        );
                        source_changed = response.changed();
                        if focus {
                            response.request_focus();
                            focus = false;
                        }
                    });
            });

        // Lualine en el borde inferior; un clic en el bloque del modo activa o desactiva vim.
        egui::Area::new(egui::Id::unique(("spec_status", id)))
            .order(egui::Order::Foreground)
            .constrain(false)
            .fixed_pos(bar.min)
            .show(ctx, |ui| {
                ui.set_clip_rect(clip);
                let (rect, resp) = ui.allocate_exact_size(bar.size(), Sense::click());
                let position = spec_position(&markdown, cursor);
                let progress = spec_progress(&markdown, cursor);
                let block = paint_statusline(ui.painter(), rect, mode, mode_color, &title, &position, progress, z);
                let on_block = resp.hover_pos().is_some_and(|p| block.contains(p));
                let tip = if vim_mode {
                    "Desactivar modo vim · Esc Esc para salir"
                } else {
                    "Activar modo vim · Esc Esc para salir"
                };
                if on_block {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
                let clicked = resp.clicked();
                if on_block {
                    resp.on_hover_text(tip);
                }
                if clicked && on_block {
                    vim_mode = !vim_mode;
                    settings_changed = true;
                    focus = true;
                }
            });
        self.cv.spec_focus_pending = focus;
        if settings_changed {
            self.cv.spec_vim_insert = false;
        }
        let changed = title_changed || source_changed || settings_changed || vim_text_changed;
        if changed {
            if !self.cv.spec_edit_checkpointed {
                self.checkpoint();
                self.cv.spec_edit_checkpointed = true;
            }
            if let Some(Element {
                body:
                    Body::Spec {
                        title: t,
                        markdown: m,
                        vim_mode: v,
                        ..
                    },
                ..
            }) = self.page_mut().get_mut(id)
            {
                *t = title;
                *m = markdown;
                *v = vim_mode;
                self.dirty = true;
            }
        }
        if close || save {
            // Los cambios ya se guardan solos (autoguardado); al salir o con Ctrl+S se escribe ya.
            self.dirty = true;
            self.save();
        }
        if close {
            self.cv.editing_spec = None;
            self.cv.spec_edit_checkpointed = false;
            self.cv.spec_focus_pending = false;
            self.cv.spec_vim_insert = false;
            self.cv.selection = vec![id];
        }
    }

    fn handle_spec_vim(
        &mut self,
        ctx: &egui::Context,
        id: u64,
        text: &mut String,
        enabled: bool,
    ) -> bool {
        if !enabled {
            self.cv.spec_vim_insert = false;
            return false;
        }
        let text_id = spec_source_id(id);
        if !ctx.memory(|m| m.has_focus(text_id)) {
            return false;
        }
        if self.cv.spec_vim_insert {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.cv.spec_vim_insert = false;
                return false;
            }
            return false;
        }
        let command = ctx.input_mut(|i| {
            [
                Key::I,
                Key::A,
                Key::H,
                Key::J,
                Key::K,
                Key::L,
                Key::X,
                Key::O,
            ]
            .into_iter()
            .find(|key| i.consume_key(Modifiers::NONE, *key))
        });
        ctx.input_mut(|i| {
            i.events.retain(|event| {
                !matches!(
                    event,
                    egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Key { pressed: true, .. }
                )
            })
        });
        let Some(key) = command else {
            return false;
        };
        let chars: Vec<char> = text.chars().collect();
        let cursor = spec_cursor(ctx, text_id).min(chars.len());
        let mut next = cursor;
        let mut changed = false;
        match key {
            Key::I => self.cv.spec_vim_insert = true,
            Key::A => {
                next = (cursor + 1).min(chars.len());
                self.cv.spec_vim_insert = true;
            }
            Key::H => next = cursor.saturating_sub(1),
            Key::L => next = (cursor + 1).min(chars.len().saturating_sub(1)),
            Key::J | Key::K => {
                let line_start = chars[..cursor]
                    .iter()
                    .rposition(|c| *c == '\n')
                    .map_or(0, |p| p + 1);
                let col = cursor - line_start;
                let starts: Vec<usize> = std::iter::once(0)
                    .chain(
                        chars
                            .iter()
                            .enumerate()
                            .filter_map(|(i, c)| (*c == '\n').then_some(i + 1)),
                    )
                    .collect();
                let line = starts
                    .partition_point(|s| *s <= line_start)
                    .saturating_sub(1);
                let target_line = if key == Key::J {
                    (line + 1).min(starts.len().saturating_sub(1))
                } else {
                    line.saturating_sub(1)
                };
                let end = chars[starts[target_line]..]
                    .iter()
                    .position(|c| *c == '\n')
                    .map_or(chars.len(), |n| starts[target_line] + n);
                next = (starts[target_line] + col)
                    .min(end.saturating_sub(usize::from(end > starts[target_line])));
            }
            Key::X if cursor < chars.len() => {
                let mut c = chars;
                c.remove(cursor);
                *text = c.into_iter().collect();
                changed = true;
                next = cursor.min(text.chars().count().saturating_sub(1));
            }
            Key::O => {
                let end = chars[cursor..]
                    .iter()
                    .position(|c| *c == '\n')
                    .map_or(chars.len(), |n| cursor + n);
                let mut c = chars;
                c.insert(end, '\n');
                *text = c.into_iter().collect();
                next = end + 1;
                self.cv.spec_vim_insert = true;
                changed = true;
            }
            _ => {}
        }
        if matches!(
            key,
            Key::H | Key::J | Key::K | Key::L | Key::A | Key::O | Key::X
        ) {
            set_spec_cursor(ctx, text_id, next);
        }
        changed
    }

    fn pointer_input(&mut self, ctx: &egui::Context, bg: &Response) {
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
        let l = self.cv.to_page(screen);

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
                Some(id)
                    if self
                        .page()
                        .elements
                        .iter()
                        .any(|e| e.id == id && e.is_spec()) =>
                {
                    self.cv.editing_spec = Some(id);
                    self.cv.spec_edit_checkpointed = false;
                    self.cv.spec_focus_pending = true;
                }
                Some(id)
                    if self
                        .page()
                        .elements
                        .iter()
                        .any(|e| e.id == id && e.is_editable()) =>
                {
                    self.edit_at(ctx, id, l)
                }
                Some(id) if self.page().elements.iter().any(|e| e.id == id && e.is_sticky()) => {
                    self.edit_sticky(ctx, id)
                }
                // Doble clic sobre una flecha o línea: escribir su texto (va a mitad del recorrido).
                Some(id)
                    if self
                        .page()
                        .elements
                        .iter()
                        .any(|e| e.id == id && matches!(&e.body, Body::Shape(s) if s.kind.is_linear())) =>
                {
                    self.edit_label(ctx, id)
                }
                // Doble clic dentro de una figura cerrada: escribir su etiqueta.
                _ if self.label_target(l).is_some() => {
                    let id = self.label_target(l).unwrap_or_default();
                    self.edit_label(ctx, id);
                }
                None => self.create_text(ctx, l),
                _ => {}
            }
        }
        if down && !pressed {
            self.on_drag(l, shift);
        }
        if released {
            self.on_release(ctx);
        }
    }

    fn on_press(&mut self, ctx: &egui::Context, l: Pos2, shift: bool) {
        // Ctrl+clic sobre un enlace: abrirlo en el navegador.
        if ctx.input(|i| i.modifiers.command) {
            if let Some((_, url)) = self.cv.links.iter().find(|(r, _)| r.contains(l)) {
                ctx.open_url(egui::OpenUrl::new_tab(url.clone()));
                return;
            }
        }
        // Casillas de tareas: se marcan con un clic en selección o texto.
        if matches!(self.cv.tool, Tool::Select | Tool::Text) {
            if let Some(&(_, id, raw, done)) = self.cv.boxes.iter().find(|(r, ..)| r.contains(l)) {
                self.checkpoint();
                if let Some(Element {
                    body: Body::Text { text, .. },
                    ..
                }) = self.page_mut().get_mut(id)
                {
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
                    self.cv.drag = Drag::Resize {
                        handle,
                        start_box,
                        orig,
                    };
                    return;
                }
                if !shift {
                    if let Some((from, dots)) = self.dot_target(l) {
                        if let Some(dot) = dots
                            .into_iter()
                            .find(|d| d.distance(l) <= 8.0 / self.cv.zoom)
                        {
                            self.start_connector(from, dot, l);
                            return;
                        }
                    }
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
                        self.cv.drag = Drag::Move {
                            last: l,
                            moved: false,
                        };
                    }
                    None => {
                        let inside_group = self.cv.selection.len() > 1
                            && self.selection_box().is_some_and(|r| r.contains(l));
                        if inside_group && !shift {
                            self.cv.drag = Drag::Move {
                                last: l,
                                moved: false,
                            };
                        } else {
                            if !shift {
                                self.cv.selection.clear();
                            }
                            self.cv.drag = Drag::Marquee {
                                start: l,
                                base: self.cv.selection.clone(),
                            };
                        }
                    }
                }
            }
            Tool::Text => {
                match self.hit(l) {
                    Some(id)
                        if self
                            .page()
                            .elements
                            .iter()
                            .any(|e| e.id == id && e.is_editable()) =>
                    {
                        self.edit_at(ctx, id, l)
                    }
                    _ => self.create_text(ctx, l),
                }
                if !self.cv.locked {
                    self.cv.tool = Tool::Select;
                }
            }
            Tool::Artistic => match self.hit(l) {
                Some(id)
                    if self
                        .page()
                        .elements
                        .iter()
                        .any(|e| e.id == id && e.is_editable()) =>
                {
                    self.edit_at(ctx, id, l);
                    if !self.cv.locked {
                        self.cv.tool = Tool::Select;
                    }
                }
                _ => self.cv.drag = Drag::ArtCreate { start: l, end: l },
            },
            Tool::Section => self.cv.drag = Drag::SectionCreate { start: l, end: l },
            Tool::Spec => self.create_spec(l),
            Tool::Sticky => self.create_sticky(ctx, l),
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
                let Some(kind) = tool.shape_kind() else {
                    return;
                };
                self.checkpoint();
                let id = self.new_id();
                // Una línea o flecha que empieza sobre un elemento queda pegada a él.
                let bind_a = if kind.is_linear() {
                    self.bind_target(l, id)
                } else {
                    None
                };
                let shape = Shape {
                    kind,
                    a: [l.x, l.y],
                    b: [l.x, l.y],
                    style: self.cv.style,
                    seed: random_seed(id),
                    bind_a,
                    bind_b: None,
                    route: Vec::new(),
                    label: String::new(),
                };
                self.page_mut().elements.push(Element {
                    id,
                    body: Body::Shape(shape),
                });
                self.cv.selection = vec![id];
                self.cv.drag = Drag::Create { id, start: l };
            }
        }
    }

    fn on_drag(&mut self, l: Pos2, shift: bool) {
        match std::mem::replace(&mut self.cv.drag, Drag::None) {
            Drag::Create { id, start } => {
                if let Some(Element {
                    body: Body::Shape(s),
                    ..
                }) = self.page_mut().get_mut(id)
                {
                    let b = if shift {
                        constrain(s.kind, start, l)
                    } else {
                        l
                    };
                    s.b = [b.x, b.y];
                }
                // Snap en vivo: el extremo se pega en cuanto pasa sobre un elemento.
                self.snap_end(id, false, l);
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
                    let sel = self.expanded_selection();
                    for e in self
                        .page_mut()
                        .elements
                        .iter_mut()
                        .filter(|e| sel.contains(&e.id))
                    {
                        e.translate(d);
                        // Mover un conector solo lo despega de lo que no se mueve con él.
                        if let Body::Shape(s) = &mut e.body {
                            s.bind_a = s.bind_a.filter(|t| sel.contains(t));
                            s.bind_b = s.bind_b.filter(|t| sel.contains(t));
                        }
                    }
                    self.dirty = true;
                }
                self.cv.drag = Drag::Move { last: l, moved };
            }
            Drag::Resize {
                handle,
                start_box,
                orig,
            } => {
                let mut e = orig.clone();
                match (&mut e.body, handle) {
                    (Body::Shape(s), Handle::Start | Handle::End) => {
                        let other = if handle == Handle::Start { s.b } else { s.a };
                        let other = pos2(other[0], other[1]);
                        let p = if shift {
                            constrain(s.kind, other, l)
                        } else {
                            l
                        };
                        // El extremo arrastrado se despega; al soltarlo se vuelve a pegar si cae sobre algo.
                        if handle == Handle::Start {
                            s.a = [p.x, p.y];
                            s.bind_a = None;
                        } else {
                            s.b = [p.x, p.y];
                            s.bind_b = None;
                        }
                    }
                    _ => {
                        let keep = shift
                            || matches!(e.body, Body::Image { .. } | Body::Artistic { .. } | Body::Sticky { .. });
                        let to = resize_box(start_box, handle, l, keep);
                        e.map_box(start_box, to);
                    }
                }
                if let Some(slot) = self.page_mut().get_mut(orig.id) {
                    *slot = e;
                }
                if matches!(handle, Handle::Start | Handle::End) {
                    self.snap_end(orig.id, handle == Handle::Start, l);
                }
                self.dirty = true;
                self.cv.drag = Drag::Resize {
                    handle,
                    start_box,
                    orig,
                };
            }
            Drag::Marquee { start, base } => {
                let r = Rect::from_two_pos(start, l);
                let mut sel = base.clone();
                for e in &self.page().elements {
                    if r.contains_rect(e.bbox(self.cv.th(e.id)))
                        && !sel.contains(&e.id)
                    {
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
            Drag::ArtCreate { start, .. } => self.cv.drag = Drag::ArtCreate { start, end: l },
            Drag::SectionCreate { start, .. } => {
                self.cv.drag = Drag::SectionCreate { start, end: l }
            }
            other => self.cv.drag = other,
        }
    }

    fn on_release(&mut self, ctx: &egui::Context) {
        match std::mem::replace(&mut self.cv.drag, Drag::None) {
            Drag::Create { id, start } => {
                // Se mide el arrastre (no la caja): un conector pegado ya tiene su inicio en el borde.
                let tiny =
                    self.page()
                        .elements
                        .iter()
                        .find(|e| e.id == id)
                        .is_none_or(|e| match &e.body {
                            Body::Shape(s) => start.distance(pos2(s.b[0], s.b[1])) < 3.0,
                            _ => true,
                        });
                if !tiny {
                    self.bind_end(id, false);
                }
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
                        body: Body::Ink {
                            points: pts.iter().map(|p| [p.x, p.y]).collect(),
                            color,
                            width,
                        },
                    });
                    self.dirty = true;
                }
            }
            Drag::ArtCreate { start, end } => self.create_artistic(ctx, start, end),
            Drag::SectionCreate { start, end } => {
                let r = Rect::from_two_pos(start, end);
                if r.width() >= 40.0 && r.height() >= 35.0 {
                    self.checkpoint();
                    let id = self.new_id();
                    let rect = [r.min.x, r.min.y, r.width(), r.height()];
                    let title = self.cv.section_title.clone();
                    let color = self.cv.section_color;
                    self.page_mut().elements.push(Element {
                        id,
                        body: Body::Section {
                            rect,
                            title,
                            color,
                            members: Vec::new(),
                        },
                    });
                    self.cv.selection = vec![id];
                    self.update_section_membership();
                    self.dirty = true;
                    if !self.cv.locked {
                        self.cv.tool = Tool::Select;
                    }
                }
            }
            Drag::Resize {
                handle: h @ (Handle::Start | Handle::End),
                orig,
                ..
            } => self.bind_end(orig.id, h == Handle::Start),
            _ => {}
        }
        self.update_section_membership();
    }

    /// Actualiza los vínculos al soltar elementos: el centro dentro del marco asocia, fuera desasocia.
    fn update_section_membership(&mut self) {
        let elems = self.page().elements.clone();
        let sizes = &self.cv.text_h;
        let memberships: Vec<(u64, Vec<u64>)> = elems
            .iter()
            .filter_map(|section| {
                let Body::Section { .. } = section.body else {
                    return None;
                };
                let r = section.bbox(sizes.get(&section.id).copied().unwrap_or(Vec2::ZERO));
                let members = elems
                    .iter()
                    .filter(|e| e.id != section.id && !matches!(e.body, Body::Section { .. }))
                    .filter(|e| {
                        r.contains(
                            e.bbox(sizes.get(&e.id).copied().unwrap_or(Vec2::ZERO))
                                .center(),
                        )
                    })
                    .map(|e| e.id)
                    .collect();
                Some((section.id, members))
            })
            .collect();
        for (id, members) in memberships {
            if let Some(Element {
                body: Body::Section { members: old, .. },
                ..
            }) = self.page_mut().get_mut(id)
            {
                *old = members;
            }
        }
    }

    /// Mientras se arrastra el extremo de un conector: se pega al elemento bajo el puntero `l`, o se
    /// suelta si ya no hay ninguno (sin pegar los dos extremos al mismo elemento).
    fn snap_end(&mut self, id: u64, start: bool, l: Pos2) {
        let Some(Element { body: Body::Shape(s), .. }) = self.page().elements.iter().find(|e| e.id == id) else {
            return;
        };
        if !s.kind.is_linear() {
            return;
        }
        let other = if start { s.bind_b } else { s.bind_a };
        let target = self.bind_target(l, id).filter(|t| Some(*t) != other);
        if let Some(Element { body: Body::Shape(s), .. }) = self.page_mut().get_mut(id) {
            let (bind, end) = if start { (&mut s.bind_a, &mut s.a) } else { (&mut s.bind_b, &mut s.b) };
            *bind = target;
            if target.is_none() {
                *end = [l.x, l.y];
            }
        }
    }

    /// Pega el extremo de un conector (inicio si `start`) al elemento que tenga debajo.
    fn bind_end(&mut self, id: u64, start: bool) {
        let Some(Element {
            body: Body::Shape(s),
            ..
        }) = self.page().elements.iter().find(|e| e.id == id)
        else {
            return;
        };
        if !s.kind.is_linear() {
            return;
        }
        let (p, other) = if start {
            (s.a, s.bind_b)
        } else {
            (s.b, s.bind_a)
        };
        // No se pega los dos extremos al mismo elemento.
        let target = self
            .bind_target(pos2(p[0], p[1]), id)
            .filter(|t| Some(*t) != other);
        if let Some(Element {
            body: Body::Shape(s),
            ..
        }) = self.page_mut().get_mut(id)
        {
            if start {
                s.bind_a = target;
            } else {
                s.bind_b = target;
            }
        }
        self.update_connectors();
    }

    /// Color y grosor de la tinta según la herramienta actual.
    fn ink_paint(&self) -> ([u8; 4], f32) {
        if self.cv.tool == Tool::Highlighter {
            let InkPrefs { color: c, width } = self.cv.highlighter;
            ([c[0], c[1], c[2], HIGHLIGHT_ALPHA], width)
        } else {
            (self.cv.pen.color, self.cv.pen.width)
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
        let Some(Element {
            body: Body::Text { text, .. },
            ..
        }) = self.page_mut().get_mut(id)
        else {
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
        state
            .cursor
            .set_char_range(Some(egui::text_selection::CCursorRange::two(
                egui::text::CCursor::new(a),
                egui::text::CCursor::new(z),
            )));
        state.store(ctx, te_id(id));
        self.focus_block = Some(id);
        self.dirty = true;
    }

    /// Editor del texto en edición (solo uno a la vez), con atajos de formato y listas.
    fn text_editor(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, size: Vec2) {
        let Some(id) = self.editing_id(ctx) else {
            return;
        };
        if self
            .page()
            .elements
            .iter()
            .any(|e| e.id == id && e.is_artistic())
        {
            self.artistic_editor(ui, ctx, id, size);
            return;
        }
        if self.page().elements.iter().any(|e| e.id == id && e.is_labelable()) {
            self.label_editor(ui, ctx, id);
            return;
        }
        if self.page().elements.iter().any(|e| e.id == id && e.is_sticky()) {
            self.sticky_editor(ui, ctx, id);
            return;
        }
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
            let Some(Element {
                body: Body::Text { text, .. },
                ..
            }) = self.page_mut().get_mut(id)
            else {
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
            state
                .cursor
                .set_char_range(Some(egui::text_selection::CCursorRange::two(
                    egui::text::CCursor::new(a),
                    egui::text::CCursor::new(z),
                )));
            state.store(ctx, tid);
            self.dirty = true;
        }

        let focus_now = self.focus_block == Some(id);
        let (ts, z) = (self.cv.ts(), self.cv.zoom);
        let Some(Element {
            body: Body::Text { pos, width, text, color },
            ..
        }) = self.page_mut().get_mut(id)
        else {
            return;
        };
        let color = *color;
        let top_left = ts * pos2(pos[0], pos[1]);
        let max_rect = Rect::from_min_size(top_left, vec2(*width * z, size.y));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(max_rect));
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
            let mut job = richtext::compose(buf.as_str(), false).job;
            scale_job(&mut job, z);
            recolor(&mut job, color);
            job.wrap.max_width = wrap;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let resp = child.add(
            egui::TextEdit::multiline(text)
                .id(tid)
                .frame(egui::Frame::NONE.inner_margin(pad_margin(z)))
                .font(font(TEXT_SIZE * z, W::Regular))
                .desired_width(*width * z)
                .desired_rows(1)
                .lock_focus(true)
                .layouter(&mut layouter),
        );
        let empty = text.trim().is_empty();
        let changed = resp.changed();
        ui.painter().rect_stroke(
            resp.rect.expand(3.0),
            6.0,
            egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.35)),
            egui::StrokeKind::Outside,
        );
        self.cv.text_h.insert(id, resp.rect.size() / z);
        if changed {
            self.dirty = true;
        }
        if focus_now {
            resp.request_focus();
            self.focus_block = None;
        }
        if resp.lost_focus() && empty {
            // Un texto vacío se descarta, con los conectores que lo unían (p. ej. un nodo nuevo).
            self.page_mut().elements.retain(|e| {
                e.id != id && !matches!(&e.body, Body::Shape(s) if s.bind_a == Some(id) || s.bind_b == Some(id))
            });
            self.active_block = None;
            self.cv.selection.retain(|s| *s != id);
            self.dirty = true;
        }
    }

    /// Editor de la etiqueta de una figura: centrado dentro de ella, con su color.
    fn label_editor(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, id: u64) {
        let tid = te_id(id);
        if ctx.memory(|m| m.has_focus(tid)) {
            self.active_block = Some(id);
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                ctx.memory_mut(|m| m.surrender_focus(tid));
                self.cv.selection = vec![id];
            }
        }
        let focus_now = self.focus_block == Some(id);
        let (ts, z) = (self.cv.ts(), self.cv.zoom);
        let prev_h = self.cv.text_h.get(&id).map_or(TEXT_SIZE * 1.4, |v| v.y);
        let Some(e) = self.page_mut().get_mut(id) else {
            return;
        };
        let (center, box_w) = match &e.body {
            Body::Shape(s) => label_anchor(e, s, ts, z),
            _ => return,
        };
        let Body::Shape(s) = &mut e.body else {
            return;
        };
        let wrap = label_wrap(s, box_w, z);
        let col = label_color(s);
        let style = s.clone();
        // Centrado en vertical con el alto del fotograma anterior.
        let h = prev_h * z;
        let max_rect = Rect::from_center_size(center, vec2(wrap, h.max(TEXT_SIZE * z * 1.4)));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(max_rect));
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
            ui.fonts_mut(|f| f.layout_job(label_job(buf.as_str(), &style, box_w, z)))
        };
        let out = egui::TextEdit::multiline(&mut s.label)
            .id(tid)
            .frame(egui::Frame::NONE)
            .font(font(TEXT_SIZE * z, W::Medium))
            .text_color(col)
            .align(egui::Align2::CENTER_CENTER)
            .desired_width(wrap)
            .desired_rows(1)
            .lock_focus(true)
            .clip_text(false)
            .layouter(&mut layouter)
            .show(&mut child);
        let resp = out.response;
        self.cv.text_h.insert(id, out.galley.size() / z);
        if resp.changed() {
            self.dirty = true;
        }
        if focus_now {
            resp.request_focus();
            self.focus_block = None;
        }
        if resp.lost_focus() {
            self.active_block = None;
        }
    }

    /// Editor de un texto artístico: sin ajuste de línea, crece hacia la derecha al escribir.
    fn artistic_editor(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, id: u64, size: Vec2) {
        let tid = te_id(id);
        if ctx.memory(|m| m.has_focus(tid)) {
            self.active_block = Some(id);
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                ctx.memory_mut(|m| m.surrender_focus(tid));
                self.cv.selection = vec![id];
            }
        }
        let focus_now = self.focus_block == Some(id);
        let measured = self.cv.th(id);
        let (ts, z) = (self.cv.ts(), self.cv.zoom);
        let Some(Element {
            body:
                Body::Artistic {
                    pos,
                    size: fs,
                    text,
                    color,
                    bold,
                },
            ..
        }) = self.page_mut().get_mut(id)
        else {
            return;
        };
        let (fs, col, bold) = (*fs, to_color(*color), *bold);
        // Ancho del texto más un carácter de holgura para lo que se va a escribir.
        let w = measured.x.max(artistic_estimate(text, fs).x) + fs;
        let top_left = ts * pos2(pos[0], pos[1]);
        let max_rect = Rect::from_min_size(top_left, vec2((w + 2.0 * TEXT_PAD.x) * z, size.y));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(max_rect));
        // En el editor la letra se limita a MAX_GLYPH_PX (con zooms extremos se ve más pequeña).
        let px = (fs * z).min(MAX_GLYPH_PX);
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
            ui.fonts_mut(|f| f.layout_job(artistic_job(buf.as_str(), px, col, bold)))
        };
        let out = egui::TextEdit::multiline(text)
            .id(tid)
            .frame(egui::Frame::NONE.inner_margin(pad_margin(z)))
            .font(artistic_font(px, bold))
            .text_color(col)
            .desired_width(w * z)
            .desired_rows(1)
            .lock_focus(true)
            .clip_text(false)
            .layouter(&mut layouter)
            .show(&mut child);
        let resp = out.response;
        let empty = text.trim().is_empty();
        let real = out.galley.size() * (fs * z / px) / z + 2.0 * TEXT_PAD;
        let outline = Rect::from_min_size(top_left, real.max(vec2(fs * 0.6, 0.0)) * z);
        ui.painter().rect_stroke(
            outline.expand(3.0),
            6.0,
            egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.35)),
            egui::StrokeKind::Outside,
        );
        self.cv.text_h.insert(id, real);
        if resp.changed() {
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
    fn paint_overlays_canvas(
        &mut self,
        painter: &egui::Painter,
        ctx: &egui::Context,
        bg: &Response,
    ) {
        let (ts, z) = (self.cv.ts(), self.cv.zoom);
        let dashed = |r: Rect, col: Color32| {
            let pts = vec![
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
                r.left_top(),
            ];
            painter.extend(egui::Shape::dashed_line(
                &pts,
                egui::Stroke::new(1.0, col),
                4.0,
                3.0,
            ));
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
            let r = (ts * e.bbox(self.cv.th(e.id))).expand(5.0);
            if !matches!(&e.body, Body::Shape(s) if s.kind.is_linear()) {
                dashed(r, ACCENT);
            }
        }
        if selected.len() > 1 {
            if let Some(r) = self.selection_box() {
                dashed((ts * r).expand(9.0), ACCENT.gamma_multiply(0.6));
            }
        }
        if let [e] = &selected[..] {
            if self.cv.idle() || matches!(self.cv.drag, Drag::Resize { .. }) {
                for (h, p) in handles(e, self.cv.th(e.id), 5.0 / z) {
                    let c = ts * p;
                    if matches!(h, Handle::Start | Handle::End) {
                        painter.circle_filled(c, 5.0, Color32::WHITE);
                        painter.circle_stroke(c, 5.0, egui::Stroke::new(1.5, ACCENT));
                    } else {
                        let r = Rect::from_center_size(c, vec2(8.0, 8.0));
                        painter.rect_filled(r, 2.0, Color32::WHITE);
                        painter.rect_stroke(
                            r,
                            2.0,
                            egui::Stroke::new(1.3, ACCENT),
                            egui::StrokeKind::Middle,
                        );
                    }
                }
            }
        }

        // Recuadro de selección.
        if let (Drag::Marquee { start, .. }, Some(p)) =
            (&self.cv.drag, ctx.input(|i| i.pointer.interact_pos()))
        {
            let r = Rect::from_two_pos(ts * *start, p);
            painter.rect_filled(r, 2.0, ACCENT.gamma_multiply(0.07));
            painter.rect_stroke(
                r,
                2.0,
                egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.7)),
                egui::StrokeKind::Middle,
            );
        }

        // Texto artístico en creación: guía vertical con el tamaño de letra.
        if let Drag::ArtCreate { start, end } = self.cv.drag {
            let (a, b) = (ts * start, ts * pos2(start.x, end.y));
            let stroke = egui::Stroke::new(1.5, ACCENT);
            painter.line_segment([a, b], stroke);
            for y in [a.y, b.y] {
                painter.line_segment([pos2(a.x - 5.0, y), pos2(a.x + 5.0, y)], stroke);
            }
            let h = (end.y - start.y).abs();
            if h >= 6.0 {
                let pt = h.clamp(ARTISTIC_MIN, ARTISTIC_MAX);
                let top = a.y.min(b.y);
                painter.text(
                    pos2(a.x + 8.0, top),
                    egui::Align2::LEFT_TOP,
                    "Aa",
                    artistic_font((pt * z).min(MAX_GLYPH_PX), self.cv.art_bold),
                    to_color(self.cv.style.stroke).gamma_multiply(0.3),
                );
                painter.text(
                    pos2(a.x + 8.0, a.y.max(b.y) + 4.0),
                    egui::Align2::LEFT_TOP,
                    format!("{pt:.0} pt"),
                    font(11.0, W::Medium),
                    ACCENT,
                );
            }
        }

        if let Drag::SectionCreate { start, end } = self.cv.drag {
            let r = ts * Rect::from_two_pos(start, end);
            painter.rect_filled(r, 8.0, ACCENT.gamma_multiply(0.07));
            painter.rect_stroke(
                r,
                8.0,
                egui::Stroke::new(1.5, ACCENT),
                egui::StrokeKind::Inside,
            );
            painter.text(
                r.left_top() + vec2(12.0, 7.0),
                egui::Align2::LEFT_TOP,
                "Sección",
                font(14.0, W::Semibold),
                ACCENT,
            );
        }

        // Conectores: resalta el elemento al que se pegaría el extremo que se arrastra.
        let pointer = ctx
            .input(|i| i.pointer.interact_pos())
            .map(|p| self.cv.to_page(p));
        let dragging_end = match &self.cv.drag {
            Drag::Create { id, .. } => Some(*id),
            Drag::Resize {
                handle: Handle::Start | Handle::End,
                orig,
                ..
            } => Some(orig.id),
            _ => None,
        }
        .filter(|id| {
            self.page()
                .elements
                .iter()
                .any(|e| e.id == *id && matches!(&e.body, Body::Shape(s) if s.kind.is_linear()))
        });
        let hovering_line_tool =
            self.cv.idle() && matches!(self.cv.tool, Tool::Arrow | Tool::Line) && bg.hovered();
        if let Some(p) = pointer.filter(|_| dragging_end.is_some() || hovering_line_tool) {
            if let Some(t) = self.bind_target(p, dragging_end.unwrap_or(0)) {
                if let Some(e) = self.page().elements.iter().find(|e| e.id == t) {
                    let r = (ts * e.bbox(self.cv.th(t))).expand(4.0);
                    painter.rect_stroke(
                        r,
                        6.0,
                        egui::Stroke::new(2.0, ACCENT.gamma_multiply(0.8)),
                        egui::StrokeKind::Outside,
                    );
                }
            }
        }
        // Puntos de conexión al pasar sobre un elemento (herramienta de selección).
        if self.cv.tool == Tool::Select && self.cv.idle() && bg.hovered() {
            if let Some(p) = pointer {
                if self.handle_at(p).is_none() {
                    if let Some((_, dots)) = self.dot_target(p) {
                        for d in dots {
                            let c = ts * d;
                            let hot = d.distance(p) <= 8.0 / z;
                            painter.circle_filled(
                                c,
                                if hot { 6.0 } else { 4.5 },
                                if hot { ACCENT } else { Color32::WHITE },
                            );
                            painter.circle_stroke(
                                c,
                                if hot { 6.0 } else { 4.5 },
                                egui::Stroke::new(1.5, ACCENT),
                            );
                        }
                    }
                }
            }
        }

        // Nota adhesiva: vista previa bajo el puntero.
        if self.cv.tool == Tool::Sticky && self.cv.idle() && bg.hovered() {
            if let Some(p) = pointer {
                let r = ts * Rect::from_center_size(p, vec2(STICKY_SIZE, STICKY_SIZE));
                paint_sticky_paper(painter, r, self.cv.sticky_color, z, true);
            }
        }

        // Trazo en curso.
        if !self.cv.current.is_empty() {
            let (color, width) = self.ink_paint();
            paint_polyline(
                painter,
                self.cv.current.iter().map(|p| ts * *p).collect(),
                to_color(color),
                width * z,
            );
        }

        // Cursores.
        if !bg.hovered() {
            return;
        }
        let hover = ctx
            .input(|i| i.pointer.hover_pos())
            .map(|p| self.cv.to_page(p));
        let cursor = match self.cv.tool {
            Tool::Hand => Some(CursorIcon::Grab),
            Tool::Text | Tool::Artistic => Some(CursorIcon::Text),
            Tool::Pen | Tool::Highlighter => Some(CursorIcon::Crosshair),
            Tool::Eraser => {
                if let Some(p) = hover {
                    let r = self.cv.eraser;
                    painter.circle_stroke(ts * p, r * z, egui::Stroke::new(1.0, SECONDARY));
                }
                Some(CursorIcon::None)
            }
            Tool::Select => hover.and_then(|p| {
                let on_dot = self.dot_target(p).is_some_and(|(_, dots)| {
                    dots.iter().any(|d| d.distance(p) <= 8.0 / self.cv.zoom)
                });
                if let Some((h, _)) = self.handle_at(p) {
                    Some(h.cursor())
                } else if on_dot {
                    Some(CursorIcon::Crosshair)
                } else if self.cv.boxes.iter().any(|(r, ..)| r.contains(p))
                    || (ctx.input(|i| i.modifiers.command) && self.cv.links.iter().any(|(r, _)| r.contains(p)))
                {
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

        if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::T)) {
            self.set_tool(Tool::Artistic);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::S)) {
            self.set_tool(Tool::Section);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::D)) {
            self.set_tool(Tool::Spec);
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
                    if let Some(Element {
                        body: Body::Text { text, .. } | Body::Artistic { text, .. },
                        ..
                    }) = self.page().elements.iter().find(|e| e.id == id)
                    {
                        let end = text.chars().count();
                        self.begin_edit(ctx, id, end);
                    } else if self.page().elements.iter().any(|e| e.id == id && e.is_sticky()) {
                        self.edit_sticky(ctx, id);
                    } else if self.page().elements.iter().any(|e| e.id == id && e.is_labelable()) {
                        // Enter sobre una figura seleccionada: escribir su etiqueta.
                        self.edit_label(ctx, id);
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
            let sel = self.expanded_selection();
            for e in self
                .page_mut()
                .elements
                .iter_mut()
                .filter(|e| sel.contains(&e.id))
            {
                e.translate(nudge);
            }
            self.update_section_membership();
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
                    let text: Vec<&str> = self
                        .cv
                        .clip
                        .iter()
                        .filter_map(|e| match &e.body {
                            Body::Text { text, .. } | Body::Artistic { text, .. } => {
                                Some(text.as_str())
                            }
                            _ => None,
                        })
                        .collect();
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
                        self.update_section_membership();
                        self.set_tool(Tool::Select);
                        self.dirty = true;
                    } else if !text.trim().is_empty() {
                        // Texto de otra app: un cuadro de texto nuevo, como en Excalidraw.
                        self.checkpoint();
                        let at = self
                            .pointer_on_page(ctx)
                            .unwrap_or(pos2(0.0, crate::content_bottom(self.page()) + 16.0));
                        let id = self.new_id();
                        self.page_mut().elements.push(Element {
                            id,
                            body: Body::Text {
                                pos: [at.x.max(0.0), at.y.max(0.0)],
                                width: BLOCK_WIDTH,
                                text,
                                color: None,
                            },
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
        let bbox = copies
            .iter()
            .map(|e| e.bbox(self.cv.th(e.id)))
            .reduce(|a, b| a.union(b));
        match (self.pointer_on_page(ctx), bbox) {
            (Some(p), Some(b)) => p - b.center(),
            _ => vec2(20.0, 20.0),
        }
    }

    // ---------- Zoom ----------

    /// Cambia el zoom manteniendo quieto el punto de la hoja que está bajo `anchor` (pantalla).
    pub fn zoom_to(&mut self, new: f32, anchor: Pos2) {
        let z = self.cv.zoom;
        let nz = new.clamp(ZOOM_MIN, ZOOM_MAX);
        if (nz - z).abs() < 1e-4 {
            return;
        }
        let p = self.cv.to_page(anchor).to_vec2();
        // El desplazamiento nuevo es el viejo + p·(nz − z); `pan` se resta del desplazamiento.
        self.cv.pan -= p * (nz - z);
        self.cv.zoom = nz;
    }

    /// Ctrl + rueda (o pellizco en el panel táctil) hacia el puntero, y Ctrl + / Ctrl − / Ctrl 0
    /// hacia el centro de la vista, como en Affinity.
    pub fn zoom_input(&mut self, ctx: &egui::Context, view: Rect) {
        let (zd, hover) = ctx.input(|i| (i.zoom_delta(), i.pointer.hover_pos()));
        if zd != 1.0 {
            if let Some(h) = hover.filter(|h| view.contains(*h)) {
                self.zoom_to(self.cv.zoom * zd, h);
            }
        }
        let cmd = Modifiers::COMMAND;
        let (zoom_in, zoom_out, reset) = ctx.input_mut(|i| {
            (
                i.consume_key(cmd, Key::Plus) || i.consume_key(cmd, Key::Equals),
                i.consume_key(cmd, Key::Minus),
                i.consume_key(cmd, Key::Num0),
            )
        });
        let z = self.cv.zoom;
        if zoom_in {
            self.zoom_to(next_zoom_step(z, true), view.center());
        } else if zoom_out {
            self.zoom_to(next_zoom_step(z, false), view.center());
        } else if reset {
            self.zoom_to(1.0, view.center());
        }
    }

    /// Indicador de zoom flotante (abajo a la izquierda): − 100 % +.
    pub fn zoom_controls(&mut self, ctx: &egui::Context, view: Rect) {
        let z = self.cv.zoom;
        let mut target = None;
        egui::Area::new(egui::Id::unique("zoom_controls"))
            .order(egui::Order::Foreground)
            .fixed_pos(zoom_controls_position(view, self.cv.palette_rect))
            .pivot(egui::Align2::LEFT_TOP)
            .show(ctx, |ui| {
                floating_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                        let btn = |ui: &mut egui::Ui, label: String, w: f32, tip: &str| {
                            let text = RichText::new(label)
                                .font(font(13.0, W::Medium))
                                .color(LABEL);
                            ui.add(egui::Button::new(text).frame(false).min_size(vec2(w, 28.0)))
                                .on_hover_text(tip)
                                .clicked()
                        };
                        if btn(ui, "−".into(), 28.0, "Alejar — Ctrl + rueda o Ctrl −") {
                            target = Some(next_zoom_step(z, false));
                        }
                        if btn(
                            ui,
                            format!("{:.0} %", z * 100.0),
                            58.0,
                            "Volver al 100 % — Ctrl 0",
                        ) {
                            target = Some(1.0);
                        }
                        if btn(ui, "+".into(), 28.0, "Acercar — Ctrl + rueda o Ctrl +") {
                            target = Some(next_zoom_step(z, true));
                        }
                    });
                });
            });
        if let Some(t) = target {
            self.zoom_to(t, view.center());
        }
    }

    // ---------- Paneles flotantes ----------

    /// Paleta de herramientas flotante, abajo en el centro (como la barra de Excalidraw).
    pub fn tool_palette(&mut self, ctx: &egui::Context, view: Rect) {
        let resp = egui::Area::new(egui::Id::unique("tool_palette"))
            .order(egui::Order::Foreground)
            .fixed_pos(view.center_bottom() - vec2(0.0, 18.0))
            .pivot(egui::Align2::CENTER_BOTTOM)
            .show(ctx, |ui| {
                floating_frame().show(ui, |ui| {
                    // Si no cabe en una fila, se reparte en dos.
                    ui.set_max_width((view.width() - 40.0).max(200.0));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                        let tip = if self.cv.locked {
                            "Herramienta fijada (Q)"
                        } else {
                            "Fijar herramienta tras dibujar (Q)"
                        };
                        if icon_button(
                            ui,
                            Icon::Lock {
                                locked: self.cv.locked,
                            },
                            self.cv.locked,
                            tip,
                        )
                        .clicked()
                        {
                            self.cv.locked = !self.cv.locked;
                        }
                        divider(ui);
                        for (tool, icon, key, tip) in TOOLS {
                            let r = tool_button(ui, icon, self.cv.tool == tool, key, tip);
                            if r.clicked() {
                                self.set_tool(tool);
                            }
                            if tool == Tool::Artistic {
                                if tool_button(ui, Icon::Photo, false, "9", "Insertar imagen — 9")
                                    .clicked()
                                {
                                    self.pick_images();
                                }
                            }
                        }
                        divider(ui);
                        let can_undo = !self.cv.undo.is_empty();
                        let can_redo = !self.cv.redo.is_empty();
                        if ui
                            .add_enabled_ui(can_undo, |ui| {
                                icon_button(ui, Icon::Undo, false, "Deshacer (Ctrl+Z)")
                            })
                            .inner
                            .clicked()
                        {
                            self.undo();
                        }
                        if ui
                            .add_enabled_ui(can_redo, |ui| {
                                icon_button(ui, Icon::Redo, false, "Rehacer (Ctrl+Shift+Z)")
                            })
                            .inner
                            .clicked()
                        {
                            self.redo();
                        }
                    });
                });
            });
        self.cv.palette_rect = resp.response.rect;
        if self.cv.tool.is_ink() {
            self.ink_bar(ctx, view);
        }
        if self.cv.tool == Tool::Section || self.selected_section().is_some() {
            self.section_bar(ctx, view);
        }
        if self.cv.tool == Tool::Spec || self.selected_spec().is_some() {
            self.spec_bar(ctx, view);
        }
        if self.cv.tool == Tool::Sticky || !self.selected_stickies().is_empty() {
            self.sticky_bar(ctx, view);
        }
    }

    fn selected_spec(&self) -> Option<u64> {
        self.cv.selection.iter().copied().find(|id| {
            self.page()
                .elements
                .iter()
                .any(|e| e.id == *id && e.is_spec())
        })
    }

    fn spec_bar(&mut self, ctx: &egui::Context, view: Rect) {
        let anchor = if self.cv.palette_rect.is_positive() {
            self.cv.palette_rect.center_top() - vec2(0.0, 8.0)
        } else {
            view.center_bottom() - vec2(0.0, 80.0)
        };
        let selected = self.selected_spec();
        let editing = selected.is_some_and(|id| self.cv.editing_spec == Some(id));
        let mut edit = false;
        egui::Area::new(egui::Id::unique("spec_bar"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .show(ctx, |ui| {
                floating_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Spec · Markdown")
                                .font(font(12.0, W::Medium))
                                .color(SECONDARY),
                        );
                        if let Some(id) = selected {
                            if ui
                                .button(if editing { "Cerrar" } else { "Editar Markdown" })
                                .clicked()
                            {
                                edit = true;
                            }
                            ui.label(
                                RichText::new("Doble clic para editar")
                                    .font(font(10.5, W::Regular))
                                    .color(TERTIARY),
                            );
                            let _ = id;
                        } else {
                            ui.label(
                                RichText::new("Clic en el lienzo para crear")
                                    .font(font(10.5, W::Regular))
                                    .color(TERTIARY),
                            );
                        }
                    });
                });
            });
        if edit {
            if let Some(id) = selected {
                self.cv.editing_spec = if editing { None } else { Some(id) };
                self.cv.spec_focus_pending = !editing;
                self.cv.spec_edit_checkpointed = false;
                self.cv.spec_vim_insert = false;
            }
        }
    }

    fn selected_section(&self) -> Option<(u64, String, [u8; 4])> {
        self.cv.selection.iter().find_map(|id| {
            self.page()
                .elements
                .iter()
                .find(|e| e.id == *id)
                .and_then(|e| match &e.body {
                    Body::Section { title, color, .. } => Some((*id, title.clone(), *color)),
                    _ => None,
                })
        })
    }

    /// Opciones contextuales de sección, en la misma posición que la barra de tinta.
    fn section_bar(&mut self, ctx: &egui::Context, view: Rect) {
        let anchor = if self.cv.palette_rect.is_positive() {
            self.cv.palette_rect.center_top() - vec2(0.0, 8.0)
        } else {
            view.center_bottom() - vec2(0.0, 80.0)
        };
        let selected = self.selected_section();
        let mut title = selected
            .as_ref()
            .map_or_else(|| self.cv.section_title.clone(), |(_, t, _)| t.clone());
        let mut title_changed = false;
        let mut new_color = None;
        egui::Area::new(egui::Id::unique("section_bar"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .show(ctx, |ui| {
                floating_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(5.0, 2.0);
                        ui.label(
                            RichText::new("Sección")
                                .font(font(12.0, W::Medium))
                                .color(SECONDARY),
                        );
                        title_changed = ui
                            .add(
                                egui::TextEdit::singleline(&mut title)
                                    .desired_width(120.0)
                                    .hint_text("Nombre"),
                            )
                            .changed();
                        divider(ui);
                        let current = selected
                            .as_ref()
                            .map_or(self.cv.section_color, |(_, _, c)| *c);
                        for color in STROKE_COLORS {
                            if color_dot(ui, to_color(color), current == color, false).clicked() {
                                new_color = Some(color);
                            }
                        }
                    });
                });
            });
        if title_changed {
            if let Some((id, _, _)) = &selected {
                self.checkpoint();
                if let Some(Element {
                    body: Body::Section { title: current, .. },
                    ..
                }) = self.page_mut().get_mut(*id)
                {
                    *current = title;
                    self.dirty = true;
                }
            } else {
                self.cv.section_title = title;
            }
        }
        if let Some(color) = new_color {
            self.cv.section_color = color;
            if let Some((id, _, _)) = &selected {
                self.checkpoint();
                if let Some(Element {
                    body: Body::Section { color: current, .. },
                    ..
                }) = self.page_mut().get_mut(*id)
                {
                    *current = color;
                    self.dirty = true;
                }
            }
        }
    }

    /// Barra de tinta sobre la paleta (como en FigJam): tipo de lápiz, grosor y colores Catppuccin.
    fn ink_bar(&mut self, ctx: &egui::Context, view: Rect) {
        let anchor = if self.cv.palette_rect.is_positive() {
            self.cv.palette_rect.center_top() - vec2(0.0, 8.0)
        } else {
            view.center_bottom() - vec2(0.0, 80.0)
        };
        let tool = self.cv.tool;
        let hl = tool == Tool::Highlighter;
        let prefs = if hl { self.cv.highlighter } else { self.cv.pen };
        let (colors, widths): (&[(&str, [u8; 4])], [f32; 3]) = if hl {
            (&CAT_HIGHLIGHT, HIGHLIGHT_WIDTHS)
        } else {
            (&CAT_INK, PEN_WIDTHS)
        };
        let mut new_tool = None;
        let mut new_prefs = prefs;
        egui::Area::new(egui::Id::unique("ink_bar"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .show(ctx, |ui| {
                floating_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(3.0, 2.0);
                        for (t, icon, tip) in [
                            (Tool::Pen, Icon::Pen, "Lápiz — P"),
                            (Tool::Highlighter, Icon::Highlighter, "Resaltador — M"),
                            (Tool::Eraser, Icon::Eraser, "Borrador — E"),
                        ] {
                            if tool_button(ui, icon, tool == t, "", tip).clicked() {
                                new_tool = Some(t);
                            }
                        }
                        if tool == Tool::Eraser {
                            divider(ui);
                            for (sz, tip) in ERASER_SIZES.iter().zip(["Pequeño", "Mediano", "Grande"]) {
                                let sel = (self.cv.eraser - sz).abs() < 0.01;
                                let r = option_button(ui, sel, tip, |p, r, col| {
                                    p.circle_stroke(r.center(), sz / 2.0 + 1.5, egui::Stroke::new(1.4, col));
                                });
                                if r.clicked() {
                                    self.cv.eraser = *sz;
                                }
                            }
                            return;
                        }
                        divider(ui);
                        for (w, tip) in widths.iter().zip(["Fino", "Medio", "Grueso"]) {
                            let col = to_color([
                                prefs.color[0],
                                prefs.color[1],
                                prefs.color[2],
                                if hl { 150 } else { 255 },
                            ]);
                            let sel = (prefs.width - w).abs() < 0.01;
                            let r = option_button(ui, sel, tip, |p, r, _| {
                                let rad = if hl { w / 3.2 } else { w / 1.4 + 1.5 };
                                p.circle_filled(r.center(), rad, col);
                            });
                            if r.clicked() {
                                new_prefs.width = *w;
                            }
                        }
                        divider(ui);
                        for (name, c) in colors {
                            if color_dot(ui, to_color(*c), prefs.color == *c, hl)
                                .on_hover_text(*name)
                                .clicked()
                            {
                                new_prefs.color = *c;
                            }
                        }
                        let mut col = to_color(prefs.color);
                        if ui
                            .color_edit_button_srgba(&mut col)
                            .on_hover_text("Otro color")
                            .changed()
                        {
                            new_prefs.color = col.to_srgba_unmultiplied();
                            new_prefs.color[3] = 255;
                        }
                    });
                });
            });
        if let Some(t) = new_tool {
            self.set_tool(t);
        }
        if hl {
            self.cv.highlighter = new_prefs;
        } else if tool == Tool::Pen {
            self.cv.pen = new_prefs;
        }
    }

    /// Panel de propiedades (derecha), visible al dibujar o con figuras/tinta seleccionadas.
    /// Cuadro de texto al que se aplica el dock de texto: el que se edita (o se acaba de editar)
    /// o el único seleccionado. El segundo valor indica si se usa la selección del cursor.
    fn text_dock_target(&self) -> Option<(u64, bool)> {
        let is_text = |id: u64| self.page().elements.iter().any(|e| e.id == id && e.is_text());
        if let Some(id) = self.active_block.filter(|id| is_text(*id)) {
            return Some((id, true));
        }
        match self.cv.selection[..] {
            [id] if is_text(id) => Some((id, false)),
            _ => None,
        }
    }

    /// Aplica un formato al cuadro de texto: a la selección del cursor si se está editando, o a
    /// todo el texto si solo está seleccionado. Después queda en edición.
    fn text_dock_format(&mut self, ctx: &egui::Context, id: u64, use_cursor: bool, f: Fmt) {
        if !use_cursor {
            self.checkpoint();
            let n = match self.page().elements.iter().find(|e| e.id == id) {
                Some(Element { body: Body::Text { text, .. }, .. }) => text.chars().count(),
                _ => return,
            };
            let mut state = egui::text_edit::TextEditState::load(ctx, te_id(id)).unwrap_or_default();
            state.cursor.set_char_range(Some(egui::text_selection::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(n),
            )));
            state.store(ctx, te_id(id));
            self.cv.selection.clear();
        }
        self.active_block = Some(id);
        self.pending_fmt = Some(f);
    }

    /// Crea un nodo hijo conectado a la derecha del cuadro `from`, como en los mapas mentales de
    /// FigJam, y lo deja en edición. Los hijos se apilan uno debajo de otro.
    fn add_mind_node(&mut self, ctx: &egui::Context, from: u64) {
        let Some(parent) = self.page().elements.iter().find(|e| e.id == from) else {
            return;
        };
        let pr = parent.bbox(self.cv.th(from));
        let color = match &parent.body {
            Body::Text { color, .. } => *color,
            _ => None,
        };
        let children_bottom = self
            .page()
            .elements
            .iter()
            .filter_map(|e| match &e.body {
                Body::Shape(s) if s.kind.is_linear() && s.bind_a == Some(from) => s.bind_b,
                _ => None,
            })
            .filter_map(|c| self.page().elements.iter().find(|e| e.id == c))
            .map(|c| c.bbox(self.cv.th(c.id)).bottom())
            .reduce(f32::max);
        let at = pos2(pr.right() + MIND_GAP_X, children_bottom.map_or(pr.top(), |b| b + MIND_GAP_Y));
        self.checkpoint();
        let node = self.new_id();
        let line = self.new_id();
        let style = Style { stroke: CAT_INK[1].1, width: 1.5, rough: 0, ..Style::default() };
        let page = self.page_mut();
        page.elements.push(Element {
            id: line,
            body: Body::Shape(Shape {
                kind: ShapeKind::Line,
                a: [pr.right(), pr.center().y],
                b: [at.x, at.y],
                style,
                seed: 1,
                bind_a: Some(from),
                bind_b: Some(node),
                route: Vec::new(),
                label: String::new(),
            }),
        });
        page.elements.push(Element {
            id: node,
            body: Body::Text { pos: [at.x, at.y], width: MIND_NODE_WIDTH, text: String::new(), color },
        });
        self.cv.undo.pop(); // `begin_edit` vuelve a guardar; el punto de deshacer es antes de crear.
        self.begin_edit(ctx, node, 0);
        self.dirty = true;
    }

    /// Dock flotante del cuadro de texto (como en FigJam): color, estilo de párrafo, negrita,
    /// tachado, enlace, listas y nodo de mapa conceptual.
    pub fn text_dock(&mut self, ctx: &egui::Context, view: Rect) {
        let Some((id, use_cursor)) = self.text_dock_target() else {
            self.cv.text_colors_open = false;
            return;
        };
        if !self.cv.idle() || !matches!(self.cv.tool, Tool::Select | Tool::Text) {
            return;
        }
        let Some(e) = self.page().elements.iter().find(|e| e.id == id) else {
            return;
        };
        let Body::Text { text, color, .. } = &e.body else {
            return;
        };
        let r = self.cv.ts() * e.bbox(self.cv.th(id));
        // Párrafo de referencia: el del cursor si se edita, si no la primera línea.
        let cursor = if use_cursor {
            egui::text_edit::TextEditState::load(ctx, te_id(id))
                .and_then(|s| s.cursor.char_range())
                .map_or(0, |c| c.primary.index.0)
        } else {
            0
        };
        let line = text.chars().take(cursor).filter(|c| *c == '\n').count();
        let kind = richtext::parse_prefix(text.split('\n').nth(line).unwrap_or("")).kind;
        let cur_color = color.unwrap_or(CAT_INK[0].1);
        let has_color = color.is_some();

        // Encima del cuadro; si no cabe, debajo.
        let above = r.top() - 64.0 > view.top();
        let (pos, pivot) = if above {
            (pos2(r.left(), r.top() - 10.0), egui::Align2::LEFT_BOTTOM)
        } else {
            // Debajo deja sitio para el botón de nodo hermano.
            (pos2(r.left(), r.bottom() + 46.0), egui::Align2::LEFT_TOP)
        };
        let pos = pos2(pos.x.clamp(view.left() + 8.0, (view.right() - 460.0).max(view.left() + 8.0)), pos.y);

        let mut fmt = None;
        let mut new_color: Option<Option<[u8; 4]>> = None;
        let mut node = false;
        let mut toggle_colors = false;
        let colors_open = self.cv.text_colors_open;
        egui::Area::new(egui::Id::unique("text_dock"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .pivot(pivot)
            .show(ctx, |ui| {
                floating_frame().show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(3.0, 4.0);
                    ui.horizontal(|ui| {
                        // Círculo de color.
                        let (cr, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                        let c = cr.center();
                        ui.painter().circle_filled(c, 10.0, to_color(cur_color));
                        let ring = if colors_open { ACCENT } else { Color32::from_black_alpha(40) };
                        ui.painter().circle_stroke(c, 13.0, egui::Stroke::new(1.5, ring));
                        if resp.on_hover_text("Color del texto").on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            toggle_colors = true;
                        }
                        divider(ui);
                        // Estilo de párrafo.
                        let styles = [
                            (Fmt::Heading(1), richtext::Kind::Heading(1), "Título"),
                            (Fmt::Heading(2), richtext::Kind::Heading(2), "Subtítulo"),
                            (Fmt::Heading(3), richtext::Kind::Heading(3), "Encabezado"),
                            (Fmt::Paragraph, richtext::Kind::Normal, "Texto"),
                        ];
                        let current = styles.iter().find(|(_, k, _)| *k == kind).map_or("Texto", |s| s.2);
                        egui::ComboBox::from_id_salt(("text_dock_style", id))
                            .selected_text(RichText::new(current).font(font(13.0, W::Medium)))
                            .width(104.0)
                            .show_ui(ui, |ui| {
                                for (f, k, label) in styles {
                                    let size = match k {
                                        richtext::Kind::Heading(1) => 20.0,
                                        richtext::Kind::Heading(2) => 17.0,
                                        richtext::Kind::Heading(3) => 15.0,
                                        _ => 13.5,
                                    };
                                    let w = if k == richtext::Kind::Normal { W::Regular } else { W::Semibold };
                                    let text = RichText::new(label).font(font(size, w));
                                    if ui.selectable_label(k == kind, text).clicked() {
                                        fmt = Some(f);
                                    }
                                }
                            });
                        divider(ui);
                        let glyph = |ui: &mut egui::Ui, label: RichText, tip: &str| {
                            ui.add(egui::Button::new(label).frame(false).min_size(vec2(30.0, 30.0)))
                                .on_hover_text(tip)
                                .clicked()
                        };
                        if glyph(ui, RichText::new("B").font(font(15.0, W::Semibold)).color(LABEL), "Negrita — Ctrl+B") {
                            fmt = Some(Fmt::Bold);
                        }
                        if glyph(ui, RichText::new("S").font(font(15.0, W::Medium)).color(LABEL).strikethrough(), "Tachado — Ctrl+Shift+X") {
                            fmt = Some(Fmt::Strike);
                        }
                        let link = option_button(ui, false, "Enlace (Ctrl+clic para abrirlo)", |p, r, col| {
                            let c = r.center();
                            let st = egui::Stroke::new(1.6, col);
                            p.rect_stroke(Rect::from_center_size(c + vec2(-3.5, 2.0), vec2(9.0, 5.5)), 2.7, st, egui::StrokeKind::Middle);
                            p.rect_stroke(Rect::from_center_size(c + vec2(3.5, -2.0), vec2(9.0, 5.5)), 2.7, st, egui::StrokeKind::Middle);
                        });
                        if link.clicked() {
                            fmt = Some(Fmt::Link);
                        }
                        divider(ui);
                        let lists = [
                            (Fmt::Bullet, richtext::Kind::Bullet, "Lista con viñetas — Ctrl+."),
                            (Fmt::Numbered, richtext::Kind::Number(1), "Lista numerada — Ctrl+/"),
                            (Fmt::TaskCycle, richtext::Kind::Task(false), "Lista de tareas — Ctrl+1"),
                        ];
                        for (f, k, tip) in lists {
                            let sel = std::mem::discriminant(&k) == std::mem::discriminant(&kind);
                            let resp = option_button(ui, sel, tip, |p, r, col| {
                                for row in 0..3 {
                                    let y = r.top() + 9.0 + row as f32 * 6.0;
                                    let x = r.left() + 9.0;
                                    match f {
                                        Fmt::Bullet => {
                                            p.circle_filled(pos2(x, y), 1.6, col);
                                        }
                                        Fmt::Numbered => {
                                            p.text(pos2(x, y), egui::Align2::CENTER_CENTER, format!("{}", row + 1), font(7.5, W::Semibold), col);
                                        }
                                        _ => {
                                            p.rect_stroke(Rect::from_center_size(pos2(x, y), vec2(4.0, 4.0)), 1.0, egui::Stroke::new(1.0, col), egui::StrokeKind::Middle);
                                        }
                                    }
                                    p.line_segment([pos2(x + 5.0, y), pos2(r.right() - 7.0, y)], egui::Stroke::new(1.3, col));
                                }
                            });
                            if resp.clicked() {
                                fmt = Some(f);
                            }
                        }
                        divider(ui);
                        let node_btn = option_button(ui, false, "Añadir nodo hijo (mapa conceptual)", paint_add_child);
                        if node_btn.clicked() {
                            node = true;
                        }
                    });
                    if colors_open {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(1.0, 2.0);
                            if color_dot(ui, to_color(CAT_INK[0].1), !has_color, false).on_hover_text("Automático").clicked() {
                                new_color = Some(None);
                            }
                            for (name, c) in CAT_INK.iter().skip(1) {
                                if color_dot(ui, to_color(*c), has_color && cur_color == *c, false).on_hover_text(*name).clicked() {
                                    new_color = Some(Some(*c));
                                }
                            }
                        });
                    }
                });
            });

        if toggle_colors {
            self.cv.text_colors_open = !self.cv.text_colors_open;
        }
        if let Some(c) = new_color {
            self.checkpoint();
            if let Some(Element { body: Body::Text { color, .. }, .. }) = self.page_mut().get_mut(id) {
                *color = c;
            }
            self.dirty = true;
            self.cv.text_colors_open = false;
            if use_cursor {
                self.focus_block = Some(id);
            }
        }
        if let Some(f) = fmt {
            self.text_dock_format(ctx, id, use_cursor, f);
        }
        // Botón redondo bajo el cuadro: añadir un nodo hermano (mismo padre, debajo).
        let sibling = egui::Area::new(egui::Id::unique("mind_sibling"))
            .order(egui::Order::Foreground)
            .fixed_pos(r.center_bottom() + vec2(0.0, 8.0))
            .pivot(egui::Align2::CENTER_TOP)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                let c = rect.center();
                let hot = resp.hovered();
                ui.painter().circle_filled(c, 11.0, if hot { ACCENT } else { Color32::WHITE });
                ui.painter().circle_stroke(c, 11.0, egui::Stroke::new(1.3, if hot { ACCENT } else { SEPARATOR }));
                let col = if hot { Color32::WHITE } else { ACCENT };
                let st = egui::Stroke::new(1.8, col);
                ui.painter().line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], st);
                ui.painter().line_segment([c - vec2(0.0, 5.0), c + vec2(0.0, 5.0)], st);
                resp.on_hover_text("Añadir nodo hermano").on_hover_cursor(CursorIcon::PointingHand).clicked()
            })
            .inner;

        if node {
            self.add_mind_node(ctx, id);
        } else if sibling {
            self.add_mind_sibling(ctx, id);
        }
    }

    /// Nodo padre de `id` en un mapa conceptual: el elemento del que sale el conector que llega a él.
    fn mind_parent(&self, id: u64) -> Option<u64> {
        self.page().elements.iter().find_map(|e| match &e.body {
            Body::Shape(s) if s.kind.is_linear() && s.bind_b == Some(id) => s.bind_a,
            _ => None,
        })
    }

    /// Añade un hermano de `id`: un hijo más de su padre (debajo del último). Si `id` no tiene
    /// padre, crea un cuadro suelto justo debajo, alineado a la izquierda.
    fn add_mind_sibling(&mut self, ctx: &egui::Context, id: u64) {
        if let Some(parent) = self.mind_parent(id) {
            self.add_mind_node(ctx, parent);
            return;
        }
        let Some(e) = self.page().elements.iter().find(|e| e.id == id) else {
            return;
        };
        let r = e.bbox(self.cv.th(id));
        let (width, color) = match &e.body {
            Body::Text { width, color, .. } => (*width, *color),
            _ => (MIND_NODE_WIDTH, None),
        };
        self.checkpoint();
        let node = self.new_id();
        self.page_mut().elements.push(Element {
            id: node,
            body: Body::Text { pos: [r.left(), r.bottom() + MIND_GAP_Y], width, text: String::new(), color },
        });
        self.cv.undo.pop(); // `begin_edit` vuelve a guardar; el punto de deshacer es antes de crear.
        self.begin_edit(ctx, node, 0);
        self.dirty = true;
    }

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
        let art_target = self.artistic_target();
        let art_ui = art_target.is_some() || tool == Tool::Artistic;
        // Valores mostrados: los del texto artístico elegido, o los de la herramienta.
        let (art_size, art_color, art_bold) = art_target
            .and_then(|id| self.page().elements.iter().find(|e| e.id == id))
            .and_then(|e| match &e.body {
                Body::Artistic {
                    size, color, bold, ..
                } => Some((*size, *color, *bold)),
                _ => None,
            })
            .unwrap_or((self.cv.art_size, self.cv.style.stroke, self.cv.art_bold));
        // El texto en edición no está en la selección: se le aplican los cambios aparte.
        let art_extra = art_target.filter(|id| !self.cv.selection.contains(id));
        if !(shape_ui || has_ink || tool.uses_style() || has_sel || art_ui) {
            return;
        }
        let closed = sel_kinds
            .iter()
            .any(|b| matches!(b, Body::Shape(s) if !s.kind.is_linear()))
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
                    if art_ui {
                        section_label(ui, "Texto artístico");
                        ui.horizontal(|ui| {
                            for c in STROKE_COLORS {
                                if swatch(ui, Some(to_color(c)), art_color == c).clicked() {
                                    change = Some(StyleChange::Stroke(c));
                                }
                            }
                            let mut col = to_color(art_color);
                            if ui.color_edit_button_srgba(&mut col).changed() {
                                change = Some(StyleChange::Stroke(col.to_srgba_unmultiplied()));
                            }
                        });
                        section_label(ui, "Tamaño de letra");
                        let mut sz = art_size;
                        let r = ui.add(
                            egui::Slider::new(&mut sz, ARTISTIC_MIN..=ARTISTIC_MAX)
                                .logarithmic(true)
                                .max_decimals(0)
                                .suffix(" pt"),
                        );
                        if r.changed() {
                            change = Some(StyleChange::FontSize(sz.round()));
                        }
                        ui.horizontal(|ui| {
                            for pt in [24.0, 48.0, 72.0, 120.0] {
                                let sel = (art_size - pt).abs() < 0.5;
                                let label = RichText::new(format!("{pt:.0}")).color(if sel {
                                    ACCENT
                                } else {
                                    LABEL
                                });
                                if ui
                                    .add(egui::Button::new(label).fill(theme::FIELD))
                                    .clicked()
                                {
                                    change = Some(StyleChange::FontSize(pt));
                                }
                            }
                            let b = RichText::new("B")
                                .font(font(13.0, W::Semibold))
                                .color(if art_bold { ACCENT } else { LABEL });
                            if ui
                                .add(egui::Button::new(b).fill(theme::FIELD).selected(art_bold))
                                .on_hover_text("Negrita")
                                .clicked()
                            {
                                change = Some(StyleChange::Bold(!art_bold));
                            }
                        });
                    }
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
                            if swatch(ui, None, st.background.is_none())
                                .on_hover_text("Transparente")
                                .clicked()
                            {
                                change = Some(StyleChange::Background(None));
                            }
                            for c in BG_COLORS {
                                if swatch(ui, Some(to_color(c)), st.background == Some(c)).clicked()
                                {
                                    change = Some(StyleChange::Background(Some(c)));
                                }
                            }
                            let mut col = st.background.map_or(Color32::WHITE, to_color);
                            if ui.color_edit_button_srgba(&mut col).changed() {
                                change = Some(StyleChange::Background(Some(
                                    col.to_srgba_unmultiplied(),
                                )));
                            }
                        });
                        if st.background.is_some() {
                            section_label(ui, "Relleno");
                            ui.horizontal(|ui| {
                                for (f, tip) in [
                                    (Fill::Hachure, "Rayado"),
                                    (Fill::CrossHatch, "Cruzado"),
                                    (Fill::Solid, "Sólido"),
                                ] {
                                    let r = option_button(ui, st.fill == f, tip, |p, r, col| {
                                        let sq = r.shrink(7.0);
                                        match f {
                                            Fill::Solid => {
                                                p.rect_filled(sq, 2.0, col);
                                            }
                                            _ => {
                                                p.rect_stroke(
                                                    sq,
                                                    2.0,
                                                    egui::Stroke::new(1.2, col),
                                                    egui::StrokeKind::Middle,
                                                );
                                                for k in 0..4 {
                                                    let x = sq.left() + 3.0 + k as f32 * 4.0;
                                                    p.line_segment(
                                                        [
                                                            pos2(x, sq.bottom() - 1.0),
                                                            pos2(x + 5.0, sq.top() + 1.0),
                                                        ],
                                                        egui::Stroke::new(1.0, col),
                                                    );
                                                    if f == Fill::CrossHatch {
                                                        p.line_segment(
                                                            [
                                                                pos2(x, sq.top() + 1.0),
                                                                pos2(x + 5.0, sq.bottom() - 1.0),
                                                            ],
                                                            egui::Stroke::new(1.0, col),
                                                        );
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
                                let r = option_button(
                                    ui,
                                    (st.width - w).abs() < 0.01,
                                    tip,
                                    |p, r, col| {
                                        p.line_segment(
                                            [
                                                r.left_center() + vec2(7.0, 0.0),
                                                r.right_center() - vec2(7.0, 0.0),
                                            ],
                                            egui::Stroke::new(*w, col),
                                        );
                                    },
                                );
                                if r.clicked() {
                                    change = Some(StyleChange::Width(*w));
                                }
                            }
                        });
                    }
                    if shape_ui {
                        section_label(ui, "Tipo de línea");
                        ui.horizontal(|ui| {
                            for (d, tip) in [
                                (Dash::Solid, "Continua"),
                                (Dash::Dashed, "Discontinua"),
                                (Dash::Dotted, "Punteada"),
                            ] {
                                let r = option_button(ui, st.dash == d, tip, |p, r, col| {
                                    let pts = [
                                        r.left_center() + vec2(6.0, 0.0),
                                        r.right_center() - vec2(6.0, 0.0),
                                    ];
                                    let stroke = egui::Stroke::new(1.6, col);
                                    match d {
                                        Dash::Solid => {
                                            p.line_segment(pts, stroke);
                                        }
                                        Dash::Dashed => p.extend(egui::Shape::dashed_line(
                                            &pts, stroke, 4.0, 3.0,
                                        )),
                                        Dash::Dotted => {
                                            p.extend(egui::Shape::dotted_line(&pts, col, 4.0, 1.0))
                                        }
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
                                            let y =
                                                r.center().y + (t * 9.0).sin() * lvl as f32 * 1.6;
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
                        let r = ui.add(
                            egui::Slider::new(&mut op, 10..=100)
                                .show_value(true)
                                .suffix(" %"),
                        );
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
                                if ui
                                    .add(egui::Button::new(label).fill(theme::FIELD))
                                    .on_hover_text(tip)
                                    .clicked()
                                {
                                    action = Some(a);
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui
                                .add(egui::Button::new("Duplicar").fill(theme::FIELD))
                                .on_hover_text("Ctrl+D")
                                .clicked()
                            {
                                action = Some(2);
                            }
                            let del = RichText::new("Borrar").color(Color32::from_rgb(224, 49, 49));
                            if ui
                                .add(egui::Button::new(del).fill(theme::FIELD))
                                .on_hover_text("Supr")
                                .clicked()
                            {
                                action = Some(3);
                            }
                        });
                    }
                });
            });

        if let Some(ch) = change {
            if has_sel || art_extra.is_some() {
                self.checkpoint();
            }
            self.apply_style(ch, art_extra);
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
        .shadow(egui::epaint::Shadow {
            offset: [0, 6],
            blur: 22,
            spread: 0,
            color: Color32::from_black_alpha(34),
        })
        .inner_margin(Margin::symmetric(8, 6))
}

fn zoom_controls_position(view: Rect, palette: Rect) -> Pos2 {
    let size = vec2(134.0, 40.0);
    let max_x = (view.right() - size.x).max(view.left());
    let max_y = (view.bottom() - size.y).max(view.top());
    let left = (view.left() + 14.0).clamp(view.left(), max_x);
    let right = (view.right() - 14.0 - size.x).clamp(view.left(), max_x);
    let top = (view.top() + 14.0).clamp(view.top(), max_y);
    let bottom = (view.bottom() - 18.0 - size.y).clamp(view.top(), max_y);
    let candidates = [
        Rect::from_min_size(pos2(left, bottom), size),
        Rect::from_min_size(pos2(right, bottom), size),
        Rect::from_min_size(pos2(left, top), size),
        Rect::from_min_size(pos2(right, top), size),
        Rect::from_min_size(
            pos2((view.center().x - size.x / 2.0).clamp(view.left(), max_x), top),
            size,
        ),
    ];
    let palette_guard = if palette.is_positive() {
        palette.expand(10.0)
    } else {
        palette
    };

    candidates
        .iter()
        .find(|candidate| view.contains_rect(**candidate) && !palette_guard.intersects(**candidate))
        .or_else(|| {
            candidates
                .iter()
                .filter(|candidate| view.contains_rect(**candidate))
                .max_by(|a, b| {
                    a.center()
                        .distance(palette_guard.center())
                        .total_cmp(&b.center().distance(palette_guard.center()))
                })
        })
        .map_or(pos2(left, top), |candidate| candidate.min)
}

fn divider(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 26.0), Sense::hover());
    ui.painter()
        .vline(r.center().x, r.y_range(), egui::Stroke::new(1.0, SEPARATOR));
}

fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(text)
            .font(font(11.5, W::Medium))
            .color(SECONDARY),
    );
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
    ui.painter().text(
        rect.right_bottom() - vec2(4.0, 2.0),
        egui::Align2::RIGHT_BOTTOM,
        key,
        font(8.5, W::Medium),
        TERTIARY,
    );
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
            ui.painter().line_segment(
                [
                    r.left_bottom() + vec2(3.0, -3.0),
                    r.right_top() + vec2(-3.0, 3.0),
                ],
                egui::Stroke::new(1.5, Color32::from_rgb(224, 49, 49)),
            );
        }
    }
    ui.painter().rect_stroke(
        r,
        5.0,
        egui::Stroke::new(1.0, Color32::from_black_alpha(30)),
        egui::StrokeKind::Inside,
    );
    if selected {
        ui.painter().rect_stroke(
            rect,
            6.0,
            egui::Stroke::new(1.8, ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    resp
}

/// Icono «añadir hijo» de mapa conceptual: un nodo, una rama y un nodo nuevo con «+».
fn paint_add_child(p: &egui::Painter, r: Rect, col: Color32) {
    let st = egui::Stroke::new(1.4, col);
    let parent = Rect::from_center_size(r.center() + vec2(-8.0, 0.0), vec2(8.0, 8.0));
    let child = Rect::from_center_size(r.center() + vec2(7.0, 0.0), vec2(10.0, 10.0));
    p.rect_stroke(parent, 2.0, st, egui::StrokeKind::Middle);
    p.rect_filled(child, 2.5, col);
    p.line_segment([parent.right_center(), child.left_center()], st);
    let w = egui::Stroke::new(1.4, Color32::WHITE);
    let c = child.center();
    p.line_segment([c - vec2(3.0, 0.0), c + vec2(3.0, 0.0)], w);
    p.line_segment([c - vec2(0.0, 3.0), c + vec2(0.0, 3.0)], w);
}

/// Muestra de color redonda de la barra de tinta. Con `soft` se ve como un resaltador.
fn color_dot(ui: &mut egui::Ui, color: Color32, selected: bool, soft: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 30.0), Sense::click());
    let c = rect.center();
    let grow = if resp.hovered() { 1.0 } else { 0.0 };
    if selected {
        ui.painter()
            .circle_stroke(c, 12.0, egui::Stroke::new(2.0, color));
    }
    let fill = if soft {
        color.gamma_multiply(0.75)
    } else {
        color
    };
    ui.painter().circle_filled(c, 8.5 + grow, fill);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Botón de opción con vista previa dibujada.
fn option_button(
    ui: &mut egui::Ui,
    selected: bool,
    tip: &str,
    paint: impl FnOnce(&egui::Painter, Rect, Color32),
) -> Response {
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
    fn connector_enters_perpendicular_to_side() {
        // B a la derecha y algo más abajo que A: lados derecho de A e izquierdo de B.
        let ra = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 60.0));
        let rb = Rect::from_min_size(pos2(300.0, 120.0), vec2(100.0, 60.0));
        let (na, nb) = pick_sides(ra, rb);
        assert_eq!((na, nb), (vec2(1.0, 0.0), vec2(-1.0, 0.0)));
        let (a, b) = (port(ra, na, CONNECT_GAP), port(rb, nb, CONNECT_GAP));
        let route = connector_route(a, Some(na), b, Some(nb), &[ra, rb]);
        assert_eq!((route[0], *route.last().unwrap()), (a, b));
        // El último tramo llega en horizontal hacia la derecha: la punta apunta a B.
        let last = route[route.len() - 1] - route[route.len() - 2];
        assert!(last.y.abs() < 1e-3 && last.x > 0.0);
        // Ningún tramo cruza el interior de las figuras.
        for w in route.windows(2) {
            for r in [ra, rb] {
                let mid = w[0] + (w[1] - w[0]) / 2.0;
                assert!(!r.shrink(1.0).contains(mid), "{route:?}");
            }
        }
    }

    #[test]
    fn spec_statusline_stays_inside_card_at_any_zoom() {
        for z in [ZOOM_MIN, 0.5, 1.0, 2.0, ZOOM_MAX] {
            let card = TSTransform::new(vec2(30.0, 40.0), z) * Rect::from_min_size(pos2(10.0, 20.0), vec2(520.0, 620.0));
            let bar = spec_status_rect(card, z);
            assert!(card.contains_rect(bar), "zoom {z}");
            assert!((card.bottom() - bar.bottom() - 10.0 * z).abs() < 1e-3, "pegada al borde, zoom {z}");
        }
    }

    #[test]
    fn spec_statusline_position() {
        assert_eq!(spec_position("hola\nmundo", 0), "1:1");
        assert_eq!(spec_position("hola\nmundo", 7), "2:3");
        assert_eq!(spec_mode(true, true).0, "INSERT");
        assert_eq!(spec_mode(true, false).0, "NORMAL");
        assert_eq!(spec_mode(false, true).0, "EDIT");
        assert_eq!(spec_progress("a\nb\nc", 0), 0.0);
        assert_eq!(spec_progress("a\nb\nc", 4), 1.0);
    }

    #[test]
    fn zoom_steps() {
        assert_eq!(next_zoom_step(1.0, true), 1.25);
        assert_eq!(next_zoom_step(1.1, false), 1.0);
        assert_eq!(next_zoom_step(ZOOM_MAX, true), ZOOM_MAX);
        assert_eq!(next_zoom_step(ZOOM_MIN, false), ZOOM_MIN);
    }

    #[test]
    fn spec_card_scales_with_zoom_like_a_shape() {
        let element = Element {
            id: 1,
            body: Body::Spec {
                pos: [20.0, 30.0],
                size: [520.0, 620.0],
                title: String::new(),
                markdown: "# Hola".into(),
                vim_mode: false,
            },
        };
        // La caja está en coordenadas de página: al 200 % ocupa el doble en pantalla.
        let r = element.bbox(Vec2::ZERO);
        assert_eq!(r.size(), vec2(520.0, 620.0));
        let at_200 = TSTransform::new(Vec2::ZERO, 2.0) * r;
        assert_eq!(at_200.min, pos2(40.0, 60.0));
        assert_eq!(at_200.size(), vec2(1040.0, 1240.0));
        // Y el texto interno también: las letras se duplican.
        let mut job = spec_job("# Hola", 476.0);
        let base = job.sections[0].format.font_id.size;
        scale_job(&mut job, 2.0);
        assert_eq!(job.sections[0].format.font_id.size, base * 2.0);
    }

    #[test]
    fn zoom_controls_use_free_lower_side() {
        let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let palette = Rect::from_min_size(pos2(300.0, 540.0), vec2(200.0, 42.0));
        let position = zoom_controls_position(view, palette);
        let controls = Rect::from_min_size(position, vec2(134.0, 40.0));

        assert_eq!(position, pos2(14.0, 542.0));
        assert!(view.contains_rect(controls));
        assert!(!palette.expand(10.0).intersects(controls));
    }

    #[test]
    fn zoom_controls_move_above_wide_palette_in_narrow_view() {
        let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 220.0));
        let palette = Rect::from_min_size(pos2(12.0, 164.0), vec2(276.0, 40.0));
        let position = zoom_controls_position(view, palette);
        let controls = Rect::from_min_size(position, vec2(134.0, 40.0));

        assert_eq!(position, pos2(14.0, 14.0));
        assert!(view.contains_rect(controls));
        assert!(!palette.expand(10.0).intersects(controls));
    }

    #[test]
    fn constrain_square_and_angles() {
        let p = constrain(ShapeKind::Rectangle, pos2(0.0, 0.0), pos2(30.0, -10.0));
        assert_eq!(p, pos2(30.0, -30.0));
        let q = constrain(ShapeKind::Line, pos2(0.0, 0.0), pos2(100.0, 3.0));
        assert!(q.y.abs() < 1e-3);
    }
}
