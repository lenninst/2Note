//! Importación de cuadernos de Microsoft OneNote® (.onetoc2, .one, .onepkg).
//!
//! Lee los archivos con `onenote_parser` y los traduce al modelo de TwoNote:
//! cuaderno → secciones (los grupos de secciones se aplanan como «Grupo / Sección») → páginas.
//! En cada página, los contenedores de texto se convierten en cuadros de texto en la misma
//! posición, con el formato traducido a las marcas de TwoNote; las imágenes se copian a la
//! carpeta de imágenes y la tinta se convierte en trazos.

use crate::images;
use crate::model::{ImageItem, Notebook, Page, Section, Stroke, TextBlock, SECTION_COLORS};
use onenote_parser::contents::{
    Content, EmbeddedObject, Image, Ink, InkStroke, Outline, OutlineElement, OutlineItem, RichText,
    Table,
};
use onenote_parser::page::{Page as OnePage, PageContent};
use onenote_parser::property::common::ColorRef;
use onenote_parser::property::rich_text::ParagraphStyling;
use onenote_parser::section::{Section as OneSection, SectionEntry};
use onenote_parser::Parser;
use std::io::Read;
use std::path::Path;

/// Píxeles por unidad de maquetación de OneNote (media pulgada a 96 ppp).
const PX: f32 = 48.0;
/// Unidades de tinta (himétricas, 1/2540 de pulgada) por píxel a 96 ppp.
const INK_UNITS_PER_PX: f32 = 2540.0 / 96.0;
/// Ancho por defecto de un contenedor de texto (en medias pulgadas), como OneNote.
const DEFAULT_OUTLINE_WIDTH: f32 = 13.0;
/// Alto de un aviso de una línea dentro de un contenedor.
const LINE_HEIGHT: f32 = 24.0;
/// Marca de lista numerada en `List::list_format`.
const NUMBERED_LIST: char = '\u{fffd}';

pub struct ImportResult {
    pub notebook: Notebook,
    /// Siguiente id libre tras los usados en la importación.
    pub next_id: u64,
    pub stats: Stats,
}

#[derive(Default, Debug)]
pub struct Stats {
    pub sections: usize,
    pub pages: usize,
    pub images: usize,
    pub ink_groups: usize,
    pub attachments: usize,
    /// Elementos que no se pudieron traer tal cual (agrupados en el resumen).
    pub warnings: Vec<String>,
}

impl Stats {
    pub fn summary(&self) -> String {
        let mut parts = vec![
            plural(self.sections, "sección", "secciones"),
            plural(self.pages, "página", "páginas"),
        ];
        if self.images > 0 {
            parts.push(plural(self.images, "imagen", "imágenes"));
        }
        if self.ink_groups > 0 {
            parts.push(plural(self.ink_groups, "dibujo", "dibujos"));
        }
        let mut s = format!("Importado: {}.", parts.join(", "));
        if self.attachments > 0 {
            let verb = if self.attachments == 1 { "queda" } else { "quedan" };
            s.push_str(&format!(
                " {} {verb} como referencia de texto.",
                plural(self.attachments, "archivo adjunto", "archivos adjuntos")
            ));
        }
        if !self.warnings.is_empty() {
            s.push_str(&format!(" {} no se pudieron convertir.", plural(self.warnings.len(), "elemento", "elementos")));
        }
        s
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[cfg_attr(target_os = "android", allow(dead_code))] // solo lo usa el diálogo de archivo de escritorio
pub const EXTENSIONS: [&str; 3] = ["onetoc2", "one", "onepkg"];

/// Importa un cuaderno (`.onetoc2` o `.onepkg`) o una sección suelta (`.one`).
/// Los ids de bloques e imágenes empiezan en `start_id`.
pub fn import(path: &Path, img_dir: &Path, start_id: u64) -> Result<ImportResult, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    let path_str = path.to_string_lossy().into_owned();
    let typed = typed_path::TypedPath::derive(&path_str);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "OneNote".into());
    let parent_name = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| stem.clone());

    let parser = Parser::new();
    let mut cx = Converter {
        img_dir,
        next_id: start_id,
        stats: Stats::default(),
    };
    let fail = |e: onenote_parser::errors::Error| format!("No se pudo leer el archivo de OneNote: {e}");

    let notebook = match ext.as_str() {
        // En un cuaderno de OneNote el .onetoc2 suele llamarse «Open Notebook»: el nombre real es la carpeta.
        "onetoc2" => {
            let nb = parser.parse_notebook(typed).map_err(fail)?;
            cx.notebook(parent_name, nb.entries())
        }
        "onepkg" => {
            let nb = parser.parse_package(typed).map_err(fail)?;
            cx.notebook(stem, nb.entries())
        }
        "one" => {
            let section = parser.parse_section(typed).map_err(fail)?;
            let mut sections = Vec::new();
            cx.section(&mut sections, &section, "");
            Notebook {
                name: parent_name,
                sections,
                collapsed: false,
            }
        }
        _ => return Err("Formato no compatible: elige un archivo .onetoc2, .one o .onepkg".into()),
    };
    if notebook.sections.is_empty() {
        return Err("El cuaderno no contiene ninguna sección legible".into());
    }
    Ok(ImportResult {
        notebook,
        next_id: cx.next_id,
        stats: cx.stats,
    })
}

