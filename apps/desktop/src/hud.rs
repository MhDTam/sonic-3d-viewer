use crate::gizmo::draw_orientation_gizmo;
use crate::i18n::Language;
use crate::recent::AppPrefs;
use crate::theme::{apply_theme, card_frame, pill_frame, toggle_switch, ThemePalette};
use crate::win_integration::is_open_with_registered;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, RichText, Stroke, TextureHandle,
    Vec2,
};
use sonic_core::{
    CameraPreset, FrameRateLimit, ProjectionMode, RenderMode, SonicEngine, StudioPreset, ThemeMode,
    ToneMapping,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub enum UiAction {
    OpenModelDialog,
    OpenHdrDialog,
    LoadModelPath(PathBuf),
    RemoveRecent(PathBuf),
    ClearAllRecents,
    ClearScene,
    CaptureScreenshot { scale: u32, transparent: bool },
    ToggleLanguage,
    ThemeChanged(ThemeMode),
    FpsLimitChanged(FrameRateLimit),
    RegisterOpenWith,
    UnregisterOpenWith,
    CopyMcpConfig,
    CheckForUpdates,
    InstallUpdate(crate::updater::UpdateInfo),
    DismissUpdate,
    WindowDrag,
    WindowMinimize,
    WindowToggleMaximize,
    WindowClose,
}

pub struct HudState {
    pub show_left_panel: bool,
    pub show_right_panel: bool,
    pub hide_all: bool,
    pub is_maximized: bool,
    pub language: Language,
    pub open_with_registered: bool,
    pub search_query: String,
    pub filter_meshes_only: bool,
    pub expanded_nodes: HashSet<usize>,
    pub show_lighting_section: bool,
    pub loading_label: Option<String>,
    pub toast_message: Option<(String, bool, std::time::Instant)>,
    pub recent_thumbs: HashMap<PathBuf, TextureHandle>,
    pub update_available: Option<crate::updater::UpdateInfo>,
    pub update_dismissed: bool,
    pub update_progress: Option<f32>,
    pub update_installing: bool,
}

impl Default for HudState {
    fn default() -> Self {
        Self {
            // Start cleanly uncluttered on the Welcome screen; panels auto-open when a model loads
            show_left_panel: false,
            show_right_panel: false,
            hide_all: false,
            is_maximized: false,
            language: Language::English,
            open_with_registered: is_open_with_registered(),
            search_query: String::new(),
            filter_meshes_only: false,
            expanded_nodes: HashSet::new(),
            show_lighting_section: false,
            loading_label: None,
            toast_message: None,
            recent_thumbs: HashMap::new(),
            update_available: None,
            update_dismissed: false,
            update_progress: None,
            update_installing: false,
        }
    }
}

impl HudState {
    pub fn expand_all_nodes(&mut self, count: usize) {
        self.expanded_nodes = (0..count).collect();
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast_message = Some((msg.into(), is_error, std::time::Instant::now()));
    }
}

pub fn draw_hud(
    ctx: &egui::Context,
    engine: &mut SonicEngine,
    hud: &mut HudState,
    prefs: &AppPrefs,
    logo_tex: Option<&TextureHandle>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let palette = apply_theme(ctx, engine.settings.theme);
    let screen = ctx.screen_rect();
    let scale_px = ctx.pixels_per_point();
    let lang = hud.language;

    // Keep engine overlay visibility strictly synced with "Hide All" mode
    if engine.settings.hide_all_overlays != hud.hide_all {
        engine.settings.hide_all_overlays = hud.hide_all;
        engine.mark_dirty();
    }

    // PURE PRESENTATION MODE ("Hide All" / "إخفاء الكل"): hides EVERY bar, panel, gizmo, grid, bbox & number!
    if hud.hide_all {
        egui::Area::new(egui::Id::new("restore_ui_pill"))
            .fixed_pos(Pos2::new(14.0, 14.0))
            .fade_in(false)
            .show(ctx, |ui| {
                let bg = match engine.settings.theme {
                    ThemeMode::Light => Color32::from_rgba_unmultiplied(255, 255, 255, 165),
                    ThemeMode::Dark => Color32::from_rgba_unmultiplied(20, 25, 36, 165),
                };
                egui::Frame::new()
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(lang.txt("Show UI (Tab)", "إظهار الواجهة (Tab)"))
                                        .size(12.5)
                                        .color(palette.text_primary),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
                            hud.hide_all = false;
                            engine.settings.hide_all_overlays = false;
                            engine.mark_dirty();
                        }
                    });
            });
        return actions;
    }

    // 0. Dedicated Sleek Top Window Title Bar matching the exact Dark / Semi-Light studio theme!
    draw_custom_titlebar(ctx, engine, hud, logo_tex, palette, screen, &mut actions);

    // 1. 3D Projected Bounding Box Dimension Labels (hidden automatically in Hide All or Empty Scene)
    if engine.settings.show_bounding_box && !engine.is_empty() {
        draw_dimension_labels(ctx, engine, palette, scale_px);
    }

    // 2. Top Floating Pill Bars (3 crisp floating cards cleanly below the 34px titlebar)
    draw_top_pills(ctx, engine, hud, prefs, logo_tex, palette, &mut actions);

    // 3. Interactive 3D Orientation Compass (click to snap/flip, drag to orbit!)
    if !engine.is_empty() {
        let gizmo_anchor = Pos2::new(screen.right() - 16.0, 98.0);
        let gz = draw_orientation_gizmo(ctx, &engine.camera, engine.settings.theme, gizmo_anchor);
        if let Some(preset) = gz.clicked_preset {
            engine.apply_camera_preset(preset);
        }
        if let Some((dx, dy)) = gz.drag_orbit {
            engine.camera.orbit(dx, dy);
            engine.mark_dirty();
        }
    }

    // 4. Left Floating Card: Scene Inspector
    if hud.show_left_panel {
        draw_scene_inspector(ctx, engine, hud, palette, screen, &mut actions);
    }

    // 5. Right Floating Card: Studio & Properties
    if hud.show_right_panel {
        draw_studio_properties(ctx, engine, hud, palette, screen, &mut actions);
    }

    // 6. Professional General-Purpose Welcome Interface with Visual Recent Models Gallery
    if engine.is_empty() && hud.loading_label.is_none() {
        draw_welcome_screen(ctx, lang, prefs, hud, logo_tex, palette, &mut actions);
    }

    // 7. Floating Animation Bar (when the scene has animations)
    if !engine.scene.animations.is_empty() {
        draw_animation_bar(ctx, engine, lang, palette);
    }

    // 8. Bottom Telemetry Status Bar
    draw_status_bar(ctx, engine, lang, palette, screen);

    // 9. Async Loading Spinner Pill
    if let Some(label) = &hud.loading_label {
        egui::Area::new(egui::Id::new("loading_overlay"))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .order(egui::Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                card_frame(palette).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(lang.format_rtl(label))
                                .strong()
                                .size(14.0)
                                .color(palette.text_primary),
                        );
                    });
                });
            });
    }

    // 10. Toast Notification (auto-dismiss after 4 seconds)
    let mut clear_toast = false;
    if let Some((msg, is_err, created)) = &hud.toast_message {
        if created.elapsed().as_secs_f32() > 4.2 {
            clear_toast = true;
        } else {
            let accent = if *is_err {
                Color32::from_rgb(220, 38, 38)
            } else {
                palette.accent
            };
            egui::Area::new(egui::Id::new("toast_pill"))
                .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 96.0))
                .order(egui::Order::Foreground)
                .fade_in(false)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(palette.pill_bg)
                        .stroke(Stroke::new(1.3_f32, accent))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(16, 9))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(lang.format_rtl(msg))
                                    .size(13.0)
                                    .color(palette.text_primary),
                            );
                        });
                });
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }
    if clear_toast {
        hud.toast_message = None;
    }

    // Subtle non-intrusive GitHub update notification pill (disabled on Microsoft Store builds)
    if !crate::updater::is_msix_packaged() && !hud.update_dismissed {
        if let Some(info) = hud.update_available.clone() {
            egui::Area::new(egui::Id::new("update_pill"))
                .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 96.0))
                .order(egui::Order::Foreground)
                .fade_in(false)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(palette.pill_bg)
                        .stroke(Stroke::new(1.2_f32, palette.accent))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let label = if hud.update_installing {
                                    lang.txt(
                                        "Installing update & restarting...",
                                        "جاري التثبيت وإعادة التشغيل...",
                                    )
                                } else if let Some(p) = hud.update_progress {
                                    if lang == Language::Arabic {
                                        format!("جاري تحميل التحديث v{}... {:.0}%", info.version, p * 100.0)
                                    } else {
                                        format!("Downloading v{}... {:.0}%", info.version, p * 100.0)
                                    }
                                } else if lang == Language::Arabic {
                                    format!("تحديث جديد متوفر: v{}", info.version)
                                } else {
                                    format!("Update v{} available", info.version)
                                };
                                ui.label(
                                    RichText::new(lang.format_rtl(&label))
                                        .size(12.5)
                                        .color(palette.text_primary),
                                );
                                if hud.update_progress.is_none() && !hud.update_installing {
                                    if pill_button(
                                        ui,
                                        &lang.txt("Update Now", "تحديث الآن"),
                                        true,
                                        palette,
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::InstallUpdate(info));
                                    }
                                    if ui
                                        .button(
                                            RichText::new(lang.txt("Later", "لاحقاً"))
                                                .size(11.5)
                                                .color(palette.text_secondary),
                                        )
                                        .clicked()
                                    {
                                        actions.push(UiAction::DismissUpdate);
                                    }
                                }
                            });
                        });
                });
        }
    }

    actions
}

