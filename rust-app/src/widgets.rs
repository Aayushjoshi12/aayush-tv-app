//! Reusable polished widgets: nav items, poster cards, server buttons,
//! search bar, badges, placeholders.

use crate::image_cache::ImageCache;
use crate::models::{MediaItem, ServerKind, ServerOption};
use crate::theme;
use egui::{Color32, FontId, Pos2, Rect, RichText, Rounding, Sense, Stroke, Vec2};

/// Deterministic pleasant gradient colour pair for a title placeholder.
fn placeholder_colors(title: &str) -> (Color32, Color32) {
    let mut hash: u32 = 2166136261;
    for b in title.bytes() {
        hash = (hash ^ b as u32).wrapping_mul(16777619);
    }
    let hue = (hash % 360) as f32 / 360.0;
    let a = egui::ecolor::Hsva::new(hue, 0.55, 0.32, 1.0);
    let b = egui::ecolor::Hsva::new((hue + 0.08) % 1.0, 0.65, 0.16, 1.0);
    (Color32::from(a), Color32::from(b))
}

fn initials(title: &str) -> String {
    title
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

/// Draw poster image (or gradient placeholder) filling `rect`.
pub fn poster(ui: &mut egui::Ui, cache: &mut ImageCache, item: &MediaItem, rect: Rect) {
    let painter = ui.painter_at(rect);
    let rounding = Rounding::same(theme::RADIUS);
    let texture = item
        .poster_url
        .as_deref()
        .and_then(|url| cache.texture(ui.ctx(), url));
    match texture {
        Some(tex) => {
            painter.image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            // egui painter.image ignores rounding; overlay a border to soften edges.
            painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, theme::BORDER));
        }
        None => {
            let (top, bottom) = placeholder_colors(&item.title);
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(rect.left_top(), top);
            mesh.colored_vertex(rect.right_top(), top);
            mesh.colored_vertex(rect.right_bottom(), bottom);
            mesh.colored_vertex(rect.left_bottom(), bottom);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(egui::Shape::mesh(mesh));
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                initials(&item.title),
                FontId::proportional(44.0),
                Color32::from_white_alpha(200),
            );
        }
    }
    if let Some(badge) = &item.badge {
        badge_pill(ui, rect.left_top() + Vec2::new(8.0, 8.0), badge);
    }
    if let Some(rating) = item.rating {
        if rating > 0.0 {
            let text = format!("★ {rating:.1}");
            let galley = ui.painter().layout_no_wrap(
                text,
                FontId::proportional(12.5),
                theme::GOLD,
            );
            let size = galley.size() + Vec2::new(14.0, 7.0);
            let pill = Rect::from_min_size(rect.right_top() + Vec2::new(-size.x - 8.0, 8.0), size);
            painter.rect_filled(pill, Rounding::same(7.0), Color32::from_black_alpha(170));
            painter.galley(pill.min + Vec2::new(7.0, 3.5), galley, theme::GOLD);
        }
    }
}

pub fn badge_pill(ui: &mut egui::Ui, pos: Pos2, text: &str) {
    let live = text.to_uppercase().contains("LIVE");
    let bg = if live { theme::ACCENT } else { Color32::from_black_alpha(170) };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(11.5), Color32::WHITE);
    let size = galley.size() + Vec2::new(14.0, 7.0);
    let rect = Rect::from_min_size(pos, size);
    ui.painter().rect_filled(rect, Rounding::same(7.0), bg);
    ui.painter().galley(rect.min + Vec2::new(7.0, 3.5), galley, Color32::WHITE);
}