struct Converter<'a> {
    img_dir: &'a Path,
    next_id: u64,
    stats: Stats,
}

/// Texto pendiente de un contenedor, que se vuelca en un cuadro cuando aparece una imagen o tinta.
struct OutlineCursor {
    x: f32,
    y: f32,
    width: f32,
    lines: Vec<String>,
}

impl OutlineCursor {
    fn flush(&mut self, cx: &mut Converter, page: &mut Page) {
        while self.lines.last().is_some_and(|l| l.trim().is_empty()) {
            self.lines.pop();
        }
        if self.lines.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.lines).join("\n");
        let height = estimate_block_height(&text, self.width);
        page.blocks.push(TextBlock {
            id: cx.id(),
            pos: [self.x, self.y],
            width: self.width,
            text,
        });
        self.y += height + 8.0;
    }
}

/// Alto aproximado de un cuadro de texto en TwoNote, contando el ajuste de línea.
/// (OneNote usa Calibri 11 pt; TwoNote usa Inter 16 px, que ocupa más.)
fn estimate_block_height(text: &str, width: f32) -> f32 {
    use crate::richtext::{parse_prefix, Kind};
    let usable = (width - 8.0).max(40.0);
    text.split('\n')
        .map(|line| {
            // (ancho medio de carácter, alto de fila) según el tipo de línea.
            let (char_w, row_h) = match parse_prefix(line).kind {
                Kind::Heading(1) => (15.5, 34.0),
                Kind::Heading(2) => (12.5, 27.0),
                Kind::Heading(_) => (9.8, 23.0),
                _ => (8.3, 19.5),
            };
            let visible = crate::richtext::compose(line, true).job.text.chars().count() as f32;
            (visible * char_w / usable).ceil().max(1.0) * row_h
        })
        .sum()
}

