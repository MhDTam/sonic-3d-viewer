use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use glam::Vec3;
use sonic_core::{CameraPreset, OrbitCamera, ThemeMode};

struct AxisNode {
    label: &'static str,
    dir: Vec3,
    color: Color32,
    preset: CameraPreset,
    positive: bool,
}

#[derive(Default)]
pub struct GizmoResponse {
    pub clicked_preset: Option<CameraPreset>,
    pub drag_orbit: Option<(f32, f32)>,
}

/// Interactive Blender-grade 3D Orientation Compass:
/// - Click any axis circle (+X/-X/+Y/-Y/+Z/-Z) to snap cleanly (clicking the active front axis flips to opposite!)
/// - Drag directly on the compass to orbit smoothly.
pub fn draw_orientation_gizmo(
    ctx: &egui::Context,
    camera: &OrbitCamera,
    theme: ThemeMode,
    top_right_anchor: Pos2,
) -> GizmoResponse {
    let size = 86.0;
    let rect = Rect::from_min_size(top_right_anchor - Vec2::new(size, 0.0), Vec2::splat(size));
    let mut out = GizmoResponse::default();

    egui::Area::new(egui::Id::new("orientation_gizmo"))
        .fixed_pos(rect.min)
        .interactable(true)
        .order(egui::Order::Middle)
        .fade_in(false)
        .show(ctx, |ui| {
            let (resp_rect, response) =
                ui.allocate_exact_size(Vec2::splat(size), Sense::click_and_drag());
            let painter = ui.painter_at(resp_rect);
            let center = resp_rect.center();
            let radius = 29.0;

            // Subtle glass backdrop ring on hover/drag
            let hovered_area = response.hovered() || response.dragged();
            if hovered_area {
                let bg = match theme {
                    ThemeMode::Light => Color32::from_rgba_unmultiplied(15, 23, 42, 22),
                    ThemeMode::Dark => Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                };
                let ring = match theme {
                    ThemeMode::Light => Color32::from_rgba_unmultiplied(15, 23, 42, 42),
                    ThemeMode::Dark => Color32::from_rgba_unmultiplied(255, 255, 255, 38),
                };
                painter.circle_filled(center, size * 0.46, bg);
                painter.circle_stroke(center, size * 0.46, Stroke::new(1.0_f32, ring));
            }

            if response.dragged_by(egui::PointerButton::Primary) {
                let delta = response.drag_delta();
                if delta.length_sq() > 0.01 {
                    out.drag_orbit = Some((delta.x * 1.4, delta.y * 1.4));
                }
            }

            let view = camera.view_matrix();
            let axes = [
                AxisNode {
                    label: "X",
                    dir: Vec3::X,
                    color: Color32::from_rgb(239, 68, 68),
                    preset: CameraPreset::Right,
                    positive: true,
                },
                AxisNode {
                    label: "-X",
                    dir: -Vec3::X,
                    color: Color32::from_rgba_unmultiplied(239, 68, 68, 150),
                    preset: CameraPreset::Left,
                    positive: false,
                },
                AxisNode {
                    label: "Y",
                    dir: Vec3::Y,
                    color: Color32::from_rgb(34, 197, 94),
                    preset: CameraPreset::Top,
                    positive: true,
                },
                AxisNode {
                    label: "-Y",
                    dir: -Vec3::Y,
                    color: Color32::from_rgba_unmultiplied(34, 197, 94, 150),
                    preset: CameraPreset::Bottom,
                    positive: false,
                },
                AxisNode {
                    label: "Z",
                    dir: Vec3::Z,
                    color: Color32::from_rgb(59, 130, 246),
                    preset: CameraPreset::Front,
                    positive: true,
                },
                AxisNode {
                    label: "-Z",
                    dir: -Vec3::Z,
                    color: Color32::from_rgba_unmultiplied(59, 130, 246, 150),
                    preset: CameraPreset::Back,
                    positive: false,
                },
            ];

            let mut projected: Vec<(&AxisNode, Pos2, f32)> = axes
                .iter()
                .map(|a| {
                    let v = view.transform_vector3(a.dir);
                    let pos = center + Vec2::new(v.x * radius, -v.y * radius);
                    (a, pos, v.z)
                })
                .collect();

            // Back-to-front depth sort (+Z in RH view space is closer to viewer)
            projected.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));

            let hover_pos = response.hover_pos();
            let click_pos = if response.clicked() {
                response.interact_pointer_pos()
            } else {
                None
            };

            let mut best_click: Option<CameraPreset> = None;

            for (axis, pos, _depth) in &projected {
                if axis.positive {
                    painter.line_segment([center, *pos], Stroke::new(2.4_f32, axis.color));
                }
                let r = if axis.positive { 10.2 } else { 6.4 };
                let is_hovered = hover_pos.map(|p| p.distance(*pos) <= r + 3.5).unwrap_or(false);
                let fill = if is_hovered {
                    Color32::from_rgb(
                        axis.color.r().saturating_add(30),
                        axis.color.g().saturating_add(30),
                        axis.color.b().saturating_add(30),
                    )
                } else {
                    axis.color
                };
                let draw_r = if is_hovered { r + 1.4 } else { r };
                painter.circle_filled(*pos, draw_r, fill);
                if axis.positive || is_hovered {
                    painter.text(
                        *pos,
                        Align2::CENTER_CENTER,
                        axis.label,
                        FontId::proportional(if axis.positive { 11.0 } else { 9.5 }),
                        Color32::WHITE,
                    );
                }
                if let Some(cp) = click_pos {
                    if cp.distance(*pos) <= r + 4.5 {
                        best_click = Some(axis.preset);
                    }
                }
            }

            if let Some(preset) = best_click {
                // Blender behavior: clicking the axis you're already facing flips cleanly to the opposite side!
                out.clicked_preset = if camera.is_aligned_with(preset) {
                    Some(OrbitCamera::opposite_preset(preset))
                } else {
                    Some(preset)
                };
            }
        });

    out
}