/// Dedicated full-width 34px Windows title bar designed in our exact studio palette (Dark & Semi-Light).
fn draw_custom_titlebar(
    ctx: &egui::Context,
    engine: &SonicEngine,
    hud: &HudState,
    logo_tex: Option<&TextureHandle>,
    p: ThemePalette,
    screen: egui::Rect,
    actions: &mut Vec<UiAction>,
) {
    let lang = hud.language;
    let bar_h = 34.0;
    let bg = match engine.settings.theme {
        ThemeMode::Dark => Color32::from_rgb(13, 17, 26),
        ThemeMode::Light => Color32::from_rgb(203, 212, 226),
    };
    let rect = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(screen.width(), bar_h));

    egui::Area::new(egui::Id::new("custom_studio_titlebar"))
        .fixed_pos(Pos2::ZERO)
        .order(egui::Order::Foreground)
        .fade_in(false)
        .show(ctx, |ui| {
            let painter = ui.painter().clone();
            painter.rect_filled(rect, CornerRadius::ZERO, bg);
            painter.line_segment(
                [Pos2::new(0.0, bar_h - 0.5), Pos2::new(screen.width(), bar_h - 0.5)],
                Stroke::new(1.0_f32, p.border),
            );

            // Drag zone covers everything left of the 3 window control buttons (132px wide)
            let controls_w = 132.0;
            let drag_rect = egui::Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new((screen.width() - controls_w).max(80.0), bar_h),
            );
            let drag_resp = ui.allocate_rect(drag_rect, egui::Sense::click_and_drag());
            if drag_resp.double_clicked() {
                actions.push(UiAction::WindowToggleMaximize);
            } else if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                actions.push(UiAction::WindowDrag);
            }

            // Left: App Logo + Title + Active Model Name
            let mut cursor_x = 12.0;
            if let Some(tex) = logo_tex {
                let icon_rect = egui::Rect::from_center_size(
                    Pos2::new(cursor_x + 9.0, bar_h * 0.5),
                    Vec2::splat(18.0),
                );
                painter.image(
                    tex.id(),
                    icon_rect,
                    egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                cursor_x += 25.0;
            }
            let title_text = if engine.is_empty() {
                "3D Sonic Viewer".to_string()
            } else {
                format!("3D Sonic Viewer  —  {}", truncate_str(&engine.scene.name, 48))
            };
            painter.text(
                Pos2::new(cursor_x, bar_h * 0.5),
                Align2::LEFT_CENTER,
                title_text,
                FontId::proportional(12.5),
                p.text_primary,
            );

            // Right: Sleek Native-Style Minimize / Maximize / Close buttons (44x34 each)
            let btn_w = 44.0;
            let right = screen.width();
            let min_rect = egui::Rect::from_min_size(Pos2::new(right - btn_w * 3.0, 0.0), Vec2::new(btn_w, bar_h));
            let max_rect = egui::Rect::from_min_size(Pos2::new(right - btn_w * 2.0, 0.0), Vec2::new(btn_w, bar_h));
            let cls_rect = egui::Rect::from_min_size(Pos2::new(right - btn_w, 0.0), Vec2::new(btn_w, bar_h));

            if titlebar_ctrl_btn(ui, min_rect, 0, false, p)
                .on_hover_text(lang.txt("Minimize", "تصغير"))
                .clicked()
            {
                actions.push(UiAction::WindowMinimize);
            }
            if titlebar_ctrl_btn(ui, max_rect, if hud.is_maximized { 2 } else { 1 }, false, p)
                .on_hover_text(lang.txt("Maximize / Restore", "تكبير / استعادة"))
                .clicked()
            {
                actions.push(UiAction::WindowToggleMaximize);
            }
            if titlebar_ctrl_btn(ui, cls_rect, 3, true, p)
                .on_hover_text(lang.txt("Close", "إغلاق"))
                .clicked()
            {
                actions.push(UiAction::WindowClose);
            }
        });
}

/// Draws crisp vector Windows 11-style Minimize (0), Maximize (1), Restore (2), Close (3) titlebar buttons.
fn titlebar_ctrl_btn(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    kind: u8,
    is_close: bool,
    p: ThemePalette,
) -> egui::Response {
    let resp = ui.allocate_rect(rect, egui::Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter();
    if hovered {
        let bg = if is_close {
            Color32::from_rgb(220, 48, 52)
        } else {
            p.hover_bg
        };
        painter.rect_filled(rect, CornerRadius::ZERO, bg);
    }
    let fg = if hovered && is_close {
        Color32::WHITE
    } else {
        p.text_primary
    };
    let s = Stroke::new(1.3_f32, fg);
    let c = rect.center();
    match kind {
        0 => {
            // Minimize line
            painter.line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)], s);
        }
        1 => {
            // Maximize crisp square
            let sq = egui::Rect::from_center_size(c, Vec2::splat(9.5));
            painter.rect_stroke(sq, CornerRadius::same(1), s, egui::StrokeKind::Inside);
        }
        2 => {
            // Restore overlapping squares
            let front = egui::Rect::from_center_size(c + Vec2::new(-1.2, 1.2), Vec2::splat(8.0));
            painter.rect_stroke(front, CornerRadius::same(1), s, egui::StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(front.left() + 2.5, front.top() - 2.2), Pos2::new(front.right() + 2.2, front.top() - 2.2)],
                s,
            );
            painter.line_segment(
                [Pos2::new(front.right() + 2.2, front.top() - 2.2), Pos2::new(front.right() + 2.2, front.bottom() - 2.5)],
                s,
            );
        }
        _ => {
            // Close crisp X
            painter.line_segment([Pos2::new(c.x - 4.8, c.y - 4.8), Pos2::new(c.x + 4.8, c.y + 4.8)], s);
            painter.line_segment([Pos2::new(c.x + 4.8, c.y - 4.8), Pos2::new(c.x - 4.8, c.y + 4.8)], s);
        }
    }
    resp
}