impl Converter<'_> {
    fn id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn notebook(&mut self, name: String, entries: &[SectionEntry]) -> Notebook {
        let mut sections = Vec::new();
        self.entries(&mut sections, entries, "");
        Notebook {
            name,
            sections,
            collapsed: false,
        }
    }

    fn entries(&mut self, out: &mut Vec<Section>, entries: &[SectionEntry], prefix: &str) {
        for entry in entries {
            match entry {
                SectionEntry::Section(s) => self.section(out, s, prefix),
                SectionEntry::SectionGroup(g) => {
                    let prefix = format!("{prefix}{} / ", g.display_name());
                    self.entries(out, g.entries(), &prefix);
                }
            }
        }
    }

    fn section(&mut self, out: &mut Vec<Section>, s: &OneSection, prefix: &str) {
        let color = s
            .color()
            .map(|c| [c.r(), c.g(), c.b()])
            .filter(|c| *c != [255, 255, 255] && *c != [0, 0, 0])
            .unwrap_or(SECTION_COLORS[out.len() % SECTION_COLORS.len()]);
        let mut pages = Vec::new();
        for series in s.page_series() {
            for p in series.pages() {
                pages.push(self.page(p));
            }
        }
        if pages.is_empty() {
            pages.push(Page::new());
        }
        self.stats.sections += 1;
        out.push(Section {
            name: format!("{prefix}{}", s.display_name()),
            color,
            pages,
        });
    }

    fn page(&mut self, p: &OnePage) -> Page {
        let mut page = Page::new();
        page.title = p.title_text().unwrap_or_default().trim().to_string();
        page.modified = p.updated_time().unix_timestamp();

        for content in p.contents() {
            match content {
                PageContent::Outline(o) => self.outline(&mut page, o),
                PageContent::Image(img) => {
                    let at = (
                        img.offset_horizontal().unwrap_or(0.0) * PX,
                        img.offset_vertical().unwrap_or(0.0) * PX,
                    );
                    self.image(&mut page, img, at);
                }
                PageContent::EmbeddedFile(f) => {
                    self.stats.attachments += 1;
                    let id = self.id();
                    page.blocks.push(TextBlock {
                        id,
                        pos: [
                            f.offset_horizontal().unwrap_or(0.0) * PX,
                            f.offset_vertical().unwrap_or(0.0) * PX,
                        ],
                        width: 420.0,
                        text: format!("`Archivo adjunto: {}`", f.filename()),
                    });
                }
                PageContent::Ink(ink) => {
                    let origin = (
                        ink.offset_horizontal().unwrap_or(0.0) * PX,
                        ink.offset_vertical().unwrap_or(0.0) * PX,
                    );
                    self.ink(&mut page, ink, origin, false);
                }
                PageContent::Unknown => {}
            }
        }
        normalize(&mut page);
        page.migrate();
        self.stats.pages += 1;
        page
    }

    fn outline(&mut self, page: &mut Page, o: &Outline) {
        let width = (o.layout_max_width().unwrap_or(DEFAULT_OUTLINE_WIDTH) * PX).clamp(160.0, 1400.0);
        let mut cur = OutlineCursor {
            x: o.offset_horizontal().unwrap_or(0.0) * PX,
            y: o.offset_vertical().unwrap_or(0.0) * PX,
            width,
            lines: Vec::new(),
        };
        let base = o.child_level();
        self.items(page, &mut cur, o.items(), base, base);
        cur.flush(self, page);
    }

    fn items(&mut self, page: &mut Page, cur: &mut OutlineCursor, items: &[OutlineItem], level: u8, base: u8) {
        let mut number = 0;
        for item in items {
            match item {
                OutlineItem::Group(g) => {
                    number = 0;
                    self.items(page, cur, g.outlines(), level.saturating_add(g.child_level()), base);
                }
                OutlineItem::Element(el) => {
                    let numbered = el
                        .list_contents()
                        .first()
                        .is_some_and(|l| l.list_format().first() == Some(&NUMBERED_LIST));
                    number = if numbered { number + 1 } else { 0 };
                    let indent = "    ".repeat(level.saturating_sub(base) as usize);
                    self.element(page, cur, el, &indent, number);
                    self.items(page, cur, el.children(), level.saturating_add(el.child_level()), base);
                }
            }
        }
    }

    fn element(&mut self, page: &mut Page, cur: &mut OutlineCursor, el: &OutlineElement, indent: &str, number: u32) {
        let is_list = !el.list_contents().is_empty();
        let mut first = true;
        for content in el.contents() {
            match content {
                Content::RichText(rt) => {
                    if !rt.embedded_objects().is_empty() {
                        // Escritura a mano dentro del texto.
                        cur.flush(self, page);
                        for obj in rt.embedded_objects() {
                            if let EmbeddedObject::Ink(container) = obj {
                                let h = self.ink(page, container.ink(), (cur.x + indent.len() as f32 * 6.0, cur.y), true);
                                cur.y += h + 6.0;
                            }
                        }
                        first = false;
                        continue;
                    }
                    let prefix = if first { block_prefix(rt, is_list, number) } else { String::new() };
                    let text = styled_text(rt);
                    for (i, line) in text.split('\n').enumerate() {
                        let p = if i == 0 { prefix.as_str() } else { "" };
                        cur.lines.push(format!("{indent}{p}{line}"));
                    }
                    first = false;
                }
                Content::Table(t) => {
                    for line in table_lines(t) {
                        cur.lines.push(format!("{indent}{line}"));
                    }
                }
                Content::Image(img) => {
                    cur.flush(self, page);
                    let h = self.image(page, img, (cur.x, cur.y));
                    cur.y += h + 8.0;
                }
                Content::EmbeddedFile(f) => {
                    self.stats.attachments += 1;
                    cur.lines.push(format!("{indent}`Archivo adjunto: {}`", f.filename()));
                }
                Content::Ink(ink) => {
                    cur.flush(self, page);
                    let h = self.ink(page, ink, (cur.x, cur.y), true);
                    cur.y += h + 6.0;
                }
                Content::Unknown => {}
            }
        }
    }

    /// Copia la imagen a la carpeta de imágenes y la coloca en `at`. Devuelve el alto ocupado.
    fn image(&mut self, page: &mut Page, img: &Image, at: (f32, f32)) -> f32 {
        let mut bytes = Vec::new();
        let read = img.read().map(|mut r| r.read_to_end(&mut bytes));
        if !matches!(read, Some(Ok(_))) || bytes.is_empty() {
            self.stats.warnings.push("imagen sin datos".into());
            return 0.0;
        }
        let id = self.id();
        match images::import_bytes(self.img_dir, id, &bytes) {
            Ok((file, [pw, ph])) => {
                let (pw, ph) = (pw.max(1) as f32, ph.max(1) as f32);
                let (mut w, mut h) = match (img.layout_max_width(), img.layout_max_height()) {
                    (Some(w), Some(h)) => (w * PX, h * PX),
                    (Some(w), None) => (w * PX, w * PX * ph / pw),
                    (None, Some(h)) => (h * PX * pw / ph, h * PX),
                    (None, None) => (pw, ph),
                };
                if w > 1200.0 {
                    h *= 1200.0 / w;
                    w = 1200.0;
                }
                page.images.push(ImageItem {
                    id,
                    file,
                    pos: [at.0, at.1],
                    size: [w, h],
                });
                self.stats.images += 1;
                h
            }
            Err(e) => {
                let ext = img.extension().unwrap_or("desconocido");
                self.stats.warnings.push(format!("imagen .{ext}: {e}"));
                page.blocks.push(TextBlock {
                    id,
                    pos: [at.0, at.1],
                    width: 320.0,
                    text: format!("`Imagen no compatible (.{ext})`"),
                });
                LINE_HEIGHT
            }
        }
    }

    /// Convierte tinta en trazos. Con `relative`, la esquina superior izquierda del dibujo
    /// se coloca en `origin`; si no, `origin` es el desplazamiento de la página.
    /// Devuelve el alto del dibujo.
    fn ink(&mut self, page: &mut Page, ink: &Ink, origin: (f32, f32), relative: bool) -> f32 {
        let mut strokes = Vec::new();
        collect_strokes(ink, &mut strokes);
        let paths: Vec<(&InkStroke, Vec<[f32; 2]>)> = strokes
            .into_iter()
            .map(|s| {
                let pts = s
                    .absolute_path()
                    .iter()
                    .map(|p| [p.x() / INK_UNITS_PER_PX, p.y() / INK_UNITS_PER_PX])
                    .collect();
                (s, pts)
            })
            .filter(|(_, pts): &(_, Vec<[f32; 2]>)| !pts.is_empty())
            .collect();
        if paths.is_empty() {
            return 0.0;
        }
        let all = paths.iter().flat_map(|(_, p)| p.iter());
        let (min_x, min_y, max_y) = all.fold((f32::MAX, f32::MAX, f32::MIN), |(a, b, c), p| {
            (a.min(p[0]), b.min(p[1]), c.max(p[1]))
        });
        let (dx, dy) = if relative {
            (origin.0 - min_x, origin.1 - min_y)
        } else {
            origin
        };
        for (s, pts) in paths {
            let [r, g, b] = s.color().map_or([0, 0, 0], |v| {
                [(v & 0xff) as u8, ((v >> 8) & 0xff) as u8, ((v >> 16) & 0xff) as u8]
            });
            let alpha = 255 - s.transparency().unwrap_or(0);
            page.strokes.push(Stroke {
                points: pts.into_iter().map(|p| [p[0] + dx, p[1] + dy]).collect(),
                color: [r, g, b, alpha],
                width: (s.width() / INK_UNITS_PER_PX).max(1.0),
            });
        }
        self.stats.ink_groups += 1;
        max_y - min_y
    }
}

