use eframe::egui::{
    self, Align, Align2, FontId, Layout, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui,
};

use super::widgets;
use crate::{
    format,
    sampler::{Ring, Snapshot, HISTORY},
    theme::T,
};

pub fn show(ui: &mut Ui, snapshot: &Snapshot, icons: bool) {
    let cpu = format::percent(snapshot.cpu);
    let memory = format::percent(snapshot.memory_pct());
    let metrics = [
        (
            "CPU",
            '\u{e950}',
            cpu.clone(),
            format!("{} logical cores", snapshot.cores),
            snapshot.cpu > 85.0,
        ),
        (
            "MEMORY",
            '\u{e964}',
            memory.clone(),
            format!(
                "{} of {}",
                format::bytes(snapshot.used),
                format::bytes(snapshot.total)
            ),
            false,
        ),
        (
            "PROCESSES",
            '\u{e9d9}',
            snapshot.count.to_string(),
            format!("{} running", snapshot.count),
            false,
        ),
        (
            "UPTIME",
            '\u{e916}',
            format::duration(snapshot.uptime),
            crate::win::boot_caption(snapshot.uptime),
            false,
        ),
    ];
    ui.columns(metrics.len(), |columns| {
        for (ui, (label, glyph, value, caption, warning)) in columns.iter_mut().zip(metrics) {
            T.card(T.surface).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    widgets::icon(ui, icons, glyph, T.accent_text);
                    ui.label(T.label(label));
                });
                ui.label(
                    T.strong(value, T.kpi)
                        .color(if warning { T.warning } else { T.text }),
                );
                widgets::clipped(ui, T.caption(caption));
            });
        }
    });
    ui.add_space(T.gap);
    ui.columns(2, |columns| {
        graph(&mut columns[0], "CPU USAGE", cpu, &snapshot.cpu_history);
        graph(
            &mut columns[1],
            "MEMORY USAGE",
            memory,
            &snapshot.memory_history,
        );
    });
}

fn graph(ui: &mut Ui, label: &str, value: String, history: &Ring) {
    T.card(T.surface).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(T.label(label));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(T.strong(value, T.body).color(T.accent_text));
            });
        });
        ui.add_space(T.gap);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), T.graph_height),
            Sense::hover(),
        );
        let plot = Rect::from_min_max(rect.min, rect.max - egui::vec2(0.0, T.small + T.gap));
        let painter = ui.painter();
        for level in [0.25, 0.5, 0.75] {
            let y = plot.bottom() - plot.height() * level;
            painter.hline(plot.x_range(), y, T.stroke(T.border));
        }
        painter.hline(plot.x_range(), plot.bottom(), T.stroke(T.border));
        let values = history.values();
        let offset = HISTORY - values.len();
        let points: Vec<_> = values
            .enumerate()
            .map(|(index, value)| {
                let x = plot.left() + plot.width() * (offset + index) as f32 / (HISTORY - 1) as f32;
                let y = plot.bottom() - plot.height() * (value / 100.0).clamp(0.0, 1.0);
                Pos2::new(x, y)
            })
            .collect();
        let mut area = Mesh::default();
        for pair in points.windows(2) {
            let first = area.vertices.len() as u32;
            for point in [
                pair[0],
                pair[1],
                Pos2::new(pair[1].x, plot.bottom()),
                Pos2::new(pair[0].x, plot.bottom()),
            ] {
                area.colored_vertex(point, T.accent.gamma_multiply(T.graph_alpha));
            }
            area.add_triangle(first, first + 1, first + 2);
            area.add_triangle(first, first + 2, first + 3);
        }
        painter.add(Shape::mesh(area));
        if points.len() >= 2 {
            painter.add(Shape::line(points, Stroke::new(T.graph_line, T.accent)));
        }
        let font = FontId::proportional(T.small);
        painter.text(
            rect.left_bottom(),
            Align2::LEFT_BOTTOM,
            "60 s ago",
            font.clone(),
            T.faint,
        );
        painter.text(
            rect.right_bottom(),
            Align2::RIGHT_BOTTOM,
            "Now",
            font,
            T.faint,
        );
    });
}
