mod canvas;
mod images;
mod model;
mod onenote_import;
mod richtext;
mod rough;
mod theme;

use canvas::{CanvasState, Tool};
use chrono::{Datelike, Local, TimeZone, Timelike};
use eframe::egui::{self, pos2, vec2, Color32, Margin, Pos2, Rect, RichText, Sense, Vec2};
use model::*;
use richtext::Fmt;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use theme::{font, icon_button, Icon, W, ACCENT, ACCENT_SOFT, LABEL, SECONDARY, SEPARATOR, TERTIARY};

fn main() -> eframe::Result {
    // Modo terminal: `twonote --import <archivo.onetoc2|.one|.onepkg>...`
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--import") {
        std::process::exit(import_cli(&args[1..]));
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("TwoNote")
            .with_inner_size([1320.0, 840.0])
            .with_min_inner_size([820.0, 500.0]),
        ..Default::default()
    };
    run(options)
}

/// Abre la ventana de la app (escritorio) o la actividad (Android, desde `lib.rs`).
fn run(options: eframe::NativeOptions) -> eframe::Result {
    eframe::run_native(
        "TwoNote",
        options,
        Box::new(|cc| {
            theme::setup_fonts(&cc.egui_ctx);
            // Ctrl +/−/0 hacen zoom del lienzo, no de toda la interfaz.
            cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(TwoNote::load()))
        }),
    )
}

/// Importa cuadernos de OneNote a la biblioteca sin abrir la ventana.
fn import_cli(paths: &[String]) -> i32 {
    if paths.is_empty() {
        eprintln!("Uso: twonote --import <cuaderno.onetoc2 | seccion.one | paquete.onepkg>...");
        return 2;
    }
    let mut app = TwoNote::load();
    let mut failed = 0;
    for p in paths {
        let path = std::path::Path::new(p);
        match onenote_import::import(path, &app.img_dir, app.next_id) {
            Ok(res) => {
                println!("{}: {} → cuaderno «{}»", p, res.stats.summary(), res.notebook.name);
                for w in &res.stats.warnings {
                    println!("  aviso: {w}");
                }
                app.next_id = res.next_id;
                app.books.push(res.notebook);
            }
            Err(e) => {
                eprintln!("{p}: {e}");
                failed += 1;
            }
        }
    }
    app.dirty = true;
    app.save();
    if app.dirty {
        eprintln!("No se pudo guardar la biblioteca");
        return 1;
    }
    i32::from(failed > 0)
}

/// Formato de la primera versión (notes.json), para migrar.
#[derive(serde::Deserialize)]
struct OldNote {
    title: String,
    text: String,
    strokes: Vec<Stroke>,
}

// ---------- Persistencia ----------

/// Carpeta de datos fijada al arrancar (en Android, la carpeta privada de la app).
static DATA_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn data_dir() -> PathBuf {
    if let Some(dir) = DATA_DIR.get() {
        return dir.clone();
    }
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("twonote")
}

fn images_dir() -> PathBuf {
    data_dir().join("images")
}

/// Parte inferior del contenido de una página (estimada para el texto).
pub fn content_bottom(page: &Page) -> f32 {
    page.elements
        .iter()
        .map(|e| match &e.body {
            Body::Text { pos, text, .. } => pos[1] + 26.0 * text.lines().count().max(1) as f32,
            _ => e.bbox(Vec2::ZERO).bottom(),
        })
        .fold(0.0, f32::max)
}

