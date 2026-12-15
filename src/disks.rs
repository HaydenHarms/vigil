//! Drives that are plugged in right now, and what Windows knows about each.
//!
//! Every drive is queried on its own short-lived thread. A sick or sleeping
//! drive (like a hung USB SSD) can block a volume query for a long time; that
//! must never stall the UI or the other drives, so a slow drive just shows as
//! "Not responding" until its query returns.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

const REFRESH: Duration = Duration::from_secs(3);
const STUCK: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Fixed,
    Removable,
    Network,
    Optical,
    Ram,
    Unknown,
}

#[derive(Clone, Debug, Default)]
pub struct Device {
    pub vendor: String,
    pub product: String,
    pub revision: String,
    pub bus: Option<i32>,
    pub removable_media: bool,
    /// `Some(true)` when the disk has no seek penalty (an SSD).
    pub solid_state: Option<bool>,
}

#[derive(Clone, Copy, Debug)]
pub struct Partition {
    pub gpt: bool,
    pub offset: u64,
    pub length: u64,
}

#[derive(Clone, Debug)]
pub struct Drive {
    /// Root path, e.g. `C:\`.
    pub root: String,
    pub kind: Kind,
    /// False when there is no media (empty card reader or disc drive) or the
    /// volume could not be read.
    pub ready: bool,
    pub label: String,
    pub file_system: String,
    pub serial: Option<u32>,
    pub max_name: u32,
    pub flags: u32,
    pub total: u64,
    pub free: u64,
    pub available: u64,
    pub cluster: Option<u32>,
    pub volume_id: Option<String>,
    pub device: Option<Device>,
    pub disk_number: Option<(u32, u32)>,
    pub partition: Option<Partition>,
}

// GetVolumeInformationW flags.
pub const CASE_SENSITIVE: u32 = 0x0000_0001;
pub const COMPRESSION: u32 = 0x0000_0010;
pub const COMPRESSED: u32 = 0x0000_8000;
pub const ENCRYPTION: u32 = 0x0002_0000;
pub const READ_ONLY: u32 = 0x0008_0000;

impl Drive {
    pub fn letter(&self) -> &str {
        self.root.trim_end_matches('\\')
    }

    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }

    pub fn used_fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            self.used() as f32 / self.total as f32
        }
    }

    pub fn external(&self) -> bool {
        self.kind == Kind::Removable
            || self.device.as_ref().is_some_and(|device| {
                device.removable_media || device.bus == Some(BUS_USB) || device.bus == Some(BUS_SD)
            })
    }

    /// "Windows (C:)", or a description when the volume has no label.
    pub fn title(&self) -> String {
        let name = if !self.label.is_empty() {
            self.label.as_str()
        } else {
            match self.kind {
                Kind::Fixed if self.external() => "External drive",
                Kind::Fixed => "Local disk",
                Kind::Removable => "Removable drive",
                Kind::Network => "Network drive",
                Kind::Optical => "Disc drive",
                Kind::Ram => "RAM disk",
                Kind::Unknown => "Drive",
            }
        };
        format!("{name} ({})", self.letter())
    }

    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            Kind::Fixed if self.external() => "External",
            Kind::Fixed => "Local",
            Kind::Removable => "Removable",
            Kind::Network => "Network",
            Kind::Optical => "Optical",
            Kind::Ram => "RAM disk",
            Kind::Unknown => "Unknown",
        }
    }

    pub fn media(&self) -> Option<&'static str> {
        let device = self.device.as_ref()?;
        if device.bus == Some(BUS_NVME) {
            return Some("SSD");
        }
        device
            .solid_state
            .map(|solid| if solid { "SSD" } else { "HDD" })
    }

    pub fn bus(&self) -> Option<&'static str> {
        self.device
            .as_ref()
            .and_then(|device| device.bus)
            .map(bus_name)
    }

    pub fn model(&self) -> Option<String> {
        let device = self.device.as_ref()?;
        let model = [device.vendor.as_str(), device.product.as_str()]
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        (!model.is_empty()).then_some(model)
    }
}

pub const BUS_USB: i32 = 7;
pub const BUS_SD: i32 = 12;
pub const BUS_NVME: i32 = 17;

pub fn bus_name(bus: i32) -> &'static str {
    match bus {
        1 => "SCSI",
        2 => "ATAPI",
        3 => "ATA",
        4 => "IEEE 1394",
        5 => "SSA",
        6 => "Fibre Channel",
        7 => "USB",
        8 => "RAID",
        9 => "iSCSI",
        10 => "SAS",
        11 => "SATA",
        12 => "SD",
        13 => "MMC",
        14 => "Virtual",
        15 => "File-backed virtual",
        16 => "Storage Spaces",
        17 => "NVMe",
        18 => "SCM",
        19 => "UFS",
        _ => "Unknown",
    }
}

