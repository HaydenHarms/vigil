pub fn bytes(value: u64) -> String {
    let mut scaled = value as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if scaled < 1024.0 || unit == "TB" {
            return if unit == "B" {
                format!("{value} B")
            } else {
                format!("{scaled:.1} {unit}")
            };
        }
        scaled /= 1024.0;
    }
    unreachable!()
}

pub fn percent(value: f32) -> String {
    format!("{value:.1}%")
}

pub fn duration(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = seconds / 3600 % 24;
    let minutes = seconds / 60 % 60;
    if days > 0 {
        format!("{days} d {hours} h")
    } else if hours > 0 {
        format!("{hours} h {minutes} m")
    } else if minutes > 0 {
        format!("{minutes} m")
    } else {
        format!("{seconds} s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_units_and_boundaries() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1024), "1.0 KB");
        assert_eq!(bytes(1536 << 20), "1.5 GB");
        assert_eq!(percent(12.54), "12.5%");
        assert_eq!(duration(59), "59 s");
        assert_eq!(duration(3700), "1 h 1 m");
        assert_eq!(duration(273_600), "3 d 4 h");
    }
}
