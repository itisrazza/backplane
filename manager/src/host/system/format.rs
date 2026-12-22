//! Sizes, rates and durations as the System page writes them.

const UNITS: [&str; 5] = ["", "K", "M", "G", "T"];

/// The unit a size reads best in, and the size in it.
#[allow(clippy::cast_precision_loss, reason = "sizes are shown rounded")]
fn scaled(bytes: u64) -> (f64, &'static str) {
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    (value, UNITS[unit])
}

/// A whole number when it is ten or more, or one decimal place below that,
/// without a trailing `.0`.
fn number(value: f64) -> String {
    let text = if value >= 10.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    };
    text.strip_suffix(".0")
        .map_or_else(|| text.clone(), str::to_owned)
}

/// A size in binary units, such as `20.4 GiB` or `512 MiB`.
pub fn size(bytes: u64) -> String {
    match scaled(bytes) {
        (value, "") => format!("{} bytes", number(value)),
        (value, unit) => format!("{} {unit}iB", number(value)),
    }
}

/// A size in the activity monitor's terse units, such as `3.1G` or `512M`.
pub fn short_size(bytes: u64) -> String {
    match scaled(bytes) {
        (_, "") if bytes == 0 => "0".to_owned(),
        (_, "") => "1K".to_owned(),
        (value, unit) => format!("{}{unit}", number(value)),
    }
}

/// A rate in bytes a second, such as `1.2M/s`, or `0`.
pub fn rate(bytes: u64) -> String {
    if bytes == 0 {
        return "0".to_owned();
    }
    format!("{}/s", short_size(bytes))
}

/// A duration to the minute, such as `3 hours 12 minutes`.
pub fn duration(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = seconds % 3600 / 60;
    let plural = |count: u64, unit: &str| {
        if count == 1 {
            format!("1 {unit}")
        } else {
            format!("{count} {unit}s")
        }
    };
    match (hours, minutes) {
        (0, 0) => "less than a minute".to_owned(),
        (0, minutes) => plural(minutes, "minute"),
        (hours, 0) => plural(hours, "hour"),
        (hours, minutes) => format!("{} {}", plural(hours, "hour"), plural(minutes, "minute")),
    }
}

/// An uptime as hours, minutes and seconds, such as `3:12:45`.
pub fn clock_duration(seconds: u64) -> String {
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_sizes() {
        let cases = [
            (0, "0 bytes", "0"),
            (512, "512 bytes", "1K"),
            (14 * 1024, "14 KiB", "14K"),
            (512 * 1024 * 1024, "512 MiB", "512M"),
            (3_328_599_654, "3.1 GiB", "3.1G"),
            (21_904_118_170, "20 GiB", "20G"),
            (8 * 1024 * 1024 * 1024, "8 GiB", "8G"),
        ];
        for (bytes, long, short) in cases {
            assert_eq!(size(bytes), long, "{bytes}");
            assert_eq!(short_size(bytes), short, "{bytes}");
        }
    }

    #[test]
    fn writes_rates() {
        let cases = [(0, "0"), (40 * 1024, "40K/s"), (1_258_291, "1.2M/s")];
        for (bytes, expected) in cases {
            assert_eq!(rate(bytes), expected);
        }
    }

    #[test]
    fn writes_durations() {
        let cases = [
            (30, "less than a minute", "0:00:30"),
            (60, "1 minute", "0:01:00"),
            (3600, "1 hour", "1:00:00"),
            (11_565, "3 hours 12 minutes", "3:12:45"),
            (90_000, "25 hours", "25:00:00"),
        ];
        for (seconds, long, short) in cases {
            assert_eq!(duration(seconds), long);
            assert_eq!(clock_duration(seconds), short);
        }
    }
}
