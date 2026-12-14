use std::cmp::Ordering;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Align2, FontId, Layout, Pos2, Rect, RichText, Sense, Ui};

use super::widgets;
use crate::{
    format,
    sampler::{critical, Process, Request, Sampler, Snapshot},
    theme::T,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Name,
    Pid,
    Cpu,
    Memory,
}

impl Column {
    const ALL: [Self; 4] = [Self::Name, Self::Pid, Self::Cpu, Self::Memory];

    fn label(self) -> &'static str {
        match self {
            Self::Name => "NAME",
            Self::Pid => "PID",
            Self::Cpu => "CPU",
            Self::Memory => "MEMORY",
        }
    }

    fn compare(self, a: &Process, b: &Process) -> Ordering {
        match self {
            Self::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            Self::Pid => a.pid.cmp(&b.pid),
            Self::Cpu => a.cpu.total_cmp(&b.cpu),
            Self::Memory => a.memory.cmp(&b.memory),
        }
    }
}

struct Sort {
    by: Column,
    descending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            by: Column::Cpu,
            descending: true,
        }
    }
}

impl Sort {
    fn select(&mut self, column: Column) {
        self.descending = if self.by == column {
            !self.descending
        } else {
            matches!(column, Column::Cpu | Column::Memory)
        };
        self.by = column;
    }

    fn rows<'a>(&self, processes: &'a [Process], query: &str) -> Vec<&'a Process> {
        let query = query.trim().to_lowercase();
        let mut rows: Vec<_> = processes
            .iter()
            .filter(|p| {
                query.is_empty()
                    || p.name.to_lowercase().contains(&query)
                    || p.pid.to_string().contains(&query)
            })
            .collect();
        rows.sort_unstable_by(|a, b| {
            let order = self.by.compare(a, b);
            (if self.descending {
                order.reverse()
            } else {
                order
            })
            .then_with(|| a.pid.cmp(&b.pid))
        });
        rows
    }
}

#[derive(Default)]
pub struct State {
    pub query: String,
    sort: Sort,
    selected: Option<(u32, u64)>,
    feedback: Option<(String, Instant)>,
}

impl State {
    pub fn show(&mut self, ui: &mut Ui, snapshot: &Snapshot, sampler: &Sampler) {
        for error in sampler.errors.try_iter() {
            self.feedback = Some((error, Instant::now()));
        }
        if self
            .feedback
            .as_ref()
            .is_some_and(|(_, since)| since.elapsed() >= Duration::from_secs(4))
        {
            self.feedback = None;
        }
        let selected = snapshot
            .processes
            .iter()
            .find(|p| self.selected == Some((p.pid, p.started)));
        if selected.is_none() {
            self.selected = None;
        }
        let mut end =
            ui.input(|i| i.key_pressed(egui::Key::Delete)) && !ui.ctx().text_edit_focused();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} processes", snapshot.count)).color(T.muted));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let fill = if selected.is_some() {
                    T.danger_fill
                } else {
                    T.surface
                };
                let color = if selected.is_some() { T.text } else { T.danger };
                let button = egui::Button::new(RichText::new("End task").color(color)).fill(fill);
                end |= ui.add_enabled(selected.is_some(), button).clicked();
                if let Some(process) = selected {
                    widgets::clipped(ui, &process.name);
                }
            });
        });
        if end {
            if let Some(process) = selected {
                if critical(process.pid, &process.name) {
                    self.feedback = Some(("Vigil protects this process.".into(), Instant::now()));
                } else {
                    let _ = sampler.requests.send(Request::End(process.clone()));
                }
            }
        }
        if let Some((message, _)) = &self.feedback {
            ui.label(RichText::new(message).color(T.danger));
            ui.ctx().request_repaint_after(Duration::from_secs(4));
        }
        ui.add_space(T.tight);
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width();
        let (head, _) = ui.allocate_exact_size(egui::vec2(width, T.row), Sense::hover());
        ui.painter().rect_filled(head, T.radius, T.surface);
        for (column, rect) in Column::ALL.into_iter().zip(cells(head)) {
            let response = ui.interact(rect, ui.scope_id().with(column.label()), Sense::click());
            let label = if self.sort.by == column {
                format!(
                    "{} {}",
                    column.label(),
                    if self.sort.descending { "▼" } else { "▲" }
                )
            } else {
                column.label().into()
            };
            ui.painter().text(
                rect.left_center(),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(T.small),
                if response.hovered() { T.text } else { T.muted },
            );
            if response.clicked() {
                self.sort.select(column);
            }
        }
        widgets::separator(ui, head.bottom(), head.left(), head.right());
        let rows = self.sort.rows(&snapshot.processes, &self.query);
        if rows.is_empty() {
            ui.add_space(T.gap);
            ui.label(
                RichText::new(if self.query.trim().is_empty() {
                    "Waiting for process data…"
                } else {
                    "No matching processes"
                })
                .color(T.muted),
            );
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, T.row, rows.len(), |ui, range| {
                for &process in &rows[range] {
                    let key = (process.pid, process.started);
                    let (row, _) = ui.allocate_exact_size(egui::vec2(width, T.row), Sense::hover());
                    let response = ui.interact(row, ui.scope_id().with(key), Sense::click());
                    let selected = self.selected == Some(key);
                    if selected || response.hovered() {
                        ui.painter().rect_filled(
                            row,
                            0,
                            if selected { T.accent_tint } else { T.raised },
                        );
                    }
                    if selected {
                        ui.painter().rect_filled(
                            Rect::from_min_size(row.min, egui::vec2(T.selection, T.row)),
                            0,
                            T.accent,
                        );
                    }
                    if response.clicked() {
                        self.selected = Some(key);
                    }
                    let [name, pid, cpu, mem] = cells(row);
                    let font = FontId::proportional(T.body);
                    ui.painter().with_clip_rect(name).text(
                        name.left_center(),
                        Align2::LEFT_CENTER,
                        &process.name,
                        font.clone(),
                        T.text,
                    );
                    ui.painter().text(
                        pid.left_center(),
                        Align2::LEFT_CENTER,
                        process.pid,
                        font,
                        T.muted,
                    );
                    usage(
                        ui,
                        cpu,
                        format::percent(process.cpu),
                        process.cpu / 100.0,
                        process.cpu > 50.0,
                    );
                    usage(
                        ui,
                        mem,
                        format::bytes(process.memory),
                        process.memory as f32 / snapshot.total.max(1) as f32,
                        false,
                    );
                    widgets::separator(ui, row.bottom() - T.hairline, row.left(), row.right());
                }
            });
    }
}

