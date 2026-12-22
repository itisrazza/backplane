//! The System page's and top bar's part of the control API.

mod activity;
mod information;
mod parse;
pub(super) mod power;

use std::{
    fs, io, mem,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use backplane_config::Class;
use backplane_protocol::{
    control::{
        Update,
        system::{self, Activity, Backplane, Clock, Information},
    },
    display::{Action, Output},
};
use backplane_service::display_chain;
use tracing::{info, warn};

use self::activity::Sampler;
use super::{HostPower, State, tray};

/// How often the activity is sampled.
const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);

/// How often the information, storage, power and clock are read again.
const STATUS_INTERVAL: Duration = Duration::from_secs(5);

/// How old the last activity sample may be to send a new subscriber.
const FRESH: Duration = Duration::from_secs(3);

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("failed to read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not make sense of {}", path.display())]
    Parse { path: PathBuf },
    #[error("failed to find the free space at {}", path.display())]
    Statvfs {
        path: PathBuf,
        #[source]
        source: rustix::io::Errno,
    },
    #[error("failed to read the host's time zone")]
    TimeZone(#[source] tz::Error),
    #[error("failed to find the host's UTC offset")]
    Offset(#[source] tz::TzError),
}

/// Why a request was refused.
#[derive(Debug, thiserror::Error)]
pub(super) enum RequestError {
    #[error("the volume goes up to 100%, not {level}%")]
    TooLoud { level: u8 },
    #[error(transparent)]
    Tray(#[from] tray::Error),
}

fn read(path: &Path) -> Result<String, Error> {
    std::fs::read_to_string(path).map_err(|source| Error::Read {
        path: path.to_owned(),
        source,
    })
}

fn parse_file<T>(path: &str, parse: impl Fn(&str) -> Option<T>) -> Result<T, Error> {
    let path = Path::new(path);
    parse(&read(path)?).ok_or_else(|| Error::Parse {
        path: path.to_owned(),
    })
}

/// What the page's ticks keep between them.
#[derive(Debug)]
pub(super) struct System {
    started: Instant,
    next_sample: Instant,
    next_status: Instant,
    sampler: Sampler,
    activity: Option<(Instant, Box<Activity>)>,
    /// The latest of each kind of update but the activity, as sent.
    published: Vec<system::Update>,
    /// The host's screens, as `displayd` last reported them.
    screens: Vec<Output>,
}

impl Default for System {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            next_sample: now,
            next_status: now,
            sampler: Sampler::default(),
            activity: None,
            published: Vec::new(),
            screens: Vec::new(),
        }
    }
}

impl State {
    pub(super) fn system_request(&mut self, request: &system::Request) -> Result<(), RequestError> {
        match *request {
            system::Request::SetVolume { level } if level > 100 => {
                return Err(RequestError::TooLoud { level });
            }
            system::Request::SetVolume { level } => {
                self.change_tray(Action::SetVolume { level })?;
            }
            system::Request::SetMute { muted } => self.change_tray(Action::SetMute { muted })?,
            system::Request::ShutDownHost => self.shut_down_host(HostPower::PowerOff),
            system::Request::RestartHost => self.shut_down_host(HostPower::Reboot),
        }
        Ok(())
    }

    /// The updates a client gets when it subscribes: what was last sent, or
    /// for the first client, the state as it is now.
    pub(super) fn system_updates(&self) -> Vec<Update> {
        let activity = self
            .system
            .activity
            .as_ref()
            .filter(|(at, _)| at.elapsed() < FRESH)
            .map(|(_, activity)| system::Update::Activity(activity.clone()));
        let status = if self.system.published.is_empty() {
            self.status_updates()
        } else {
            self.system.published.clone()
        };
        let displays = system::Update::Displays(self.system.screens.clone());
        status
            .into_iter()
            .chain(activity)
            .chain([displays])
            .map(Update::System)
            .collect()
    }

    /// Takes the screens `displayd` reports, keeping the size of the one it
    /// draws on for `vm` and publishing them.
    pub(super) fn set_screens(&mut self, screens: Vec<Output>) {
        let file = backplane_protocol::screen_file(&self.runtime);
        let written = match screen_size(&screens) {
            Some((width, height)) => {
                info!(width, height, "screen size");
                fs::write(&file, format!("{width}x{height}"))
            }
            None => fs::remove_file(&file).or_else(|error| match error.kind() {
                io::ErrorKind::NotFound => Ok(()),
                _ => Err(error),
            }),
        };
        if let Err(error) = written {
            warn!(file = %file.display(), %error, "failed to keep the screen size");
        }
        self.system.screens.clone_from(&screens);
        self.publish(&Update::System(system::Update::Displays(screens)));
    }

    /// When [`Self::system_tick`] next has work to do, if ever. The main loop
    /// wakes by then.
    pub(super) fn system_next_tick(&self) -> Option<Instant> {
        self.has_subscribers().then_some(self.system.next_sample)
    }

