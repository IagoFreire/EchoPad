//! Visual identity: deep-night palette, violet accent, Segoe UI typography.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals,
};

pub const BG: Color32 = Color32::from_rgb(12, 14, 21);
pub const PANEL: Color32 = Color32::from_rgb(18, 21, 31);
pub const CARD: Color32 = Color32::from_rgb(26, 30, 45);
pub const CARD_HOVER: Color32 = Color32::from_rgb(34, 39, 58);
pub const BORDER: Color32 = Color32::from_rgb(40, 45, 66);
pub const TEXT: Color32 = Color32::from_rgb(232, 234, 242);
pub const MUTED: Color32 = Color32::from_rgb(136, 143, 168);
pub const ACCENT: Color32 = Color32::from_rgb(124, 92, 255);
pub const DANGER: Color32 = Color32::from_rgb(255, 92, 122);
pub const SUCCESS: Color32 = Color32::from_rgb(52, 211, 153);
pub const WARN: Color32 = Color32::from_rgb(251, 191, 36);

pub const PAD_COLORS: [Color32; 8] = [
    Color32::from_rgb(124, 92, 255),
    Color32::from_rgb(34, 211, 238),
    Color32::from_rgb(244, 114, 182),
    Color32::from_rgb(52, 211, 153),
    Color32::from_rgb(251, 191, 36),
    Color32::from_rgb(96, 165, 250),
    Color32::from_rgb(251, 146, 60),
    Color32::from_rgb(167, 139, 250),
];

const BOLD_FAMILY: &str = "bold";

pub fn pad_color(id: u64) -> Color32 {
    PAD_COLORS[(id as usize) % PAD_COLORS.len()]
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD_FAMILY.into()))
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Pixels a button's background grows on hover / shrinks while pressed.
const HOVER_GROW: f32 = 1.0;
const PRESS_SINK: f32 = 2.0;
/// How much hand-drawn buttons scale down while pressed, and how fast.
const PRESS_SCALE: f32 = 0.9;
const PRESS_TIME: f32 = 0.08;

/// Smooth press scale (1.0 → `PRESS_SCALE`) for hand-drawn buttons, so they
/// sink like the regular ones.
pub fn press_scale(ui: &egui::Ui, resp: &egui::Response) -> f32 {
    let t = ui.ctx().animate_bool_with_time(resp.id.with("press"), resp.is_pointer_button_down_on(), PRESS_TIME);
    1.0 - (1.0 - PRESS_SCALE) * t
}

/// Inner padding of every dialog.
const MODAL_PADDING: i8 = 24;

/// A dialog with the app's card look and generous padding.
pub fn modal(id: &str) -> egui::Modal {
    egui::Modal::new(egui::Id::new(id)).frame(
        egui::Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(16)
            .inner_margin(egui::Margin::same(MODAL_PADDING))
            .shadow(egui::Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(120) }),
    )
}

/// Secondary action next to an accent/danger button, same height.
pub fn secondary_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(text).font(bold(14.0)))
        .corner_radius(10)
        .min_size(egui::vec2(0.0, 34.0))
}

const CHECK_SIZE: f32 = 18.0;
const CHECK_RADIUS: f32 = 3.0;
const CHECK_GAP: f32 = 9.0;

