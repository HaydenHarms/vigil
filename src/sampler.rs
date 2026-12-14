use std::collections::{HashMap, VecDeque};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use sysinfo::System;

use crate::win::RawProcess;

pub const HISTORY: usize = 60;
const SECOND: Duration = Duration::from_secs(1);
const WARMUP: Duration = Duration::from_millis(300);

#[derive(Clone, Default)]
pub struct Ring(VecDeque<f32>);

impl Ring {
    fn push(&mut self, value: f32) {
        if self.0.len() == HISTORY {
            self.0.pop_front();
        }
        self.0.push_back(value);
    }

    pub fn values(&self) -> impl ExactSizeIterator<Item = f32> + '_ {
        self.0.iter().copied()
    }
}

#[derive(Clone)]
pub struct Process {
    pub pid: u32,
    pub started: u64,
    pub name: String,
    pub cpu: f32,
    pub memory: u64,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub cpu: f32,
    pub cores: usize,
    pub used: u64,
    pub total: u64,
    pub count: usize,
    pub uptime: u64,
    pub cpu_history: Ring,
    pub memory_history: Ring,
    pub processes: Arc<Vec<Process>>,
    pub process_cpu_ready: bool,
}

impl Snapshot {
    pub fn memory_pct(&self) -> f32 {
        self.used as f32 / self.total.max(1) as f32 * 100.0
    }
}

pub enum Request {
    Visible(bool),
    End(Process),
}

pub struct Sampler {
    pub snapshot: Arc<Mutex<Snapshot>>,
    pub requests: mpsc::Sender<Request>,
    pub errors: mpsc::Receiver<String>,
}

impl Sampler {
    pub fn start(visible: bool) -> Self {
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let (requests, incoming) = mpsc::channel();
        let (errors, feedback) = mpsc::channel();
        let published = snapshot.clone();
        thread::spawn(move || sample(published, incoming, errors, visible));
        Self {
            snapshot,
            requests,
            errors: feedback,
        }
    }
}

fn sample(
    published: Arc<Mutex<Snapshot>>,
    incoming: mpsc::Receiver<Request>,
    errors: mpsc::Sender<String>,
    mut visible: bool,
) {
    let mut system = System::new();
    let mut snapshot = Snapshot {
        cores: crate::win::logical_cores(),
        ..Default::default()
    };
    let mut cpu_times = None;
    let mut global_due = Instant::now();
    let mut process_due = visible.then(Instant::now);
    let mut warmup = visible;
    let mut buffer = Vec::new();
    let mut cpu = CpuTracker::default();
    loop {
        let now = Instant::now();
        let global = now >= global_due;
        let full = process_due.is_some_and(|due| now >= due);
        if global {
            system.refresh_memory_specifics(sysinfo::MemoryRefreshKind::nothing().with_ram());
            if let Some(current) = crate::win::cpu_times() {
                if let Some(previous) = cpu_times.replace(current) {
                    snapshot.cpu = current.usage_since(previous);
                    snapshot.cpu_history.push(snapshot.cpu);
                }
            }
            snapshot.used = system.used_memory();
            snapshot.total = system.total_memory();
            snapshot.uptime = System::uptime();
            snapshot.count = crate::win::process_count();
            snapshot.memory_history.push(snapshot.memory_pct());
            global_due += SECOND;
            if global_due <= now {
                global_due = now + SECOND;
            }
            *published.lock().unwrap() = snapshot.clone();
        }
        if full {
            let raw = crate::win::processes(&mut buffer);
            snapshot.processes = Arc::new(cpu.update(raw, Instant::now(), snapshot.cores));
            snapshot.process_cpu_ready = !warmup;
            process_due = Some(Instant::now() + if warmup { WARMUP } else { SECOND });
            warmup = false;
            *published.lock().unwrap() = snapshot.clone();
        }
        let due = process_due.map_or(global_due, |time| time.min(global_due));
        match incoming.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Ok(Request::Visible(show)) if show != visible => {
                visible = show;
                process_due = show.then(Instant::now);
                warmup = show;
            }
            Ok(Request::End(target)) if visible => match crate::win::end_task(&target) {
                Ok(()) => process_due = Some(Instant::now()),
                Err(error) => {
                    let _ = errors.send(error);
                }
            },
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            _ => {}
        }
    }
}