/// Sleek, general-purpose studio Welcome Screen with visual 3D preview cards for Recent Files.
fn draw_welcome_screen(
    ctx: &egui::Context,
    lang: Language,
    prefs: &AppPrefs,
    hud: &HudState,
    logo_tex: Option<&TextureHandle>,
    p: ThemePalette,
    actions: &mut Vec<UiAction>,
) {
    let has_recents = !prefs.paths.is_empty();
    let card_width = if has_recents { 668.0 } else { 460.0 };

    egui::Area::new(egui::Id::new("welcome_hero_card"))
        .anchor(Align2::CENTER_CENTER, Vec2::new(0.0, 6.0))
        .order(egui::Order::Middle)
        .fade_in(false)
        .show(ctx, |ui| {
            card_frame(p).show(ui, |ui| {
                ui.set_width(card_width);
                ui.add_space(4.0);

                if has_recents {
                    // Compact Studio Header Row + Open CTA so the visual Recent Models gallery takes center stage
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if let Some(tex) = logo_tex {
                            ui.add(egui::Image::new((tex.id(), Vec2::splat(48.0))));
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(
                                RichText::new("3D Sonic Viewer")
                                    .strong()
                                    .size(20.0)
                                    .color(p.text_primary),
                            );
                            ui.label(
                                RichText::new(lang.txt(
                                    "Drag & drop any 3D file (GLB, glTF, OBJ, STL, PLY, HDR)",
                                    "اسحب وأفلت أي ملف ثلاثي الأبعاد (GLB, glTF, OBJ, STL, PLY, HDR)",
                                ))
                                .size(12.5)
                                .color(p.text_secondary),
                            );
                        });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let open_btn = egui::Button::new(
                                RichText::new(lang.txt("Open 3D File...", "فتح ملف ثلاثي الأبعاد..."))
                                    .size(13.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(p.accent)
                            .stroke(Stroke::new(1.0_f32, p.accent))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(160.0, 36.0));
                            if ui.add(open_btn).clicked() {
                                actions.push(UiAction::OpenModelDialog);
                            }
                        });
                    });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(10.0);

                    // Recent Models Gallery Header with Clear All button
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(lang.txt("Recent Files", "الملفات الأخيرة"))
                                .strong()
                                .size(14.0)
                                .color(p.text_primary),
                        );
                        egui::Frame::new()
                            .fill(p.subtle_bg)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(7, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("{}", prefs.paths.len()))
                                        .size(11.5)
                                        .color(p.text_secondary),
                                );
                            });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let clear_btn = egui::Button::new(
                                RichText::new(lang.txt("Clear All", "حذف الكل"))
                                    .size(12.0)
                                    .color(Color32::from_rgb(239, 68, 68)),
                            )
                            .fill(Color32::from_rgba_unmultiplied(239, 68, 68, 18))
                            .stroke(Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(239, 68, 68, 85),
                            ))
                            .corner_radius(CornerRadius::same(7))
                            .min_size(Vec2::new(76.0, 24.0));
                            if ui
                                .add(clear_btn)
                                .on_hover_text(lang.txt(
                                    "Remove all recent files and cached previews",
                                    "حذف جميع الملفات الأخيرة والصور المصغرة المحفوظة",
                                ))
                                .clicked()
                            {
                                actions.push(UiAction::ClearAllRecents);
                            }
                        });
                    });

                    ui.add_space(10.0);

                    // 3-Column Visual Thumbnail Gallery (no scroll jump for <= 6 files; scrollable up to 12)
                    let cols = 3usize;
                    let gap = 12.0_f32;
                    let tile_w = ((card_width - gap * (cols as f32 - 1.0) - 4.0) / cols as f32).floor();
                    let thumb_h = 114.0_f32;
                    let tile_h = thumb_h + 44.0;
                    let mut draw_grid = |ui: &mut egui::Ui| {
                        for (row_idx, row) in prefs.paths.chunks(cols).enumerate() {
                            if row_idx > 0 {
                                ui.add_space(gap);
                            }
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for path in row {
                                    draw_recent_thumb_card(
                                        ui,
                                        path,
                                        hud.recent_thumbs.get(path),
                                        Vec2::new(tile_w, tile_h),
                                        thumb_h,
                                        lang,
                                        p,
                                        actions,
                                    );
                                }
                            });
                        }
                    };
                    if prefs.paths.len() > 6 {
                        egui::ScrollArea::vertical()
                            .id_salt("welcome_recent_grid")
                            .max_height(352.0)
                            .auto_shrink([false, true])
                            .show(ui, draw_grid);
                    } else {
                        draw_grid(ui);
                    }
                } else {
                    // Clean Empty-State Welcome Hero (when no recent files exist)
                    ui.vertical_centered(|ui| {
                        ui.add_space(6.0);
                        if let Some(tex) = logo_tex {
                            ui.add(egui::Image::new((tex.id(), Vec2::splat(68.0))));
                        }
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("3D Sonic Viewer")
                                .strong()
                                .size(22.0)
                                .color(p.text_primary),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(lang.txt(
                                "Ultra-Lightweight, Native PBR 3D Model Viewer",
                                "عارض نماذج ثلاثية الأبعاد فائق الخفة والسرعة والدقة",
                            ))
                            .size(13.5)
                            .color(p.text_secondary),
                        );

                        ui.add_space(14.0);

                        ui.horizontal(|ui| {
                            ui.add_space(70.0);
                            for fmt in ["GLB", "glTF", "OBJ", "STL", "PLY", "HDR"] {
                                egui::Frame::new()
                                    .fill(p.subtle_bg)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(egui::Margin::symmetric(8, 3))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(fmt)
                                                .size(11.5)
                                                .strong()
                                                .color(p.text_secondary),
                                        );
                                    });
                            }
                        });

                        ui.add_space(18.0);

                        egui::Frame::new()
                            .fill(p.subtle_bg)
                            .stroke(Stroke::new(1.2_f32, p.border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(20, 18))
                            .show(ui, |ui| {
                                ui.set_width(396.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new(lang.txt(
                                            "Drag & drop any 3D file directly onto this window",
                                            "اسحب وأفلت أي ملف ثلاثي الأبعاد مباشرة داخل النافذة",
                                        ))
                                        .size(13.0)
                                        .color(p.text_secondary),
                                    );
                                    ui.add_space(12.0);
                                    let open_btn = egui::Button::new(
                                        RichText::new(lang.txt(
                                            "Open 3D File...",
                                            "فتح ملف ثلاثي الأبعاد...",
                                        ))
                                        .size(14.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                    )
                                    .fill(p.accent)
                                    .stroke(Stroke::new(1.0_f32, p.accent))
                                    .corner_radius(CornerRadius::same(8))
                                    .min_size(Vec2::new(210.0, 36.0));
                                    if ui.add(open_btn).clicked() {
                                        actions.push(UiAction::OpenModelDialog);
                                    }
                                });
                            });
                    });
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);

                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(lang.txt(
                            "Mouse: Orbit / Pan / Zoom   •   WASD + Q/E: Move   •   R: Reset   •   Tab: Hide All",
                            "الفأرة: تدوير وتحريك وتقريب   •   WASD + Q/E: تحرك أفقي   •   R: إعادة   •   Tab: إخفاء الكل",
                        ))
                        .size(12.0)
                        .color(p.text_secondary),
                    );
                });
                ui.add_space(2.0);
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_recent_thumb_card(
    ui: &mut egui::Ui,
    path: &std::path::Path,
    thumb_tex: Option<&TextureHandle>,
    size: Vec2,
    thumb_h: f32,
    lang: Language,
    p: ThemePalette,
    actions: &mut Vec<UiAction>,
) {
    let (card_rect, card_resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let del_rect = egui::Rect::from_min_size(
        Pos2::new(card_rect.right() - 28.0, card_rect.top() + 6.0),
        Vec2::splat(22.0),
    );
    let del_id = ui.id().with(("del_recent", path));
    let del_resp = ui.interact(del_rect, del_id, egui::Sense::click());

    let painter = ui.painter().clone();
    let card_hovered = card_resp.hovered() && !del_resp.hovered();
    let border_col = if card_hovered { p.accent } else { p.border };
    let border_w = if card_hovered { 1.4_f32 } else { 1.0_f32 };

    // Outer card shell
    painter.rect_filled(card_rect, CornerRadius::same(10), p.subtle_bg);

    // Top 3D Preview area
    let img_rect = egui::Rect::from_min_size(card_rect.min, Vec2::new(size.x, thumb_h));
    let top_corners = CornerRadius {
        nw: 9,
        ne: 9,
        sw: 0,
        se: 0,
    };
    if let Some(tex) = thumb_tex {
        egui::Image::new((tex.id(), img_rect.size()))
            .corner_radius(top_corners)
            .paint_at(ui, img_rect);
    } else {
        // Sleek studio placeholder with subtle 3D isometric wireframe cube
        let placeholder_bg = if p.is_dark {
            Color32::from_rgb(16, 21, 32)
        } else {
            Color32::from_rgb(206, 215, 228)
        };
        painter.rect_filled(img_rect, top_corners, placeholder_bg);
        draw_isometric_cube_icon(&painter, img_rect.center(), 20.0, p.text_secondary);
    }

    // Subtle divider between thumbnail and caption footer
    painter.line_segment(
        [
            Pos2::new(card_rect.left(), img_rect.bottom()),
            Pos2::new(card_rect.right(), img_rect.bottom()),
        ],
        Stroke::new(1.0_f32, p.border),
    );

    // Top-left Format Pill (GLB / STL / OBJ / PLY / GLTF)
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("3D")
        .to_uppercase();
    let badge_rect = egui::Rect::from_min_size(
        Pos2::new(card_rect.left() + 7.0, card_rect.top() + 7.0),
        Vec2::new((ext.len() as f32 * 7.2 + 12.0).max(32.0), 18.0),
    );
    painter.rect_filled(
        badge_rect,
        CornerRadius::same(5),
        Color32::from_rgba_unmultiplied(15, 23, 42, 195),
    );
    painter.text(
        badge_rect.center(),
        Align2::CENTER_CENTER,
        ext,
        FontId::proportional(10.0),
        Color32::from_rgb(226, 232, 240),
    );

    // Top-right individual Delete (×) pill button
    let del_bg = if del_resp.hovered() {
        Color32::from_rgb(220, 38, 38)
    } else {
        Color32::from_rgba_unmultiplied(15, 23, 42, 175)
    };
    painter.rect_filled(del_rect, CornerRadius::same(6), del_bg);
    let dc = del_rect.center();
    let xs = Stroke::new(1.5_f32, Color32::WHITE);
    painter.line_segment([Pos2::new(dc.x - 4.0, dc.y - 4.0), Pos2::new(dc.x + 4.0, dc.y + 4.0)], xs);
    painter.line_segment([Pos2::new(dc.x + 4.0, dc.y - 4.0), Pos2::new(dc.x - 4.0, dc.y + 4.0)], xs);

    // Bottom caption: Filename + compact parent folder name
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Model");
    let folder_name = path
        .parent()
        .and_then(|par| par.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("");
    painter.text(
        Pos2::new(card_rect.left() + 10.0, img_rect.bottom() + 14.0),
        Align2::LEFT_CENTER,
        truncate_str(file_name, 23),
        FontId::proportional(12.2),
        p.text_primary,
    );
    if !folder_name.is_empty() {
        painter.text(
            Pos2::new(card_rect.left() + 10.0, img_rect.bottom() + 31.0),
            Align2::LEFT_CENTER,
            truncate_str(folder_name, 26),
            FontId::proportional(10.5),
            p.text_secondary,
        );
    }

    // Crisp outer border stroke drawn last
    painter.rect_stroke(
        card_rect,
        CornerRadius::same(10),
        Stroke::new(border_w, border_col),
        egui::StrokeKind::Inside,
    );

    let del_clicked = del_resp
        .on_hover_text(lang.txt("Remove from recents", "حذف هذا الملف من القائمة"))
        .clicked();
    if del_clicked {
        actions.push(UiAction::RemoveRecent(path.to_path_buf()));
    } else if card_resp
        .on_hover_text(path.display().to_string())
        .clicked()
    {
        actions.push(UiAction::LoadModelPath(path.to_path_buf()));
    }
}

fn draw_isometric_cube_icon(painter: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    let dx = r * 0.866;
    let dy = r * 0.5;
    let top = Pos2::new(c.x, c.y - r);
    let tr = Pos2::new(c.x + dx, c.y - dy);
    let br = Pos2::new(c.x + dx, c.y + dy);
    let bot = Pos2::new(c.x, c.y + r);
    let bl = Pos2::new(c.x - dx, c.y + dy);
    let tl = Pos2::new(c.x - dx, c.y - dy);
    let stroke = Stroke::new(1.5_f32, col);
    for [a, b] in [
        [top, tr],
        [tr, br],
        [br, bot],
        [bot, bl],
        [bl, tl],
        [tl, top],
        [c, top],
        [c, br],
        [c, bl],
    ] {
        painter.line_segment([a, b], stroke);
    }
}

fn draw_dimension_labels(
    ctx: &egui::Context,
    engine: &SonicEngine,
    palette: ThemePalette,
    scale_px: f32,
) {
    let (w, h) = engine.viewport_size();
    let painter = ctx.layer_painter(egui::LayerId::background());
    let bg = match engine.settings.theme {
        ThemeMode::Light => Color32::from_rgba_unmultiplied(255, 255, 255, 232),
        ThemeMode::Dark => Color32::from_rgba_unmultiplied(18, 24, 34, 232),
    };

    for anchor in engine.bounding_box_dimension_anchors() {
        if let Some(p_px) = engine.camera.project_to_screen(anchor.world_pos, w as f32, h as f32) {
            let pos = Pos2::new(p_px.x / scale_px, p_px.y / scale_px);
            let galley = painter.layout_no_wrap(
                anchor.label,
                FontId::proportional(12.5),
                palette.text_primary,
            );
            let rect = egui::Rect::from_center_size(pos, galley.size() + Vec2::new(14.0, 6.0));
            painter.rect_filled(rect, CornerRadius::same(6), bg);
            painter.rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.0_f32, palette.border),
                egui::StrokeKind::Inside,
            );
            painter.galley(rect.center() - galley.size() * 0.5, galley, palette.text_primary);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_top_pills(
    ctx: &egui::Context,
    engine: &mut SonicEngine,
    hud: &mut HudState,
    prefs: &AppPrefs,
    logo_tex: Option<&TextureHandle>,
    p: ThemePalette,
    actions: &mut Vec<UiAction>,
) {
    let lang = hud.language;

    // TOP-LEFT PILL: Open + Clear + Files (cleanly positioned below the 34px studio titlebar)
    egui::Area::new(egui::Id::new("top_left_pill"))
        .fixed_pos(Pos2::new(14.0, 46.0))
        .fade_in(false)
        .show(ctx, |ui| {
            pill_frame(p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if let Some(tex) = logo_tex {
                        ui.add(egui::Image::new((tex.id(), Vec2::splat(20.0))));
                    }

                    if pill_button(ui, &lang.txt("Open", "فتح"), false, p)
                        .on_hover_text(lang.txt("Open 3D File (Ctrl+O)", "فتح ملف ثلاثي الأبعاد (Ctrl+O)"))
                        .clicked()
                    {
                        actions.push(UiAction::OpenModelDialog);
                    }

                    if !engine.is_empty()
                        && pill_button(ui, &lang.txt("Clear", "مسح الكل"), false, p)
                            .on_hover_text(lang.txt(
                                "Remove all models (Ctrl+Delete)",
                                "إزالة كل شيء وتفريغ مساحة العرض",
                            ))
                            .clicked()
                    {
                        actions.push(UiAction::ClearScene);
                    }

                    ui.menu_button(
                        RichText::new(lang.txt("Files", "ملفات"))
                            .size(13.0)
                            .color(p.text_primary),
                        |ui| {
                            ui.set_min_width(265.0);
                            if prefs.paths.is_empty() {
                                ui.label(
                                    RichText::new(lang.txt("No recent files yet", "لا توجد ملفات سابقة"))
                                        .size(12.5)
                                        .color(p.text_secondary),
                                );
                            } else {
                                for path in &prefs.paths {
                                    let name = path
                                        .file_name()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("Model");
                                    ui.horizontal(|ui| {
                                        if ui
                                            .button(RichText::new(truncate_str(name, 26)).size(13.0))
                                            .on_hover_text(path.display().to_string())
                                            .clicked()
                                        {
                                            actions.push(UiAction::LoadModelPath(path.clone()));
                                            ui.close_menu();
                                        }
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("×")
                                                                .size(13.5)
                                                                .color(Color32::from_rgb(239, 68, 68)),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .on_hover_text(lang.txt(
                                                        "Remove from recents",
                                                        "حذف من القائمة",
                                                    ))
                                                    .clicked()
                                                {
                                                    actions.push(UiAction::RemoveRecent(
                                                        path.clone(),
                                                    ));
                                                }
                                            },
                                        );
                                    });
                                }
                                ui.add_space(2.0);
                                if ui
                                    .button(
                                        RichText::new(lang.txt(
                                            "Clear All Recents",
                                            "حذف جميع الملفات الأخيرة",
                                        ))
                                        .size(12.5)
                                        .color(Color32::from_rgb(239, 68, 68)),
                                    )
                                    .clicked()
                                {
                                    actions.push(UiAction::ClearAllRecents);
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui
                                .button(
                                    RichText::new(lang.txt(
                                        "Load Custom .HDR Studio...",
                                        "تحميل بيئة إضاءة HDR...",
                                    ))
                                    .size(13.0),
                                )
                                .clicked()
                            {
                                actions.push(UiAction::OpenHdrDialog);
                                ui.close_menu();
                            }
                            if ui
                                .button(
                                    RichText::new(lang.txt("Clear Everything", "إزالة كل شيء"))
                                        .size(13.0),
                                )
                                .clicked()
                            {
                                actions.push(UiAction::ClearScene);
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui
                                .button(
                                    RichText::new(lang.txt(
                                        "Copy AI MCP Config (JSON)",
                                        "نسخ إعداد MCP للذكاء الاصطناعي",
                                    ))
                                    .size(12.5)
                                    .color(p.accent),
                                )
                                .on_hover_text(lang.txt(
                                    "Copy ready-to-paste MCP server config for Antigravity, Claude Desktop, Cursor, etc.",
                                    "نسخ إعداد الربط الجاهز لبرامج الذكاء الاصطناعي لعرض النماذج والتقاط الصور",
                                ))
                                .clicked()
                            {
                                actions.push(UiAction::CopyMcpConfig);
                                ui.close_menu();
                            }
                            ui.separator();
                            if !crate::updater::is_msix_packaged() {
                                if ui
                                    .button(
                                        RichText::new(lang.txt(
                                            "Check for Updates (GitHub)...",
                                            "فحص التحديثات المباشرة...",
                                        ))
                                        .size(12.5),
                                    )
                                    .clicked()
                                {
                                    actions.push(UiAction::CheckForUpdates);
                                    ui.close_menu();
                                }
                                ui.separator();
                            }
                            if hud.open_with_registered {
                                ui.label(
                                    RichText::new(lang.txt(
                                        "✓ Registered in Windows 'Open With'",
                                        "✓ مفعّل في قائمة فتح باستخدام",
                                    ))
                                    .size(12.0)
                                    .color(p.accent),
                                );
                                if ui
                                    .button(
                                        RichText::new(lang.txt(
                                            "Remove 'Open With' Integration",
                                            "إلغاء تسجيل فتح باستخدام",
                                        ))
                                        .size(12.5),
                                    )
                                    .clicked()
                                {
                                    actions.push(UiAction::UnregisterOpenWith);
                                    ui.close_menu();
                                }
                            } else if ui
                                .button(
                                    RichText::new(lang.txt(
                                        "Register Windows 'Open With'",
                                        "تفعيل فتح باستخدام في ويندوز",
                                    ))
                                    .size(12.5),
                                )
                                .clicked()
                            {
                                actions.push(UiAction::RegisterOpenWith);
                                ui.close_menu();
                            }
                        },
                    );
                });
            });
        });

    // TOP-CENTER PILL: Quick Render Modes + Ortho / Persp (visible when a model is loaded)
    if !engine.is_empty() {
        egui::Area::new(egui::Id::new("top_center_pill"))
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 46.0))
            .fade_in(false)
            .show(ctx, |ui| {
                pill_frame(p).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for mode in [RenderMode::LitPbr, RenderMode::ClayMatcap, RenderMode::Wireframe]
                        {
                            let active = engine.settings.render_mode == mode;
                            if pill_button(ui, &lang.render_mode_short(mode), active, p).clicked() {
                                engine.settings.render_mode = mode;
                                engine.mark_dirty();
                            }
                        }

                        ui.separator();

                        let is_ortho = engine.settings.projection == ProjectionMode::Orthographic;
                        if pill_button(ui, &lang.txt("Ortho", "متعامد"), is_ortho, p).clicked() {
                            engine.settings.projection = ProjectionMode::Orthographic;
                            engine.mark_dirty();
                        }
                        if pill_button(ui, &lang.txt("Persp", "منظوري"), !is_ortho, p).clicked() {
                            engine.settings.projection = ProjectionMode::Perspective;
                            engine.mark_dirty();
                        }

                        ui.separator();

                        // One-click Reset View button right in the center toolbar (R)
                        if pill_button(ui, &lang.txt("Reset", "إعادة"), false, p)
                            .on_hover_text(lang.txt(
                                "Reset camera to default centered view (R)",
                                "إعادة الكاميرا والزوم للوضع الافتراضي (R)",
                            ))
                            .clicked()
                        {
                            engine.settings.projection = ProjectionMode::Perspective;
                            engine.reset_view();
                        }
                    });
                });
            });
    }

    // TOP-RIGHT PILL: Language + Theme + Shot + Panels + Hide All
    egui::Area::new(egui::Id::new("top_right_pill"))
        .anchor(Align2::RIGHT_TOP, Vec2::new(-14.0, 46.0))
        .fade_in(false)
        .show(ctx, |ui| {
            pill_frame(p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    let lang_btn_lbl = match lang {
                        Language::English => crate::i18n::shape_arabic_for_egui("عربي"),
                        Language::Arabic => "EN".to_string(),
                    };
                    if pill_button(ui, &lang_btn_lbl, false, p)
                        .on_hover_text(lang.txt("Switch to Arabic", "التبديل إلى الإنجليزية"))
                        .clicked()
                    {
                        actions.push(UiAction::ToggleLanguage);
                    }

                    let theme_lbl = match engine.settings.theme {
                        ThemeMode::Light => lang.txt("Semi-Light", "شبه نهاري"),
                        ThemeMode::Dark => lang.txt("Dark", "ليلي"),
                    };
                    if pill_button(ui, &theme_lbl, false, p)
                        .on_hover_text(lang.txt("Toggle Light / Dark Theme", "تبديل النهاري / الليلي"))
                        .clicked()
                    {
                        let next = match engine.settings.theme {
                            ThemeMode::Light => ThemeMode::Dark,
                            ThemeMode::Dark => ThemeMode::Light,
                        };
                        engine.settings.theme = next;
                        engine.mark_dirty();
                        actions.push(UiAction::ThemeChanged(next));
                    }

                    if !engine.is_empty() {
                        ui.menu_button(
                            RichText::new(lang.txt("Shot", "لقطة"))
                                .size(13.0)
                                .color(p.text_primary),
                            |ui| {
                                if ui
                                    .button(
                                        RichText::new(lang.txt(
                                            "Save PNG (1x Native)",
                                            "حفظ صورة PNG (الدقة الأصلية)",
                                        ))
                                        .size(13.0),
                                    )
                                    .clicked()
                                {
                                    actions.push(UiAction::CaptureScreenshot {
                                        scale: 1,
                                        transparent: false,
                                    });
                                    ui.close_menu();
                                }
                                if ui
                                    .button(
                                        RichText::new(lang.txt(
                                            "Save High-Res PNG (2x)",
                                            "حفظ صورة عالية الدقة (2x)",
                                        ))
                                        .size(13.0),
                                    )
                                    .clicked()
                                {
                                    actions.push(UiAction::CaptureScreenshot {
                                        scale: 2,
                                        transparent: false,
                                    });
                                    ui.close_menu();
                                }
                                if ui
                                    .button(
                                        RichText::new(
                                            lang.txt(
                                                "Save Print PNG (4x)",
                                                "حفظ صورة للطباعة (4x)",
                                            ),
                                        )
                                        .size(13.0),
                                    )
                                    .clicked()
                                {
                                    actions.push(UiAction::CaptureScreenshot {
                                        scale: 4,
                                        transparent: false,
                                    });
                                    ui.close_menu();
                                }
                                if ui
                                    .button(
                                        RichText::new(lang.txt(
                                            "Save Transparent PNG (2x)",
                                            "حفظ بخلفية شفافة (2x)",
                                        ))
                                        .size(13.0),
                                    )
                                    .clicked()
                                {
                                    actions.push(UiAction::CaptureScreenshot {
                                        scale: 2,
                                        transparent: true,
                                    });
                                    ui.close_menu();
                                }
                            },
                        );

                        let panels_open = hud.show_left_panel || hud.show_right_panel;
                        if pill_button(
                            ui,
                            &lang.txt("Panels", "اللوحات"),
                            panels_open,
                            p,
                        )
                        .on_hover_text(lang.txt("Show / Hide Side Panels", "إظهار / إخفاء اللوحات الجانبية"))
                        .clicked()
                        {
                            let next = !panels_open;
                            hud.show_left_panel = next;
                            hud.show_right_panel = next;
                        }

                        // Dedicated "Hide All" button — hides UI, gizmo, bounding box, grid & numbers!
                        if pill_button(ui, &lang.txt("Hide All", "إخفاء الكل"), false, p)
                            .on_hover_text(lang.txt(
                                "Hide everything including numbers & overlays (Tab / H)",
                                "إخفاء كل شيء حتى الأرقام والشبكة للعرض النقي (Tab / H)",
                            ))
                            .clicked()
                        {
                            hud.hide_all = true;
                            engine.settings.hide_all_overlays = true;
                            engine.mark_dirty();
                        }
                    }
                });
            });
        });
}

