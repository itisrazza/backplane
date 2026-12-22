//! The host's network, sound and battery, which displayd's interrupt menu
//! offers like a tray, and the changes the menu makes to them. `NetworkManager`
//! and `PipeWire` are reached through their command-line tools.

use std::{
    io,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use backplane_protocol::{
    Connection as Link,
    control::system::BatteryStatus,
    display::{Action, Battery, Connection, Network, Tray as Status, Update, Volume, WifiNetwork},
};
use tracing::{info, warn};

use super::{State, keep_display, system::power};

/// How often the tray is read while displayd is connected.
const REFRESH: Duration = Duration::from_secs(5);
/// How soon after a change it is read again, to show its effect.
const AFTER_CHANGE: Duration = Duration::from_secs(1);

const SINK: &str = "@DEFAULT_AUDIO_SINK@";
const WIRELESS: &str = "802-11-wireless";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to run {program}")]
    Run {
        program: &'static str,
        #[source]
        source: io::Error,
    },
    #[error("{program} {args:?} failed ({status}): {stderr}")]
    Failed {
        program: &'static str,
        args: Vec<String>,
        status: std::process::ExitStatus,
        stderr: String,
    },
    #[error("could not make sense of {program}'s output: {output:?}")]
    Parse {
        program: &'static str,
        output: String,
    },
    #[error(transparent)]
    Power(#[from] super::system::Error),
}

#[derive(Default)]
pub(super) struct Tray {
    next_refresh: Option<Instant>,
    sent: Option<Status>,
    /// Saved Wi-Fi connections by name, and their SSIDs.
    saved: Vec<(String, String)>,
    /// What each part last failed with, so a lasting failure is logged once.
    failures: [Option<String>; 3],
    /// Changes still running.
    commands: Vec<(Action, Child)>,
}

impl State {
    pub(super) fn tray_next_tick(&self) -> Option<Instant> {
        let reap = (!self.tray.commands.is_empty()).then(|| Instant::now() + AFTER_CHANGE);
        let refresh = self.tray.next_refresh.filter(|_| !self.displays.is_empty());
        reap.into_iter().chain(refresh).min()
    }

    pub(super) fn tray_tick(&mut self, now: Instant) {
        self.reap_tray_commands();
        if self.displays.is_empty() || self.tray.next_refresh.is_some_and(|next| now < next) {
            return;
        }
        self.tray.next_refresh = Some(now + REFRESH);
        let status = self.read_tray();
        if self.tray.sent.as_ref() != Some(&status) {
            self.tray.sent = Some(status);
            self.broadcast(Self::send_tray);
        }
    }

    /// Sends the tray to a displayd that has just connected, and reads it
    /// again soon in case it is stale.
    pub(super) fn send_tray(&mut self, display: &mut Link) -> bool {
        self.tray.next_refresh.get_or_insert_with(Instant::now);
        let Some(status) = self.tray.sent.clone() else {
            return true;
        };
        keep_display(display.send(&Update::Tray(status), &[]))
    }

    /// Starts the change `action` asks for, without waiting for it.
    pub(super) fn change_tray(&mut self, action: Action) {
        let Some((program, args)) = self.tray_command(&action) else {
            warn!(?action, "no saved Wi-Fi network has that SSID");
            return;
        };
        let started = spawn(program, &args);
        match started {
            Ok(child) => self.tray.commands.push((action, child)),
            Err(error) => warn!(?action, %error, "failed to change the tray"),
        }
        self.tray.next_refresh = Some(Instant::now() + AFTER_CHANGE);
    }

    fn tray_command(&self, action: &Action) -> Option<(&'static str, Vec<String>)> {
        let command = match action {
            Action::JoinWifi { ssid } => {
                let name = self
                    .tray
                    .saved
                    .iter()
                    .find(|(_, saved)| saved == ssid)
                    .map(|(name, _)| name.clone())?;
                ("nmcli", strings(&["connection", "up", "id", &name]))
            }
            Action::SetWifi { enabled } => (
                "nmcli",
                strings(&["radio", "wifi", if *enabled { "on" } else { "off" }]),
            ),
            Action::SetVolume { level } => (
                "wpctl",
                strings(&["set-volume", SINK, &format!("{level}%")]),
            ),
            Action::SetMute { muted } => (
                "wpctl",
                strings(&["set-mute", SINK, if *muted { "1" } else { "0" }]),
            ),
            _ => return None,
        };
        Some(command)
    }

    fn reap_tray_commands(&mut self) {
        self.tray
            .commands
            .retain_mut(|(action, child)| match child.try_wait() {
                Ok(None) => true,
                Ok(Some(status)) if status.success() => {
                    info!(?action, "tray changed");
                    false
                }
                Ok(Some(status)) => {
                    warn!(?action, %status, "failed to change the tray");
                    false
                }
                Err(error) => {
                    warn!(?action, %error, "failed to wait for a tray change");
                    false
                }
            });
    }

    fn read_tray(&mut self) -> Status {
        let network = read_network().map(|(network, saved)| {
            self.tray.saved = saved;
            network
        });
        let [network_failure, volume_failure, battery_failure] = &mut self.tray.failures;
        Status {
            network: reported("network", network, network_failure),
            volume: reported("volume", read_volume(), volume_failure),
            battery: reported("battery", read_battery(), battery_failure).flatten(),
        }
    }
}

/// The value, or `None` with the failure logged if it is new.
fn reported<T>(part: &str, result: Result<T, Error>, last: &mut Option<String>) -> Option<T> {
    match result {
        Ok(value) => {
            *last = None;
            Some(value)
        }
        Err(error) => {
            let message = backplane_service::display_chain(&error).clone();
            if last.as_ref() != Some(&message) {
                warn!(part, error = message, "failed to read the tray");
            }
            *last = Some(message);
            None
        }
    }
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().copied().map(str::to_owned).collect()
}

fn spawn(program: &'static str, args: &[String]) -> Result<Child, Error> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| Error::Run { program, source })
}

fn run(program: &'static str, args: &[&str]) -> Result<String, Error> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|source| Error::Run { program, source })?;
    if !output.status.success() {
        return Err(Error::Failed {
            program,
            args: strings(args),
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn read_network() -> Result<(Network, Vec<(String, String)>), Error> {
    let devices = run("nmcli", &["-t", "-f", "TYPE,STATE", "device"])?;
    let radio = run("nmcli", &["radio", "wifi"])?;
    let visible = run(
        "nmcli",
        &[
            "-t",
            "-f",
            "ACTIVE,SSID,SIGNAL",
            "device",
            "wifi",
            "list",
            "--rescan",
            "no",
        ],
    )?;
    let saved = saved_wifi()?;
    let wifi = wifi_networks(&visible, &saved);
    let wired = wired_connected(&devices);
    let connection = if wired {
        Some(Connection::Wired)
    } else {
        wifi.iter()
            .find(|network| network.connected)
            .map(|network| Connection::Wifi {
                ssid: network.ssid.clone(),
            })
    };
    let network = Network {
        connection,
        wifi_enabled: radio.trim() == "enabled",
        wifi,
    };
    Ok((network, saved))
}

/// The saved Wi-Fi connections, by name, with their SSIDs.
fn saved_wifi() -> Result<Vec<(String, String)>, Error> {
    let connections = run("nmcli", &["-t", "-f", "NAME,TYPE", "connection", "show"])?;
    terse(&connections)
        .filter(|fields| fields.get(1).map(String::as_str) == Some(WIRELESS))
        .filter_map(|fields| fields.into_iter().next())
        .map(|name| {
            let ssid = run(
                "nmcli",
                &[
                    "-g",
                    "802-11-wireless.ssid",
                    "connection",
                    "show",
                    "id",
                    &name,
                ],
            )?;
            Ok((name, ssid.trim().to_owned()))
        })
        .collect()
}

fn wired_connected(devices: &str) -> bool {
    terse(devices).any(|fields| {
        fields.first().map(String::as_str) == Some("ethernet")
            && fields.get(1).map(String::as_str) == Some("connected")
    })
}

/// The saved networks in range, strongest first, each once.
fn wifi_networks(visible: &str, saved: &[(String, String)]) -> Vec<WifiNetwork> {
    let mut networks: Vec<WifiNetwork> = terse(visible)
        .filter_map(|fields| match fields.as_slice() {
            [active, ssid, signal] => Some(WifiNetwork {
                ssid: ssid.clone(),
                signal: signal.parse().unwrap_or(0),
                connected: active == "yes",
            }),
            _ => None,
        })
        .filter(|network| saved.iter().any(|(_, ssid)| *ssid == network.ssid))
        .collect();
    networks.sort_by(|a, b| {
        a.ssid
            .cmp(&b.ssid)
            .then(b.connected.cmp(&a.connected))
            .then(b.signal.cmp(&a.signal))
    });
    networks.dedup_by(|later, earlier| later.ssid == earlier.ssid);
    networks.sort_by_key(|network| std::cmp::Reverse(network.signal));
    networks
}

/// nmcli's terse lines, split on the colons it does not escape.
fn terse(output: &str) -> impl Iterator<Item = Vec<String>> + '_ {
    output.lines().filter(|line| !line.is_empty()).map(|line| {
        let mut fields = vec![String::new()];
        let mut chars = line.chars();
        while let Some(character) = chars.next() {
            match character {
                '\\' => fields
                    .last_mut()
                    .expect("fields start with one")
                    .extend(chars.next()),
                ':' => fields.push(String::new()),
                _ => fields
                    .last_mut()
                    .expect("fields start with one")
                    .push(character),
            }
        }
        fields
    })
}

fn read_volume() -> Result<Volume, Error> {
    let output = run("wpctl", &["get-volume", SINK])?;
    parse_volume(&output).ok_or(Error::Parse {
        program: "wpctl",
        output,
    })
}

/// Reads `Volume: 0.40`, followed by ` [MUTED]` when muted.
fn parse_volume(output: &str) -> Option<Volume> {
    let rest = output.trim().strip_prefix("Volume: ")?;
    let (level, muted) = match rest.split_once(' ') {
        Some((level, flags)) => (level, flags.contains("[MUTED]")),
        None => (rest, false),
    };
    let level: f32 = level.parse().ok()?;
    Some(Volume {
        level: percent(level),
        muted,
    })
}

fn read_battery() -> Result<Option<Battery>, Error> {
    Ok(power::read_power()?.battery.map(|battery| Battery {
        charge: percent(battery.charge),
        charging: battery.status == BatteryStatus::Charging,
    }))
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..=255 first"
)]
fn percent(fraction: f32) -> u8 {
    (fraction * 100.0).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use backplane_protocol::display::{Volume, WifiNetwork};

    use super::{parse_volume, terse, wifi_networks, wired_connected};

    #[test]
    fn volumes() {
        let cases = [
            ("Volume: 0.40\n", Some((40, false))),
            ("Volume: 1.00 [MUTED]\n", Some((100, true))),
            ("Volume: 1.50", Some((150, false))),
            ("Volume:", None),
            ("Translate ID error", None),
        ];
        for (output, expected) in cases {
            let parsed = parse_volume(output).map(|Volume { level, muted }| (level, muted));
            assert_eq!(parsed, expected, "{output:?}");
        }
    }

    #[test]
    fn terse_fields() {
        let fields: Vec<Vec<String>> = terse("yes:Cafe\\: upstairs:72\n\nno::35\n").collect();
        assert_eq!(
            fields,
            [
                vec![
                    "yes".to_owned(),
                    "Cafe: upstairs".to_owned(),
                    "72".to_owned()
                ],
                vec!["no".to_owned(), String::new(), "35".to_owned()],
            ]
        );
    }

    #[test]
    fn saved_networks_in_range() {
        let visible = "no:Home:75\nyes:Home:72\nno::59\nno:Cafe:40\nno:Neighbour:90\n";
        let saved = [
            ("Home".to_owned(), "Home".to_owned()),
            ("Cafe wifi".to_owned(), "Cafe".to_owned()),
            ("Office".to_owned(), "Office".to_owned()),
        ];
        let network = |ssid: &str, signal, connected| WifiNetwork {
            ssid: ssid.to_owned(),
            signal,
            connected,
        };
        assert_eq!(
            wifi_networks(visible, &saved),
            [network("Home", 72, true), network("Cafe", 40, false)]
        );
    }

    #[test]
    fn wired() {
        let cases = [
            ("wifi:connected\nethernet:unavailable\n", false),
            ("ethernet:connected\n", true),
            ("", false),
        ];
        for (devices, expected) in cases {
            assert_eq!(wired_connected(devices), expected, "{devices:?}");
        }
    }
}
