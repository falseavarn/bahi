//! FalseAvarn dark theme with Bahi's identity color, Ember. Ember marks the primary action and the
//! current selection only. Credits are green and debits stay neutral; the sign is always printed.

use eframe::egui::{self, Color32, Stroke, vec2};

pub const OBSIDIAN: Color32 = Color32::from_rgb(0x11, 0x13, 0x15);
pub const RAISED: Color32 = Color32::from_rgb(0x1A, 0x1C, 0x1F);
pub const ACTIVE: Color32 = Color32::from_rgb(0x26, 0x28, 0x2C);
pub const SUNK: Color32 = Color32::from_rgb(0x0B, 0x0C, 0x0E);
pub const CANVAS: Color32 = Color32::from_rgb(0xFA, 0xFA, 0xF9);
// avzinc (#71717A) is under 4.5:1 on obsidian, so secondary text uses a lighter zinc.
pub const MUTED: Color32 = Color32::from_rgb(0xA1, 0xA1, 0xAA);
pub const EMBER: Color32 = Color32::from_rgb(0xF4, 0x62, 0x3A);
const EMBER_DIM: Color32 = Color32::from_rgb(0x5A, 0x2A, 0x1E);
pub const CREDIT: Color32 = Color32::from_rgb(0x6F, 0xCF, 0x97);
pub const WARN: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);

// shortcut: one static weight per face. Add Inter Medium when the UI needs a second weight.
pub fn fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    for (name, bytes) in [
        (
            "Inter",
            &include_bytes!("../assets/fonts/Inter-Regular.ttf")[..],
        ),
        (
            "SpaceGrotesk",
            &include_bytes!("../assets/fonts/SpaceGrotesk-Bold.ttf")[..],
        ),
        (
            "JetBrainsMono",
            &include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")[..],
        ),
    ] {
        defs.font_data
            .insert(name.into(), egui::FontData::from_static(bytes).into());
        defs.families
            .insert(egui::FontFamily::Name(name.into()), vec![name.into()]);
    }
    for (family, name) in [
        (egui::FontFamily::Proportional, "Inter"),
        (egui::FontFamily::Monospace, "JetBrainsMono"),
    ] {
        defs.families
            .entry(family)
            .or_default()
            .insert(0, name.into());
    }
    ctx.set_fonts(defs);
}

pub fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = OBSIDIAN;
    v.window_fill = RAISED;
    v.extreme_bg_color = SUNK;
    v.faint_bg_color = RAISED;
    v.hyperlink_color = EMBER;
    v.selection.bg_fill = EMBER_DIM;
    v.selection.stroke = Stroke::new(1.0, EMBER);
    v.text_cursor.stroke.color = EMBER;
    v.widgets.noninteractive.fg_stroke.color = CANVAS;
    v.widgets.noninteractive.bg_stroke.color = ACTIVE;
    v.widgets.inactive.weak_bg_fill = RAISED;
    v.widgets.hovered.weak_bg_fill = ACTIVE;
    // FalseAvarn is dark-only, so pin the theme instead of following the OS.
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.visuals = v;
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 5.0);
        for (text, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Monospace, 13.0),
            (egui::TextStyle::Heading, 20.0),
        ] {
            if let Some(font) = s.text_styles.get_mut(&text) {
                font.size = size;
            }
        }
        if let Some(font) = s.text_styles.get_mut(&egui::TextStyle::Heading) {
            font.family = egui::FontFamily::Name("SpaceGrotesk".into());
        }
    });
}

/// A small filled circle in a tag's color. A tag with no color gets a ring.
pub fn dot(ui: &mut egui::Ui, color: Option<Color32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
    match color {
        Some(c) => ui.painter().circle_filled(rect.center(), 5.0, c),
        None => ui
            .painter()
            .circle_stroke(rect.center(), 4.5, Stroke::new(1.0, MUTED)),
    };
}

/// The one filled button on a screen.
pub fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_owned()).color(OBSIDIAN)).fill(EMBER)
}

pub fn muted(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).color(MUTED)
}

/// Section title inside a screen. Sentence case, muted, no decoration.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(text).color(MUTED).size(13.0));
}

/// "₹1,23,456.78" with Indian digit grouping. `signed` prints "+" or "−" in front.
pub fn inr(paise: i64, signed: bool) -> String {
    let abs = paise.unsigned_abs();
    let (rupees, ps) = (abs / 100, abs % 100);
    let digits = rupees.to_string();
    let (head, last3) = digits.split_at(digits.len().saturating_sub(3));
    let mut grouped = String::new();
    for (i, c) in head.chars().enumerate() {
        if i > 0 && (head.len() - i) % 2 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    if !grouped.is_empty() {
        grouped.push(',');
    }
    grouped.push_str(last3);
    let sign = match (signed, paise) {
        (true, p) if p > 0 => "+",
        (_, p) if p < 0 => "\u{2212}",
        _ => "",
    };
    format!("{sign}\u{20B9}{grouped}.{ps:02}")
}

#[cfg(test)]
mod tests {
    use super::inr;

    #[test]
    fn indian_grouping() {
        assert_eq!(inr(0, false), "\u{20B9}0.00");
        assert_eq!(inr(99_999, false), "\u{20B9}999.99");
        assert_eq!(inr(100_000, false), "\u{20B9}1,000.00");
        assert_eq!(inr(12_345_678, false), "\u{20B9}1,23,456.78");
        assert_eq!(
            inr(-15_000_000_000, true),
            "\u{2212}\u{20B9}15,00,00,000.00"
        );
        assert_eq!(inr(250, true), "+\u{20B9}2.50");
        assert_eq!(inr(250, false), "\u{20B9}2.50");
    }
}