fn draw_scene_inspector(
    ctx: &egui::Context,
    engine: &mut SonicEngine,
    hud: &mut HudState,
    p: ThemePalette,
    screen: egui::Rect,
    actions: &mut Vec<UiAction>,
) {
    let lang = hud.language;
    let max_h = (screen.height() - 210.0).clamp(260.0, 580.0);
    egui::Area::new(egui::Id::new("scene_inspector_card"))
        .fixed_pos(Pos2::new(14.0, 174.0))
        .fade_in(false)
        .show(ctx, |ui| {
            card_frame(p).show(ui, |ui| {
                ui.set_width(268.0);
                ui.set_max_height(max_h);

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(lang.txt("Scene Inspector", "مفتّش المشهد"))
                            .strong()
                            .size(14.5)
                            .color(p.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("×").size(15.0)).frame(false))
                            .on_hover_text(lang.txt("Hide Scene Inspector", "إخفاء مفتش المشهد"))
                            .clicked()
                        {
                            hud.show_left_panel = false;
                        }
                        if !engine.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(lang.txt("Clear", "مسح"))
                                            .size(12.0)
                                            .color(p.text_secondary),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text(lang.txt("Clear All Models", "إزالة كل شيء"))
                                .clicked()
                        {
                            actions.push(UiAction::ClearScene);
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(if hud.filter_meshes_only {
                                        lang.txt("Mesh", "أجسام")
                                    } else {
                                        lang.txt("All", "الكل")
                                    })
                                    .size(12.0)
                                    .color(if hud.filter_meshes_only {
                                        p.accent
                                    } else {
                                        p.text_secondary
                                    }),
                                )
                                .frame(false),
                            )
                            .on_hover_text(lang.txt("Toggle Mesh-Only Filter", "تصفية الأجسام فقط"))
                            .clicked()
                        {
                            hud.filter_meshes_only = !hud.filter_meshes_only;
                        }
                        if engine.isolated_node.is_some()
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(lang.txt("Show All", "إلغاء العزل"))
                                            .size(11.5)
                                            .color(p.accent),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                        {
                            engine.isolated_node = None;
                            engine.recompute_effective_visibility();
                            engine.invalidate_shadows();
                        }
                    });
                });

                ui.add_space(6.0);

                ui.add(
                    egui::TextEdit::singleline(&mut hud.search_query)
                        .hint_text(lang.txt("Search scene hierarchy...", "ابحث في عناصر المشهد..."))
                        .desired_width(f32::INFINITY),
                );

                ui.add_space(8.0);

                let scroll_h = (max_h - 124.0).max(120.0);
                let roots = engine.scene.root_nodes.clone();
                let mut action_select: Option<usize> = None;
                let mut action_focus: Option<usize> = None;
                let mut action_toggle_vis: Option<usize> = None;
                let mut action_toggle_iso: Option<usize> = None;

                egui::ScrollArea::vertical()
                    .max_height(scroll_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if roots.is_empty() {
                            ui.add_space(24.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(lang.txt("Scene is empty", "المشهد فارغ"))
                                        .size(13.0)
                                        .color(p.text_secondary),
                                );
                            });
                        } else {
                            let query = hud.search_query.trim().to_ascii_lowercase();
                            for root in roots {
                                draw_node_row(
                                    ui,
                                    engine,
                                    hud,
                                    p,
                                    root,
                                    0,
                                    &query,
                                    &mut action_select,
                                    &mut action_focus,
                                    &mut action_toggle_vis,
                                    &mut action_toggle_iso,
                                );
                            }
                        }
                    });

                if let Some(id) = action_select {
                    engine.select_node(Some(id));
                }
                if let Some(id) = action_focus {
                    engine.select_node(Some(id));
                    engine.focus_selected_or_all();
                }
                if let Some(id) = action_toggle_vis {
                    engine.toggle_node_visibility(id);
                }
                if let Some(id) = action_toggle_iso {
                    engine.toggle_isolate_node(id);
                }

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(2.0);

                let footer = if let Some(name) = &engine.stats.selected_name {
                    match lang {
                        Language::English => format!(
                            "Selected: {}  |  Verts: {}  |  Polys: {}",
                            truncate_str(name, 16),
                            format_num(engine.stats.selected_vertices),
                            format_num(engine.stats.selected_triangles),
                        ),
                        Language::Arabic => lang.format_rtl(&format!(
                            "المحدد: {} | نقاط: {} | مضلعات: {}",
                            truncate_str(name, 14),
                            format_num(engine.stats.selected_vertices),
                            format_num(engine.stats.selected_triangles),
                        )),
                    }
                } else {
                    match lang {
                        Language::English => format!(
                            "Scene: {}  |  Verts: {}  |  Polys: {}",
                            truncate_str(&engine.scene.name, 14),
                            format_num(engine.stats.total_vertices),
                            format_num(engine.stats.total_triangles),
                        ),
                        Language::Arabic => lang.format_rtl(&format!(
                            "النقاط: {} | المضلعات: {}",
                            format_num(engine.stats.total_vertices),
                            format_num(engine.stats.total_triangles),
                        )),
                    }
                };
                ui.label(RichText::new(footer).size(12.0).color(p.text_secondary));
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_node_row(
    ui: &mut egui::Ui,
    engine: &SonicEngine,
    hud: &mut HudState,
    p: ThemePalette,
    node_id: usize,
    depth: usize,
    query: &str,
    action_select: &mut Option<usize>,
    action_focus: &mut Option<usize>,
    action_toggle_vis: &mut Option<usize>,
    action_toggle_iso: &mut Option<usize>,
) {
    let lang = hud.language;
    let Some(node) = engine.scene.nodes.get(node_id) else {
        return;
    };

    let has_children = !node.children.is_empty();
    let matches_query = query.is_empty() || node.name.to_ascii_lowercase().contains(query);
    let matches_filter = !hud.filter_meshes_only || node.mesh_index.is_some();

    if matches_query && matches_filter {
        let is_selected = engine.selected_node == Some(node_id);
        let is_isolated = engine.isolated_node == Some(node_id);
        let effective_vis = engine
            .effective_visibility
            .get(node_id)
            .copied()
            .unwrap_or(true);

        let row_bg = if is_selected {
            p.accent_soft
        } else {
            Color32::TRANSPARENT
        };

        egui::Frame::new()
            .fill(row_bg)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(5, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.add_space((depth as f32) * 12.0);

                    if has_children {
                        let expanded = hud.expanded_nodes.contains(&node_id);
                        let (caret_rect, caret_resp) =
                            ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::click());
                        draw_caret_icon(ui.painter(), caret_rect, expanded, p.text_secondary);
                        if caret_resp.clicked() {
                            if expanded {
                                hud.expanded_nodes.remove(&node_id);
                            } else {
                                hud.expanded_nodes.insert(node_id);
                            }
                        }
                    } else {
                        let dot_col = if is_selected { p.accent } else { p.text_secondary };
                        ui.label(RichText::new("•").size(12.5).color(dot_col));
                    }

                    let text_col = if !effective_vis {
                        p.text_secondary.linear_multiply(0.55)
                    } else if is_selected {
                        p.accent
                    } else {
                        p.text_primary
                    };

                    let name_resp = ui.add(
                        egui::Label::new(
                            RichText::new(&node.name)
                                .size(13.0)
                                .color(text_col),
                        )
                        .truncate()
                        .sense(egui::Sense::click()),
                    );
                    if name_resp.clicked() {
                        *action_select = Some(node_id);
                    }
                    if name_resp.double_clicked() {
                        *action_focus = Some(node_id);
                    }
                    name_resp.context_menu(|ui| {
                        if ui
                            .button(RichText::new(lang.txt("Focus Camera (F)", "تركيز الكاميرا (F)")).size(13.0))
                            .clicked()
                        {
                            *action_focus = Some(node_id);
                            ui.close_menu();
                        }
                        if ui
                            .button(
                                RichText::new(if is_isolated {
                                    lang.txt("Exit Isolate", "إنهاء العزل")
                                } else {
                                    lang.txt("Isolate Part", "عزل هذا الجزء")
                                })
                                .size(13.0),
                            )
                            .clicked()
                        {
                            *action_toggle_iso = Some(node_id);
                            ui.close_menu();
                        }
                        if ui
                            .button(
                                RichText::new(if node.visible {
                                    lang.txt("Hide", "إخفاء")
                                } else {
                                    lang.txt("Show", "إظهار")
                                })
                                .size(13.0),
                            )
                            .clicked()
                        {
                            *action_toggle_vis = Some(node_id);
                            ui.close_menu();
                        }
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (eye_rect, eye_resp) =
                            ui.allocate_exact_size(Vec2::new(17.0, 15.0), egui::Sense::click());
                        draw_eye_icon(ui.painter(), eye_rect, node.visible, p.text_secondary);
                        if eye_resp
                            .on_hover_text(lang.txt("Toggle Visibility", "إظهار / إخفاء"))
                            .clicked()
                        {
                            *action_toggle_vis = Some(node_id);
                        }

                        if is_isolated {
                            let badge = egui::Button::new(
                                RichText::new(lang.txt("ISOLATED", "معزول"))
                                    .size(10.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(p.accent)
                            .corner_radius(CornerRadius::same(4));
                            if ui
                                .add(badge)
                                .on_hover_text(lang.txt("Click to exit isolation", "اضغط لإلغاء العزل"))
                                .clicked()
                            {
                                *action_toggle_iso = Some(node_id);
                            }
                        } else if is_selected
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(lang.txt("ISO", "عزل"))
                                            .size(10.5)
                                            .color(p.text_secondary),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text(lang.txt("Isolate this part", "عزل هذا الجزء"))
                                .clicked()
                        {
                            *action_toggle_iso = Some(node_id);
                        }
                    });
                });
            });
    }

    let show_children = !query.is_empty() || hud.expanded_nodes.contains(&node_id);
    if show_children {
        let children = node.children.clone();
        for c in children {
            draw_node_row(
                ui,
                engine,
                hud,
                p,
                c,
                depth + 1,
                query,
                action_select,
                action_focus,
                action_toggle_vis,
                action_toggle_iso,
            );
        }
    }
}