/// Square checkbox in the app's style. Pass "" for a bare box.
pub fn checkbox(ui: &mut egui::Ui, checked: &mut bool, text: &str) -> egui::Response {
    let galley = (!text.is_empty()).then(|| ui.painter().layout_no_wrap(text.to_owned(), regular(14.0), TEXT));
    let text_w = galley.as_ref().map_or(0.0, |g| CHECK_GAP + g.size().x);
    let text_h = galley.as_ref().map_or(0.0, |g| g.size().y);
    let size = egui::vec2(CHECK_SIZE + text_w, CHECK_SIZE.max(text_h));
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let mut resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }

    let on = ui.ctx().animate_bool_with_time(resp.id.with("check"), *checked, 0.12);
    let scale = press_scale(ui, &resp);
    let box_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + CHECK_SIZE / 2.0, rect.center().y),
        egui::vec2(CHECK_SIZE, CHECK_SIZE) * scale,
    );
    let painter = ui.painter();
    let (idle_fill, border) = if resp.hovered() { (CARD_HOVER, MUTED) } else { (BG, BORDER) };
    painter.rect_filled(box_rect, CHECK_RADIUS, idle_fill.lerp_to_gamma(ACCENT, on));
    painter.rect_stroke(
        box_rect,
        CHECK_RADIUS,
        Stroke::new(1.5_f32, border.lerp_to_gamma(ACCENT, on)),
        egui::StrokeKind::Inside,
    );
    if on > 0.0 {
        let (c, s) = (box_rect.center(), box_rect.width() / CHECK_SIZE);
        let tick = vec![c + egui::vec2(-4.5, 0.2) * s, c + egui::vec2(-1.3, 3.4) * s, c + egui::vec2(4.6, -3.4) * s];
        painter.add(egui::Shape::line(tick, Stroke::new(2.0_f32, Color32::WHITE.gamma_multiply(on))));
    }
    if let Some(galley) = galley {
        let pos = egui::pos2(rect.left() + CHECK_SIZE + CHECK_GAP, rect.center().y - galley.size().y / 2.0);
        painter.galley(pos, galley, TEXT);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *checked, text));
    resp
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    let mut v = Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = CARD;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_corner_radius = 14.into();
    v.menu_corner_radius = 10.into();
    v.selection.bg_fill = ACCENT.gamma_multiply(0.55);
    // Focus ring of text fields: accent instead of a hard white outline.
    v.selection.stroke = Stroke::new(1.5_f32, ACCENT);
    v.hyperlink_color = PAD_COLORS[1];
    v.slider_trailing_fill = true;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    let states = [
        (&mut v.widgets.inactive, CARD),
        (&mut v.widgets.hovered, CARD_HOVER),
        (&mut v.widgets.active, ACCENT),
        (&mut v.widgets.open, CARD_HOVER),
    ];
    for (w, fill) in states {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.corner_radius = 8.into();
        w.bg_stroke = Stroke::new(1.0_f32, BORDER);
        w.fg_stroke = Stroke::new(1.0_f32, TEXT);
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.7));
    // Click feedback on every button: grows slightly on hover, sinks when pressed.
    v.widgets.hovered.expansion = HOVER_GROW;
    v.widgets.active.expansion = -PRESS_SINK;
    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.slider_width = 170.0;
        // Breathing room for context menus, combo popups and tooltips.
        s.spacing.menu_margin = egui::Margin::same(10);
        s.spacing.window_margin = egui::Margin::same(16);
        s.spacing.menu_spacing = 4.0;
        // Scroll bars get their own lane (never over the content): a slim,
        // rounded handle with no track that brightens on hover and drag.
        s.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 6.0,
            handle_min_length: 28.0,
            bar_inner_margin: 6.0,
            bar_outer_margin: 0.0,
            foreground_color: true,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            dormant_handle_opacity: 0.18,
            active_handle_opacity: 0.35,
            interact_handle_opacity: 0.55,
            ..egui::style::ScrollStyle::solid()
        };
        s.text_styles = [
            (TextStyle::Small, regular(12.0)),
            (TextStyle::Body, regular(14.0)),
            (TextStyle::Button, regular(14.0)),
            (TextStyle::Heading, bold(20.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
    });
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let load = |file: &str| std::fs::read(format!("{windir}\\Fonts\\{file}")).ok();

    if let Some(bytes) = load("segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "segoe".into());
        }
    }
    // Windows symbol/emoji fonts as last-resort fallbacks for icons
    // (⏹ ⌨ ⟳ 🗑 🎧 …) that egui's bundled fonts don't cover.
    for (name, file) in [("segoe-sym", "seguisym.ttf"), ("segoe-emoji", "seguiemj.ttf")] {
        if let Some(bytes) = load(file) {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
                list.push(name.into());
            }
        }
    }
    let mut bold_list = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Some(bytes) = load("seguisb.ttf") {
        fonts.font_data.insert("segoe-sb".into(), Arc::new(FontData::from_owned(bytes)));
        bold_list.insert(0, "segoe-sb".into());
    }
    fonts.families.insert(FontFamily::Name(BOLD_FAMILY.into()), bold_list);
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every icon glyph used anywhere in the UI.
    const ICONS: &str = "◉⏹▶🔍🎧+⟳●⌨✏⌫🗑⚠↗—·→“”";

    #[test]
    fn all_icons_have_glyphs() {
        let ctx = egui::Context::default();
        install(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let missing: Vec<char> = ctx.fonts(|f| {
            ICONS
                .chars()
                .filter(|c| {
                    !f.has_glyphs(&regular(14.0), &c.to_string())
                        || !f.has_glyphs(&bold(14.0), &c.to_string())
                })
                .collect()
        });
        assert!(missing.is_empty(), "glyphs sem fonte: {missing:?}");
    }
}
