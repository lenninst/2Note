//! Estilo visual inspirado en las apps de Apple: claro, aireado, con iconos de trazo fino.

use eframe::egui::{
    self, epaint::Shadow, pos2, text::LayoutJob, vec2, Align2, Color32, CornerRadius, FontFamily,
    FontId, Margin, Painter, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui,
};
use std::sync::Arc;

pub const ACCENT: Color32 = Color32::from_rgb(0, 122, 255);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(224, 236, 255);
pub const SIDEBAR: Color32 = Color32::from_rgb(244, 244, 246);
pub const SEPARATOR: Color32 = Color32::from_rgb(229, 229, 234);
pub const FIELD: Color32 = Color32::from_rgb(236, 236, 240);
pub const LABEL: Color32 = Color32::from_rgb(29, 29, 31);
pub const SECONDARY: Color32 = Color32::from_rgb(134, 134, 139);
pub const TERTIARY: Color32 = Color32::from_rgb(180, 180, 185);
pub const ICON: Color32 = Color32::from_rgb(95, 95, 100);

// ---------- Fuentes ----------

const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
const INTER_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
const INTER_ITALIC: &[u8] = include_bytes!("../assets/fonts/Inter-Italic.ttf");
const INTER_SEMIBOLD_ITALIC: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBoldItalic.ttf");

#[derive(Clone, Copy)]
pub enum W {
    Regular,
    Medium,
    Semibold,
}

pub fn font(size: f32, weight: W) -> FontId {
    let family = match weight {
        W::Regular => "tn",
        W::Medium => "tn-m",
        W::Semibold => "tn-b",
    };
    FontId::new(size, FontFamily::Name(family.into()))
}

/// Registra Inter (incluida en el binario) y la usa también para toda la interfaz.
/// Familias: `tn` regular, `tn-m` media, `tn-b` seminegrita, `tn-i` cursiva, `tn-bi` seminegrita cursiva.
pub fn setup_fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    let fallback = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (name, bytes) in [
        ("tn", INTER_REGULAR),
        ("tn-m", INTER_MEDIUM),
        ("tn-b", INTER_SEMIBOLD),
        ("tn-i", INTER_ITALIC),
        ("tn-bi", INTER_SEMIBOLD_ITALIC),
    ] {
        defs.font_data
            .insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
        let mut list = vec![name.to_string()];
        list.extend(fallback.iter().cloned());
        defs.families.insert(FontFamily::Name(name.into()), list);
    }
    if let Some(p) = defs.families.get_mut(&FontFamily::Proportional) {
        p.insert(0, "tn".into());
    }
    ctx.set_fonts(defs);
}

// ---------- Tema ----------

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    ctx.style_mut_of(egui::Theme::Light, |s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Heading, font(20.0, W::Semibold)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();

        let sp = &mut s.spacing;
        sp.item_spacing = vec2(8.0, 6.0);
        sp.button_padding = vec2(9.0, 4.0);
        sp.interact_size.y = 26.0;
        sp.menu_margin = Margin::same(8);
        sp.window_margin = Margin::same(16);

        let v = &mut s.visuals;
        v.panel_fill = Color32::WHITE;
        v.window_fill = Color32::WHITE;
        v.faint_bg_color = Color32::from_rgb(248, 248, 250);
        v.extreme_bg_color = FIELD;
        v.text_edit_bg_color = Some(FIELD);
        v.hyperlink_color = ACCENT;
        v.weak_text_color = Some(SECONDARY);
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_stroke = Stroke::new(1.0, Color32::from_rgb(218, 218, 222));
        v.window_shadow = Shadow {
            offset: [0, 10],
            blur: 30,
            spread: 0,
            color: Color32::from_black_alpha(38),
        };
        v.popup_shadow = Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(32),
        };
        v.selection.bg_fill = Color32::from_rgb(196, 220, 255);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.text_cursor.stroke = Stroke::new(2.0, ACCENT);

        let w = &mut v.widgets;
        w.noninteractive.bg_stroke = Stroke::new(1.0, SEPARATOR);
        w.noninteractive.fg_stroke = Stroke::new(1.0, LABEL);
        w.noninteractive.corner_radius = CornerRadius::same(8);
        for (wv, weak, fill) in [
            (
                &mut w.inactive,
                Color32::TRANSPARENT,
                Color32::from_rgb(229, 229, 234),
            ),
            (
                &mut w.hovered,
                Color32::from_black_alpha(12),
                Color32::from_rgb(220, 220, 226),
            ),
            (
                &mut w.active,
                Color32::from_black_alpha(24),
                Color32::from_rgb(208, 208, 214),
            ),
            (
                &mut w.open,
                Color32::from_black_alpha(12),
                Color32::from_rgb(220, 220, 226),
            ),
        ] {
            wv.weak_bg_fill = weak;
            wv.bg_fill = fill;
            wv.bg_stroke = Stroke::NONE;
            wv.fg_stroke = Stroke::new(1.5, LABEL);
            wv.corner_radius = CornerRadius::same(7);
            wv.expansion = 0.0;
        }
    });
}

