use eframe::egui::{self, Color32, Frame, Margin, RichText, Ui};

use crate::theme::T;

pub fn icon(ui: &mut Ui, available: bool, glyph: char, color: Color32) {
    if available {
        ui.label(T.icon(glyph, color));
    }
}

pub fn tag(ui: &mut Ui, text: &str, color: Color32, fill: Color32) {
    Frame::new()
        .fill(fill)
        .corner_radius(T.tag_radius)
        .inner_margin(Margin::symmetric(T.tag_pad, 0))
        .show(ui, |ui| {
            ui.spacing_mut().interact_size.y = T.tag_height;
            ui.label(RichText::new(text).size(T.small).color(color))
        });
}

pub fn separator(ui: &mut Ui, y: f32, left: f32, right: f32) {
    ui.painter().hline(left..=right, y, T.stroke(T.border));
}

pub fn clipped(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Label::new(text).truncate())
}

/// The Vigil logo (same ring as the tray and exe icon), drawn crisply at `size`.
pub fn logo(ui: &mut Ui, size: f32) {
    use crate::logo::{FILL, INNER, OUTER, RING};
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter();
    let color = |c: [u8; 4]| egui::Color32::from_rgb(c[0], c[1], c[2]);
    painter.circle_filled(rect.center(), OUTER * size, color(RING));
    painter.circle_filled(rect.center(), INNER * size, color(FILL));
}
