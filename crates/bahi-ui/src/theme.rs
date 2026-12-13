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
    // Icons are a fallback of the proportional face, so `icons::X` can sit in any label.
    egui_phosphor::add_to_fonts(&mut defs, egui_phosphor::Variant::Regular);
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

/// The one filled button on a screen (FastFrame primary, which `look` colors Ember).
pub fn primary_button(text: &str) -> fastframe_ui::Button<'static> {
    fastframe_ui::Button::primary(text.to_owned())
}

/// The primary button of a form. While the form is not ready it is a plain button, because the
/// faded Ember fill makes its dark label unreadable. Use it with `add_enabled(ready, ..)`.
pub fn submit_button(ready: bool, text: &str) -> fastframe_ui::Button<'static> {
    if ready {
        primary_button(text)
    } else {
        fastframe_ui::Button::new(text.to_owned())
    }
}

/// A help line under a toolbar. It wraps, so it stays readable in a wide window.
pub fn hint(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.scope(|ui| {
        ui.set_max_width(ui.available_width().min(680.0));
        ui.add(egui::Label::new(muted(text).size(12.0)).wrap());
    });
}

/// Draws FastFrame components in the FalseAvarn palette. Call before `style`.
pub fn look(ctx: &egui::Context) {
    let b = fastframe_ui::BaseColors {
        window: OBSIDIAN,
        panel: RAISED,
        surface: RAISED,
        surface_hover: ACTIVE,
        surface_active: ACTIVE,
        outline: ACTIVE,
        text: CANVAS,
        secondary: MUTED,
        accent: EMBER,
        accent_hover: EMBER,
        on_accent: OBSIDIAN,
        danger: Color32::from_rgb(0xEF, 0x44, 0x44),
        warning: WARN,
        popover: RAISED,
        scrim: Color32::from_black_alpha(160),
    };
    let dark = fastframe_ui::Colors::from_base("FalseAvarn", true, &b);
    let theme = fastframe_ui::Theme::new("FalseAvarn", dark.clone(), dark);
    fastframe_ui::set_look(ctx, fastframe_ui::Look::fastframe().with_theme(theme));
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

/// A FastFrame table that keeps its column widths between frames. `cell` draws one cell.
pub fn table(
    ui: &mut egui::Ui,
    salt: &str,
    columns: &[fastframe_ui::Column<'_>],
    rows: usize,
    max_height: f32,
    cell: impl FnMut(&mut egui::Ui, &fastframe_ui::TableCell<'_>),
) {
    table_rows(ui, salt, columns, rows, max_height, None, cell);
}

/// `table` with a row height of its own, for rows that hold a field.
pub fn table_rows(
    ui: &mut egui::Ui,
    salt: &str,
    columns: &[fastframe_ui::Column<'_>],
    rows: usize,
    max_height: f32,
    row_height: Option<f32>,
    cell: impl FnMut(&mut egui::Ui, &fastframe_ui::TableCell<'_>),
) {
    let id = ui.make_persistent_id(("bahi_table", salt));
    let mut state: fastframe_ui::TableState = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    let mut table = fastframe_ui::Table::new(&mut state, columns)
        .id_salt(salt.to_owned())
        .size(fastframe_ui::Size::Small)
        .bordered(false)
        .stripe(true)
        .max_height(max_height);
    if let Some(h) = row_height {
        table = table.row_height(h);
    }
    table.show_cells(ui, rows, cell);
    ui.data_mut(|d| d.insert_temp(id, state));
}

/// A number in the mono face, with the color for a credit or a warning when asked.
pub fn num(text: String, color: Option<Color32>) -> egui::RichText {
    let r = egui::RichText::new(text).monospace();
    match color {
        Some(c) => r.color(c),
        None => r,
    }
}

/// A raised panel that fills the width it is given.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(RAISED)
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A dropdown over `items`. `None` shows `placeholder` and can be picked again with the clear button.
pub fn dropdown<T: PartialEq + Clone>(
    ui: &mut egui::Ui,
    salt: impl egui::AsIdSalt,
    value: &mut Option<T>,
    placeholder: &str,
    width: f32,
    items: impl IntoIterator<Item = (T, String)>,
) {
    ui.add(
        fastframe_ui::Combobox::new(salt, value)
            .placeholder(placeholder.to_owned())
            .cleanable(true)
            .highlight_matches(true)
            .empty_text("No match")
            .width(width)
            .items(items),
    );
}

/// A single-line field in the mono face, framed like a FastFrame `Input` (it has no font option).
/// A monospace text box of `rows` lines, for one regex on each line.
pub fn mono_multiline(
    ui: &mut egui::Ui,
    text: &mut String,
    hint: &str,
    width: f32,
    rows: usize,
) -> egui::Response {
    egui::Frame::new()
        .fill(SUNK)
        .stroke(Stroke::new(1.0, ACTIVE))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(text)
                    .font(egui::TextStyle::Monospace)
                    .frame(egui::Frame::NONE)
                    .hint_text(egui::RichText::new(hint).monospace())
                    .desired_rows(rows)
                    .desired_width(width - 22.0),
            )
        })
        .inner
}

pub fn mono_input(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    egui::Frame::new()
        .fill(SUNK)
        .stroke(Stroke::new(1.0, ACTIVE))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(text)
                    .font(egui::TextStyle::Monospace)
                    .frame(egui::Frame::NONE)
                    .hint_text(egui::RichText::new(hint).monospace())
                    .desired_width(width - 22.0),
            )
        })
        .inner
}

/// A strip of joined buttons, one selected: the segmented control for a small enum.
pub fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) {
    use fastframe_ui::{Button, ButtonGroup, button_styles};
    let mut selected = options
        .iter()
        .position(|o| o.0 == *value)
        .into_iter()
        .collect::<Vec<_>>();
    ui.add(
        ButtonGroup::new()
            .style(&button_styles::Outline)
            .buttons(options.iter().map(|o| {
                let b = Button::new(o.1);
                // Ember marks the current choice only.
                if o.0 == *value {
                    b.tint(fastframe_ui::Tint::Primary)
                } else {
                    b
                }
            }))
            .selection(&mut selected),
    );
    if let Some(&i) = selected.first() {
        *value = options[i].0;
    }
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