/// Carga la biblioteca. El segundo valor indica si se leyó de disco sin problemas.
fn load_books() -> (Vec<Notebook>, bool) {
    let dir = data_dir();
    if let Ok(s) = std::fs::read_to_string(dir.join("library.json")) {
        // Antes de migrar al formato de elementos (v6), se guarda una copia del archivo antiguo.
        let legacy = s.contains("\"blocks\"") || s.contains("\"strokes\"");
        let backup = dir.join("library.pre-v6.json");
        if legacy && !backup.exists() {
            let _ = std::fs::write(&backup, &s);
        }
        match serde_json::from_str::<Vec<Notebook>>(&s) {
            Ok(books) if !books.is_empty() => return (books, true),
            Ok(_) => {}
            Err(e) => {
                // No sobrescribir una biblioteca que no se pudo leer: se guarda una copia.
                eprintln!("twonote: no se pudo leer library.json: {e}");
                let _ = std::fs::copy(dir.join("library.json"), dir.join("library.json.unreadable"));
            }
        }
    }

    let mut book = Notebook::new("Mi cuaderno");
    if let Some(old) = std::fs::read_to_string(dir.join("notes.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<OldNote>>(&s).ok())
        .filter(|n| !n.is_empty())
    {
        book.sections[0].pages = old
            .into_iter()
            .map(|n| {
                let mut p = Page::new();
                p.title = n.title;
                if !n.text.trim().is_empty() {
                    p.blocks.push(TextBlock { id: 0, pos: [0.0, 8.0], width: BLOCK_WIDTH, text: n.text });
                }
                p.strokes = n.strokes;
                p
            })
            .collect();
    }
    (vec![book], false)
}

/// Borra de la carpeta de imágenes los archivos que ya no usa ninguna página.
/// (Al borrar una imagen el archivo se conserva durante la sesión para poder deshacer.)
fn collect_unused_images(books: &[Notebook], dir: &std::path::Path) {
    let used: std::collections::HashSet<&str> = books
        .iter()
        .flat_map(|b| &b.sections)
        .flat_map(|s| &s.pages)
        .flat_map(|p| p.image_files())
        .collect();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let Some(name) = name.to_str() {
            if !used.contains(name) && entry.path().is_file() {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

// ---------- Fechas ----------

const MONTHS: [&str; 12] = [
    "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre",
    "octubre", "noviembre", "diciembre",
];
const WEEKDAYS: [&str; 7] = ["Lunes", "Martes", "Miércoles", "Jueves", "Viernes", "Sábado", "Domingo"];

fn local(ts: i64) -> Option<chrono::DateTime<Local>> {
    (ts > 0).then(|| Local.timestamp_opt(ts, 0).single()).flatten()
}

/// «1 de diciembre de 2026, 22:10»
fn fmt_long(ts: i64) -> String {
    local(ts).map_or_else(String::new, |d| {
        format!("{} de {} de {}, {:02}:{:02}", d.day(), MONTHS[d.month0() as usize], d.year(), d.hour(), d.minute())
    })
}

/// «22:10», «Ayer», «Martes» o «1/12/26».
fn fmt_short(ts: i64) -> String {
    let Some(d) = local(ts) else {
        return String::new();
    };
    let days = (Local::now().date_naive() - d.date_naive()).num_days();
    match days {
        0 => format!("{:02}:{:02}", d.hour(), d.minute()),
        1 => "Ayer".into(),
        2..=6 => WEEKDAYS[d.weekday().num_days_from_monday() as usize].into(),
        _ => format!("{}/{}/{:02}", d.day(), d.month(), d.year() % 100),
    }
}

// ---------- Estado de la app ----------

#[derive(Clone, Copy)]
enum Target {
    Notebook(usize),
    Section(usize),
    Page(usize),
}

pub struct TwoNote {
    books: Vec<Notebook>,
    nb: usize,
    sec: usize,
    pg: usize,
    /// Lienzo: herramienta, selección, historial…
    cv: CanvasState,
    /// Texto que debe recibir el foco en el próximo fotograma.
    focus_block: Option<u64>,
    focus_title: bool,
    next_id: u64,
    confirm_delete: Option<Target>,
    dirty: bool,
    last_save: Instant,
    /// Último texto editado (destino del menú de formato).
    active_block: Option<u64>,
    /// Formato pedido desde el menú, pendiente de aplicar.
    pending_fmt: Option<Fmt>,
    /// Página mostrada en el fotograma anterior.
    page_key: (usize, usize, usize),
    show_sidebar: bool,
    show_notes_panel: bool,
    /// Si la ventana era estrecha en el fotograma anterior (para plegar la barra lateral una vez).
    was_narrow: bool,
    search: String,
    img_dir: PathBuf,
    textures: images::TextureCache,
    /// Zona visible del editor.
    editor_view: Rect,
    /// Aviso temporal en la parte inferior: (mensaje, desde, duración).
    toast: Option<(String, Instant, Duration)>,
    /// Importación de OneNote en segundo plano.
    import_job: Option<std::sync::mpsc::Receiver<Result<onenote_import::ImportResult, String>>>,
}

fn display(s: &str, empty: &str) -> String {
    if s.trim().is_empty() {
        empty.to_string()
    } else {
        s.to_string()
    }
}

/// Ajusta el índice seleccionado tras borrar `removed`. Devuelve true si cambió el elemento seleccionado.
fn shift_after_remove(sel: &mut usize, removed: usize, len: usize) -> bool {
    if removed < *sel {
        *sel -= 1;
        false
    } else if removed == *sel {
        *sel = (*sel).min(len.saturating_sub(1));
        true
    } else {
        false
    }
}

/// Texto de vista previa de una página (sin marcas de formato).
fn page_preview(page: &Page) -> String {
    let mut texts: Vec<(&[f32; 2], &str)> = page
        .elements
        .iter()
        .filter_map(|e| match &e.body {
            Body::Text { pos, text, .. } | Body::Artistic { pos, text, .. } => Some((pos, text.as_str())),
            _ => None,
        })
        .collect();
    texts.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]).then(a.0[0].total_cmp(&b.0[0])));
    let mut s = String::new();
    for (_, t) in texts {
        s.push_str(&richtext::compose(t, true).job.text);
        s.push(' ');
        if s.len() > 200 {
            break;
        }
    }
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let has = |f: fn(&Body) -> bool| page.elements.iter().any(|e| f(&e.body));
    if !s.is_empty() {
        s
    } else if has(|b| matches!(b, Body::Image { .. })) {
        "Imagen".into()
    } else if has(|b| matches!(b, Body::Shape(_))) {
        "Diagrama".into()
    } else if has(|b| matches!(b, Body::Ink { .. })) {
        "Dibujo a mano".into()
    } else {
        "Sin texto adicional".into()
    }
}

fn page_matches(page: &Page, query: &str) -> bool {
    page.title.to_lowercase().contains(query) || page.texts().any(|t| t.to_lowercase().contains(query))
}

impl TwoNote {
    fn load() -> Self {
        let (mut books, from_disk) = load_books();
        let next_id = prepare_books(&mut books);
        let img_dir = images_dir();
        if from_disk {
            collect_unused_images(&books, &img_dir);
        }
        Self {
            books,
            nb: 0,
            sec: 0,
            pg: 0,
            cv: CanvasState::default(),
            focus_block: None,
            focus_title: false,
            next_id,
            confirm_delete: None,
            dirty: false,
            last_save: Instant::now(),
            active_block: None,
            pending_fmt: None,
            page_key: (0, 0, 0),
            show_sidebar: true,
            show_notes_panel: true,
            was_narrow: false,
            search: String::new(),
            img_dir,
            textures: images::TextureCache::default(),
            editor_view: Rect::NOTHING,
            toast: None,
            import_job: None,
        }
    }

    fn save(&mut self) {
        self.last_save = Instant::now();
        let dir = data_dir();
        let result = std::fs::create_dir_all(&dir).and_then(|_| {
            let json = serde_json::to_string_pretty(&self.books)?;
            let tmp = dir.join("library.json.tmp");
            std::fs::write(&tmp, json)?;
            std::fs::rename(&tmp, dir.join("library.json"))
        });
        match result {
            Ok(()) => self.dirty = false,
            Err(e) => eprintln!("twonote: no se pudo guardar: {e}"),
        }
    }

    fn page_mut(&mut self) -> &mut Page {
        &mut self.books[self.nb].sections[self.sec].pages[self.pg]
    }

    fn new_page(&mut self) {
        let background = self.page().background;
        let pages = &mut self.books[self.nb].sections[self.sec].pages;
        let mut page = Page::new();
        page.background = background;
        pages.push(page);
        self.pg = pages.len() - 1;
        self.search.clear();
        self.cv.tool = Tool::Select;
        self.focus_title = true;
        self.dirty = true;
    }

    /// Crea un cuadro de texto debajo del contenido y pone el cursor al final.
    fn new_block(&mut self, ctx: &egui::Context, text: &str) {
        self.checkpoint();
        let id = self.next_id;
        self.next_id += 1;
        let page = self.page_mut();
        let bottom = content_bottom(page);
        let y = if page.elements.is_empty() { 8.0 } else { bottom + 18.0 };
        page.elements.push(Element {
            id,
            body: Body::Text { pos: [0.0, y], width: BLOCK_WIDTH, text: text.into(), color: None },
        });
        let mut state = egui::text_edit::TextEditState::default();
        state.cursor.set_char_range(Some(egui::text_selection::CCursorRange::one(
            egui::text::CCursor::new(text.chars().count()),
        )));
        state.store(ctx, canvas::te_id(id));
        self.focus_block = Some(id);
        self.active_block = Some(id);
        self.cv.tool = Tool::Select;
        self.cv.selection.clear();
        self.dirty = true;
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now(), Duration::from_secs(4)));
    }

    /// Pide un archivo de OneNote y lo importa en segundo plano.
    #[cfg_attr(target_os = "android", allow(unreachable_code, unused_variables))]
    fn start_onenote_import(&mut self) {
        if self.import_job.is_some() {
            return;
        }
        #[cfg(target_os = "android")]
        let path: PathBuf = {
            self.show_toast("Importar de OneNote aún no está disponible en Android");
            return;
        };
        #[cfg(not(target_os = "android"))]
        let Some(path) = rfd::FileDialog::new()
            .set_title("Importar de OneNote")
            .add_filter("OneNote (cuaderno, sección o paquete)", &onenote_import::EXTENSIONS)
            .pick_file()
        else {
            return;
        };
        // Reserva un rango de ids para lo importado, para no chocar con lo que se cree mientras tanto.
        let start_id = self.next_id;
        self.next_id += 50_000_000;
        let img_dir = self.img_dir.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(onenote_import::import(&path, &img_dir, start_id));
        });
        self.import_job = Some(rx);
    }

    fn poll_import(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.import_job else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(res)) => {
                self.import_job = None;
                self.next_id = self.next_id.max(res.next_id);
                self.books.push(res.notebook);
                self.nb = self.books.len() - 1;
                self.sec = 0;
                self.pg = 0;
                self.search.clear();
                self.dirty = true;
                for w in &res.stats.warnings {
                    eprintln!("twonote: importación: {w}");
                }
                self.toast = Some((res.stats.summary(), Instant::now(), Duration::from_secs(9)));
            }
            Ok(Err(e)) => {
                self.import_job = None;
                self.toast = Some((e, Instant::now(), Duration::from_secs(9)));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(150)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.import_job = None;
                self.show_toast("La importación se interrumpió inesperadamente");
            }
        }
    }

    /// Posición (en la página) bajo el puntero, si está sobre el editor.
    fn pointer_on_page(&self, ctx: &egui::Context) -> Option<Pos2> {
        let p = ctx.input(|i| i.pointer.hover_pos())?;
        self.editor_view.contains(p).then(|| self.cv.to_page(p))
    }

    /// Añade una imagen ya guardada a la página actual.
    /// Con `at`, la centra ahí; si no, va debajo del texto activo o del contenido.
    fn insert_image(&mut self, id: u64, file: String, dims: [usize; 2], at: Option<Pos2>) {
        let (w, h) = (dims[0].max(1) as f32, dims[1].max(1) as f32);
        let shown_w = w.min(BLOCK_WIDTH).min((self.editor_view.width() - 120.0).max(200.0));
        let size = [shown_w, shown_w * h / w];
        let active = self.active_block;
        self.checkpoint();
        let page = self.page_mut();
        let pos = match at {
            Some(p) => [(p.x - size[0] / 2.0).max(0.0), (p.y - size[1] / 2.0).max(0.0)],
            None => {
                let below_active = active.and_then(|a| page.elements.iter().find(|e| e.id == a)).and_then(|e| match &e.body {
                    Body::Text { pos, text, .. } => Some([pos[0], pos[1] + 26.0 * text.lines().count().max(1) as f32 + 12.0]),
                    _ => None,
                });
                below_active.unwrap_or_else(|| {
                    let bottom = content_bottom(page);
                    [0.0, if bottom > 0.0 { bottom + 16.0 } else { 8.0 }]
                })
            }
        };
        page.elements.push(Element { id, body: Body::Image { file, pos, size } });
        page.modified = now_ts();
        self.cv.tool = Tool::Select;
        self.cv.selection = vec![id];
        self.dirty = true;
    }

    fn paste_image(&mut self, img: &egui::ColorImage, at: Option<Pos2>) {
        let id = self.next_id;
        self.next_id += 1;
        match images::save_color_image(&self.img_dir, id, img) {
            Ok((file, dims)) => self.insert_image(id, file, dims, at),
            Err(e) => self.show_toast(format!("No se pudo pegar la imagen: {e}")),
        }
    }

    fn import_image_bytes(&mut self, bytes: &[u8], at: Option<Pos2>) {
        let id = self.next_id;
        self.next_id += 1;
        match images::import_bytes(&self.img_dir, id, bytes) {
            Ok((file, dims)) => self.insert_image(id, file, dims, at),
            Err(e) => self.show_toast(format!("No se pudo añadir la imagen: {e}")),
        }
    }

    #[cfg_attr(target_os = "android", allow(unreachable_code, unused_variables))]
    fn pick_images(&mut self) {
        #[cfg(target_os = "android")]
        let paths: Vec<PathBuf> = {
            self.show_toast("Insertar imágenes desde archivo aún no está disponible en Android");
            return;
        };
        #[cfg(not(target_os = "android"))]
        let Some(paths) = rfd::FileDialog::new()
            .set_title("Insertar imagen")
            .add_filter("Imágenes", &images::EXTENSIONS)
            .pick_files()
        else {
            return;
        };
        for path in paths {
            match std::fs::read(&path) {
                Ok(bytes) => self.import_image_bytes(&bytes, None),
                Err(e) => self.show_toast(format!("No se pudo leer {}: {e}", path.display())),
            }
        }
    }

    fn delete(&mut self, target: Target) {
        match target {
            Target::Notebook(i) => {
                self.books.remove(i);
                if shift_after_remove(&mut self.nb, i, self.books.len()) {
                    self.sec = 0;
                    self.pg = 0;
                }
            }
            Target::Section(i) => {
                let sections = &mut self.books[self.nb].sections;
                sections.remove(i);
                if shift_after_remove(&mut self.sec, i, sections.len()) {
                    self.pg = 0;
                }
            }
            Target::Page(i) => {
                let pages = &mut self.books[self.nb].sections[self.sec].pages;
                pages.remove(i);
                shift_after_remove(&mut self.pg, i, pages.len());
            }
        }
        self.cv.reset_for_page();
        self.dirty = true;
    }

    // ---------- Barra lateral: cuadernos y secciones ----------

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("Cuadernos").font(font(12.0, W::Semibold)).color(SECONDARY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let plus = icon_button(ui, Icon::Plus, false, "Nuevo cuaderno o importar");
                egui::Popup::menu(&plus).show(|ui| {
                    ui.set_min_width(210.0);
                    if ui.button("Nuevo cuaderno").clicked() {
                        let n = self.books.len();
                        self.books.push(Notebook::new(&format!("Cuaderno {}", n + 1)));
                        self.nb = n;
                        self.sec = 0;
                        self.pg = 0;
                        self.search.clear();
                        self.dirty = true;
                    }
                    let importing = self.import_job.is_some();
                    if ui
                        .add_enabled(!importing, egui::Button::new("Importar de OneNote…"))
                        .on_hover_text("Cuaderno (.onetoc2), sección (.one) o paquete (.onepkg)")
                        .clicked()
                    {
                        self.start_onenote_import();
                    }
                });
            });
        });
        ui.add_space(2.0);

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let nbooks = self.books.len();
            for i in 0..nbooks {
                let (rect, resp) = theme::row(ui, 30.0, false);
                let cy = rect.center().y;
                let collapsed = self.books[i].collapsed;
                let p = ui.painter();
                theme::paint_icon(
                    p,
                    Rect::from_center_size(pos2(rect.left() + 11.0, cy), vec2(12.0, 12.0)),
                    Icon::Chevron { open: !collapsed },
                    SECONDARY,
                );
                theme::paint_icon(
                    p,
                    Rect::from_center_size(pos2(rect.left() + 29.0, cy), vec2(16.0, 16.0)),
                    Icon::Book,
                    ACCENT,
                );
                let name = display(&self.books[i].name, "Sin nombre");
                let g = theme::one_line(ui.ctx(), &[(&name, font(14.0, W::Medium), LABEL)], rect.width() - 50.0);
                ui.painter().galley(pos2(rect.left() + 42.0, cy - g.size().y / 2.0), g, LABEL);
                if resp.clicked() {
                    self.books[i].collapsed = !collapsed;
                    self.dirty = true;
                }
                resp.context_menu(|ui| {
                    ui.label(RichText::new("Nombre del cuaderno").color(SECONDARY));
                    if ui.text_edit_singleline(&mut self.books[i].name).changed() {
                        self.dirty = true;
                    }
                    ui.separator();
                    if ui
                        .add_enabled(nbooks > 1, egui::Button::new("Borrar cuaderno…"))
                        .clicked()
                    {
                        self.confirm_delete = Some(Target::Notebook(i));
                        ui.close();
                    }
                });
                if collapsed {
                    continue;
                }

                let nsec = self.books[i].sections.len();
                for j in 0..nsec {
                    let selected = self.search.is_empty() && self.nb == i && self.sec == j;
                    let (rect, resp) = theme::row(ui, 28.0, selected);
                    let cy = rect.center().y;
                    let s = &self.books[i].sections[j];
                    let [r, g, b] = s.color;
                    let p = ui.painter();
                    p.circle_filled(pos2(rect.left() + 31.0, cy), 4.5, Color32::from_rgb(r, g, b));
                    let count = s.pages.len().to_string();
                    let cg = theme::one_line(ui.ctx(), &[(&count, font(12.0, W::Regular), SECONDARY)], 40.0);
                    let cw = cg.size().x;
                    ui.painter().galley(pos2(rect.right() - 10.0 - cw, cy - cg.size().y / 2.0), cg, SECONDARY);
                    let name = display(&s.name, "Sin nombre");
                    let ng = theme::one_line(ui.ctx(), &[(&name, font(14.0, W::Regular), LABEL)], rect.width() - 62.0 - cw);
                    ui.painter().galley(pos2(rect.left() + 42.0, cy - ng.size().y / 2.0), ng, LABEL);

                    if resp.clicked() {
                        self.nb = i;
                        self.sec = j;
                        self.pg = 0;
                        self.search.clear();
                    }
                    resp.context_menu(|ui| {
                        let s = &mut self.books[i].sections[j];
                        ui.label(RichText::new("Nombre de la sección").color(SECONDARY));
                        if ui.text_edit_singleline(&mut s.name).changed() {
                            self.dirty = true;
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            for c in SECTION_COLORS {
                                let (rr, cr) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                                let col = Color32::from_rgb(c[0], c[1], c[2]);
                                ui.painter().circle_filled(rr.center(), 7.0, col);
                                if s.color == c {
                                    ui.painter().circle_stroke(rr.center(), 9.5, egui::Stroke::new(1.5, col));
                                }
                                if cr.clicked() {
                                    s.color = c;
                                    self.dirty = true;
                                }
                            }
                        });
                        ui.separator();
                        if ui
                            .add_enabled(nsec > 1, egui::Button::new("Borrar sección…"))
                            .clicked()
                        {
                            if self.nb != i {
                                self.nb = i;
                                self.sec = j;
                                self.pg = 0;
                            }
                            self.confirm_delete = Some(Target::Section(j));
                            ui.close();
                        }
                    });
                }

                let (rect, resp) = theme::row(ui, 26.0, false);
                let col = if resp.hovered() { ACCENT } else { TERTIARY };
                let cy = rect.center().y;
                theme::paint_icon(
                    ui.painter(),
                    Rect::from_center_size(pos2(rect.left() + 31.0, cy), vec2(10.0, 10.0)),
                    Icon::Plus,
                    col,
                );
                ui.painter().text(
                    pos2(rect.left() + 42.0, cy),
                    egui::Align2::LEFT_CENTER,
                    "Nueva sección",
                    font(13.0, W::Regular),
                    col,
                );
                if resp.clicked() {
                    let sections = &mut self.books[i].sections;
                    let n = sections.len();
                    sections.push(Section::new(&format!("Sección {}", n + 1), n));
                    self.nb = i;
                    self.sec = n;
                    self.pg = 0;
                    self.search.clear();
                    self.dirty = true;
                }
                ui.add_space(6.0);
            }
        });
    }

    // ---------- Lista de páginas ----------

    fn page_list(&mut self, ui: &mut egui::Ui) {
        let query = self.search.trim().to_lowercase();
        let results: Vec<(usize, usize, usize)> = if query.is_empty() {
            (0..self.books[self.nb].sections[self.sec].pages.len())
                .map(|p| (self.nb, self.sec, p))
                .collect()
        } else {
            let mut v = Vec::new();
            for (bi, b) in self.books.iter().enumerate() {
                for (si, s) in b.sections.iter().enumerate() {
                    for (pi, p) in s.pages.iter().enumerate() {
                        if page_matches(p, &query) {
                            v.push((bi, si, pi));
                        }
                    }
                }
            }
            v
        };

        egui::Frame::new()
            .inner_margin(Margin { left: 16, right: 10, top: 8, bottom: 10 })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let (title, n) = if query.is_empty() {
                            let s = &self.books[self.nb].sections[self.sec];
                            (display(&s.name, "Sin nombre"), s.pages.len())
                        } else {
                            ("Resultados".to_string(), results.len())
                        };
                        ui.label(RichText::new(title).font(font(20.0, W::Semibold)).color(LABEL));
                        let unit = if n == 1 { "nota" } else { "notas" };
                        ui.label(RichText::new(format!("{n} {unit}")).font(font(12.0, W::Regular)).color(SECONDARY));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if icon_button(ui, Icon::Compose, false, "Nueva página (Ctrl+N)").clicked() {
                            self.new_page();
                        }
                    });
                });
                ui.add_space(8.0);
                theme::search_field(ui, &mut self.search);
            });

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(Margin { left: 8, right: 8, top: 0, bottom: 8 })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if results.is_empty() {
                        ui.add_space(30.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("Sin resultados").color(SECONDARY));
                        });
                    }
                    let current = (self.nb, self.sec, self.pg);
                    for (k, &(bi, si, pi)) in results.iter().enumerate() {
                        let selected = (bi, si, pi) == current;
                        let next_selected = results.get(k + 1) == Some(&current);
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click());
                        let fill = if selected {
                            ACCENT_SOFT
                        } else if resp.hovered() {
                            Color32::from_black_alpha(7)
                        } else {
                            Color32::TRANSPARENT
                        };
                        ui.painter().rect_filled(rect, 8.0, fill);

                        let page = &self.books[bi].sections[si].pages[pi];
                        let inner = rect.width() - 24.0;
                        let title = display(&page.title, "Nueva nota");
                        let tg = theme::one_line(ui.ctx(), &[(&title, font(14.0, W::Semibold), LABEL)], inner);
                        ui.painter().galley(pos2(rect.left() + 12.0, rect.top() + 11.0), tg, LABEL);
                        let date = fmt_short(page.modified);
                        let detail = if query.is_empty() {
                            page_preview(page)
                        } else {
                            let b = &self.books[bi];
                            format!("{} › {}", b.name, b.sections[si].name)
                        };
                        let sep = if date.is_empty() { "" } else { "   " };
                        let dg = theme::one_line(
                            ui,
                            &[
                                (&date, font(12.5, W::Medium), Color32::from_rgb(70, 70, 75)),
                                (sep, font(12.5, W::Regular), SECONDARY),
                                (&detail, font(12.5, W::Regular), SECONDARY),
                            ],
                            inner,
                        );
                        ui.painter().galley(pos2(rect.left() + 12.0, rect.top() + 33.0), dg, SECONDARY);
                        if !selected && !next_selected && k + 1 < results.len() {
                            ui.painter().hline(
                                rect.left() + 12.0..=rect.right() - 12.0,
                                rect.bottom() - 0.5,
                                egui::Stroke::new(1.0, SEPARATOR),
                            );
                        }

                        if resp.clicked() && !selected {
                            self.nb = bi;
                            self.sec = si;
                            self.pg = pi;
                        }
                        let can_delete = self.books[bi].sections[si].pages.len() > 1;
                        resp.context_menu(|ui| {
                            if ui
                                .add_enabled(can_delete, egui::Button::new("Borrar página…"))
                                .clicked()
                            {
                                self.nb = bi;
                                self.sec = si;
                                self.pg = pi;
                                self.confirm_delete = Some(Target::Page(pi));
                                ui.close();
                            }
                        });
                    }
                });
        });
    }

    // ---------- Editor ----------

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let sidebar_tip = if self.show_sidebar { "Ocultar cuadernos" } else { "Mostrar cuadernos" };
            if icon_button(ui, Icon::Sidebar, self.show_sidebar, sidebar_tip).clicked() {
                self.show_sidebar = !self.show_sidebar;
            }
            let notes_tip = if self.show_notes_panel { "Ocultar notas" } else { "Mostrar notas" };
            if icon_button(ui, Icon::Notes, self.show_notes_panel, notes_tip).clicked() {
                self.show_notes_panel = !self.show_notes_panel;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_delete = self.books[self.nb].sections[self.sec].pages.len() > 1;
                let trash = ui
                    .add_enabled_ui(can_delete, |ui| icon_button(ui, Icon::Trash, false, "Borrar página"))
                    .inner;
                if trash.clicked() {
                    self.confirm_delete = Some(Target::Page(self.pg));
                }
                ui.add_space(10.0);

                let current_bg = self.page().background;
                let ruled = icon_button(ui, Icon::Ruled, current_bg != Background::None, "Fondo de la hoja (Ctrl+')");
                egui::Popup::menu(&ruled).show(|ui| {
                    ui.set_min_width(180.0);
                    for b in [Background::None, Background::Lines, Background::Dots, Background::Grid] {
                        if ui.selectable_label(current_bg == b, b.label()).clicked() {
                            self.page_mut().background = b;
                            self.dirty = true;
                        }
                    }
                });
                if icon_button(ui, Icon::Photo, false, "Insertar imagen — 9 (o pega con Ctrl+V / arrastra un archivo)").clicked() {
                    self.pick_images();
                }
                if icon_button(ui, Icon::Checklist, false, "Lista de tareas (Ctrl+1)").clicked() {
                    if self.active_block.is_some() {
                        self.pending_fmt = Some(Fmt::TaskCycle);
                    } else {
                        self.new_block(&ui.ctx().clone(), "- [ ] ");
                    }
                }
                let aa = ui
                    .add_enabled_ui(self.active_block.is_some(), |ui| icon_button(ui, Icon::Text, false, "Formato del texto"))
                    .inner;
                egui::Popup::menu(&aa)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| self.format_menu(ui));
            });
        });
    }

    fn format_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(250.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        let full = vec2(ui.available_width(), 0.0);
        for (label, size, weight, f) in [
            ("Título", 22.0, W::Semibold, Fmt::Heading(1)),
            ("Encabezado", 18.0, W::Semibold, Fmt::Heading(2)),
            ("Subencabezado", 15.5, W::Semibold, Fmt::Heading(3)),
            ("Cuerpo", 14.0, W::Regular, Fmt::Paragraph),
        ] {
            let b = egui::Button::new(RichText::new(label).font(font(size, weight))).min_size(full);
            if ui.add(b).clicked() {
                self.pending_fmt = Some(f);
            }
        }
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(4.0);

        let chip = |text: RichText| {
            egui::Button::new(text)
                .fill(theme::FIELD)
                .corner_radius(7)
                .min_size(vec2(56.0, 32.0))
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (t, f, tip) in [
                (RichText::new("B").font(font(15.0, W::Semibold)), Fmt::Bold, "Negrita (Ctrl+B)"),
                (RichText::new("I").italics(), Fmt::Italic, "Cursiva (Ctrl+I)"),
                (RichText::new("U").underline(), Fmt::Underline, "Subrayado (Ctrl+U)"),
                (RichText::new("S").strikethrough(), Fmt::Strike, "Tachado (Ctrl+Shift+X)"),
            ] {
                if ui.add(chip(t)).on_hover_text(tip).clicked() {
                    self.pending_fmt = Some(f);
                }
            }
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (t, f, tip) in [
                ("•  Viñetas", Fmt::Bullet, "Ctrl+."),
                ("1.  Numerada", Fmt::Numbered, "Ctrl+/"),
            ] {
                let b = egui::Button::new(t).fill(theme::FIELD).corner_radius(7).min_size(vec2(115.0, 30.0));
                if ui.add(b).on_hover_text(tip).clicked() {
                    self.pending_fmt = Some(f);
                }
            }
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let hl = RichText::new("Resaltar").background_color(Color32::from_rgb(255, 240, 120));
            for (t, f, tip) in [
                (hl, Fmt::Mark, "Ctrl+Shift+H"),
                (RichText::new("Código").monospace(), Fmt::Code, "Ctrl+Shift+C"),
            ] {
                let b = egui::Button::new(t).fill(theme::FIELD).corner_radius(7).min_size(vec2(115.0, 30.0));
                if ui.add(b).on_hover_text(tip).clicked() {
                    self.pending_fmt = Some(f);
                }
            }
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (t, f, tip) in [
                ("Menos sangría", Fmt::Outdent, "Shift+Tab"),
                ("Más sangría", Fmt::Indent, "Tab"),
            ] {
                let b = egui::Button::new(t).fill(theme::FIELD).corner_radius(7).min_size(vec2(115.0, 30.0));
                if ui.add(b).on_hover_text(tip).clicked() {
                    self.pending_fmt = Some(f);
                }
            }
        });
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        let r = egui::Panel::top("toolbar")
            .frame(egui::Frame::new().fill(Color32::WHITE).inner_margin(Margin::symmetric(10, 8)))
            .show_separator_line(false)
            .show(ui, |ui| self.toolbar(ui));
        let tb = r.response.rect;
        ui.painter().hline(tb.x_range(), tb.bottom() - 0.5, egui::Stroke::new(1.0, SEPARATOR));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::WHITE))
            .show(ui, |ui| {
                let view = ui.max_rect();
                self.editor_view = view;
                self.zoom_input(&ui.ctx().clone(), view);
                let mut area = egui::ScrollArea::both().auto_shrink(false);
                if self.cv.pan != egui::Vec2::ZERO {
                    area = area.scroll_offset((self.cv.scroll - self.cv.pan).max(egui::Vec2::ZERO));
                    self.cv.pan = egui::Vec2::ZERO;
                }
                let out = area.show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(Margin { left: 40, right: 24, top: 10, bottom: 0 })
                        .show(ui, |ui| {
                            let w = (view.width() - 64.0).max(200.0);
                            let date = fmt_long(self.page().modified);
                            ui.allocate_ui_with_layout(vec2(w, 18.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                                ui.label(RichText::new(date).font(font(12.0, W::Regular)).color(SECONDARY));
                            });
                            ui.add_space(6.0);
                            let title = &mut self.books[self.nb].sections[self.sec].pages[self.pg].title;
                            let resp = ui.add(
                                egui::TextEdit::singleline(title)
                                    .font(font(28.0, W::Semibold))
                                    .text_color(LABEL)
                                    .hint_text("Título")
                                    .desired_width(w)
                                    .frame(egui::Frame::NONE),
                            );
                            if resp.changed() {
                                self.dirty = true;
                            }
                            if self.focus_title {
                                resp.request_focus();
                                self.focus_title = false;
                            }
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                let first = self.page().elements.iter().find(|e| e.is_text()).map(|e| e.id);
                                match first {
                                    Some(id) => self.focus_block = Some(id),
                                    None => self.new_block(&ui.ctx().clone(), ""),
                                }
                            }
                            ui.add_space(8.0);
                            self.canvas(ui);
                        });
                });
                self.cv.scroll = out.state.clamped_offset();
                let ctx = ui.ctx().clone();
                self.tool_palette(&ctx, view);
                self.properties_panel(&ctx, view);
                self.text_dock(&ctx, view);
                self.zoom_controls(&ctx, view);
            });
    }

    /// Ctrl+V con imagen y archivos soltados.
    fn handle_image_input(&mut self, ctx: &egui::Context) {
        let pasted: Vec<std::sync::Arc<egui::ColorImage>> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::PasteImage(img) => Some(img.clone()),
                    _ => None,
                })
                .collect()
        });
        for img in pasted {
            let at = self.pointer_on_page(ctx);
            self.paste_image(&img, at);
        }

        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            let mut at = self.pointer_on_page(ctx);
            let mut skipped = 0;
            for f in dropped {
                let path = f.path();
                if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("md")) {
                    match std::fs::read_to_string(path) {
                        Ok(markdown) => {
                            let title = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Spec").replace(['-', '_'], " ");
                            self.insert_spec_document(title, markdown, at.unwrap_or(pos2(80.0, 80.0)));
                            at = at.map(|p| p + vec2(28.0, 28.0));
                        }
                        Err(e) => self.show_toast(format!("No se pudo leer el archivo Markdown: {e}")),
                    }
                    continue;
                }
                if !images::is_image_path(f.path()) {
                    skipped += 1;
                    continue;
                }
                match f.bytes() {
                    Ok(bytes) => self.import_image_bytes(&bytes, at),
                    Err(e) => self.show_toast(format!("No se pudo leer el archivo: {e}")),
                }
                at = at.map(|p| p + vec2(28.0, 28.0));
            }
            if skipped > 0 {
                self.show_toast("Suelta imágenes (PNG, JPEG, GIF, WebP, BMP) o documentos Markdown (.md)");
            }
        }
    }

    /// Aviso al arrastrar archivos encima y avisos temporales.
    fn paint_overlays(&mut self, ctx: &egui::Context) {
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("overlay")));
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) && self.editor_view.is_positive() {
            let r = self.editor_view.shrink(12.0);
            painter.rect_filled(r, 14.0, ACCENT.gamma_multiply(0.08));
            painter.rect_stroke(r, 14.0, egui::Stroke::new(2.0, ACCENT.gamma_multiply(0.6)), egui::StrokeKind::Inside);
            painter.text(r.center(), egui::Align2::CENTER_CENTER, "Suelta la imagen para añadirla", font(16.0, W::Semibold), ACCENT);
        }
        let bottom = self.editor_view.center_bottom() - vec2(0.0, 96.0);
        if self.import_job.is_some() {
            let r = Rect::from_center_size(bottom, vec2(330.0, 40.0));
            painter.rect_filled(r, 10.0, Color32::from_black_alpha(200));
            let t = ctx.input(|i| i.time) as f32;
            let c = pos2(r.left() + 22.0, r.center().y);
            for k in 0..8 {
                let a = t * 6.0 + k as f32 * std::f32::consts::TAU / 8.0;
                let alpha = (40 + k * 25) as u8;
                painter.circle_filled(c + vec2(a.cos(), a.sin()) * 7.0, 1.8, Color32::from_white_alpha(alpha));
            }
            painter.text(pos2(r.left() + 40.0, r.center().y), egui::Align2::LEFT_CENTER, "Importando cuaderno de OneNote…", font(13.0, W::Medium), Color32::WHITE);
            ctx.request_repaint();
        } else if let Some((msg, at, dur)) = &self.toast {
            if at.elapsed() > *dur {
                self.toast = None;
            } else {
                let g = theme::one_line(ctx, &[(msg, font(13.0, W::Medium), Color32::WHITE)], (self.editor_view.width() - 60.0).max(300.0));
                let r = Rect::from_center_size(bottom, g.size() + vec2(28.0, 16.0));
                painter.rect_filled(r, 10.0, Color32::from_black_alpha(200));
                painter.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
    }

    fn confirm_modal(&mut self, ctx: &egui::Context) {
        let Some(target) = self.confirm_delete else {
            return;
        };
        let book = &self.books[self.nb];
        let (title, what) = match target {
            Target::Notebook(i) => (
                format!("¿Borrar «{}»?", display(&self.books[i].name, "Sin nombre")),
                "Se borrarán todas sus secciones y páginas.",
            ),
            Target::Section(i) => (
                format!("¿Borrar «{}»?", display(&book.sections[i].name, "Sin nombre")),
                "Se borrarán todas sus páginas.",
            ),
            Target::Page(i) => (
                format!(
                    "¿Borrar «{}»?",
                    display(&book.sections[self.sec].pages[i].title, "Nueva nota")
                ),
                "La página se borrará.",
            ),
        };

        let mut confirmed = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("confirm_delete")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(title).font(font(15.0, W::Semibold)).color(LABEL));
                ui.add_space(2.0);
                ui.label(RichText::new(format!("{what} Esta acción no se puede deshacer.")).color(SECONDARY));
            });
            ui.add_space(14.0);
            ui.columns(2, |cols| {
                let size = vec2(cols[0].available_width(), 30.0);
                if cols[0]
                    .add(egui::Button::new("Cancelar").fill(theme::FIELD).min_size(size))
                    .clicked()
                {
                    cancel = true;
                }
                let del = RichText::new("Borrar").font(font(14.0, W::Semibold)).color(Color32::WHITE);
                if cols[1]
                    .add(egui::Button::new(del).fill(Color32::from_rgb(255, 59, 48)).min_size(size))
                    .clicked()
                {
                    confirmed = true;
                }
            });
        });
        if confirmed {
            self.delete(target);
        }
        if confirmed || cancel || modal.should_close() {
            self.confirm_delete = None;
        }
    }
}