/// Turns cumulative CPU times into per-interval percentages of the whole
/// machine, keyed by (pid, creation time) so a reused PID starts fresh.
#[derive(Default)]
struct CpuTracker {
    last: HashMap<(u32, u64), u64>,
    at: Option<Instant>,
}

impl CpuTracker {
    fn update(&mut self, raw: Vec<RawProcess>, now: Instant, cores: usize) -> Vec<Process> {
        let elapsed = self
            .at
            .replace(now)
            .map(|then| now.duration_since(then).as_nanos() as u64 / 100);
        let mut last = HashMap::with_capacity(raw.len());
        let processes = raw
            .into_iter()
            .filter(|p| p.pid != 0)
            .map(|p| {
                let key = (p.pid, p.created);
                let cpu = match (elapsed, self.last.get(&key)) {
                    (Some(ticks), Some(&before)) => {
                        cpu_percent(p.cpu_time.saturating_sub(before), ticks, cores)
                    }
                    _ => 0.0,
                };
                last.insert(key, p.cpu_time);
                Process {
                    pid: p.pid,
                    started: (p.created / 10_000_000).saturating_sub(11_644_473_600),
                    name: p.name,
                    cpu,
                    memory: p.private_ws,
                }
            })
            .collect();
        self.last = last;
        processes
    }
}

/// CPU used over an interval as a percentage of all cores.
fn cpu_percent(cpu_ticks: u64, elapsed_ticks: u64, cores: usize) -> f32 {
    let capacity = elapsed_ticks.saturating_mul(cores.max(1) as u64).max(1);
    (cpu_ticks as f64 / capacity as f64 * 100.0).min(100.0) as f32
}

pub fn critical(pid: u32, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    pid <= 4
        || pid == std::process::id()
        || matches!(
            name,
            "system"
                | "idle"
                | "system idle process"
                | "smss"
                | "csrss"
                | "wininit"
                | "winlogon"
                | "services"
                | "lsass"
                | "vigil"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(pid: u32, created: u64, cpu_time: u64) -> RawProcess {
        RawProcess {
            pid,
            name: format!("p{pid}"),
            created,
            cpu_time,
            private_ws: 0,
        }
    }

    #[test]
    fn cpu_percent_is_share_of_all_cores() {
        assert_eq!(cpu_percent(10_000_000, 10_000_000, 1), 100.0);
        assert_eq!(cpu_percent(10_000_000, 10_000_000, 8), 12.5);
        assert_eq!(cpu_percent(0, 0, 0), 0.0);
        assert_eq!(cpu_percent(50, 10, 1), 100.0);
    }

    #[test]
    fn tracker_uses_deltas_and_resets_reused_pids() {
        let mut tracker = CpuTracker::default();
        let start = Instant::now();
        let first = tracker.update(vec![raw(0, 1, 5), raw(8, 1, 100)], start, 2);
        assert_eq!(first.len(), 1, "the idle process is dropped");
        assert_eq!(first[0].cpu, 0.0, "no interval yet");
        let later = start + Duration::from_secs(1);
        let second = tracker.update(vec![raw(8, 1, 100 + 10_000_000), raw(9, 2, 7)], later, 2);
        assert_eq!(second[0].cpu, 50.0);
        assert_eq!(second[1].cpu, 0.0, "new process has no baseline");
        let reused = tracker.update(
            vec![raw(8, 3, 99_999_999)],
            later + Duration::from_secs(1),
            2,
        );
        assert_eq!(reused[0].cpu, 0.0, "same pid, new process");
    }

    #[test]
    fn ring_retains_latest_in_order() {
        let mut ring = Ring::default();
        for i in 0..65 {
            ring.push(i as f32);
        }
        assert_eq!(
            ring.values().collect::<Vec<_>>(),
            (5..65).map(|i| i as f32).collect::<Vec<_>>()
        );
    }

    #[test]
    fn protects_critical_names_case_insensitively_and_own_pid() {
        assert!(critical(100_000, "CSRSS.EXE"));
        assert!(critical(std::process::id(), "other"));
        assert!(critical(4, "other"));
        assert!(!critical(100_000, "lsass-helper.exe"));
    }
}