fn draw_studio_properties(
    ctx: &egui::Context,
    engine: &mut SonicEngine,
    hud: &mut HudState,
    p: ThemePalette,
    screen: egui::Rect,
    actions: &mut Vec<UiAction>,
) {
    let lang = hud.language;
    let max_h = (screen.height() - 220.0).clamp(300.0, 650.0);
    egui::Area::new(egui::Id::new("studio_properties_card"))
        .anchor(Align2::RIGHT_TOP, Vec2::new(-14.0, 184.0))
        .fade_in(false)
        .show(ctx, |ui| {
            card_frame(p).show(ui, |ui| {
                ui.set_width(268.0);
                ui.set_max_height(max_h);

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(lang.txt("Studio & Properties", "الاستوديو والخصائص"))
                            .strong()
                            .size(14.5)
                            .color(p.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("×").size(15.0)).frame(false))
                            .on_hover_text(lang.txt("Hide Studio & Properties", "إخفاء اللوحة"))
                            .clicked()
                        {
                            hud.show_right_panel = false;
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(lang.txt("Light", "إضاءة"))
                                        .size(12.0)
                                        .color(if hud.show_lighting_section {
                                            p.accent
                                        } else {
                                            p.text_secondary
                                        }),
                                )
                                .frame(false),
                            )
                            .on_hover_text(lang.txt("Toggle Studio Lighting Controls", "إعدادات الإضاءة والبيئة"))
                            .clicked()
                        {
                            hud.show_lighting_section = !hud.show_lighting_section;
                        }
                    });
                });

                ui.add_space(6.0);

                egui::ScrollArea::vertical()
                    .max_height((max_h - 46.0).max(160.0))
                    .show(ui, |ui| {
                        section_title(ui, &lang.txt("Render Modes", "أوضاع العرض"), p);
                        egui::Grid::new("render_modes_grid")
                            .num_columns(2)
                            .spacing([6.0, 6.0])
                            .show(ui, |ui| {
                                for (idx, mode) in RenderMode::ALL.iter().enumerate() {
                                    let active = engine.settings.render_mode == *mode;
                                    let btn = egui::Button::new(
                                        RichText::new(lang.render_mode_label(*mode))
                                            .size(12.5)
                                            .color(if active {
                                                Color32::WHITE
                                            } else {
                                                p.text_primary
                                            }),
                                    )
                                    .fill(if active { p.accent } else { p.subtle_bg })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if active { p.accent } else { p.border },
                                    ))
                                    .corner_radius(CornerRadius::same(7))
                                    .min_size(Vec2::new(126.0, 29.0));

                                    if ui.add(btn).clicked() {
                                        engine.settings.render_mode = *mode;
                                        engine.mark_dirty();
                                    }
                                    if idx % 2 == 1 {
                                        ui.end_row();
                                    }
                                }
                            });

                        ui.add_space(10.0);

                        section_title(ui, &lang.txt("Visual Overlays", "الطبقات البصرية"), p);
                        if overlay_switch_row(
                            ui,
                            &lang.txt("Bounding Box", "صندوق الأبعاد"),
                            &mut engine.settings.show_bounding_box,
                            p,
                        ) {
                            engine.mark_dirty();
                        }
                        if overlay_switch_row(
                            ui,
                            &lang.txt("World Grid", "شبكة الأرضية"),
                            &mut engine.settings.show_grid,
                            p,
                        ) {
                            engine.mark_dirty();
                        }
                        if overlay_switch_row(
                            ui,
                            &lang.txt("Selection Outline", "تمييز الجزء المحدد"),
                            &mut engine.settings.show_selection_outline,
                            p,
                        ) {
                            engine.mark_dirty();
                        }
                        if overlay_switch_row(
                            ui,
                            &lang.txt("Backface Culling", "إخفاء الأوجه الخلفية"),
                            &mut engine.settings.backface_culling,
                            p,
                        ) {
                            engine.mark_dirty();
                        }
                        if overlay_switch_row(
                            ui,
                            &lang.txt("Soft Shadows", "الظلال الناعمة"),
                            &mut engine.settings.show_shadows,
                            p,
                        ) {
                            engine.invalidate_shadows();
                        }

                        ui.add_space(10.0);

                        // FPS CAP SELECTOR (30 / 60 / 120 / VSync — VSync is default for 100% smooth hardware pacing!)
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(lang.txt("FPS Limit", "حد الإطارات"))
                                    .strong()
                                    .size(12.5)
                                    .color(p.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                for limit in FrameRateLimit::ALL.iter().rev() {
                                    let active = engine.settings.fps_limit == *limit;
                                    let lbl = match limit {
                                        FrameRateLimit::Unlimited => lang.txt("VSync", "تلقائي"),
                                        other => other.label().to_string(),
                                    };
                                    let btn = egui::Button::new(
                                        RichText::new(lbl).size(11.5).color(if active {
                                            Color32::WHITE
                                        } else {
                                            p.text_primary
                                        }),
                                    )
                                    .fill(if active { p.accent } else { p.subtle_bg })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if active { p.accent } else { p.border },
                                    ))
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(Vec2::new(32.0, 22.0));
                                    if ui.add(btn).clicked() {
                                        engine.settings.fps_limit = *limit;
                                        actions.push(UiAction::FpsLimitChanged(*limit));
                                    }
                                }
                            });
                        });

                        ui.add_space(10.0);

                        section_title(ui, &lang.txt("Camera Presets", "زوايا الكاميرا"), p);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                            for preset in [
                                CameraPreset::Front,
                                CameraPreset::Back,
                                CameraPreset::Top,
                                CameraPreset::Bottom,
                                CameraPreset::Left,
                                CameraPreset::Right,
                                CameraPreset::Iso,
                            ] {
                                let btn = egui::Button::new(
                                    RichText::new(lang.camera_preset_label(preset))
                                        .size(12.0)
                                        .color(p.text_primary),
                                )
                                .fill(p.subtle_bg)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(34.0, 24.0));
                                if ui.add(btn).clicked() {
                                    engine.apply_camera_preset(preset);
                                }
                            }
                        });

                        if hud.show_lighting_section {
                            ui.add_space(10.0);
                            section_title(
                                ui,
                                &lang.txt("Environment & Lighting", "البيئة والإضاءة"),
                                p,
                            );

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(lang.txt("Studio", "الاستوديو"))
                                        .size(12.5)
                                        .color(p.text_secondary),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let current_studio = if engine.has_custom_hdr {
                                        engine
                                            .custom_hdr_name
                                            .clone()
                                            .unwrap_or_else(|| "Custom HDR".into())
                                    } else {
                                        lang.studio_preset_label(engine.settings.studio_preset)
                                    };
                                    egui::ComboBox::from_id_salt("studio_preset_combo")
                                        .selected_text(current_studio)
                                        .width(146.0)
                                        .show_ui(ui, |ui| {
                                            for preset in StudioPreset::ALL {
                                                if ui
                                                    .selectable_label(
                                                        !engine.has_custom_hdr
                                                            && engine.settings.studio_preset == preset,
                                                        lang.studio_preset_label(preset),
                                                    )
                                                    .clicked()
                                                {
                                                    engine.clear_custom_hdr();
                                                    engine.settings.studio_preset = preset;
                                                    engine.mark_dirty();
                                                }
                                            }
                                            ui.separator();
                                            if ui
                                                .button(lang.txt(
                                                    "Load Custom .HDR...",
                                                    "تحميل بيئة HDR...",
                                                ))
                                                .clicked()
                                            {
                                                actions.push(UiAction::OpenHdrDialog);
                                            }
                                        });
                                });
                            });

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(lang.txt("Exposure", "التعريض"))
                                        .size(12.5)
                                        .color(p.text_secondary),
                                );
                                if ui
                                    .add(
                                        egui::Slider::new(&mut engine.settings.exposure, 0.3..=2.4)
                                            .show_value(true)
                                            .fixed_decimals(2),
                                    )
                                    .changed()
                                {
                                    engine.mark_dirty();
                                }
                            });

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(lang.txt("Rotation", "التدوير"))
                                        .size(12.5)
                                        .color(p.text_secondary),
                                );
                                if ui
                                    .add(
                                        egui::Slider::new(
                                            &mut engine.settings.env_rotation,
                                            0.0..=std::f32::consts::TAU,
                                        )
                                        .show_value(false),
                                    )
                                    .changed()
                                {
                                    engine.mark_dirty();
                                }
                            });

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(lang.txt("FOV", "مجال الرؤية"))
                                        .size(12.5)
                                        .color(p.text_secondary),
                                );
                                if ui
                                    .add(
                                        egui::Slider::new(&mut engine.settings.fov_degrees, 20.0..=85.0)
                                            .suffix("°")
                                            .fixed_decimals(0),
                                    )
                                    .changed()
                                {
                                    engine.mark_dirty();
                                }
                            });

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(lang.txt("Tonemap", "تدرج الألوان"))
                                        .size(12.5)
                                        .color(p.text_secondary),
                                );
                                for tm in [ToneMapping::KhronosPbrNeutral, ToneMapping::AcesFilmic] {
                                    let active = engine.settings.tone_mapping == tm;
                                    if pill_button(ui, &lang.tonemap_label(tm), active, p).clicked()
                                    {
                                        engine.settings.tone_mapping = tm;
                                        engine.mark_dirty();
                                    }
                                }
                            });
                        }

                        ui.add_space(10.0);

                        let (title, vec) = if engine.selected_node.is_some() {
                            (lang.txt("Transform", "الإحداثيات"), engine.stats.selected_position)
                        } else {
                            (
                                lang.txt("Bounds (W / H / D)", "الأبعاد (W / H / D)"),
                                engine.stats.scene_dimensions,
                            )
                        };
                        section_title(ui, &title, p);
                        ui.columns(3, |cols| {
                            xyz_chip(&mut cols[0], "X", vec.x, p);
                            xyz_chip(&mut cols[1], "Y", vec.y, p);
                            xyz_chip(&mut cols[2], "Z", vec.z, p);
                        });
                    });
            });
        });
}

