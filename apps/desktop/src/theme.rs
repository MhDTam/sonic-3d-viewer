use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Visuals};
use sonic_core::ThemeMode;

#[derive(Copy, Clone, Debug)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub card_bg: Color32,
    pub pill_bg: Color32,
    pub status_bg: Color32,
    pub border: Color32,
    pub subtle_bg: Color32,
    pub hover_bg: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub switch_off: Color32,
    pub shadow_color: Color32,
}

impl ThemePalette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self {
                is_dark: false,
                // Comfortable Semi-Light Studio Theme (zero harsh pure-white eye glare!)
                card_bg: Color32::from_rgba_unmultiplied(226, 232, 241, 246),
                pill_bg: Color32::from_rgba_unmultiplied(229, 235, 243, 248),
                status_bg: Color32::from_rgba_unmultiplied(214, 222, 234, 244),
                border: Color32::from_rgb(176, 189, 208),
                subtle_bg: Color32::from_rgb(209, 218, 230),
                hover_bg: Color32::from_rgb(194, 206, 224),
                text_primary: Color32::from_rgb(15, 23, 42),      // Crisp high-contrast dark ink
                text_secondary: Color32::from_rgb(56, 70, 92),    // Clear readable slate
                accent: Color32::from_rgb(37, 99, 235),           // Royal Blue #2563EB
                accent_soft: Color32::from_rgba_unmultiplied(37, 99, 235, 36),
                switch_off: Color32::from_rgb(162, 176, 196),
                shadow_color: Color32::from_rgba_unmultiplied(15, 23, 42, 34),
            },
            ThemeMode::Dark => Self {
                is_dark: true,
                card_bg: Color32::from_rgba_unmultiplied(20, 25, 36, 246),
                pill_bg: Color32::from_rgba_unmultiplied(22, 28, 40, 248),
                status_bg: Color32::from_rgba_unmultiplied(14, 18, 27, 244),
                border: Color32::from_rgb(50, 62, 84),
                subtle_bg: Color32::from_rgb(32, 41, 58),
                hover_bg: Color32::from_rgb(44, 56, 78),
                text_primary: Color32::from_rgb(248, 250, 252),   // Crisp pure white
                text_secondary: Color32::from_rgb(192, 204, 220), // High-contrast light slate
                accent: Color32::from_rgb(59, 130, 246),          // Bright Cobalt #3B82F6
                accent_soft: Color32::from_rgba_unmultiplied(59, 130, 246, 52),
                switch_off: Color32::from_rgb(68, 82, 106),
                shadow_color: Color32::from_rgba_unmultiplied(0, 0, 0, 105),
            },
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) -> ThemePalette {
    let p = ThemePalette::for_mode(mode);
    let mut visuals = match mode {
        ThemeMode::Light => Visuals::light(),
        ThemeMode::Dark => Visuals::dark(),
    };

    visuals.window_fill = p.card_bg;
    visuals.panel_fill = p.card_bg;
    visuals.faint_bg_color = p.subtle_bg;
    visuals.extreme_bg_color = p.subtle_bg;
    visuals.override_text_color = Some(p.text_primary);
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);

    visuals.widgets.noninteractive.bg_fill = p.card_bg;
    visuals.widgets.noninteractive.weak_bg_fill = p.subtle_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(7);

    visuals.widgets.inactive.bg_fill = p.subtle_bg;
    visuals.widgets.inactive.weak_bg_fill = p.subtle_bg;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = p.hover_bg;
    visuals.widgets.hovered.weak_bg_fill = p.hover_bg;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

    visuals.widgets.active.bg_fill = p.accent;
    visuals.widgets.active.weak_bg_fill = p.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);

    visuals.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: p.shadow_color,
    };

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.text_styles.insert(TextStyle::Body, FontId::new(13.5, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(13.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Small, FontId::new(12.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Heading, FontId::new(16.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace));
    style.spacing.item_spacing = egui::vec2(6.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.5);
    style.spacing.slider_width = 132.0;
    ctx.set_style(style);
    p
}

pub fn card_frame(p: ThemePalette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.card_bg)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
        .shadow(Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: p.shadow_color,
        })
}

pub fn pill_frame(p: ThemePalette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.pill_bg)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(11))
        .inner_margin(Margin::symmetric(9, 6))
        .shadow(Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: p.shadow_color,
        })
}

pub fn toggle_switch(ui: &mut egui::Ui, on: &mut bool, p: ThemePalette) -> egui::Response {
    let desired_size = egui::vec2(36.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let radius = rect.height() * 0.5;
        let bg = Color32::from_rgba_unmultiplied(
            lerp_u8(p.switch_off.r(), p.accent.r(), how_on),
            lerp_u8(p.switch_off.g(), p.accent.g(), how_on),
            lerp_u8(p.switch_off.b(), p.accent.b(), how_on),
            255,
        );
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius as u8), bg);
        let knob_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        let center = egui::pos2(knob_x, rect.center().y);
        ui.painter()
            .circle_filled(center, radius - 2.4, Color32::WHITE);
    }
    response
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
}
