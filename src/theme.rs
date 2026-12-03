//! Colors and egui styling.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};

pub const ACCENT_CPU: Color32 = Color32::from_rgb(0x4E, 0x9B, 0xFF);
pub const ACCENT_MEM: Color32 = Color32::from_rgb(0xA8, 0x7B, 0xFF);
pub const ACCENT_GPU: Color32 = Color32::from_rgb(0x3F, 0xC9, 0x7E);
pub const ACCENT_DISK: Color32 = Color32::from_rgb(0xF2, 0x9D, 0x38);
pub const ACCENT_NET: Color32 = Color32::from_rgb(0x2E, 0xC4, 0xD6);
pub const DANGER: Color32 = Color32::from_rgb(0xE5, 0x4B, 0x4B);

pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: Color32::from_rgb(0x13, 0x15, 0x1A),
            panel: Color32::from_rgb(0x19, 0x1C, 0x22),
            card: Color32::from_rgb(0x1F, 0x23, 0x2B),
            line: Color32::from_rgb(0x2D, 0x32, 0x3C),
            text: Color32::from_rgb(0xE7, 0xE9, 0xEE),
            muted: Color32::from_rgb(0x8B, 0x93, 0xA3),
            accent: Color32::from_rgb(0x5B, 0x9D, 0xFF),
        }
    } else {
        Palette {
            bg: Color32::from_rgb(0xF1, 0xF3, 0xF6),
            panel: Color32::from_rgb(0xFA, 0xFB, 0xFC),
            card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            line: Color32::from_rgb(0xDD, 0xE0, 0xE6),
            text: Color32::from_rgb(0x1B, 0x1F, 0x27),
            muted: Color32::from_rgb(0x6A, 0x72, 0x82),
            accent: Color32::from_rgb(0x2F, 0x6F, 0xE4),
        }
    }
}

fn visuals(dark: bool) -> egui::Visuals {
    let p = palette(dark);
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.extreme_bg_color = if dark { Color32::from_rgb(0x10, 0x12, 0x16) } else { Color32::WHITE };
    v.faint_bg_color = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 6)
    } else {
        Color32::from_rgba_unmultiplied(0, 0, 0, 7)
    };
    v.window_stroke = Stroke::new(1.0, p.line);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.override_text_color = Some(p.text);
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), if dark { 70 } else { 55 });
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.hyperlink_color = p.accent;
    let r = CornerRadius::same(6);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    v.widgets.inactive.bg_fill = p.card;
    v.widgets.inactive.weak_bg_fill = p.card;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.line);
    v
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_visuals_of(egui::Theme::Dark, visuals(true));
    ctx.set_visuals_of(egui::Theme::Light, visuals(false));
    ctx.all_styles_mut(|st| {
        st.text_styles.insert(TextStyle::Body, FontId::new(13.5, FontFamily::Proportional));
        st.text_styles.insert(TextStyle::Button, FontId::new(13.5, FontFamily::Proportional));
        st.text_styles.insert(TextStyle::Small, FontId::new(11.5, FontFamily::Proportional));
        st.text_styles.insert(TextStyle::Heading, FontId::new(18.0, FontFamily::Proportional));
        st.text_styles.insert(TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace));
        st.spacing.item_spacing = egui::vec2(8.0, 6.0);
        st.spacing.button_padding = egui::vec2(10.0, 5.0);
        st.spacing.interact_size.y = 26.0;
    });
}

/// Uses Segoe UI from the system when present (native look, tabular digits);
/// falls back to egui's bundled font otherwise.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let sys = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
    if let Ok(bytes) = std::fs::read(sys.join("Fonts").join("segoeui.ttf")) {
        fonts.font_data.insert("segoe".into(), std::sync::Arc::new(FontData::from_owned(bytes)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    if let Ok(bytes) = std::fs::read(sys.join("Fonts").join("consola.ttf")) {
        fonts.font_data.insert("consola".into(), std::sync::Arc::new(FontData::from_owned(bytes)));
        fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "consola".into());
    }
    ctx.set_fonts(fonts);
}

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// App icon drawn in code: a rounded square with rising bars.
pub fn icon() -> egui::IconData {
    let n = 128usize;
    let mut rgba = vec![0u8; n * n * 4];
    let bars = [(0.20f32, 0.38f32), (0.38, 0.55), (0.56, 0.72), (0.74, 0.88)];
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 / n as f32, y as f32 / n as f32);
            // rounded square mask
            let (cx, cy) = ((fx - 0.5).abs() - 0.5 + 0.2, (fy - 0.5).abs() - 0.5 + 0.2);
            let d = (cx.max(0.0).powi(2) + cy.max(0.0).powi(2)).sqrt() - 0.2;
            let alpha = (0.5 - d * n as f32).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            // diagonal gradient
            let t = (fx + fy) / 2.0;
            let (mut r, mut g, mut b) = (
                0x2B as f32 + (0x6B - 0x2B) as f32 * t,
                0x7B as f32 + (0x5C - 0x7B) as f32 * t,
                0xF0 as f32 + (0xF5 - 0xF0) as f32 * t,
            );
            for (i, (x0, top)) in bars.iter().enumerate() {
                let w = 0.12;
                let h = 0.20 + 0.15 * i as f32;
                let _ = top;
                if fx >= *x0 - 0.02 && fx <= *x0 - 0.02 + w && fy <= 0.82 && fy >= 0.82 - h {
                    r = 255.0;
                    g = 255.0;
                    b = 255.0;
                }
            }
            let i = (y * n + x) * 4;
            rgba[i] = r as u8;
            rgba[i + 1] = g as u8;
            rgba[i + 2] = b as u8;
            rgba[i + 3] = (alpha * 255.0) as u8;
        }
    }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}