// ---------- Iconos ----------

#[derive(Clone, Copy)]
pub enum Icon {
    Sidebar,
    Notes,
    Compose,
    Trash,
    Checklist,
    Pen,
    Highlighter,
    Eraser,
    Search,
    Plus,
    Chevron { open: bool },
    Book,
    Undo,
    Redo,
    Text,
    Photo,
    Cursor,
    Hand,
    Rect,
    Diamond,
    Ellipse,
    Arrow,
    Line,
    TextTool,
    ArtisticText,
    Section,
    Spec,
    Sticky,
    Lock { locked: bool },
    Ruled,
}

pub fn paint_icon(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let st = Stroke::new(1.6, color);
    let line = |pts: &[(f32, f32)], w: f32, col: Color32| {
        let pts = pts.iter().map(|(x, y)| pos2(c.x + x, c.y + y)).collect();
        p.add(Shape::line(pts, Stroke::new(w, col)));
    };
    match icon {
        Icon::Sidebar => {
            let r = Rect::from_center_size(c, vec2(18.0, 14.0));
            p.rect_stroke(r, 3.5, st, StrokeKind::Middle);
            line(&[(-3.0, -7.0), (-3.0, 7.0)], 1.6, color);
        }
        Icon::Notes => {
            let r = Rect::from_center_size(c, vec2(18.0, 14.0));
            p.rect_stroke(r, 3.0, st, StrokeKind::Middle);
            for y in [-3.5, 0.0, 3.5] {
                p.circle_filled(c + vec2(-5.0, y), 0.9, color);
                line(&[(-2.5, y), (5.0, y)], 1.2, color);
            }
        }
        Icon::Compose => {
            let r = Rect::from_center_size(c + vec2(-1.5, 1.5), vec2(14.0, 14.0));
            p.rect_stroke(r, 3.5, st, StrokeKind::Middle);
            line(&[(-2.0, 2.5), (7.0, -6.5)], 2.0, color);
        }
        Icon::Trash => {
            line(&[(-7.0, -5.0), (7.0, -5.0)], 1.6, color);
            line(&[(-2.5, -7.5), (2.5, -7.5)], 1.6, color);
            line(
                &[(-5.5, -5.0), (-4.5, 7.5), (4.5, 7.5), (5.5, -5.0)],
                1.6,
                color,
            );
            line(&[(-1.6, -2.0), (-1.4, 4.5)], 1.3, color);
            line(&[(1.6, -2.0), (1.4, 4.5)], 1.3, color);
        }
        Icon::Checklist => {
            p.circle_stroke(c, 7.5, st);
            line(&[(-3.5, 0.2), (-1.0, 2.8), (3.8, -2.6)], 1.6, color);
        }
        Icon::Pen => {
            line(&[(-5.5, 5.5), (5.5, -5.5)], 3.0, color);
            line(&[(-7.0, 7.0), (-5.5, 5.5)], 1.4, color);
        }
        Icon::Highlighter => {
            line(&[(-4.5, 4.5), (5.5, -5.5)], 6.0, color.gamma_multiply(0.5));
            line(&[(-8.0, 8.0), (-1.0, 8.0)], 1.6, color);
        }
        Icon::Eraser => {
            let rot = egui::emath::Rot2::from_angle(-std::f32::consts::FRAC_PI_4);
            let corner = |x: f32, y: f32| c + rot * vec2(x, y);
            let pts = vec![
                corner(-8.0, -3.5),
                corner(8.0, -3.5),
                corner(8.0, 3.5),
                corner(-8.0, 3.5),
            ];
            p.add(Shape::closed_line(pts, st));
            p.line_segment([corner(-2.5, -3.5), corner(-2.5, 3.5)], st);
        }
        Icon::Search => {
            p.circle_stroke(c + vec2(-1.5, -1.5), 4.5, st);
            line(&[(1.8, 1.8), (5.5, 5.5)], 1.8, color);
        }
        Icon::Plus => {
            line(&[(-5.5, 0.0), (5.5, 0.0)], 1.7, color);
            line(&[(0.0, -5.5), (0.0, 5.5)], 1.7, color);
        }
        Icon::Chevron { open } => {
            if open {
                line(&[(-3.5, -1.5), (0.0, 2.0), (3.5, -1.5)], 1.6, color);
            } else {
                line(&[(-1.5, -3.5), (2.0, 0.0), (-1.5, 3.5)], 1.6, color);
            }
        }
        Icon::Book => {
            let r = Rect::from_center_size(c, vec2(12.0, 15.0));
            p.rect_stroke(r, 2.5, st, StrokeKind::Middle);
            line(&[(-2.5, -7.5), (-2.5, 7.5)], 1.4, color);
        }
        Icon::Undo | Icon::Redo => {
            // La de rehacer es la de deshacer en espejo.
            let sx = if matches!(icon, Icon::Redo) {
                -1.0
            } else {
                1.0
            };
            let m = |x: f32, y: f32| pos2(c.x + sx * x, c.y + y);
            let mut pts = vec![m(-5.5, -4.0)];
            for t in 0..=10 {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * t as f32 / 10.0;
                pts.push(m(1.0 + a.cos() * 5.0, 1.0 + a.sin() * 5.0));
            }
            pts.push(m(-3.0, 6.0));
            p.add(Shape::line(pts, st));
            p.add(Shape::line(
                vec![m(-2.5, -7.0), m(-5.5, -4.0), m(-2.5, -1.0)],
                st,
            ));
        }
        Icon::Text => {
            p.text(c, Align2::CENTER_CENTER, "Aa", font(15.0, W::Medium), color);
        }
        Icon::Cursor => {
            let pts = vec![
                c + vec2(-4.5, -7.0),
                c + vec2(5.0, 1.5),
                c + vec2(0.5, 2.0),
                c + vec2(-2.0, 6.5),
                c + vec2(-4.5, -7.0),
            ];
            p.add(Shape::line(pts, st));
        }
        Icon::Hand => {
            for (x, top) in [(-4.0, -3.0), (-1.3, -6.0), (1.4, -6.5), (4.0, -4.5)] {
                line(&[(x, 3.0), (x, top)], 1.5, color);
            }
            line(&[(-4.0, 3.0), (-6.5, 0.5)], 1.5, color);
            let body = Rect::from_min_max(c + vec2(-4.8, 0.0), c + vec2(4.8, 7.0));
            p.rect_stroke(body, 3.0, st, StrokeKind::Middle);
        }
        Icon::Rect => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(15.0, 12.0)),
                2.0,
                st,
                StrokeKind::Middle,
            );
        }
        Icon::Diamond => {
            let pts = vec![
                c + vec2(0.0, -8.0),
                c + vec2(8.0, 0.0),
                c + vec2(0.0, 8.0),
                c + vec2(-8.0, 0.0),
            ];
            p.add(Shape::closed_line(pts, st));
        }
        Icon::Ellipse => {
            p.circle_stroke(c, 7.0, st);
        }
        Icon::Arrow => {
            line(&[(-7.0, 7.0), (7.0, -7.0)], 1.6, color);
            line(&[(0.5, -7.0), (7.0, -7.0), (7.0, -0.5)], 1.6, color);
        }
        Icon::Line => {
            line(&[(-7.5, 0.0), (7.5, 0.0)], 1.8, color);
        }
        Icon::TextTool => {
            line(&[(-6.0, -6.0), (6.0, -6.0)], 1.8, color);
            line(&[(0.0, -6.0), (0.0, 7.0)], 1.8, color);
        }
        Icon::ArtisticText => {
            // Una «A» grande con una «a» pequeña: texto de tamaño libre.
            line(&[(-8.0, 7.0), (-2.5, -7.0), (3.0, 7.0)], 1.8, color);
            line(&[(-5.8, 2.5), (0.8, 2.5)], 1.6, color);
            p.circle_stroke(c + vec2(6.3, 4.6), 2.4, Stroke::new(1.4, color));
            line(&[(8.7, 2.0), (8.7, 7.0)], 1.4, color);
        }
        Icon::Section => {
            let r = Rect::from_center_size(c, vec2(17.0, 14.0));
            p.rect_stroke(r, 2.0, st, StrokeKind::Middle);
            p.line_segment(
                [r.left_top(), pos2(r.right(), r.top())],
                Stroke::new(1.4, color),
            );
            p.line_segment(
                [pos2(r.left(), r.top() + 4.0), pos2(r.left(), r.bottom())],
                Stroke::new(1.4, color),
            );
        }
        Icon::Sticky => {
            // Nota adhesiva: cuadrado con la esquina inferior derecha doblada.
            let r = Rect::from_center_size(c, vec2(15.0, 15.0));
            let fold = 5.0;
            let pts = vec![
                r.left_top(),
                r.right_top(),
                pos2(r.right(), r.bottom() - fold),
                pos2(r.right() - fold, r.bottom()),
                r.left_bottom(),
                r.left_top(),
            ];
            p.add(Shape::line(pts, st));
            p.add(Shape::line(
                vec![pos2(r.right(), r.bottom() - fold), pos2(r.right() - fold, r.bottom() - fold), pos2(r.right() - fold, r.bottom())],
                Stroke::new(1.3, color),
            ));
        }
        Icon::Spec => {
            let r = Rect::from_center_size(c, vec2(13.0, 17.0));
            p.rect_stroke(r, 2.0, st, StrokeKind::Middle);
            for y in [-4.0, 0.0, 4.0] {
                line(&[(-4.0, y), (4.0, y)], 1.2, color);
            }
        }
        Icon::Lock { locked } => {
            let body = Rect::from_center_size(c + vec2(0.0, 2.5), vec2(12.0, 9.0));
            p.rect_stroke(body, 2.0, st, StrokeKind::Middle);
            if locked {
                line(
                    &[
                        (-3.5, -2.0),
                        (-3.5, -4.5),
                        (-1.5, -7.0),
                        (1.5, -7.0),
                        (3.5, -4.5),
                        (3.5, -2.0),
                    ],
                    1.5,
                    color,
                );
            } else {
                line(
                    &[
                        (-3.5, -2.0),
                        (-3.5, -4.5),
                        (-1.5, -7.0),
                        (1.5, -7.0),
                        (3.5, -5.0),
                    ],
                    1.5,
                    color,
                );
            }
        }
        Icon::Ruled => {
            let r = Rect::from_center_size(c, vec2(14.0, 17.0));
            p.rect_stroke(r, 2.5, st, StrokeKind::Middle);
            for y in [-3.0, 1.0, 5.0] {
                line(&[(-4.0, y), (4.0, y)], 1.1, color);
            }
        }
        Icon::Photo => {
            let r = Rect::from_center_size(c, vec2(18.0, 14.0));
            p.rect_stroke(r, 3.0, st, StrokeKind::Middle);
            p.circle_stroke(c + vec2(3.5, -2.5), 1.6, Stroke::new(1.3, color));
            line(
                &[(-8.0, 5.0), (-3.0, 0.0), (1.0, 4.0), (3.5, 2.0), (8.0, 6.0)],
                1.5,
                color,
            );
        }
    }
}

