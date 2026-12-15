use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, Ui};

use super::widgets;
use crate::{
    disks::{self, Drive, Entry, Kind, Scanner},
    format,
    theme::T,
};

#[derive(Default)]
pub struct State {
    scanner: Scanner,
    selected: Option<String>,
}

impl State {
    /// True once every plugged-in drive has answered at least once.
    pub fn ready(&self) -> bool {
        self.scanner.complete()
    }

    pub fn show(&mut self, ui: &mut Ui, icons: bool) {
        self.scanner.poll(ui.ctx());
        let selected = &mut self.selected;
        self.scanner.with(|entries| {
            totals(ui, entries);
            ui.add_space(T.gap);
            if entries.is_empty() {
                ui.label(RichText::new("No drives found.").color(T.muted));
                return;
            }
            let roots: Vec<&str> = entries.iter().map(root).collect();
            if !selected.as_deref().is_some_and(|s| roots.contains(&s)) {
                *selected = Some(roots[0].to_owned());
            }
            let height = ui.available_height();
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(T.drive_list, height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("drives")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for entry in entries {
                                    let is_selected = selected.as_deref() == Some(root(entry));
                                    if card(ui, entry, is_selected, icons).clicked() {
                                        *selected = Some(root(entry).to_owned());
                                    }
                                    ui.add_space(T.tight);
                                }
                            });
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("details")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if let Some(entry) = entries
                                    .iter()
                                    .find(|e| selected.as_deref() == Some(root(e)))
                                {
                                    inspector(ui, entry, icons);
                                }
                            });
                    },
                );
            });
        });
    }
}

fn root<'a>(entry: &Entry<'a>) -> &'a str {
    match entry {
        Entry::Ready(drive) => &drive.root,
        Entry::Pending(root) | Entry::Stuck(root) => root,
    }
}

fn totals(ui: &mut Ui, entries: &[Entry<'_>]) {
    let drives = entries.iter().filter_map(|entry| match entry {
        Entry::Ready(drive) if drive.ready => Some(*drive),
        _ => None,
    });
    let (total, free) = drives.fold((0, 0), |(total, free), drive| {
        (total + drive.total, free + drive.free)
    });
    let external = entries
        .iter()
        .filter(|entry| matches!(entry, Entry::Ready(drive) if drive.external()))
        .count();
    let tiles = [
        (
            "DRIVES",
            entries.len().to_string(),
            T.accent_tint,
            T.accent_text,
        ),
        ("CAPACITY", format::bytes(total), T.surface, T.text),
        ("FREE", format::bytes(free), T.surface, T.success),
        ("EXTERNAL", external.to_string(), T.surface, T.muted),
    ];
    ui.columns(tiles.len(), |columns| {
        for (ui, (label, value, fill, color)) in columns.iter_mut().zip(tiles) {
            T.card(fill).show(ui, |ui| {
                ui.set_min_height(T.tile_height - f32::from(T.pad));
                ui.vertical_centered(|ui| {
                    ui.label(T.label(label).color(color));
                    ui.label(T.strong(value, T.title).color(color));
                });
            });
        }
    });
}

fn glyph(drive: Option<&Drive>) -> char {
    match drive {
        Some(drive) if drive.kind == Kind::Network => '\u{e8ce}',
        Some(drive) if drive.external() => '\u{e88e}',
        _ => '\u{eda2}',
    }
}

fn usage_color(fraction: f32) -> Color32 {
    if fraction >= 0.95 {
        T.danger
    } else if fraction >= 0.85 {
        T.warning
    } else {
        T.accent
    }
}

fn bar(ui: &mut Ui, fraction: f32, height: f32) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 1, T.raised);
    let fill = Rect::from_min_size(
        rect.min,
        egui::vec2(rect.width() * fraction.clamp(0.0, 1.0), rect.height()),
    );
    painter.rect_filled(fill, 1, usage_color(fraction));
}

