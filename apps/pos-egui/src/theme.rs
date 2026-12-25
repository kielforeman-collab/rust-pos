//! Theme tokens + egui styling helpers. Extracted verbatim from
//! main.rs in slice 12 (modular split step 1, see
//! ../MODULAR-SPLIT.md); no behaviour change.

use eframe::egui;

use crate::config::config_path;

// ---------- theme tokens ----------
// Token-based theming from the start (Kiel, Dec 24): screens read
// Theme tokens, never hardcoded colours. This slice ships only the
// clean default theme; Expanse/Mono/Dark/LCARS/TOS variants (see
// apps/shared-themes) come later once screens settle.
#[derive(Clone, Copy)]
pub(crate) struct Theme {
    #[allow(dead_code)] // theme variants (LCARS/Expanse) later
    pub(crate) name: &'static str,
    pub(crate) nav_bg: egui::Color32,
    pub(crate) nav_bg_dark: egui::Color32,
    pub(crate) nav_muted: egui::Color32,
    pub(crate) nav_text_muted: egui::Color32,
    pub(crate) accent: egui::Color32,
    pub(crate) accent_dark: egui::Color32,
    pub(crate) success: egui::Color32,
    pub(crate) bg: egui::Color32,
    pub(crate) panel: egui::Color32,
    pub(crate) border: egui::Color32,
    pub(crate) ink: egui::Color32,
    pub(crate) muted: egui::Color32,
    pub(crate) row_alt: egui::Color32,
    pub(crate) row_selected: egui::Color32,
    pub(crate) hover_bg: egui::Color32,
    pub(crate) active_bg: egui::Color32,
    pub(crate) selection_bg: egui::Color32,
    pub(crate) amber_bg: egui::Color32,
    pub(crate) amber_text: egui::Color32,
    pub(crate) error: egui::Color32,
    pub(crate) on_accent: egui::Color32,
    pub(crate) radius: f32,
    pub(crate) card_radius: f32,
    pub(crate) spacing: f32,
    pub(crate) font_body: f32,
    pub(crate) font_small: f32,
    pub(crate) font_heading: f32,
}

pub(crate) const CLEAN_THEME: Theme = Theme {
    name: "Clean",
    nav_bg: egui::Color32::from_rgb(0x1b, 0x3a, 0x5c),
    nav_bg_dark: egui::Color32::from_rgb(0x13, 0x2c, 0x47),
    nav_muted: egui::Color32::from_rgb(0x8f, 0xa6, 0xbb),
    nav_text_muted: egui::Color32::from_rgb(0xb9, 0xcb, 0xdb),
    accent: egui::Color32::from_rgb(0x0e, 0x7c, 0x86),
    accent_dark: egui::Color32::from_rgb(0x0a, 0x63, 0x6b),
    success: egui::Color32::from_rgb(0x1e, 0x8e, 0x4f),
    bg: egui::Color32::from_rgb(0xee, 0xf1, 0xf4),
    panel: egui::Color32::WHITE,
    border: egui::Color32::from_rgb(0xd4, 0xdb, 0xe2),
    ink: egui::Color32::from_rgb(0x1c, 0x27, 0x33),
    muted: egui::Color32::from_rgb(0x5d, 0x6d, 0x7d),
    row_alt: egui::Color32::from_rgb(0xf4, 0xf7, 0xfa),
    row_selected: egui::Color32::from_rgb(0xdc, 0xe9, 0xf5),
    hover_bg: egui::Color32::from_rgb(0xe3, 0xec, 0xf5),
    active_bg: egui::Color32::from_rgb(0xd7, 0xea, 0xec),
    selection_bg: egui::Color32::from_rgb(0xc9, 0xe6, 0xe9),
    amber_bg: egui::Color32::from_rgb(0xff, 0xf4, 0xdb),
    amber_text: egui::Color32::from_rgb(0x7a, 0x5a, 0x00),
    error: egui::Color32::from_rgb(0xb0, 0x23, 0x2a),
    on_accent: egui::Color32::WHITE,
    radius: 6.0,
    card_radius: 8.0,
    spacing: 8.0,
    font_body: 16.0,
    font_small: 15.0,
    font_heading: 22.0,
};