fn draw_animation_bar(
    ctx: &egui::Context,
    engine: &mut SonicEngine,
    lang: Language,
    p: ThemePalette,
) {
    let clip_count = engine.scene.animations.len();
    if clip_count == 0 {
        return;
    }
    let active_idx = engine.animation.active_clip.min(clip_count - 1);
    let duration = engine.scene.animations[active_idx].duration.max(0.001);
    let clip_name = engine.scene.animations[active_idx].name.clone();

    egui::Area::new(egui::Id::new("animation_floating_bar"))
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -40.0))
        .fade_in(false)
        .show(ctx, |ui| {
            pill_frame(p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let play_lbl = if engine.animation.playing {
                        lang.txt("Pause", "إيقاف")
                    } else {
                        lang.txt("Play", "تشغيل")
                    };
                    if pill_button(ui, &play_lbl, engine.animation.playing, p).clicked() {
                        engine.animation.playing = !engine.animation.playing;
                        engine.mark_dirty();
                    }

                    if clip_count > 1 {
                        egui::ComboBox::from_id_salt("anim_clip_sel")
                            .selected_text(truncate_str(&clip_name, 16))
                            .width(126.0)
                            .show_ui(ui, |ui| {
                                for i in 0..clip_count {
                                    let name = engine.scene.animations[i].name.clone();
                                    if ui.selectable_label(active_idx == i, name).clicked() {
                                        engine.animation.active_clip = i;
                                        engine.animation.time = 0.0;
                                        engine.recompute_scene_state();
                                        engine.mark_dirty();
                                    }
                                }
                            });
                    } else {
                        ui.label(
                            RichText::new(truncate_str(&clip_name, 18))
                                .size(12.5)
                                .color(p.text_secondary),
                        );
                    }

                    ui.spacing_mut().slider_width = 160.0;
                    if ui
                        .add(
                            egui::Slider::new(&mut engine.animation.time, 0.0..=duration)
                                .show_value(false),
                        )
                        .changed()
                    {
                        engine.recompute_scene_state();
                        engine.invalidate_shadows();
                    }

                    ui.label(
                        RichText::new(format!("{:.1}s / {:.1}s", engine.animation.time, duration))
                            .size(12.0)
                            .monospace()
                            .color(p.text_secondary),
                    );

                    if pill_button(
                        ui,
                        &lang.txt("Loop", "تكرار"),
                        engine.animation.looping,
                        p,
                    )
                    .clicked()
                    {
                        engine.animation.looping = !engine.animation.looping;
                    }
                });
            });
        });
}

