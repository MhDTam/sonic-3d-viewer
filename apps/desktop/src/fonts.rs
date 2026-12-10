use egui::{ColorImage, FontData, FontDefinitions, FontFamily, FontTweak, TextureHandle, TextureOptions};
use std::path::Path;
use std::sync::Arc;

pub const LOGO_PNG_BYTES: &[u8] = include_bytes!("../assets/logo_128.png");

fn load_first_existing(candidates: &[&str]) -> Option<Vec<u8>> {
    for path in candidates {
        if Path::new(path).exists() {
            if let Ok(bytes) = std::fs::read(path) {
                return Some(bytes);
            }
        }
    }
    None
}

/// Configures ultra-crisp, solid-weight typography for Windows HiDPI & 100% DPI screens:
/// - English: Inter-Medium (crisp stems without fuzziness) -> Segoe UI fallback
/// - Arabic: Tahoma scaled 1.15x via FontTweak so dots & letters stay sharp and match Latin height
pub fn configure_fonts(ctx: &egui::Context) {
    let latin_bytes = load_first_existing(&[
        r"C:\Windows\Fonts\Inter-Medium.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\Inter-Regular.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]);

    let arabic_bytes = load_first_existing(&[
        r"C:\Windows\Fonts\tahoma.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]);

    let mut fonts = if latin_bytes.is_some() {
        FontDefinitions::empty()
    } else {
        FontDefinitions::default()
    };

    if let Some(bytes) = latin_bytes {
        let data = FontData::from_owned(bytes).tweak(FontTweak {
            scale: 1.04,
            y_offset_factor: 0.0,
            y_offset: 0.0,
            baseline_offset_factor: 0.0,
        });
        fonts.font_data.insert("sonic_latin".to_owned(), Arc::new(data));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("sonic_latin".to_owned());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("sonic_latin".to_owned());
    }

    if let Some(bytes) = arabic_bytes {
        let data = FontData::from_owned(bytes).tweak(FontTweak {
            scale: 1.15,
            y_offset_factor: -0.02,
            y_offset: 0.0,
            baseline_offset_factor: 0.0,
        });
        fonts.font_data.insert("sonic_arabic".to_owned(), Arc::new(data));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("sonic_arabic".to_owned());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("sonic_arabic".to_owned());
    }

    ctx.set_fonts(fonts);
    ctx.tessellation_options_mut(|opts| {
        opts.round_text_to_pixels = true;
        opts.feathering = true;
    });
}

/// Loads the embedded 128×128 3D Sonic Viewer logo as a crisp GPU texture for the HUD & Welcome screen.
pub fn load_logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let img = image::load_from_memory(LOGO_PNG_BYTES).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let color_img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(ctx.load_texture("sonic_app_logo", color_img, TextureOptions::LINEAR))
}

/// Loads the embedded 128×128 logo as a native `winit::window::Icon` for the Windows taskbar & Alt+Tab.
pub fn load_window_icon() -> Option<winit::window::Icon> {
    let img = image::load_from_memory(LOGO_PNG_BYTES).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    winit::window::Icon::from_rgba(img.into_raw(), w, h).ok()
}