fn collect_strokes<'a>(ink: &'a Ink, out: &mut Vec<&'a InkStroke>) {
    out.extend(ink.ink_strokes());
    for child in ink.child_groups() {
        collect_strokes(child, out);
    }
}

/// Marca de bloque para el primer párrafo de un elemento: tarea, lista o título.
fn block_prefix(rt: &RichText, is_list: bool, number: u32) -> String {
    let task = rt
        .note_tags()
        .iter()
        .find(|t| t.definition().is_some_and(|d| d.shape().is_checkable()));
    if let Some(tag) = task {
        return if tag.item_status().completed() { "- [x] " } else { "- [ ] " }.into();
    }
    if is_list {
        return if number > 0 { format!("{number}. ") } else { "- ".into() };
    }
    match rt.paragraph_style().style_id() {
        Some("h1") => "# ".into(),
        Some("h2") => "## ".into(),
        Some("h3" | "h4" | "h5" | "h6") => "### ".into(),
        _ => String::new(),
    }
}

/// Texto de un párrafo con el formato de cada tramo traducido a marcas de TwoNote.
fn styled_text(rt: &RichText) -> String {
    let utf16: Vec<u16> = rt.text().encode_utf16().collect();
    let styles = rt.text_run_formatting();
    let mut bounds = vec![0];
    bounds.extend(rt.text_run_indices().iter().map(|&i| (i as usize).min(utf16.len())));
    bounds.push(utf16.len());

    let mut out = String::new();
    for (k, w) in bounds.windows(2).enumerate() {
        let (a, b) = (w[0], w[1].max(w[0]));
        let seg = String::from_utf16_lossy(&utf16[a..b]).replace(['\u{000b}', '\r'], "\n");
        match styles.get(k) {
            Some(s) if s.hidden() => {} // marcadores internos de hipervínculos
            Some(s) if !s.math_formatting() => {
                let pieces: Vec<String> = seg.split('\n').map(|piece| wrap_marks(piece, s)).collect();
                out.push_str(&pieces.join("\n"));
            }
            _ => out.push_str(&seg),
        }
    }
    out
}