    /// Called on every pass of the main loop, at `now`; does nothing unless
    /// a tick is due.
    pub(super) fn system_tick(&mut self, now: Instant) {
        if !self.has_subscribers() || now < self.system.next_sample {
            return;
        }
        self.system.next_sample = now + SAMPLE_INTERVAL;
        self.sample_activity(now);
        if now >= self.system.next_status {
            self.system.next_status = now + STATUS_INTERVAL;
            self.refresh_status();
        }
    }

    fn sample_activity(&mut self, now: Instant) {
        let running: Vec<(String, String)> = self
            .running
            .iter()
            .map(|running| {
                let name = self
                    .find(&running.id)
                    .map_or_else(|| running.id.clone(), |vm| vm.definition.name.clone());
                (running.id.clone(), name)
            })
            .collect();
        let sampled = activity::targets(&running)
            .and_then(|targets| self.system.sampler.sample(now, &targets));
        match sampled {
            Ok(Some(activity)) => {
                let activity = Box::new(activity);
                self.system.activity = Some((now, activity.clone()));
                self.publish(&Update::System(system::Update::Activity(activity)));
            }
            Ok(None) => {}
            Err(error) => warn!(error = %display_chain(&error), "failed to sample the activity"),
        }
    }

    /// Sends the information, storage, power and clock that changed since
    /// they were last sent.
    fn refresh_status(&mut self) {
        for update in self.status_updates() {
            if self.system.published.contains(&update) {
                continue;
            }
            let kind = mem::discriminant(&update);
            self.system
                .published
                .retain(|published| mem::discriminant(published) != kind);
            self.system.published.push(update.clone());
            self.publish(&Update::System(update));
        }
    }

    /// The information, storage, power and clock as they are now. What
    /// cannot be read is logged and left out.
    fn status_updates(&self) -> Vec<system::Update> {
        let information = self
            .information()
            .map(|information| system::Update::Information(Box::new(information)));
        let storage = self
            .storage()
            .map(|storage| storage.map(system::Update::Storage));
        let power = power::read_power().map(system::Update::Power);
        let clock = clock().map(system::Update::Clock);
        [
            information.map(Some),
            storage,
            power.map(Some),
            clock.map(Some),
        ]
        .into_iter()
        .filter_map(|update| {
            update
                .inspect_err(
                    |error| warn!(error = %display_chain(error), "failed to read the host's state"),
                )
                .ok()
                .flatten()
        })
        .collect()
    }

    fn information(&self) -> Result<Information, Error> {
        let is_environment = |class: Class| class != Class::Management;
        let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
        let mut machine = information::read_machine()?;
        machine.uptime = to_minute(machine.uptime);
        Ok(Information {
            machine,
            backplane: Backplane {
                version: env!("CARGO_PKG_VERSION").to_owned(),
                uptime: to_minute(self.system.started.elapsed().as_secs()),
                defined: count(
                    self.vms
                        .iter()
                        .filter(|vm| is_environment(vm.definition.class))
                        .count(),
                ),
                running: count(
                    self.running
                        .iter()
                        .filter_map(|running| self.find(&running.id))
                        .filter(|vm| is_environment(vm.definition.class))
                        .count(),
                ),
            },
        })
    }

    /// The filesystem holding the VMs, and each environment's disks; none
    /// when there are no VMs.
    fn storage(&self) -> Result<Option<system::Storage>, Error> {
        let Some(first) = self.vms.first() else {
            return Ok(None);
        };
        let vms: Vec<(String, Vec<PathBuf>)> = self
            .vms
            .iter()
            .filter(|vm| vm.definition.class != Class::Management)
            .map(|vm| {
                let disks = vm.definition.disks.iter().map(|disk| disk.path.clone());
                (vm.definition.name.clone(), disks.collect())
            })
            .collect();
        information::read_storage(&first.dir, &vms).map(Some)
    }
}

/// The host's memory, in bytes.
pub(super) fn host_memory() -> Result<u64, Error> {
    Ok(parse_file("/proc/meminfo", parse::meminfo)?.total)
}

/// Uptimes are shown to the minute, so they change, and are sent, no more
/// often than that.
fn to_minute(seconds: u64) -> u64 {
    seconds - seconds % 60
}

fn clock() -> Result<Clock, Error> {
    let zone = tz::TimeZone::local().map_err(Error::TimeZone)?;
    let now = zone.find_current_local_time_type().map_err(Error::Offset)?;
    Ok(Clock {
        utc_offset: now.ut_offset(),
    })
}

/// The size of the screen `displayd` draws on.
fn screen_size(screens: &[Output]) -> Option<(u16, u16)> {
    screens
        .iter()
        .find(|output| output.in_use)
        .and_then(|output| output.current)
        .map(|mode| (mode.width, mode.height))
}