/// Línea divisoria fina en el borde derecho de un panel lateral.
fn hairline(ui: &egui::Ui, rect: Rect) {
    ui.painter()
        .vline(rect.right() - 0.5, rect.y_range(), egui::Stroke::new(1.0, SEPARATOR));
}

// ---------- Bucle principal ----------

impl eframe::App for TwoNote {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(target_os = "android")]
        system_bar_insets(ui);

        // Como en las apps de Apple: con ventana estrecha la barra lateral se pliega sola.
        let narrow = ui.available_width() < 1050.0;
        if narrow && !self.was_narrow {
            self.show_sidebar = false;
        } else if !narrow && self.was_narrow {
            self.show_sidebar = true;
        }
        self.was_narrow = narrow;
        // El editor nunca queda por debajo de este ancho.
        let editor_min = 340.0;

        if self.show_sidebar {
            let notes_min = if self.show_notes_panel { 210.0 } else { 0.0 };
            let r = egui::Panel::left("sidebar")
                .frame(egui::Frame::new().fill(theme::SIDEBAR).inner_margin(Margin { left: 8, right: 8, top: 12, bottom: 8 }))
                .resizable(true)
                .show_separator_line(false)
                .default_size(230.0)
                .min_size(170.0)
                .max_size((ui.available_width() - editor_min - notes_min).max(170.0))
                .show(ui, |ui| self.sidebar(ui));
            hairline(ui, r.response.rect);
        }
        if self.show_notes_panel {
            let r = egui::Panel::left("pages")
                .frame(egui::Frame::new().fill(Color32::WHITE))
                .resizable(true)
                .show_separator_line(false)
                .default_size(290.0)
                .min_size(210.0)
                .max_size((ui.available_width() - editor_min).max(210.0))
                .show(ui, |ui| self.page_list(ui));
            hairline(ui, r.response.rect);
        }

        let key = (self.nb, self.sec, self.pg);
        if key != self.page_key {
            self.page_key = key;
            self.active_block = None;
            self.focus_block = None;
            self.cv.reset_for_page();
        }

        // Lo que cambie dentro del editor actualiza la fecha de la página.
        let was_dirty = self.dirty;
        self.dirty = false;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::WHITE))
            .show(ui, |ui| self.editor(ui));
        self.handle_image_input(&ctx);
        self.canvas_keys(&ctx);
        if self.dirty {
            self.page_mut().modified = now_ts();
        }
        self.dirty |= was_dirty;

        self.poll_import(&ctx);
        if ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::N))) {
            self.new_page();
        }

        self.confirm_modal(&ctx);
        self.paint_overlays(&ctx);
        #[cfg(target_os = "android")]
        sync_soft_keyboard(&ctx);

        // Guardado automático, como mucho cada 800 ms y nunca a mitad de un gesto.
        if self.dirty && self.cv.idle() {
            if self.last_save.elapsed() > Duration::from_millis(800) {
                self.save();
            } else {
                ctx.request_repaint_after(Duration::from_millis(900));
            }
        }
    }

    fn on_exit(&mut self) {
        if self.dirty {
            self.save();
        }
    }
}

