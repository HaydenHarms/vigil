use crate::win::{self, Hive};

const WOW_RUN: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_RUN: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_RUN32: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32";
const APPROVED_FOLDER: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";

#[derive(Clone, Copy)]
struct Source {
    hive: Hive,
    label: &'static str,
    approval: &'static str,
}

pub struct Entry {
    key: String,
    source: Source,
    pub name: String,
    pub command: String,
    pub enabled: bool,
    pub error: Option<String>,
}

impl Entry {
    fn new(source: Source, key: String, name: String, command: String) -> Self {
        let result = win::approval(source.hive, source.approval, &key);
        let enabled = parse(result.as_ref().ok().and_then(|data| data.as_ref()));
        Self {
            key,
            source,
            name,
            command,
            enabled,
            error: result.err().map(|error| error.to_string()),
        }
    }

    pub fn label(&self) -> &'static str {
        self.source.label
    }

    pub fn toggle(&mut self) {
        let enabled = !self.enabled;
        let data = encode(enabled, win::filetime());
        match win::set_approval(self.source.hive, self.source.approval, &self.key, &data) {
            Ok(()) => {
                self.enabled = enabled;
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }
}

pub fn discover() -> (Vec<Entry>, Vec<String>) {
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    let sources = [
        (Hive::User, "Registry · User", win::RUN, APPROVED_RUN),
        (Hive::Machine, "Registry · Machine", win::RUN, APPROVED_RUN),
        (Hive::Machine, "Registry · Machine", WOW_RUN, APPROVED_RUN32),
    ];
    for (hive, label, path, approval) in sources {
        let source = Source {
            hive,
            label,
            approval,
        };
        match win::strings(hive, path) {
            Ok(values) => entries.extend(values.into_iter().map(|(name, command)| {
                let display = if name.is_empty() {
                    "(Default)".into()
                } else {
                    name.clone()
                };
                Entry::new(source, name, display, command)
            })),
            Err(error) => errors.push(format!("{label} · {error}")),
        }
    }
    let folders = [
        (Hive::User, "Startup folder · User", "APPDATA", "Startup"),
        (
            Hive::Machine,
            "Startup folder · All users",
            "ProgramData",
            "StartUp",
        ),
    ];
    for (hive, label, env, folder) in folders {
        let source = Source {
            hive,
            label,
            approval: APPROVED_FOLDER,
        };
        let Some(root) = std::env::var_os(env) else {
            continue;
        };
        let path = std::path::PathBuf::from(root)
            .join(r"Microsoft\Windows\Start Menu\Programs")
            .join(folder);
        match std::fs::read_dir(path) {
            Ok(files) => {
                for file in files {
                    match file {
                        Ok(file) => {
                            let key = file.file_name().to_string_lossy().into_owned();
                            if key.eq_ignore_ascii_case("desktop.ini")
                                || file.file_type().is_ok_and(|kind| kind.is_dir())
                            {
                                continue;
                            }
                            let path = file.path();
                            let name = path
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            entries.push(Entry::new(source, key, name, path.display().to_string()));
                        }
                        Err(error) => errors.push(format!("{label} · {error}")),
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => errors.push(format!("{label} · {error}")),
        }
    }
    entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
    (entries, errors)
}

fn parse(value: Option<&[u8; 12]>) -> bool {
    value.is_none_or(|bytes| bytes[0] & 1 == 0)
}

fn encode(enabled: bool, timestamp: u64) -> [u8; 12] {
    let mut bytes = [0; 12];
    bytes[0] = if enabled { 2 } else { 3 };
    if !enabled {
        bytes[4..].copy_from_slice(&timestamp.to_le_bytes());
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interprets_bit_zero() {
        assert!(parse(None));
        for (byte, enabled) in [(2, true), (3, false), (6, true), (7, false)] {
            let mut bytes = [0; 12];
            bytes[0] = byte;
            assert_eq!(parse(Some(&bytes)), enabled);
        }
    }

    #[test]
    fn encodes_fixed_length_and_little_endian_timestamp() {
        assert_eq!(encode(true, u64::MAX), [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            encode(false, 0x0807_0605_0403_0201),
            [3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]
        );
    }
}