fn draw_status_bar(
    ctx: &egui::Context,
    engine: &SonicEngine,
    lang: Language,
    p: ThemePalette,
    screen: egui::Rect,
) {
    let bar_h = 28.0;
    let rect = egui::Rect::from_min_max(
        Pos2::new(screen.left(), screen.bottom() - bar_h),
        screen.max,
    );
    egui::Area::new(egui::Id::new("bottom_status_bar"))
        .fixed_pos(rect.min)
        .fade_in(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(p.status_bg)
                .stroke(Stroke::new(1.0_f32, p.border))
                .inner_margin(egui::Margin::symmetric(14, 4))
                .show(ui, |ui| {
                    ui.set_min_size(Vec2::new(screen.width() - 28.0, bar_h - 8.0));
                    ui.horizontal(|ui| {
                        let (vw, vh) = engine.viewport_size();
                        let dim = engine.stats.scene_dimensions;
                        let sel = engine.stats.selected_name.as_deref().unwrap_or("None");
                        let text = if engine.is_empty() {
                            match lang {
                                Language::English => format!(
                                    "3D Sonic Viewer v1.0.0   •   Ready   •   Native Resolution: {vw}×{vh}   •   Drag & Drop any 3D model to inspect"
                                ),
                                Language::Arabic => lang.format_rtl(&format!(
                                    "3D Sonic Viewer  •  جاهز  •  الدقة الكاملة: {vw}×{vh}  •  اسحب وأفلت أي ملف ثلاثي الأبعاد للعرض"
                                )),
                            }
                        } else {
                            match lang {
                                Language::English => format!(
                                    "3D Sonic Viewer   •   {}   •   {vw}×{vh}   •   FPS: {:.0}   •   Triangles: {}   •   Dimensions: {:.2} × {:.2} × {:.2} m   •   Selected: {}",
                                    engine.settings.render_mode.label(),
                                    engine.stats.fps,
                                    format_num(engine.stats.total_triangles),
                                    dim.x,
                                    dim.y,
                                    dim.z,
                                    sel
                                ),
                                Language::Arabic => lang.format_rtl(&format!(
                                    "3D Sonic Viewer  •  {vw}×{vh}  •  FPS: {:.0}  •  المثلثات: {}  •  الأبعاد: {:.2} × {:.2} × {:.2} m  •  المحدد: {}",
                                    engine.stats.fps,
                                    format_num(engine.stats.total_triangles),
                                    dim.x,
                                    dim.y,
                                    dim.z,
                                    if sel == "None" { "لا شيء" } else { sel }
                                )),
                            }
                        };
                        ui.label(RichText::new(text).size(12.0).color(p.text_secondary));
                    });
                });
        });
}