/// La app de Android, guardada por `android_main` (en `lib.rs`).
#[cfg(target_os = "android")]
static ANDROID_APP: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> =
    std::sync::OnceLock::new();

/// Muestra u oculta el teclado en pantalla según haya un campo de texto con el foco.
#[cfg(target_os = "android")]
fn sync_soft_keyboard(ctx: &egui::Context) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static SHOWN: AtomicBool = AtomicBool::new(false);
    let Some(app) = ANDROID_APP.get() else { return };
    let want = ctx.text_edit_focused();
    if SHOWN.swap(want, Ordering::Relaxed) != want {
        if want { app.show_soft_input(true) } else { app.hide_soft_input(true) }
    }
}

/// Alto de la barra de estado en píxeles, leído de Android al arrancar (0 = aún no se sabe).
#[cfg(target_os = "android")]
static STATUS_BAR_PX: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Barras del sistema como en Android 15: transparentes, con iconos oscuros sobre la app,
/// y apunta el alto real de la barra de estado. Se llama una vez al arrancar.
#[cfg(target_os = "android")]
#[allow(dead_code)] // se llama desde `android_main` en lib.rs
fn setup_system_bars(app: &winit::platform::android::activity::AndroidApp) {
    let app2 = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        use jni::{jni_sig, jni_str, objects::JObject, JValue};
        let jvm = unsafe { jni::JavaVM::from_raw(app2.vm_as_ptr() as _) };
        let r = jvm.attach_current_thread(|env| -> jni::errors::Result<()> {
            let activity = unsafe { JObject::from_raw(env, app2.activity_as_ptr() as _) };
            let window = env.call_method(&activity, jni_str!("getWindow"), jni_sig!("()Landroid/view/Window;"), &[])?.l()?;
            env.call_method(&window, jni_str!("setStatusBarColor"), jni_sig!("(I)V"), &[JValue::Int(0)])?;
            env.call_method(&window, jni_str!("setNavigationBarColor"), jni_sig!("(I)V"), &[JValue::Int(0)])?;
            let decor = env.call_method(&window, jni_str!("getDecorView"), jni_sig!("()Landroid/view/View;"), &[])?.l()?;
            // SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR: iconos oscuros.
            env.call_method(&decor, jni_str!("setSystemUiVisibility"), jni_sig!("(I)V"), &[JValue::Int(0x2000 | 0x10)])?;

            let res = env.call_method(&activity, jni_str!("getResources"), jni_sig!("()Landroid/content/res/Resources;"), &[])?.l()?;
            let name = env.new_string("status_bar_height")?;
            let kind = env.new_string("dimen")?;
            let pkg = env.new_string("android")?;
            let id = env
                .call_method(
                    &res,
                    jni_str!("getIdentifier"),
                    jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I"),
                    &[JValue::Object(&name), JValue::Object(&kind), JValue::Object(&pkg)],
                )?
                .i()?;
            if id != 0 {
                let px = env.call_method(&res, jni_str!("getDimensionPixelSize"), jni_sig!("(I)I"), &[JValue::Int(id)])?.i()?;
                STATUS_BAR_PX.store(px, std::sync::atomic::Ordering::Relaxed);
            }
            Ok(())
        });
        if let Err(e) = r {
            eprintln!("twonote: no se pudieron ajustar las barras del sistema: {e}");
        }
    }));
}