/// `1234ABCD` → `1234-ABCD`, the way `vol` prints it.
pub fn serial(value: u32) -> String {
    format!("{:04X}-{:04X}", value >> 16, value & 0xFFFF)
}

pub enum Entry<'a> {
    Ready(&'a Drive),
    /// Still waiting on the first answer from this drive.
    Pending(&'a str),
    /// The query has been running too long; the drive may be hung.
    Stuck(&'a str),
}

#[derive(Default)]
struct Shared {
    results: HashMap<String, Drive>,
    running: HashMap<String, Instant>,
}

#[derive(Default)]
pub struct Scanner {
    roots: Vec<String>,
    shared: Arc<Mutex<Shared>>,
    last: Option<Instant>,
}

impl Scanner {
    /// Call every frame while the Disks page is visible.
    pub fn poll(&mut self, ctx: &egui::Context) {
        if self.last.is_some_and(|last| last.elapsed() < REFRESH) {
            return;
        }
        self.last = Some(Instant::now());
        self.roots = crate::win::drive_roots();
        let mut shared = self.shared.lock().unwrap();
        shared.results.retain(|root, _| self.roots.contains(root));
        for root in &self.roots {
            if shared.running.contains_key(root) {
                continue;
            }
            shared.running.insert(root.clone(), Instant::now());
            let root = root.clone();
            let published = self.shared.clone();
            let ctx = ctx.clone();
            thread::spawn(move || {
                let drive = crate::win::drive(&root);
                let mut shared = published.lock().unwrap();
                shared.running.remove(&root);
                shared.results.insert(root, drive);
                drop(shared);
                ctx.request_repaint();
            });
        }
    }

    pub fn complete(&self) -> bool {
        let shared = self.shared.lock().unwrap();
        self.last.is_some()
            && self
                .roots
                .iter()
                .all(|root| shared.results.contains_key(root))
    }

    /// Calls `f` with every plugged-in drive, in drive-letter order.
    pub fn with<R>(&self, f: impl FnOnce(&[Entry<'_>]) -> R) -> R {
        let shared = self.shared.lock().unwrap();
        let entries: Vec<_> = self
            .roots
            .iter()
            .map(|root| {
                let stuck = shared
                    .running
                    .get(root)
                    .is_some_and(|started| started.elapsed() >= STUCK);
                match shared.results.get(root) {
                    Some(_) if stuck => Entry::Stuck(root),
                    Some(drive) => Entry::Ready(drive),
                    None if stuck => Entry::Stuck(root),
                    None => Entry::Pending(root),
                }
            })
            .collect();
        f(&entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(kind: Kind, label: &str, bus: Option<i32>) -> Drive {
        Drive {
            root: "E:\\".into(),
            kind,
            ready: true,
            label: label.into(),
            file_system: "NTFS".into(),
            serial: None,
            max_name: 255,
            flags: 0,
            total: 1000,
            free: 250,
            available: 250,
            cluster: None,
            volume_id: None,
            device: bus.map(|bus| Device {
                bus: Some(bus),
                ..Default::default()
            }),
            disk_number: None,
            partition: None,
        }
    }

    #[test]
    fn titles_and_kinds() {
        assert_eq!(drive(Kind::Fixed, "Data", None).title(), "Data (E:)");
        assert_eq!(drive(Kind::Fixed, "", None).title(), "Local disk (E:)");
        let usb = drive(Kind::Fixed, "", Some(BUS_USB));
        assert_eq!(usb.title(), "External drive (E:)");
        assert_eq!(usb.kind_name(), "External");
        assert_eq!(usb.bus(), Some("USB"));
        assert_eq!(
            drive(Kind::Removable, "", None).title(),
            "Removable drive (E:)"
        );
    }

    #[test]
    fn usage_and_serial() {
        let d = drive(Kind::Fixed, "", None);
        assert_eq!(d.used(), 750);
        assert!((d.used_fraction() - 0.75).abs() < 1e-6);
        assert_eq!(serial(0x1234_ABCD), "1234-ABCD");
        assert_eq!(serial(0x0000_00FF), "0000-00FF");
    }

    #[test]
    fn nvme_is_always_ssd() {
        let mut d = drive(Kind::Fixed, "", Some(BUS_NVME));
        assert_eq!(d.media(), Some("SSD"));
        d.device = Some(Device {
            bus: Some(11),
            solid_state: Some(false),
            ..Default::default()
        });
        assert_eq!(d.media(), Some("HDD"));
    }
}
