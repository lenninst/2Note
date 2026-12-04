//! Texto enriquecido ligero, guardado como texto plano con marcas tipo Markdown.
//!
//! Bloque (al inicio de línea, tras sangría de espacios):
//!   `# `, `## `, `### `  títulos · `- ` viñeta · `1. ` numerada · `- [ ] ` / `- [x] ` tarea
//! En línea:
//!   `**negrita**` · `_cursiva_` · `++subrayado++` · `~~tachado~~` · `==resaltado==` · `` `código` ``
//!   · `[texto](https://…)` enlace
//!
//! Hay dos formas de componer el texto:
//! - *cruda*: todos los caracteres, con las marcas atenuadas (para el editor);
//! - *limpia*: sin marcas, con viñetas y casillas (para leer).

use eframe::egui::{text::LayoutJob, Color32, FontFamily, FontId, Stroke, TextFormat};

pub const TEXT_SIZE: f32 = 16.0;
pub const INK: Color32 = Color32::from_rgb(29, 29, 31);
const DIM: Color32 = Color32::from_gray(165);
const DONE: Color32 = Color32::from_gray(140);
const CODE_BG: Color32 = Color32::from_gray(232);
const MARK_BG: Color32 = Color32::from_rgb(255, 240, 120);
/// Color de los enlaces (Catppuccin Latte Blue).
pub const LINK: Color32 = Color32::from_rgb(30, 102, 245);
/// Espacio reservado para dibujar la casilla de una tarea en la vista limpia.
const BOX_PLACEHOLDER: &str = "      ";

// ---------- Análisis de líneas ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Normal,
    Heading(u8),
    Bullet,
    Number(u32),
    Task(bool),
}

#[derive(Debug)]
pub struct Prefix {
    pub indent: usize,
    pub marker_len: usize,
    pub kind: Kind,
}

impl Prefix {
    fn len(&self) -> usize {
        self.indent + self.marker_len
    }
}

pub fn parse_prefix(line: &str) -> Prefix {
    let indent = line.chars().take_while(|c| *c == ' ').count();
    let rest = &line[indent..];
    let (kind, marker_len) = if rest.starts_with("### ") {
        (Kind::Heading(3), 4)
    } else if rest.starts_with("## ") {
        (Kind::Heading(2), 3)
    } else if rest.starts_with("# ") {
        (Kind::Heading(1), 2)
    } else if rest.starts_with("- [ ] ") {
        (Kind::Task(false), 6)
    } else if rest.starts_with("- [x] ") || rest.starts_with("- [X] ") {
        (Kind::Task(true), 6)
    } else if rest.starts_with("- ") || rest.starts_with("* ") {
        (Kind::Bullet, 2)
    } else {
        let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
        if (1..=3).contains(&digits) && rest[digits..].starts_with(". ") {
            (Kind::Number(rest[..digits].parse().unwrap_or(1)), digits + 2)
        } else {
            (Kind::Normal, 0)
        }
    };
    Prefix {
        indent,
        marker_len,
        kind,
    }
}

fn marker_str(kind: Kind) -> String {
    match kind {
        Kind::Normal => String::new(),
        Kind::Heading(n) => format!("{} ", "#".repeat(n as usize)),
        Kind::Bullet => "- ".into(),
        Kind::Number(n) => format!("{n}. "),
        Kind::Task(false) => "- [ ] ".into(),
        Kind::Task(true) => "- [x] ".into(),
    }
}

fn same_kind(a: Kind, b: Kind) -> bool {
    match (a, b) {
        (Kind::Heading(x), Kind::Heading(y)) => x == y,
        _ => std::mem::discriminant(&a) == std::mem::discriminant(&b),
    }
}

// ---------- Análisis en línea ----------

#[derive(Clone, Copy, Default)]
struct Inline {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    mark: bool,
    code: bool,
    link: bool,
}

/// Marcas en orden de prioridad (las de dos caracteres primero).
const MARKS: [&str; 6] = ["**", "++", "~~", "==", "`", "_"];

fn flag(st: &mut Inline, idx: usize) -> &mut bool {
    match idx {
        0 => &mut st.bold,
        1 => &mut st.underline,
        2 => &mut st.strike,
        3 => &mut st.mark,
        4 => &mut st.code,
        _ => &mut st.italic,
    }
}

fn starts_at(c: &[char], i: usize, m: &str) -> bool {
    let mut k = i;
    for mc in m.chars() {
        if k >= c.len() || c[k] != mc {
            return false;
        }
        k += 1;
    }
    true
}