/// Deja libre el hueco de la barra de estado (arriba) y de la de navegación (abajo),
/// pintado del mismo blanco que la app para que la barra transparente se funda con ella.
#[cfg(target_os = "android")]
fn system_bar_insets(ui: &mut egui::Ui) {
    let Some(app) = ANDROID_APP.get() else { return };
    let ppp = ui.ctx().pixels_per_point();
    let screen_h = ui.max_rect().height();
    let r = app.content_rect();
    let status_px = STATUS_BAR_PX.load(std::sync::atomic::Ordering::Relaxed);
    // Nunca más que la barra de estado real, aunque Android informe un hueco mayor.
    let top_px = match (r.top > 0, status_px > 0) {
        (true, true) => r.top.min(status_px),
        (true, false) => r.top,
        (false, true) => status_px,
        (false, false) => 0,
    };
    let top = if top_px > 0 { top_px as f32 / ppp } else { 24.0 };
    let bottom = if r.bottom > 0 { (screen_h - r.bottom as f32 / ppp).max(0.0) } else { 0.0 };
    let bar = |panel: egui::Panel, size: f32, ui: &mut egui::Ui| {
        panel
            .exact_size(size)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(Color32::WHITE))
            .show(ui, |_| {});
    };
    bar(egui::Panel::top("android_status_bar"), top, ui);
    if bottom >= 1.0 {
        bar(egui::Panel::bottom("android_nav_bar"), bottom, ui);
    }
}
