use eframe::egui::{self, Align, Layout, RichText, Ui};

use super::widgets;
use crate::{startup_apps::Entry, theme::T};

pub fn show(ui: &mut Ui, entries: &mut [Entry], errors: &[String]) {
    let enabled = entries.iter().filter(|entry| entry.enabled).count();
    let totals = [
        ("TOTAL", entries.len(), T.accent_tint, T.accent_text),
        ("ENABLED", enabled, T.surface, T.success),
        ("DISABLED", entries.len() - enabled, T.surface, T.muted),
    ];
    ui.columns(totals.len(), |columns| {
        for (ui, (label, value, fill, color)) in columns.iter_mut().zip(totals) {
            T.card(fill).show(ui, |ui| {
                ui.set_min_height(T.tile_height - f32::from(T.pad));
                ui.vertical_centered(|ui| {
                    ui.label(T.label(label).color(color));
                    ui.label(T.strong(value.to_string(), T.title).color(color));
                });
            });
        }
    });
    ui.add_space(T.gap);
    for error in errors {
        ui.label(RichText::new(error).color(T.danger));
    }
    if entries.is_empty() && errors.is_empty() {
        ui.label(RichText::new("No startup apps found.").color(T.muted));
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for entry in entries {
                card(ui, entry);
                ui.add_space(T.tight);
            }
        });
}

fn card(ui: &mut Ui, entry: &mut Entry) {
    T.card(T.surface).show(ui, |ui| {
        ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
            let label = if entry.enabled { "Disable" } else { "Enable" };
            let button = egui::Button::new(label)
                .fill(T.surface)
                .stroke(T.stroke(T.border));
            if ui.add_sized([T.startup_button, T.button], button).clicked() {
                entry.toggle();
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.horizontal(|ui| {
                    let (status, color, fill) = if entry.enabled {
                        ("Enabled", T.success, T.success_tint)
                    } else {
                        ("Disabled", T.muted, T.raised)
                    };
                    // Reserve room for the tag when an entry has a long display name.
                    let width = (ui.available_width() - T.startup_button).max(0.0);
                    ui.scope(|ui| {
                        ui.set_max_width(width);
                        widgets::clipped(ui, T.strong(&entry.name, T.body))
                            .on_hover_text(&entry.name);
                    });
                    widgets::tag(ui, status, color, fill);
                });
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(T.source_width);
                        ui.label(T.label("SOURCE").color(T.faint));
                        widgets::clipped(ui, entry.label());
                    });
                    ui.vertical(|ui| {
                        ui.label(T.label("COMMAND").color(T.faint));
                        widgets::clipped(ui, &entry.command).on_hover_text(&entry.command);
                    });
                });
                if let Some(error) = &entry.error {
                    ui.label(RichText::new(error).color(T.danger));
                }
            });
        });
    });
}
