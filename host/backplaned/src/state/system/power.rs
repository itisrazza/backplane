//! The batteries and the screen's brightness, from sysfs.

use std::{fs, path::Path};

use backplane_protocol::control::system::{Battery, BatteryStatus, Power};

use super::{Error, read};

const POWER_SUPPLIES: &str = "/sys/class/power_supply";
const BACKLIGHTS: &str = "/sys/class/backlight";

/// One battery's figures. Energy is in µWh and power in µW, or charge in
/// µAh and current in µA when the battery reports those instead; either
/// way the ratios come out the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reading {
    now: u64,
    full: u64,
    rate: u64,
    status: BatteryStatus,
}

pub fn read_power() -> Result<Power, Error> {
    let readings = batteries()?;
    Ok(Power {
        battery: combine(&readings),
        brightness: brightness(),
    })
}

/// The system's batteries; not those of a mouse or a headset, whose scope
/// is the device.
fn batteries() -> Result<Vec<Reading>, Error> {
    let dir = Path::new(POWER_SUPPLIES);
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(Error::Read {
                path: dir.to_owned(),
                source,
            });
        }
    };
    let field = |supply: &Path, name: &str| {
        fs::read_to_string(supply.join(name))
            .ok()
            .map(|text| text.trim().to_owned())
    };
    let number = |supply: &Path, names: [&str; 2]| {
        names
            .iter()
            .find_map(|name| field(supply, name).and_then(|text| text.parse::<u64>().ok()))
    };
    let readings = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|supply| field(supply, "type").as_deref() == Some("Battery"))
        .filter(|supply| field(supply, "scope").as_deref() != Some("Device"))
        .filter(|supply| field(supply, "present").as_deref() != Some("0"))
        .filter_map(|supply| {
            Some(Reading {
                now: number(&supply, ["energy_now", "charge_now"])?,
                full: number(&supply, ["energy_full", "charge_full"])?,
                rate: number(&supply, ["power_now", "current_now"]).unwrap_or(0),
                status: status(field(&supply, "status").as_deref().unwrap_or_default()),
            })
        })
        .collect();
    Ok(readings)
}

fn status(text: &str) -> BatteryStatus {
    match text {
        "Charging" => BatteryStatus::Charging,
        "Discharging" => BatteryStatus::Discharging,
        "Full" => BatteryStatus::Full,
        "Not charging" => BatteryStatus::NotCharging,
        _ => BatteryStatus::Unknown,
    }
}

/// Every battery taken together, as one.
fn combine(readings: &[Reading]) -> Option<Battery> {
    if readings.is_empty() {
        return None;
    }
    let now: u64 = readings.iter().map(|reading| reading.now).sum();
    let full: u64 = readings.iter().map(|reading| reading.full).sum();
    let rate: u64 = readings.iter().map(|reading| reading.rate).sum();
    let any = |status| readings.iter().any(|reading| reading.status == status);
    let status = if any(BatteryStatus::Charging) {
        BatteryStatus::Charging
    } else if any(BatteryStatus::Discharging) {
        BatteryStatus::Discharging
    } else if readings
        .iter()
        .all(|reading| reading.status == BatteryStatus::Full)
    {
        BatteryStatus::Full
    } else if any(BatteryStatus::NotCharging) {
        BatteryStatus::NotCharging
    } else {
        BatteryStatus::Unknown
    };
    let remaining = match status {
        BatteryStatus::Charging => Some(full.saturating_sub(now)),
        BatteryStatus::Discharging => Some(now),
        _ => None,
    }
    .filter(|_| rate > 0)
    .map(|left| left * 3600 / rate);
    #[allow(clippy::cast_precision_loss, reason = "a share")]
    let charge = if full == 0 {
        0.0
    } else {
        (now as f32 / full as f32).min(1.0)
    };
    Some(Battery {
        charge,
        status,
        remaining,
    })
}

/// The first backlight's brightness, if there is one.
fn brightness() -> Option<f32> {
    let backlight = fs::read_dir(BACKLIGHTS).ok()?.find_map(Result::ok)?.path();
    let number = |name: &str| {
        read(&backlight.join(name))
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok())
    };
    let max = number("max_brightness").filter(|max| *max > 0)?;
    #[allow(clippy::cast_precision_loss, reason = "a share")]
    let share = number("brightness")? as f32 / max as f32;
    Some(share)
}

#[cfg(test)]
mod tests {
    use backplane_protocol::control::system::{Battery, BatteryStatus};

    use super::{Reading, combine};

    fn reading(now: u64, full: u64, rate: u64, status: BatteryStatus) -> Reading {
        Reading {
            now,
            full,
            rate,
            status,
        }
    }

    #[test]
    fn combines_batteries() {
        let cases = [
            (vec![], None),
            (
                vec![
                    reading(100, 100, 0, BatteryStatus::Full),
                    reading(50, 100, 0, BatteryStatus::NotCharging),
                ],
                Some(Battery {
                    charge: 0.75,
                    status: BatteryStatus::NotCharging,
                    remaining: None,
                }),
            ),
            (
                vec![
                    reading(100, 100, 0, BatteryStatus::Full),
                    reading(50, 100, 50, BatteryStatus::Charging),
                ],
                Some(Battery {
                    charge: 0.75,
                    status: BatteryStatus::Charging,
                    remaining: Some(3600),
                }),
            ),
            (
                vec![reading(30, 120, 60, BatteryStatus::Discharging)],
                Some(Battery {
                    charge: 0.25,
                    status: BatteryStatus::Discharging,
                    remaining: Some(1800),
                }),
            ),
            (
                vec![reading(30, 120, 0, BatteryStatus::Discharging)],
                Some(Battery {
                    charge: 0.25,
                    status: BatteryStatus::Discharging,
                    remaining: None,
                }),
            ),
            (
                vec![reading(120, 120, 0, BatteryStatus::Full)],
                Some(Battery {
                    charge: 1.0,
                    status: BatteryStatus::Full,
                    remaining: None,
                }),
            ),
        ];
        for (readings, expected) in cases {
            assert_eq!(combine(&readings), expected, "{readings:?}");
        }
    }
}