/// Botón de icono sin marco, con fondo redondeado al pasar el ratón.
pub fn icon_button(ui: &mut Ui, icon: Icon, selected: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
    let enabled = ui.is_enabled();
    let bg = if selected {
        ACCENT.gamma_multiply(0.14)
    } else if enabled && resp.is_pointer_button_down_on() {
        Color32::from_black_alpha(22)
    } else if enabled && resp.hovered() {
        Color32::from_black_alpha(12)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 7.0, bg);
    let col = if !enabled {
        TERTIARY
    } else if selected {
        ACCENT
    } else {
        ICON
    };
    paint_icon(ui.painter(), rect, icon, col);
    resp.on_hover_text(tip)
}

/// Fila de lista a todo el ancho, con fondo de selección o de hover.
pub fn row(ui: &mut Ui, height: f32, selected: bool) -> (Rect, Response) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let fill = if selected {
        Color32::from_black_alpha(20)
    } else if resp.hovered() {
        Color32::from_black_alpha(9)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    (rect, resp)
}

/// Texto en una sola línea, recortado con «…» si no cabe.
pub fn one_line(
    ctx: &egui::Context,
    parts: &[(&str, FontId, Color32)],
    width: f32,
) -> Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    for (text, font, color) in parts {
        job.append(text, 0.0, egui::TextFormat::simple(font.clone(), *color));
    }
    job.wrap.max_width = width.max(10.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    ctx.fonts_mut(|f| f.layout_job(job))
}

/// Campo de búsqueda redondeado con lupa.
pub fn search_field(ui: &mut Ui, text: &mut String) -> Response {
    egui::Frame::new()
        .fill(FIELD)
        .corner_radius(8)
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
                paint_icon(ui.painter(), r, Icon::Search, SECONDARY);
                ui.add(
                    egui::TextEdit::singleline(text)
                        .hint_text("Buscar")
                        .frame(egui::Frame::NONE)
                        .font(font(13.0, W::Regular))
                        .align(Align2::LEFT_CENTER)
                        .desired_width(f32::INFINITY),
                )
            })
            .inner
        })
        .inner
}