fn card(ui: &mut Ui, entry: &Entry<'_>, selected: bool, icons: bool) -> egui::Response {
    let drive = match entry {
        Entry::Ready(drive) => Some(*drive),
        _ => None,
    };
    let frame = T
        .card(if selected { T.raised } else { T.surface })
        .stroke(T.stroke(if selected { T.accent } else { T.border }));
    let response = frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::icon(
                    ui,
                    icons,
                    glyph(drive),
                    if selected { T.accent_text } else { T.muted },
                );
                let title = drive.map_or_else(|| root(entry).to_owned(), Drive::title);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    match entry {
                        Entry::Ready(drive) => {
                            if let Some(media) = drive.media() {
                                widgets::tag(ui, media, T.muted, T.bg);
                            }
                            widgets::tag(ui, drive.kind_name(), T.accent_text, T.accent_tint);
                        }
                        Entry::Pending(_) => widgets::tag(ui, "Reading", T.muted, T.raised),
                        Entry::Stuck(_) => {
                            widgets::tag(ui, "Not responding", T.warning, T.warning_tint)
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        widgets::clipped(ui, T.strong(title, T.body));
                    });
                });
            });
            ui.add_space(T.tight);
            match drive {
                Some(drive) if drive.ready && drive.total > 0 => {
                    bar(ui, drive.used_fraction(), T.drive_bar);
                    ui.horizontal(|ui| {
                        ui.label(T.caption(format!(
                            "{} free of {}",
                            format::bytes(drive.free),
                            format::bytes(drive.total)
                        )));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(T.caption(format::percent(drive.used_fraction() * 100.0)));
                        });
                    });
                }
                Some(_) => {
                    ui.label(T.caption("No media"));
                }
                None if matches!(entry, Entry::Stuck(_)) => {
                    ui.label(T.caption("Windows is still waiting on this drive"));
                }
                None => {
                    ui.label(T.caption("Reading drive…"));
                }
            }
        })
        .response;
    let response = response.interact(Sense::click());
    if response.hovered() && !selected {
        ui.painter().rect_stroke(
            response.rect,
            T.radius,
            T.stroke(T.faint),
            egui::StrokeKind::Inside,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn inspector(ui: &mut Ui, entry: &Entry<'_>, icons: bool) {
    let drive = match entry {
        Entry::Ready(drive) => *drive,
        Entry::Pending(root) => {
            T.card(T.surface).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(T.strong(*root, T.title));
                ui.label(RichText::new("Reading drive…").color(T.muted));
            });
            return;
        }
        Entry::Stuck(root) => {
            T.card(T.surface).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(T.strong(*root, T.title));
                    widgets::tag(ui, "Not responding", T.warning, T.warning_tint);
                });
                ui.label(
                    RichText::new(
                        "Windows has been waiting on this drive for a while. \
                         It may be asleep, busy, or failing. If it is an external \
                         drive and the system feels slow, unplugging it usually helps.",
                    )
                    .color(T.muted),
                );
            });
            return;
        }
    };

    T.card(T.surface).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            widgets::icon(ui, icons, glyph(Some(drive)), T.accent_text);
            ui.label(T.strong(drive.title(), T.title));
            widgets::tag(ui, drive.kind_name(), T.accent_text, T.accent_tint);
            if let Some(media) = drive.media() {
                widgets::tag(ui, media, T.muted, T.raised);
            }
            if let Some(bus) = drive.bus() {
                widgets::tag(ui, bus, T.muted, T.raised);
            }
            if drive.ready {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = egui::Button::new("Open")
                        .fill(T.surface)
                        .stroke(T.stroke(T.border));
                    if ui.add_sized([T.startup_button, T.button], button).clicked() {
                        crate::win::open_in_explorer(&drive.root);
                    }
                });
            }
        });
        if drive.ready && drive.total > 0 {
            ui.add_space(T.gap);
            bar(ui, drive.used_fraction(), T.drive_bar * 2.0);
            ui.add_space(T.tight);
            ui.columns(3, |columns| {
                let stats = [
                    ("USED", drive.used(), usage_color(drive.used_fraction())),
                    ("FREE", drive.free, T.success),
                    ("CAPACITY", drive.total, T.text),
                ];
                for (ui, (label, value, color)) in columns.iter_mut().zip(stats) {
                    ui.label(T.label(label));
                    ui.label(T.strong(format::bytes(value), T.kpi).color(color));
                    ui.label(T.caption(format!("{} bytes", format::grouped(value))));
                }
            });
        } else if !drive.ready {
            ui.label(RichText::new("No media in this drive.").color(T.muted));
        }
    });
    ui.add_space(T.gap);

    let yes_no = |value: bool| if value { "Yes" } else { "No" }.to_owned();
    let mut volume = vec![
        ("Mount point", drive.root.clone()),
        ("Label", or_dash(&drive.label)),
        ("File system", or_dash(&drive.file_system)),
    ];
    if let Some(cluster) = drive.cluster {
        volume.push(("Cluster size", format::bytes(u64::from(cluster))));
    }
    if let Some(serial) = drive.serial {
        volume.push(("Serial number", disks::serial(serial)));
    }
    if let Some(id) = &drive.volume_id {
        volume.push(("Volume ID", id.clone()));
    }
    if drive.ready {
        volume.push(("Max file name", format!("{} characters", drive.max_name)));
        if drive.available != drive.free {
            volume.push(("Free to you", format::bytes(drive.available)));
        }
    }
    section(ui, "VOLUME", &volume);

    let mut device = Vec::new();
    if let Some(model) = drive.model() {
        device.push(("Model", model));
    }
    if let Some(info) = &drive.device {
        if !info.revision.is_empty() {
            device.push(("Firmware", info.revision.clone()));
        }
    }
    if let Some(bus) = drive.bus() {
        device.push(("Connection", bus.to_owned()));
    }
    if let Some(media) = drive.media() {
        device.push((
            "Media",
            if media == "SSD" {
                "Solid state (SSD)"
            } else {
                "Hard disk (HDD)"
            }
            .to_owned(),
        ));
    }
    if let Some(info) = &drive.device {
        device.push(("Removable media", yes_no(info.removable_media)));
    }
    if let Some((disk, partition)) = drive.disk_number {
        device.push(("Location", format!("Disk {disk}, partition {partition}")));
    }
    if let Some(partition) = drive.partition {
        device.push((
            "Partition style",
            if partition.gpt { "GPT" } else { "MBR" }.to_owned(),
        ));
        device.push(("Partition size", format::bytes(partition.length)));
        device.push(("Partition offset", format::bytes(partition.offset)));
    }
    if !device.is_empty() {
        ui.add_space(T.gap);
        section(ui, "DEVICE", &device);
    }

    if drive.ready {
        let flag = |bit: u32| drive.flags & bit != 0;
        let features = vec![
            ("Read-only", yes_no(flag(disks::READ_ONLY))),
            (
                "Compression",
                if flag(disks::COMPRESSED) {
                    "Whole volume compressed"
                } else if flag(disks::COMPRESSION) {
                    "Supported"
                } else {
                    "Not supported"
                }
                .to_owned(),
            ),
            (
                "File encryption",
                if flag(disks::ENCRYPTION) {
                    "Supported"
                } else {
                    "Not supported"
                }
                .to_owned(),
            ),
            ("Case-sensitive names", yes_no(flag(disks::CASE_SENSITIVE))),
        ];
        ui.add_space(T.gap);
        section(ui, "FEATURES", &features);
    }
}

fn or_dash(value: &str) -> String {
    if value.is_empty() {
        "—".to_owned()
    } else {
        value.to_owned()
    }
}

fn section(ui: &mut Ui, title: &str, rows: &[(&str, String)]) {
    T.card(T.surface).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(T.label(title));
        ui.add_space(T.tight);
        for (index, (key, value)) in rows.iter().enumerate() {
            if index > 0 {
                let y = ui.cursor().top();
                widgets::separator(ui, y, ui.max_rect().left(), ui.max_rect().right());
            }
            ui.horizontal(|ui| {
                ui.set_min_height(T.row);
                ui.scope(|ui| {
                    ui.set_width(T.key_width);
                    ui.label(RichText::new(*key).color(T.muted));
                });
                widgets::clipped(ui, value.as_str()).on_hover_text(value.as_str());
            });
        }
    });
}