/// Enlace `[texto](url)` que empieza en `i`: devuelve (fin del texto = índice de `]`, fin total).
fn link_at(c: &[char], i: usize) -> Option<(usize, usize)> {
    if c.get(i) != Some(&'[') {
        return None;
    }
    let close = (i + 1..c.len()).find(|k| c[*k] == ']')?;
    if close == i + 1 || c.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = (close + 2..c.len()).find(|k| c[*k] == ')')?;
    let url = &c[close + 2..end];
    (!url.is_empty() && !url.iter().any(|ch| ch.is_whitespace())).then_some((close, end + 1))
}

fn has_later(c: &[char], from: usize, m: &str) -> bool {
    (from..c.len()).any(|i| starts_at(c, i, m))
}

/// Recorre `c[from..]` emitiendo tramos `(inicio, fin, estilo, es_marca)` que cubren todo el rango.
fn walk_inline(c: &[char], from: usize, mut emit: impl FnMut(usize, usize, Inline, bool)) {
    let mut st = Inline::default();
    let mut run = from;
    let mut i = from;
    while i < c.len() {
        if st.code {
            if c[i] == '`' {
                if run < i {
                    emit(run, i, st, false);
                }
                emit(i, i + 1, st, true);
                st.code = false;
                i += 1;
                run = i;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some((close, end)) = link_at(c, i) {
            if run < i {
                emit(run, i, st, false);
            }
            emit(i, i + 1, st, true);
            emit(i + 1, close, Inline { link: true, ..st }, false);
            emit(close, end, st, true);
            i = end;
            run = i;
            continue;
        }
        let mut matched = false;
        for (idx, m) in MARKS.iter().enumerate() {
            if !starts_at(c, i, m) {
                continue;
            }
            let k = m.chars().count();
            let active = *flag(&mut st, idx);
            let ok = if active {
                // `_` solo cierra si no va seguido de letra/número.
                *m != "_" || c.get(i + 1).is_none_or(|n| !n.is_alphanumeric())
            } else {
                let prev_ok = *m != "_" || i == 0 || !c[i - 1].is_alphanumeric();
                let next_ok = c.get(i + k).is_some_and(|n| !n.is_whitespace());
                prev_ok && next_ok && has_later(c, i + k, m)
            };
            if ok {
                if run < i {
                    emit(run, i, st, false);
                }
                emit(i, i + k, st, true);
                *flag(&mut st, idx) = !active;
                i += k;
                run = i;
                matched = true;
                break;
            }
        }
        if !matched {
            i += 1;
        }
    }
    if run < c.len() {
        emit(run, c.len(), st, false);
    }
}

// ---------- Composición ----------

/// Resultado de componer un bloque de texto.
pub struct Composed {
    pub job: LayoutJob,
    /// Para cada carácter compuesto, su índice en el texto crudo (+1 entrada final).
    pub map: Vec<usize>,
    /// Casillas: (índice compuesto del hueco, índice crudo del carácter ` `/`x`, marcada).
    pub boxes: Vec<(usize, usize, bool)>,
    /// Enlaces (solo en la vista limpia): rango de caracteres compuestos y dirección.
    pub links: Vec<(std::ops::Range<usize>, String)>,
}

fn format(size: f32, heading: bool, st: Inline, dim: bool) -> TextFormat {
    let bold = st.bold || heading;
    let family = match (bold, st.italic) {
        (false, false) => "tn",
        (true, false) => "tn-b",
        (false, true) => "tn-i",
        (true, true) => "tn-bi",
    };
    let font_id = if st.code && !dim {
        FontId::monospace(size * 0.9)
    } else {
        FontId::new(size, FontFamily::Name(family.into()))
    };
    let color = if dim {
        DIM
    } else if st.link {
        LINK
    } else {
        INK
    };
    TextFormat {
        font_id,
        color,
        underline: if (st.underline || st.link) && !dim {
            Stroke::new(1.0, color)
        } else {
            Stroke::NONE
        },
        strikethrough: if st.strike && !dim {
            Stroke::new(1.0, color)
        } else {
            Stroke::NONE
        },
        background: if dim {
            Color32::TRANSPARENT
        } else if st.code {
            CODE_BG
        } else if st.mark {
            MARK_BG
        } else {
            Color32::TRANSPARENT
        },
        ..Default::default()
    }
}

fn heading_size(kind: Kind) -> (f32, bool) {
    match kind {
        Kind::Heading(1) => (28.0, true),
        Kind::Heading(2) => (22.0, true),
        Kind::Heading(3) => (18.5, true),
        _ => (TEXT_SIZE, false),
    }
}

/// Compone `text`. Con `clean = false` el texto del job es idéntico a `text` (apto para el editor).
pub fn compose(text: &str, clean: bool) -> Composed {
    let mut job = LayoutJob::default();
    let mut map = Vec::new();
    let mut boxes = Vec::new();
    let mut links = Vec::new();
    let mut pc = 0usize; // caracteres compuestos emitidos
    let mut raw_start = 0usize;

    let push = |job: &mut LayoutJob, map: &mut Vec<usize>, s: &str, raw: usize, step: bool, f: TextFormat| {
        let n = s.chars().count();
        job.append(s, 0.0, f);
        for k in 0..n {
            map.push(if step { raw + k } else { raw });
        }
        n
    };

    for (li, line) in text.split('\n').enumerate() {
        let chars: Vec<char> = line.chars().collect();
        let p = parse_prefix(line);
        let (size, heading) = heading_size(p.kind);
        let base = format(size, heading, Inline::default(), false);
        if li > 0 {
            pc += push(&mut job, &mut map, "\n", raw_start - 1, true, base.clone());
        }

        let indent: String = " ".repeat(p.indent);
        pc += push(&mut job, &mut map, &indent, raw_start, true, base.clone());
        let marker: String = chars[p.indent..p.len()].iter().collect();
        let marker_raw = raw_start + p.indent;
        if clean {
            match p.kind {
                Kind::Bullet => {
                    pc += push(&mut job, &mut map, "• ", marker_raw, false, base.clone());
                }
                Kind::Number(_) => {
                    pc += push(&mut job, &mut map, &marker, marker_raw, false, base.clone());
                }
                Kind::Task(done) => {
                    boxes.push((pc, marker_raw + 3, done));
                    pc += push(&mut job, &mut map, BOX_PLACEHOLDER, marker_raw, false, base.clone());
                }
                Kind::Normal | Kind::Heading(_) => {}
            }
        } else {
            let dim = format(size, heading, Inline::default(), true);
            pc += push(&mut job, &mut map, &marker, marker_raw, true, dim);
        }

        let done = matches!(p.kind, Kind::Task(true));
        if clean {
            // Dirección de cada enlace de la línea, en orden.
            let mut urls = Vec::new();
            let mut k = p.len();
            while k < chars.len() {
                match link_at(&chars, k) {
                    Some((close, end)) => {
                        urls.push(chars[close + 2..end - 1].iter().collect::<String>());
                        k = end;
                    }
                    None => k += 1,
                }
            }
            urls.reverse();
            let pc_ref = &mut pc;
            walk_inline(&chars, p.len(), |s, e, st, is_marker| {
                if is_marker {
                    return;
                }
                let mut f = format(size, heading, st, false);
                if done {
                    f.color = DONE;
                    f.strikethrough = Stroke::new(1.0, DONE);
                }
                let piece: String = chars[s..e].iter().collect();
                let start = *pc_ref;
                *pc_ref += push(&mut job, &mut map, &piece, raw_start + s, true, f);
                if st.link {
                    if let Some(url) = urls.pop() {
                        links.push((start..*pc_ref, url));
                    }
                }
            });
            raw_start += chars.len() + 1;
            continue;
        }
        walk_inline(&chars, p.len(), |s, e, st, is_marker| {
            if is_marker && clean {
                return;
            }
            let mut f = format(size, heading, st, is_marker);
            if done && !is_marker {
                f.color = DONE;
                f.strikethrough = Stroke::new(1.0, DONE);
            }
            let piece: String = chars[s..e].iter().collect();
            pc += push(&mut job, &mut map, &piece, raw_start + s, true, f);
        });

        raw_start += chars.len() + 1;
    }
    if job.sections.is_empty() {
        job.append("", 0.0, format(TEXT_SIZE, false, Inline::default(), false));
    }
    map.push(text.chars().count());
    Composed { job, map, boxes, links }
}

// ---------- Comandos de formato ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fmt {
    Bold,
    Italic,
    Underline,
    Strike,
    Mark,
    Code,
    /// Convierte la selección en `[texto](https://)` y deja seleccionada la dirección.
    Link,
    Heading(u8),
    Paragraph,
    Bullet,
    Numbered,
    TaskCycle,
    Indent,
    Outdent,
}

pub fn byte_at(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map_or(s.len(), |(b, _)| b)
}

fn line_starts<S: AsRef<str>>(lines: &[S]) -> Vec<usize> {
    let mut acc = 0;
    lines
        .iter()
        .map(|l| {
            let s = acc;
            acc += l.as_ref().chars().count() + 1;
            s
        })
        .collect()
}

fn line_of(starts: &[usize], ci: usize) -> usize {
    starts.partition_point(|&s| s <= ci).saturating_sub(1)
}

/// Aplica `f` a cada línea tocada por la selección `[a, b]`.
/// `f` devuelve (línea nueva, longitud de prefijo vieja, longitud de prefijo nueva) para recolocar el cursor.
fn transform_lines(
    text: &mut String,
    a: usize,
    b: usize,
    mut f: impl FnMut(&str) -> (String, usize, usize),
) -> (usize, usize) {
    let lines: Vec<String> = text.split('\n').map(String::from).collect();
    let starts = line_starts(&lines);
    let (la, lb) = (line_of(&starts, a), line_of(&starts, b));
    let mut new_lines = lines.clone();
    let mut pref = vec![(0, 0); lines.len()];
    for li in la..=lb {
        let (nl, op, np) = f(&lines[li]);
        new_lines[li] = nl;
        pref[li] = (op, np);
    }
    let new_starts = line_starts(&new_lines);
    let remap = |ci: usize| {
        let li = line_of(&starts, ci);
        let off = ci - starts[li];
        let off = if (la..=lb).contains(&li) {
            let (op, np) = pref[li];
            if off >= op { off - op + np } else { np }
        } else {
            off
        };
        new_starts[li] + off
    };
    let r = (remap(a), remap(b));
    *text = new_lines.join("\n");
    r
}

fn toggle_inline(text: &mut String, a: usize, b: usize, m: &str) -> (usize, usize) {
    let mut c: Vec<char> = text.chars().collect();
    let mc: Vec<char> = m.chars().collect();
    let k = mc.len();
    let is_m = |c: &[char], i: usize| i + k <= c.len() && c[i..i + k] == mc[..];
    let result = if a >= k && is_m(&c, a - k) && is_m(&c, b) {
        c.drain(b..b + k);
        c.drain(a - k..a);
        (a - k, b - k)
    } else if b >= a + 2 * k && is_m(&c, a) && is_m(&c, b - k) {
        c.drain(b - k..b);
        c.drain(a..a + k);
        (a, b - 2 * k)
    } else {
        c.splice(b..b, mc.iter().copied());
        c.splice(a..a, mc.iter().copied());
        (a + k, b + k)
    };
    *text = c.into_iter().collect();
    result
}

/// Aplica un comando sobre la selección `[a, b]` (índices de carácter, ordenados) y devuelve la nueva.
pub fn apply(text: &mut String, a: usize, b: usize, cmd: Fmt) -> (usize, usize) {
    let inline = match cmd {
        Fmt::Bold => Some("**"),
        Fmt::Italic => Some("_"),
        Fmt::Underline => Some("++"),
        Fmt::Strike => Some("~~"),
        Fmt::Mark => Some("=="),
        Fmt::Code => Some("`"),
        _ => None,
    };
    if let Some(m) = inline {
        return toggle_inline(text, a, b, m);
    }
    if cmd == Fmt::Link {
        let mut c: Vec<char> = text.chars().collect();
        let label: String = if a == b { "enlace".into() } else { c[a..b].iter().collect() };
        let url = "https://";
        let ins: Vec<char> = format!("[{label}]({url})").chars().collect();
        c.splice(a..b, ins);
        *text = c.into_iter().collect();
        let url_start = a + 1 + label.chars().count() + 2;
        return (url_start, url_start + url.chars().count());
    }
    match cmd {
        Fmt::Indent => transform_lines(text, a, b, |l| (format!("    {l}"), 0, 4)),
        Fmt::Outdent => transform_lines(text, a, b, |l| {
            let k = l.chars().take_while(|c| *c == ' ').count().min(4);
            (l[k..].to_string(), k, 0)
        }),
        _ => {
            let target = match cmd {
                Fmt::Heading(n) => Kind::Heading(n),
                Fmt::Bullet => Kind::Bullet,
                Fmt::Numbered => Kind::Number(1),
                Fmt::TaskCycle => Kind::Task(false),
                _ => Kind::Normal,
            };
            let lines: Vec<&str> = text.split('\n').collect();
            let starts = line_starts(&lines);
            let (la, lb) = (line_of(&starts, a), line_of(&starts, b));
            let all_same = lines[la..=lb]
                .iter()
                .all(|l| same_kind(parse_prefix(l).kind, target));
            let mut n = 0;
            transform_lines(text, a, b, |line| {
                let p = parse_prefix(line);
                let kind = match cmd {
                    Fmt::Paragraph => Kind::Normal,
                    Fmt::TaskCycle => match p.kind {
                        Kind::Task(d) => Kind::Task(!d),
                        _ => Kind::Task(false),
                    },
                    _ if all_same => Kind::Normal,
                    _ => match target {
                        Kind::Number(_) => {
                            n += 1;
                            Kind::Number(n)
                        }
                        t => t,
                    },
                };
                let m = marker_str(kind);
                let new = format!("{}{}{}", " ".repeat(p.indent), m, &line[p.len()..]);
                (new, p.len(), p.indent + m.len())
            })
        }
    }
}

/// Enter dentro de una lista: continúa la lista o, si la línea está vacía, la termina.
/// Devuelve la nueva posición del cursor si se encargó de la tecla.
pub fn enter_in_list(text: &mut String, cursor: usize) -> Option<usize> {
    let lines: Vec<&str> = text.split('\n').collect();
    let starts = line_starts(&lines);
    let li = line_of(&starts, cursor);
    let line = lines[li];
    let p = parse_prefix(line);
    let next = match p.kind {
        Kind::Bullet => Kind::Bullet,
        Kind::Number(n) => Kind::Number(n + 1),
        Kind::Task(_) => Kind::Task(false),
        _ => return None,
    };
    if cursor < starts[li] + p.len() {
        return None;
    }
    if line[p.len()..].trim().is_empty() {
        let (s, e) = (starts[li], starts[li] + line.chars().count());
        let (bs, be) = (byte_at(text, s), byte_at(text, e));
        text.replace_range(bs..be, "");
        return Some(s);
    }
    let ins = format!("\n{}{}", " ".repeat(p.indent), marker_str(next));
    let bi = byte_at(text, cursor);
    text.insert_str(bi, &ins);
    Some(cursor + ins.chars().count())
}

/// Marca o desmarca la casilla cuyo carácter (` ` o `x`) está en `raw_idx`.
pub fn toggle_box(text: &mut String, raw_idx: usize, done: bool) {
    let bi = byte_at(text, raw_idx);
    if bi < text.len() {
        text.replace_range(bi..bi + 1, if done { " " } else { "x" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_compose_keeps_text() {
        let t = "# Hola\n- [x] **listo** y _algo_\n1. uno `x`\n  - sub ==m== ~~s~~ ++u++";
        let c = compose(t, false);
        assert_eq!(c.job.text, t);
        assert_eq!(c.map.len(), t.chars().count() + 1);
    }

    #[test]
    fn clean_compose_hides_marks() {
        let c = compose("- [ ] **hola** mundo_x_y", true);
        assert_eq!(c.job.text, format!("{BOX_PLACEHOLDER}hola mundo_x_y"));
        assert_eq!(c.boxes.len(), 1);
    }

    #[test]
    fn links() {
        let t = "ver [docs](https://x.y) ya";
        let raw = compose(t, false);
        assert_eq!(raw.job.text, t);
        let c = compose(t, true);
        assert_eq!(c.job.text, "ver docs ya");
        assert_eq!(c.links, vec![(4..8, "https://x.y".to_string())]);

        let mut s = String::from("hola mundo");
        let (a, z) = apply(&mut s, 5, 10, Fmt::Link);
        assert_eq!(s, "hola [mundo](https://)");
        assert_eq!(s.chars().skip(a).take(z - a).collect::<String>(), "https://");
    }

    #[test]
    fn toggle_bold() {
        let mut t = String::from("hola mundo");
        let r = apply(&mut t, 5, 10, Fmt::Bold);
        assert_eq!(t, "hola **mundo**");
        assert_eq!(r, (7, 12));
        let r = apply(&mut t, r.0, r.1, Fmt::Bold);
        assert_eq!(t, "hola mundo");
        assert_eq!(r, (5, 10));
    }

    #[test]
    fn lists() {
        let mut t = String::from("a\nb");
        apply(&mut t, 0, 3, Fmt::Numbered);
        assert_eq!(t, "1. a\n2. b");
        apply(&mut t, 0, 0, Fmt::TaskCycle);
        assert_eq!(t, "- [ ] a\n2. b");
        apply(&mut t, 0, 0, Fmt::TaskCycle);
        assert_eq!(t, "- [x] a\n2. b");

        let mut t = String::from("- hola");
        let c = enter_in_list(&mut t, 6).unwrap();
        assert_eq!(t, "- hola\n- ");
        assert_eq!(c, 9);
        let c = enter_in_list(&mut t, 9).unwrap();
        assert_eq!(t, "- hola\n");
        assert_eq!(c, 7);
    }
}