/// One poster card. Returns true when clicked.
pub fn poster_card(ui: &mut egui::Ui, cache: &mut ImageCache, item: &MediaItem) -> bool {
    let size = Vec2::new(theme::CARD_WIDTH, theme::CARD_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        Rounding::same(theme::RADIUS),
        if hovered { theme::CARD_HOVER } else { theme::CARD },
    );
    if hovered {
        painter.rect_stroke(rect, Rounding::same(theme::RADIUS), Stroke::new(1.5_f32, theme::ACCENT));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    // Slight lift feel: poster inset shrinks on hover.
    let inset = if hovered { 2.0 } else { 0.0 };
    let poster_rect = Rect::from_min_size(
        rect.min + Vec2::new(inset, inset),
        Vec2::new(theme::CARD_WIDTH - inset * 2.0, theme::POSTER_HEIGHT - inset),
    );
    poster(ui, cache, item, poster_rect);

    let text_x = rect.left() + 10.0;
    let max_w = theme::CARD_WIDTH - 20.0;
    let title = truncate(&item.title, 24);
    painter.text(
        Pos2::new(text_x, rect.top() + theme::POSTER_HEIGHT + 10.0),
        egui::Align2::LEFT_TOP,
        title,
        FontId::proportional(14.5),
        theme::TEXT,
    );
    let sub = if item.subtitle.is_empty() {
        item.year.clone().unwrap_or_default()
    } else {
        item.subtitle.clone()
    };
    if !sub.is_empty() {
        painter.text(
            Pos2::new(text_x, rect.top() + theme::POSTER_HEIGHT + 32.0),
            egui::Align2::LEFT_TOP,
            truncate(&sub, (max_w / 7.0) as usize),
            FontId::proportional(12.5),
            theme::MUTED,
        );
    }
    response.clicked()
}

pub fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Sidebar navigation row. Returns true when clicked.
pub fn nav_item(ui: &mut egui::Ui, icon: &str, label: &str, selected: bool) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 42.0), Sense::click());
    let painter = ui.painter_at(rect);
    if selected {
        painter.rect_filled(rect, Rounding::same(10.0), theme::ACCENT);
    } else if response.hovered() {
        painter.rect_filled(rect, Rounding::same(10.0), theme::CARD_HOVER);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let color = if selected { Color32::WHITE } else { theme::TEXT };
    painter.text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        icon,
        FontId::proportional(16.0),
        color,
    );
    painter.text(
        Pos2::new(rect.left() + 44.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(15.0),
        color,
    );
    response.clicked()
}

/// Search field with hint; returns true when text changed.
pub fn search_bar(ui: &mut egui::Ui, text: &mut String, hint: &str) -> bool {
    let response = ui.add_sized(
        Vec2::new(340.0, 38.0),
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .font(FontId::proportional(15.0))
            .margin(Vec2::new(14.0, 9.0)),
    );
    response.changed()
}

pub fn section_header(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(28.0).strong().color(theme::TEXT));
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).size(14.0).color(theme::MUTED));
    }
}

/// Server / play button. Primary (first) server is solid red.
pub fn server_button(ui: &mut egui::Ui, server: &ServerOption, primary: bool) -> bool {
    let icon = match server.kind {
        ServerKind::Stream => "▶",
        ServerKind::Embed => "▣",
        ServerKind::Download => "⬇",
    };
    let label = match &server.quality {
        Some(q) if !server.label.contains(q.as_str()) => format!("{icon}  {} · {q}", server.label),
        _ => format!("{icon}  {}", server.label),
    };
    let button = egui::Button::new(RichText::new(label).size(15.0).color(
        if primary { Color32::WHITE } else { theme::TEXT },
    ))
    .fill(if primary { theme::ACCENT } else { theme::CARD })
    .stroke(Stroke::new(1.0_f32, if primary { theme::ACCENT } else { theme::BORDER }))
    .rounding(Rounding::same(10.0))
    .min_size(Vec2::new(168.0, 44.0));
    ui.add(button).clicked()
}

pub fn chip(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let button = egui::Button::new(RichText::new(label).size(13.5).color(
        if selected { Color32::WHITE } else { theme::MUTED },
    ))
    .fill(if selected { theme::ACCENT } else { theme::CARD })
    .stroke(Stroke::new(1.0_f32, theme::BORDER))
    .rounding(Rounding::same(16.0));
    ui.add(button).clicked()
}

pub fn empty_state(ui: &mut egui::Ui, title: &str, hint: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(90.0);
        ui.label(RichText::new("◎").size(44.0).color(theme::MUTED));
        ui.add_space(8.0);
        ui.label(RichText::new(title).size(19.0).strong().color(theme::TEXT));
        ui.label(RichText::new(hint).size(14.0).color(theme::MUTED));
    });
}

pub fn loading_state(ui: &mut egui::Ui, label: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(90.0);
        ui.add(egui::Spinner::new().size(36.0).color(theme::ACCENT_BRIGHT));
        ui.add_space(10.0);
        ui.label(RichText::new(label).size(15.0).color(theme::MUTED));
    });
    ui.ctx().request_repaint();
}
