//! System font setup (Segoe UI) and Apple-inspired desktop typography tokens.

use std::fs;
use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontId, TextStyle, Visuals};
use tracing::warn;

pub fn semibold_family() -> FontFamily {
    FontFamily::Name("Semibold".into())
}

/// Loads Windows Segoe UI Regular & Semibold fonts and configures 13pt macOS desktop scale.
pub fn configure_fonts_and_style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    load_system_font(
        &mut fonts,
        "segoe_ui",
        "C:\\Windows\\Fonts\\segoeui.ttf",
        FontFamily::Proportional,
    );

    fonts
        .families
        .entry(semibold_family())
        .or_default();
    load_system_font(
        &mut fonts,
        "segoe_ui_semibold",
        "C:\\Windows\\Fonts\\seguisb.ttf",
        semibold_family(),
    );
    // Fallback to proportional family if semibold font isn't loaded for a glyph.
    if let Some(prop) = fonts.families.get(&FontFamily::Proportional).cloned() {
        if let Some(sb) = fonts.families.get_mut(&semibold_family()) {
            for name in prop {
                if !sb.contains(&name) {
                    sb.push(name);
                }
            }
        }
    }

    ctx.set_fonts(fonts);

    let mut style = (*ctx.global_style()).clone();
    style.visuals = Visuals::dark();
    style.visuals.panel_fill = egui::Color32::TRANSPARENT;
    style.visuals.window_fill = egui::Color32::TRANSPARENT;
    style.visuals.window_stroke = egui::Stroke::NONE;

    // Apple HIG macOS desktop typography: 13pt default body/controls.
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );

    ctx.set_global_style(style);
}

fn load_system_font(
    fonts: &mut FontDefinitions,
    key: &str,
    path: &str,
    target_family: FontFamily,
) {
    match fs::read(path) {
        Ok(bytes) => {
            fonts
                .font_data
                .insert(key.to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(target_family)
                .or_default()
                .insert(0, key.to_owned());
        }
        Err(err) => {
            warn!("Could not load system font {path}: {err}");
        }
    }
}
