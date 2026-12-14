use eframe::egui::{self, Align, Align2, Layout, Margin, Panel, Rect, RichText, Sense, Ui};

use super::{widgets, Page};
use crate::{format, theme::T};

pub fn top(ui: &mut Ui, page: Page, icons: bool, query: &mut String) {
    Panel::top("top")
        .resizable(false)
        .exact_size(T.top)
        .show_separator_line(false)
        .frame(T.chrome().inner_margin(Margin::symmetric(T.pad, 0)))
        .show(ui, |ui| {
            let bounds = ui.max_rect();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                widgets::icon(ui, icons, '\u{e9d9}', T.accent_text);
                ui.label(T.label("VIGIL"));
                ui.separator();
                ui.label(T.strong(page.title(), T.title));
                ui.add_space(T.tight);
                ui.label(T.caption("Updated just now"));
                widgets::icon(ui, icons, '\u{e72c}', T.muted);
                if page == Page::Processes {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let edit = egui::TextEdit::singleline(query)
                            .hint_text(RichText::new("Search name or PID").color(T.faint))
                            .desired_width(T.search - T.icon_size - T.gap)
                            .background_color(T.raised)
                            .align(egui::Align2::LEFT_CENTER);
                        ui.add_sized([T.search - T.icon_size - T.gap, T.button], edit);
                        widgets::icon(ui, icons, '\u{e721}', T.muted);
                    });
                }
            });
            widgets::separator(
                ui,
                bounds.bottom() - T.hairline,
                bounds.left() - f32::from(T.pad),
                bounds.right() + f32::from(T.pad),
            );
        });
}

pub fn sidebar(ui: &mut Ui, page: &mut Page, icons: bool, host: &str, uptime: u64) {
    Panel::left("sidebar")
        .resizable(false)
        .exact_size(T.sidebar)
        .show_separator_line(false)
        .frame(T.chrome())
        .show(ui, |ui| {
            let rect = ui.max_rect();
            ui.painter().vline(
                rect.right() - T.hairline,
                rect.y_range(),
                T.stroke(T.border),
            );
            egui::Frame::new()
                .inner_margin(Margin::same(T.pad))
                .show(ui, |ui| {
                    ui.label(T.label("SYSTEM"));
                });
            ui.spacing_mut().item_spacing.y = 0.0;
            for item in [Page::Overview, Page::Processes, Page::Startup] {
                let (row, response) = ui
                    .allocate_exact_size(egui::vec2(T.sidebar - T.hairline, T.nav), Sense::click());
                let selected = *page == item;
                if selected || response.hovered() {
                    ui.painter().rect_filled(row, 0, T.raised);
                }
                if selected {
                    let stripe =
                        Rect::from_min_size(row.min, egui::vec2(T.selection, row.height()));
                    ui.painter().rect_filled(stripe, 0, T.accent);
                }
                let inset = f32::from(T.pad);
                let slot = row.shrink2(egui::vec2(inset, 0.0));
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(slot)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        widgets::icon(
                            ui,
                            icons,
                            item.icon(),
                            if selected { T.accent_text } else { T.muted },
                        );
                        ui.label(RichText::new(item.title()).color(if selected {
                            T.text
                        } else {
                            T.muted
                        }));
                    },
                );
                if response.clicked() {
                    *page = item;
                }
            }
            let footer = rect.shrink(f32::from(T.pad));
            let painter = ui.painter().with_clip_rect(footer);
            painter.text(
                footer.left_bottom(),
                Align2::LEFT_BOTTOM,
                format!("Up {}", format::duration(uptime)),
                egui::FontId::proportional(T.small),
                T.faint,
            );
            painter.text(
                footer.left_bottom() - egui::vec2(0.0, T.small + T.tight),
                Align2::LEFT_BOTTOM,
                host,
                egui::FontId::proportional(T.small),
                T.faint,
            );
        });
}