pub(crate) const EXPANSE_THEME: Theme = Theme {
    name: "Expanse Ops",
    nav_bg: egui::Color32::from_rgb(0x0a, 0x14, 0x24),
    nav_bg_dark: egui::Color32::from_rgb(0x05, 0x0b, 0x16),
    nav_muted: egui::Color32::from_rgb(0x6f, 0x8a, 0xa3),
    nav_text_muted: egui::Color32::from_rgb(0xa9, 0xc6, 0xd8),
    accent: egui::Color32::from_rgb(0xe8, 0x6a, 0x17),
    accent_dark: egui::Color32::from_rgb(0xb8, 0x50, 0x0e),
    success: egui::Color32::from_rgb(0x2e, 0xc4, 0x8a),
    bg: egui::Color32::from_rgb(0x0d, 0x18, 0x2a),
    panel: egui::Color32::from_rgb(0x14, 0x24, 0x3c),
    border: egui::Color32::from_rgb(0x2a, 0x44, 0x63),
    ink: egui::Color32::from_rgb(0xe6, 0xf2, 0xfa),
    muted: egui::Color32::from_rgb(0x9d, 0xb8, 0xcc),
    row_alt: egui::Color32::from_rgb(0x18, 0x2c, 0x48),
    row_selected: egui::Color32::from_rgb(0x1f, 0x42, 0x66),
    hover_bg: egui::Color32::from_rgb(0x1c, 0x36, 0x56),
    active_bg: egui::Color32::from_rgb(0x24, 0x44, 0x6a),
    selection_bg: egui::Color32::from_rgb(0x27, 0x52, 0x7d),
    amber_bg: egui::Color32::from_rgb(0x3d, 0x2c, 0x10),
    amber_text: egui::Color32::from_rgb(0xff, 0xc9, 0x7a),
    error: egui::Color32::from_rgb(0xff, 0x7a, 0x7a),
    on_accent: egui::Color32::WHITE,
    radius: 4.0,
    card_radius: 6.0,
    spacing: 8.0,
    font_body: 16.0,
    font_small: 15.0,
    font_heading: 22.0,
};
pub(crate) const LCARS_THEME: Theme = Theme {
    name: "LCARS",
    nav_bg: egui::Color32::from_rgb(0x00, 0x00, 0x00),
    nav_bg_dark: egui::Color32::from_rgb(0x1a, 0x12, 0x2e),
    nav_muted: egui::Color32::from_rgb(0x99, 0x99, 0xcc),
    nav_text_muted: egui::Color32::from_rgb(0xcc, 0x99, 0xcc),
    accent: egui::Color32::from_rgb(0xff, 0x99, 0x00),
    accent_dark: egui::Color32::from_rgb(0xcc, 0x66, 0x66),
    success: egui::Color32::from_rgb(0x99, 0xcc, 0x99),
    bg: egui::Color32::BLACK,
    panel: egui::Color32::from_rgb(0x11, 0x11, 0x22),
    border: egui::Color32::from_rgb(0x66, 0x66, 0x99),
    ink: egui::Color32::from_rgb(0xff, 0xcc, 0x99),
    muted: egui::Color32::from_rgb(0x99, 0x99, 0xcc),
    row_alt: egui::Color32::from_rgb(0x18, 0x18, 0x33),
    row_selected: egui::Color32::from_rgb(0x33, 0x33, 0x66),
    hover_bg: egui::Color32::from_rgb(0x22, 0x22, 0x44),
    active_bg: egui::Color32::from_rgb(0x44, 0x33, 0x55),
    selection_bg: egui::Color32::from_rgb(0x55, 0x44, 0x66),
    amber_bg: egui::Color32::from_rgb(0x33, 0x22, 0x00),
    amber_text: egui::Color32::from_rgb(0xff, 0xcc, 0x66),
    error: egui::Color32::from_rgb(0xff, 0x66, 0x66),
    on_accent: egui::Color32::BLACK,
    radius: 14.0,
    card_radius: 18.0,
    spacing: 8.0,
    font_body: 16.0,
    font_small: 15.0,
    font_heading: 22.0,
};
pub(crate) fn theme_by_name(n: &str) -> Theme {
    match n.to_lowercase().as_str() {
        "lcars" => LCARS_THEME,
        "expanse" | "expanse ops" => EXPANSE_THEME,
        _ => CLEAN_THEME,
    }
}
pub(crate) fn load_theme() -> Theme {
    let args: Vec<String> = std::env::args().collect();
    for w in args.windows(2) {
        if w[0] == "--theme" {
            return theme_by_name(&w[1]);
        }
    }
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|t| {
            t.lines().find_map(|l| {
                l.trim()
                    .strip_prefix("theme = ")
                    .map(|v| v.trim_matches('"').to_string())
            })
        })
        .map(|n| theme_by_name(&n))
        .unwrap_or(CLEAN_THEME)
}
pub(crate) fn save_theme(name: &str) {
    // Preserve other config lines (nav etc).
    let path = config_path();
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = old
        .lines()
        .filter(|l| !l.trim_start().starts_with("theme ="))
        .map(|l| l.to_string())
        .collect();
    lines.push(format!("theme = \"{name}\""));
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&path, lines.join("\n") + "\n");
}