fn section_title(ui: &mut egui::Ui, title: &str, p: ThemePalette) {
    ui.label(RichText::new(title).strong().size(12.5).color(p.text_primary));
    ui.add_space(4.0);
}

fn overlay_switch_row(ui: &mut egui::Ui, label: &str, val: &mut bool, p: ThemePalette) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(13.0).color(p.text_primary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if toggle_switch(ui, val, p).changed() {
                changed = true;
            }
        });
    });
    changed
}

fn xyz_chip(ui: &mut egui::Ui, axis: &str, val: f32, p: ThemePalette) {
    egui::Frame::new()
        .fill(p.subtle_bg)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(6, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(format!("{axis}: {val:.2} m"))
                        .size(11.5)
                        .color(p.text_primary),
                );
            });
        });
}

fn draw_eye_icon(painter: &egui::Painter, rect: egui::Rect, visible: bool, color: Color32) {
    let c = rect.center();
    let col = if visible {
        color
    } else {
        color.linear_multiply(0.38)
    };
    let s = Stroke::new(1.3_f32, col);
    let left = Pos2::new(c.x - 5.4, c.y);
    let right = Pos2::new(c.x + 5.4, c.y);
    let top = Pos2::new(c.x, c.y - 3.5);
    let bot = Pos2::new(c.x, c.y + 3.5);
    painter.line_segment([left, top], s);
    painter.line_segment([top, right], s);
    painter.line_segment([right, bot], s);
    painter.line_segment([bot, left], s);
    if visible {
        painter.circle_filled(c, 1.8, col);
    } else {
        painter.line_segment(
            [Pos2::new(c.x - 4.4, c.y + 3.6), Pos2::new(c.x + 4.4, c.y - 3.6)],
            s,
        );
    }
}

fn draw_caret_icon(painter: &egui::Painter, rect: egui::Rect, expanded: bool, color: Color32) {
    let c = rect.center();
    let pts = if expanded {
        vec![
            Pos2::new(c.x - 3.6, c.y - 2.0),
            Pos2::new(c.x + 3.6, c.y - 2.0),
            Pos2::new(c.x, c.y + 3.0),
        ]
    } else {
        vec![
            Pos2::new(c.x - 2.0, c.y - 3.6),
            Pos2::new(c.x + 3.0, c.y),
            Pos2::new(c.x - 2.0, c.y + 3.6),
        ]
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn pill_button(ui: &mut egui::Ui, label: &str, active: bool, p: ThemePalette) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).size(13.0).color(if active {
        Color32::WHITE
    } else {
        p.text_primary
    }))
    .fill(if active { p.accent } else { p.subtle_bg })
    .stroke(Stroke::new(
        1.0_f32,
        if active { p.accent } else { p.border },
    ))
    .corner_radius(CornerRadius::same(7));
    ui.add(btn)
}

fn format_num(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn truncate_str(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