fn cells(row: Rect) -> [Rect; 4] {
    let pad = f32::from(T.pad);
    let right = row.right() - pad;
    let memory = right - T.usage_width;
    let cpu = memory - T.usage_width;
    let pid = cpu - T.pid_width;
    let cell = |left, right| {
        Rect::from_min_max(Pos2::new(left, row.top()), Pos2::new(right, row.bottom()))
    };
    [
        cell(row.left() + pad, pid - pad),
        cell(pid, cpu - pad),
        cell(cpu, memory - pad),
        cell(memory, right),
    ]
}

fn usage(ui: &Ui, cell: Rect, label: String, fraction: f32, warning: bool) {
    let (color, tint) = if warning {
        (T.warning, T.warning_tint)
    } else {
        (T.accent, T.accent_tint)
    };
    let y = cell.bottom() - T.tight - T.bar;
    ui.painter().text(
        Pos2::new(cell.right(), y),
        Align2::RIGHT_BOTTOM,
        label,
        FontId::proportional(T.small),
        T.text,
    );
    let bar = Rect::from_min_size(Pos2::new(cell.left(), y), egui::vec2(cell.width(), T.bar));
    ui.painter().rect_filled(bar, 0, tint);
    ui.painter().rect_filled(
        Rect::from_min_size(
            bar.min,
            egui::vec2(bar.width() * fraction.clamp(0.0, 1.0), T.bar),
        ),
        0,
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> [Process; 3] {
        [
            Process {
                pid: 42,
                started: 1,
                name: "Explorer.exe".into(),
                cpu: 1.1,
                memory: 300,
            },
            Process {
                pid: 124,
                started: 1,
                name: "alpha".into(),
                cpu: 10.0,
                memory: 20,
            },
            Process {
                pid: 90,
                started: 1,
                name: "Beta".into(),
                cpu: 10.0,
                memory: 100,
            },
        ]
    }

    #[test]
    fn filters_by_name_or_pid_and_uses_stable_tie_breaker() {
        let processes = fixture();
        let sort = Sort::default();
        let ids = |query| {
            sort.rows(&processes, query)
                .iter()
                .map(|p| p.pid)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(""), [90, 124, 42]);
        assert_eq!(ids(" EXPLORER "), [42]);
        assert_eq!(ids("24"), [124]);
        assert!(ids("nope").is_empty());
    }

    #[test]
    fn toggles_direction_and_sorts_each_column() {
        let processes = fixture();
        let mut sort = Sort::default();
        sort.select(Column::Cpu);
        assert_eq!(sort.rows(&processes, "")[0].pid, 42);
        sort.select(Column::Memory);
        assert_eq!(sort.rows(&processes, "")[0].pid, 42);
        sort.select(Column::Name);
        assert_eq!(sort.rows(&processes, "")[0].pid, 124);
        sort.select(Column::Pid);
        assert_eq!(sort.rows(&processes, "")[0].pid, 42);
    }
}