/// Envuelve un tramo con las marcas de su estilo, dejando los espacios de los bordes fuera.
fn wrap_marks(seg: &str, s: &ParagraphStyling) -> String {
    let core = seg.trim();
    if core.is_empty() {
        return seg.to_string();
    }
    let lead = &seg[..seg.len() - seg.trim_start().len()];
    let trail = &seg[seg.trim_end().len()..];
    let highlight = matches!(s.highlight(), Some(ColorRef::Manual { .. }));
    let (mut open, mut close) = (String::new(), String::new());
    for (on, mark) in [
        (s.bold(), "**"),
        (s.italic(), "_"),
        (s.underline(), "++"),
        (s.strikethrough(), "~~"),
        (highlight, "=="),
    ] {
        if on {
            open.push_str(mark);
            close.insert_str(0, mark);
        }
    }
    format!("{lead}{open}{core}{close}{trail}")
}

/// Tabla como líneas «| a | b |» (TwoNote aún no tiene tablas).
fn table_lines(t: &Table) -> Vec<String> {
    t.contents()
        .iter()
        .map(|row| {
            let cells: Vec<String> = row
                .contents()
                .iter()
                .map(|cell| {
                    cell.contents()
                        .iter()
                        .map(element_text)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect();
            format!("| {} |", cells.join(" | "))
        })
        .collect()
}

fn element_text(el: &OutlineElement) -> String {
    let mut parts: Vec<String> = el
        .contents()
        .iter()
        .filter_map(|c| c.rich_text().map(|rt| styled_text(rt).replace('\n', " ")))
        .collect();
    for child in el.children() {
        if let OutlineItem::Element(e) = child {
            parts.push(element_text(e));
        }
    }
    parts.join(" ").trim().to_string()
}

/// Desplaza el contenido para que empiece arriba a la izquierda (el título va aparte en TwoNote).
fn normalize(page: &mut Page) {
    let xs = page
        .blocks
        .iter()
        .map(|b| b.pos[0])
        .chain(page.images.iter().map(|i| i.pos[0]))
        .chain(page.strokes.iter().flat_map(|s| s.points.iter().map(|p| p[0])));
    let ys = page
        .blocks
        .iter()
        .map(|b| b.pos[1])
        .chain(page.images.iter().map(|i| i.pos[1]))
        .chain(page.strokes.iter().flat_map(|s| s.points.iter().map(|p| p[1])));
    let min_x = xs.fold(f32::MAX, f32::min);
    let min_y = ys.fold(f32::MAX, f32::min);
    if min_x == f32::MAX {
        return;
    }
    let (dx, dy) = (-min_x, 8.0 - min_y);
    for b in &mut page.blocks {
        b.pos = [b.pos[0] + dx, b.pos[1] + dy];
    }
    for i in &mut page.images {
        i.pos = [i.pos[0] + dx, i.pos[1] + dy];
    }
    for s in &mut page.strokes {
        for p in &mut s.points {
            *p = [p[0] + dx, p[1] + dy];
        }
    }
    resolve_overlaps(page);
}

/// Baja los cuadros de texto e imágenes que, con la fuente de TwoNote, quedarían encima
/// del elemento de arriba. Recorre de arriba abajo, así que el desplazamiento se propaga.
fn resolve_overlaps(page: &mut Page) {
    #[derive(Clone, Copy)]
    enum Ref {
        Block(usize),
        Image(usize),
    }
    let mut items: Vec<(Ref, f32, f32, f32, f32)> = page
        .blocks
        .iter()
        .enumerate()
        .map(|(i, b)| (Ref::Block(i), b.pos[0], b.pos[0] + b.width, b.pos[1], estimate_block_height(&b.text, b.width)))
        .chain(
            page.images
                .iter()
                .enumerate()
                .map(|(i, im)| (Ref::Image(i), im.pos[0], im.pos[0] + im.size[0], im.pos[1], im.size[1])),
        )
        .collect();
    items.sort_by(|a, b| a.3.total_cmp(&b.3));
    for i in 0..items.len() {
        let (_, x0, x1, y, _) = items[i];
        let floor = items[..i]
            .iter()
            .filter(|o| o.1 < x1 && x0 < o.2)
            .map(|o| o.3 + o.4 + 6.0)
            .fold(f32::MIN, f32::max);
        if y < floor {
            items[i].3 = floor;
        }
    }
    for (r, _, _, y, _) in items {
        match r {
            Ref::Block(i) => page.blocks[i].pos[1] = y,
            Ref::Image(i) => page.images[i].pos[1] = y,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_items_are_pushed_down() {
        let mut page = Page::new();
        let long = "palabra ".repeat(60);
        page.blocks.push(TextBlock { id: 1, pos: [0.0, 0.0], width: 300.0, text: long });
        page.images.push(ImageItem { id: 2, file: "x.png".into(), pos: [10.0, 40.0], size: [100.0, 50.0] });
        page.images.push(ImageItem { id: 3, file: "y.png".into(), pos: [500.0, 40.0], size: [100.0, 50.0] });
        resolve_overlaps(&mut page);
        let text_bottom = estimate_block_height(&page.blocks[0].text, 300.0);
        assert!(page.images[0].pos[1] >= text_bottom, "la imagen debajo del texto baja");
        assert_eq!(page.images[1].pos[1], 40.0, "la imagen al lado no se mueve");
    }

    /// Importa el archivo de `TWONOTE_ONENOTE_SAMPLE` (si está definido) y muestra el resultado.
    /// `TWONOTE_ONENOTE_SAMPLE=/ruta/Open\ Notebook.onetoc2 cargo test onenote -- --nocapture`
    #[test]
    fn import_sample_from_env() {
        let Some(path) = std::env::var_os("TWONOTE_ONENOTE_SAMPLE") else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("twonote-import-{}", std::process::id()));
        let res = import(Path::new(&path), &dir, 1).expect("la importación falló");
        println!("{}", res.stats.summary());
        println!("avisos: {:?}", res.stats.warnings);
        println!("cuaderno: {}", res.notebook.name);
        for s in &res.notebook.sections {
            println!("── sección «{}» {:?}", s.name, s.color);
            for p in &s.pages {
                println!(
                    "   · «{}»  bloques={} imágenes={} trazos={}",
                    p.title,
                    p.blocks.len(),
                    p.images.len(),
                    p.strokes.len()
                );
                for b in p.blocks.iter().take(3) {
                    let preview: String = b.text.chars().take(160).collect();
                    println!("       [{:.0},{:.0} w{:.0}] {:?}", b.pos[0], b.pos[1], b.width, preview);
                }
            }
        }
        assert!(res.stats.pages > 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