pub(crate) fn style(ctx: &egui::Context, theme: Theme) {
    let mut v = egui::Visuals::light();
    v.panel_fill = theme.bg;
    v.window_fill = theme.panel;
    v.extreme_bg_color = theme.panel;
    v.faint_bg_color = theme.row_alt;
    v.override_text_color = Some(theme.ink);
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, theme.border);
    v.widgets.inactive.bg_fill = theme.panel;
    v.widgets.inactive.weak_bg_fill = theme.row_alt;
    v.widgets.hovered.weak_bg_fill = theme.hover_bg;
    v.widgets.active.weak_bg_fill = theme.active_bg;
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, theme.border);
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, theme.ink);
    v.widgets.hovered.bg_fill = theme.hover_bg;
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, theme.ink);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0, theme.ink);
    v.widgets.open.bg_fill = theme.panel;
    v.widgets.open.fg_stroke = egui::Stroke::new(1.0, theme.ink);
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, theme.accent);
    v.widgets.active.bg_fill = theme.active_bg;
    // Visible keyboard focus: egui maps has_focus() to the active
    // widget visuals, so give focused widgets a clear 2px ring.
    v.widgets.active.bg_stroke = egui::Stroke::new(2.0, theme.accent_dark);
    v.selection.bg_fill = theme.selection_bg;
    v.selection.stroke = egui::Stroke::new(2.0, theme.accent);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = egui::CornerRadius::same(theme.radius as u8);
    }
    ctx.set_visuals_of(egui::Theme::Light, v.clone());
    ctx.set_visuals_of(egui::Theme::Dark, v);
    let mut s = (*ctx.style_of(egui::Theme::Light)).clone();
    s.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(theme.font_body, egui::FontFamily::Proportional),
    );
    s.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(theme.font_body, egui::FontFamily::Proportional),
    );
    s.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(theme.font_heading, egui::FontFamily::Proportional),
    );
    s.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(theme.font_small, egui::FontFamily::Proportional),
    );
    s.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(15.0, egui::FontFamily::Monospace),
    );
    s.spacing.item_spacing = egui::vec2(theme.spacing, 5.0);
    s.spacing.button_padding = egui::vec2(12.0, 7.0);
    s.spacing.interact_size.y = 34.0;
    ctx.set_style_of(egui::Theme::Light, s.clone());
    ctx.set_style_of(egui::Theme::Dark, s);
    ctx.set_theme(egui::Theme::Light);
}

pub(crate) fn card<R>(theme: Theme, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(theme.panel)
        .stroke(egui::Stroke::new(1.0, theme.border))
        .corner_radius(theme.card_radius)
        .inner_margin(egui::Margin::same(12))
        .show(ui, add)
        .inner
}

pub(crate) fn nav_item(
    theme: Theme,
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    enabled: bool,
) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 6.0, theme.accent);
    } else if enabled && resp.hovered() {
        painter.rect_filled(rect, 6.0, theme.nav_bg_dark);
    }
    if enabled && resp.has_focus() {
        painter.rect_stroke(
            rect,
            6.0,
            egui::Stroke::new(2.0, theme.on_accent),
            egui::StrokeKind::Inside,
        );
    }
    let color = if enabled || selected {
        theme.on_accent
    } else {
        theme.nav_muted
    };
    painter.text(
        rect.left_center() + egui::vec2(14.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(15.0, egui::FontFamily::Proportional),
        color,
    );
    enabled && resp.clicked()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn col_text(
    ui: &egui::Ui,
    rect: egui::Rect,
    x: f32,
    w: f32,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    right: bool,
) {
    let clip = egui::Rect::from_min_size(
        egui::pos2(rect.min.x + x, rect.min.y),
        egui::vec2(w, rect.height()),
    );
    let painter = ui.painter().with_clip_rect(clip);
    let pos = if right {
        egui::pos2(clip.max.x, clip.center().y)
    } else {
        egui::pos2(clip.min.x, clip.center().y)
    };
    painter.text(
        pos,
        if right {
            egui::Align2::RIGHT_CENTER
        } else {
            egui::Align2::LEFT_CENTER
        },
        text,
        font,
        color,
    );
}

pub(crate) fn col_text_center(
    ui: &egui::Ui,
    rect: egui::Rect,
    x: f32,
    w: f32,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
) {
    let clip = egui::Rect::from_min_size(
        egui::pos2(rect.min.x + x, rect.min.y),
        egui::vec2(w, rect.height()),
    );
    ui.painter().with_clip_rect(clip).text(
        clip.center(),
        egui::Align2::CENTER_CENTER,
        text,
        font,
        color,
    );
}
