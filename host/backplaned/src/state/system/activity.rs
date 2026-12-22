//! Sampling what the VMs, Backplane's services and the host use, from
//! procfs and systemd's cgroups.

use std::{
    collections::{HashMap, VecDeque},
    fs, mem,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use backplane_protocol::control::system::{
    Activity, Group, GroupKind, Process, ProcessState, Split, Usage,
};
use tracing::debug;

use super::{
    Error,
    parse::{self, CpuTimes, MemInfo},
    parse_file, read,
};

/// How many samples the history charts keep: a minute's, one a second.
const HISTORY_LENGTH: usize = 61;

/// Samples further apart than this start the history afresh.
const GAP: Duration = Duration::from_secs(5);

/// The units of Backplane's services beside `backplaned`'s own.
const SERVICES: [&str; 1] = ["displayd.service"];

/// The slice systemd puts the instances of `backplane-vm@.service` in.
const VM_SLICE: &str = r"app-backplane\x2dvm.slice";

/// A group to sample: a running VM, or Backplane's services.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub kind: GroupKind,
    pub cgroups: Vec<PathBuf>,
}

/// The cumulative counters a sample's rates are worked out from.
#[derive(Debug, Default)]
struct Counters {
    at: Option<Instant>,
    cpus: Vec<CpuTimes>,
    /// Each cgroup's `usage_usec`.
    cgroups: HashMap<PathBuf, u64>,
    /// Each process's clock ticks and storage bytes.
    processes: HashMap<u32, (u64, u64)>,
}

/// What the sampler keeps between samples.
#[derive(Debug, Default)]
pub struct Sampler {
    previous: Counters,
    history: HashMap<GroupKind, VecDeque<(f32, u64)>>,
}

/// A group as sampled, with the swap it holds, which only the memory
/// summary shows.
struct Sampled {
    group: Group,
    swap: u64,
}

struct CgroupReading {
    usage: u64,
    memory: u64,
    swap: u64,
    pids: Vec<u32>,
}

struct ProcessReading {
    pid: u32,
    name: String,
    state: ProcessState,
    ticks: u64,
    rss: u64,
    io: u64,
}

/// Turns counters into rates over an interval.
struct Rates {
    seconds: f64,
    ticks_per_second: f64,
    page_size: u64,
}

impl Rates {
    /// How fast `now` grew from `before`, in `scale` units a second.
    fn rate(&self, now: u64, before: Option<u64>, scale: f64) -> f64 {
        match before {
            Some(before) if self.seconds > 0.0 => {
                #[allow(clippy::cast_precision_loss, reason = "a rate needs no exact count")]
                let delta = now.saturating_sub(before) as f64;
                delta / scale / self.seconds
            }
            _ => 0.0,
        }
    }

    fn process(&self, reading: ProcessReading, before: Option<(u64, u64)>) -> Process {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "small, positive rates"
        )]
        let (cpu, disk) = (
            self.rate(
                reading.ticks,
                before.map(|before| before.0),
                self.ticks_per_second,
            ) as f32,
            self.rate(reading.io, before.map(|before| before.1), 1.0) as u64,
        );
        Process {
            pid: reading.pid,
            name: reading.name,
            state: reading.state,
            usage: Usage {
                cpu,
                memory: reading.rss * self.page_size,
                disk,
            },
        }
    }
}

impl Sampler {
    /// Samples the host and `targets` at `now`. Gives nothing on the first
    /// sample, which only sets the counters the next one measures from.
    pub fn sample(&mut self, now: Instant, targets: &[Target]) -> Result<Option<Activity>, Error> {
        let cpus = parse::cpu_times(&read(Path::new("/proc/stat"))?);
        let meminfo = parse_file("/proc/meminfo", parse::meminfo)?;
        let load = parse_file("/proc/loadavg", parse::loadavg)?;
        let uptime = parse_file("/proc/uptime", parse::uptime)?;

        let elapsed = self.previous.at.map(|at| now.saturating_duration_since(at));
        if elapsed.is_none_or(|elapsed| elapsed > GAP) {
            self.history.clear();
        }
        #[allow(clippy::cast_precision_loss, reason = "a small number")]
        let rates = Rates {
            seconds: elapsed.map_or(0.0, |elapsed| elapsed.as_secs_f64()),
            ticks_per_second: rustix::param::clock_ticks_per_second() as f64,
            page_size: u64::try_from(rustix::param::page_size()).unwrap_or(4096),
        };
        let mut counters = Counters {
            at: Some(now),
            cpus,
            ..Counters::default()
        };
        let sampled: Vec<Sampled> = targets
            .iter()
            .map(|target| self.group(target, &rates, &mut counters))
            .collect();
        let previous = mem::replace(&mut self.previous, counters);
        if rates.seconds <= 0.0 {
            return Ok(None);
        }

        let (memory_used, swap_used) = memory_split(&meminfo, &held(&sampled));
        let groups = self.with_history(sampled.into_iter().map(|sampled| sampled.group));
        let busy = busy_shares(&previous.cpus, &self.previous.cpus);
        let used = Split {
            environments: cpu_of(&groups, true),
            backplane: cpu_of(&groups, false),
            host: 0.0,
        };
        Ok(Some(Activity {
            processors: split_processors(&busy, used),
            memory_total: meminfo.total,
            memory_used,
            swap_total: meminfo.swap_total,
            swap_used,
            load,
            uptime,
            groups,
        }))
    }

    /// Reads a group's cgroups and processes, and works out what they used
    /// since the last sample.
    fn group(&self, target: &Target, rates: &Rates, counters: &mut Counters) -> Sampled {
        let mut usage = Usage::default();
        let mut swap = 0;
        let mut processes = Vec::new();
        for (cgroup, reading) in target
            .cgroups
            .iter()
            .filter_map(|cgroup| read_cgroup(cgroup).map(|reading| (cgroup, reading)))
        {
            let before = self.previous.cgroups.get(cgroup).copied();
            counters.cgroups.insert(cgroup.clone(), reading.usage);
            #[allow(clippy::cast_possible_truncation, reason = "a few processors' worth")]
            let cpu = rates.rate(reading.usage, before, 1e6) as f32;
            usage.cpu += cpu;
            usage.memory += reading.memory;
            swap += reading.swap;
            for process in reading.pids.into_iter().filter_map(read_process) {
                let before = self.previous.processes.get(&process.pid).copied();
                counters
                    .processes
                    .insert(process.pid, (process.ticks, process.io));
                let process = rates.process(process, before);
                usage.disk += process.usage.disk;
                processes.push(process);
            }
        }
        Sampled {
            group: Group {
                name: target.name.clone(),
                kind: target.kind.clone(),
                usage,
                processes,
                cpu_history: Vec::new(),
                memory_history: Vec::new(),
            },
            swap,
        }
    }

    /// Adds each group's latest figures to its history, forgets the groups
    /// that have gone, and gives the groups with their histories.
    fn with_history(&mut self, groups: impl Iterator<Item = Group>) -> Vec<Group> {
        let groups: Vec<Group> = groups.collect();
        self.history
            .retain(|kind, _| groups.iter().any(|group| &group.kind == kind));
        groups
            .into_iter()
            .map(|group| {
                let history = self.history.entry(group.kind.clone()).or_default();
                history.push_back((group.usage.cpu, group.usage.memory));
                if history.len() > HISTORY_LENGTH {
                    history.pop_front();
                }
                Group {
                    cpu_history: history.iter().map(|sample| sample.0).collect(),
                    memory_history: history.iter().map(|sample| sample.1).collect(),
                    ..group
                }
            })
            .collect()
    }
}

fn is_environment(kind: &GroupKind) -> bool {
    matches!(kind, GroupKind::Environment { .. })
}

/// The processors' worth the environments, or Backplane, used.
fn cpu_of(groups: &[Group], environments: bool) -> f32 {
    groups
        .iter()
        .filter(|group| is_environment(&group.kind) == environments)
        .map(|group| group.usage.cpu)
        .fold(0.0, |sum, cpu| sum + cpu)
}

/// The memory and swap the environments and Backplane hold, in bytes.
fn held(sampled: &[Sampled]) -> Split<(u64, u64)> {
    let total = |environments: bool| {
        sampled
            .iter()
            .filter(|sampled| is_environment(&sampled.group.kind) == environments)
            .fold((0, 0), |sum, sampled| {
                (sum.0 + sampled.group.usage.memory, sum.1 + sampled.swap)
            })
    };
    Split {
        environments: total(true),
        backplane: total(false),
        host: (0, 0),
    }
}

/// The groups to sample: each running VM, given by its id and name, by its
/// unit's cgroup, then Backplane's services. Their cgroups are beside
/// `backplaned`'s own, or for the VMs in the slice for their template.
pub fn targets(running: &[(String, String)]) -> Result<Vec<Target>, Error> {
    Ok(group_targets(&own_cgroup()?, running, Path::is_dir))
}

/// [`targets`], with `exists` telling which cgroups there are.
fn group_targets(
    own: &Path,
    running: &[(String, String)],
    exists: impl Fn(&Path) -> bool,
) -> Vec<Target> {
    let parent = own.parent().unwrap_or(own);
    let vm_cgroup = |id: &str| {
        let unit = format!("backplane-vm@{id}.service");
        let in_slice = parent.join(VM_SLICE).join(&unit);
        if exists(&in_slice) {
            in_slice
        } else {
            parent.join(unit)
        }
    };
    let vms = running.iter().map(|(id, name)| Target {
        name: name.clone(),
        kind: GroupKind::Environment { id: id.clone() },
        cgroups: vec![vm_cgroup(id)],
    });
    let services = SERVICES
        .iter()
        .map(|service| parent.join(service))
        .filter(|cgroup| exists(cgroup) && cgroup != own);
    let backplane = Target {
        name: "Backplane".to_owned(),
        kind: GroupKind::Backplane,
        cgroups: std::iter::once(own.to_owned()).chain(services).collect(),
    };
    vms.chain(std::iter::once(backplane)).collect()
}

fn own_cgroup() -> Result<PathBuf, Error> {
    let cgroup = parse_file("/proc/self/cgroup", |text| {
        parse::cgroup_path(text).map(str::to_owned)
    })?;
    Ok(Path::new("/sys/fs/cgroup").join(cgroup.trim_start_matches('/')))
}

/// A cgroup's figures, or nothing if it has gone, as a VM's does when it
/// stops between finding the targets and reading them.
fn read_cgroup(cgroup: &Path) -> Option<CgroupReading> {
    let read = |file: &str| {
        fs::read_to_string(cgroup.join(file))
            .inspect_err(
                |error| debug!(cgroup = %cgroup.display(), file, %error, "cgroup file unreadable"),
            )
            .ok()
    };
    let number = |file: &str| read(file).and_then(|text| text.trim().parse::<u64>().ok());
    Some(CgroupReading {
        usage: parse::cpu_usage(&read("cpu.stat")?)?,
        memory: number("memory.current")?
            .saturating_sub(read("memory.stat").and_then(|text| parse::reclaimable(&text))?),
        // Swap accounting may be off, which counts as none.
        swap: number("memory.swap.current").unwrap_or(0),
        pids: parse::pids(&read("cgroup.procs")?),
    })
}

/// A process's figures, or nothing if it has exited since its cgroup was
/// read.
fn read_process(pid: u32) -> Option<ProcessReading> {
    let dir = PathBuf::from(format!("/proc/{pid}"));
    let stat = parse::proc_stat(&fs::read_to_string(dir.join("stat")).ok()?)?;
    let cmdline = fs::read(dir.join("cmdline")).unwrap_or_default();
    // Only the process's own user may read its io; anyone else's counts as
    // none.
    let io = fs::read_to_string(dir.join("io"))
        .ok()
        .and_then(|text| parse::io_bytes(&text))
        .unwrap_or(0);
    Some(ProcessReading {
        pid,
        name: parse::process_name(&cmdline, &stat.comm),
        state: stat.state,
        ticks: stat.ticks,
        rss: stat.rss,
        io,
    })
}

/// How busy each processor was between two readings, from 0 to 1.
fn busy_shares(before: &[CpuTimes], now: &[CpuTimes]) -> Vec<f32> {
    now.iter()
        .zip(before)
        .map(|(now, before)| {
            let busy = now.busy.saturating_sub(before.busy);
            let total = now.total.saturating_sub(before.total);
            #[allow(clippy::cast_precision_loss, reason = "a share")]
            let share = if total == 0 {
                0.0
            } else {
                busy as f32 / total as f32
            };
            share
        })
        .collect()
}

/// Splits each processor's busy share by the part of all the busy time the
/// environments and Backplane used, given in processors' worth. The kernel
/// does not say which processor ran what, so each gets the same split.
fn split_processors(busy: &[f32], used: Split<f32>) -> Vec<Split<f32>> {
    let all_busy: f32 = busy.iter().sum();
    let (environments, backplane) = if all_busy > 0.0 {
        let environments = (used.environments / all_busy).clamp(0.0, 1.0);
        let backplane = (used.backplane / all_busy).clamp(0.0, 1.0 - environments);
        (environments, backplane)
    } else {
        (0.0, 0.0)
    };
    busy.iter()
        .map(|&busy| Split {
            environments: busy * environments,
            backplane: busy * backplane,
            host: busy * (1.0 - environments - backplane),
        })
        .collect()
}

/// The memory and swap in use, split by who holds it. Cgroups count page
/// cache the host could reclaim, so their share is capped at what is in use.
fn memory_split(meminfo: &MemInfo, held: &Split<(u64, u64)>) -> (Split<u64>, Split<u64>) {
    let split = |used: u64, environments: u64, backplane: u64| {
        let environments = environments.min(used);
        let backplane = backplane.min(used - environments);
        Split {
            environments,
            backplane,
            host: used - environments - backplane,
        }
    };
    (
        split(
            meminfo.total.saturating_sub(meminfo.available),
            held.environments.0,
            held.backplane.0,
        ),
        split(
            meminfo.swap_total.saturating_sub(meminfo.swap_free),
            held.environments.1,
            held.backplane.1,
        ),
    )
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use backplane_protocol::control::system::{GroupKind, Split};

    use super::{MemInfo, Target, group_targets, memory_split, split_processors};

    #[test]
    fn finds_the_groups_cgroups() {
        let app = Path::new("/sys/fs/cgroup/user.slice/user@1000.service/app.slice");
        let own = app.join("backplaned.service");
        let running = [("xp".to_owned(), "Windows XP".to_owned())];
        let cases: [(&[&str], PathBuf, Vec<PathBuf>); 2] = [
            (
                &[
                    r"app-backplane\x2dvm.slice/backplane-vm@xp.service",
                    "displayd.service",
                ],
                app.join(r"app-backplane\x2dvm.slice/backplane-vm@xp.service"),
                vec![own.clone(), app.join("displayd.service")],
            ),
            (&[], app.join("backplane-vm@xp.service"), vec![own.clone()]),
        ];
        for (present, vm, backplane) in cases {
            let exists = |path: &Path| present.iter().any(|present| app.join(present) == path);
            assert_eq!(
                group_targets(&own, &running, exists),
                vec![
                    Target {
                        name: "Windows XP".to_owned(),
                        kind: GroupKind::Environment {
                            id: "xp".to_owned()
                        },
                        cgroups: vec![vm],
                    },
                    Target {
                        name: "Backplane".to_owned(),
                        kind: GroupKind::Backplane,
                        cgroups: backplane,
                    },
                ]
            );
        }
    }

    #[test]
    fn splits_processors() {
        let cases = [
            (
                vec![0.5, 1.0],
                Split {
                    environments: 0.75,
                    backplane: 0.375,
                    host: 0.0,
                },
                vec![
                    Split {
                        environments: 0.25,
                        backplane: 0.125,
                        host: 0.125,
                    },
                    Split {
                        environments: 0.5,
                        backplane: 0.25,
                        host: 0.25,
                    },
                ],
            ),
            (
                vec![0.0],
                Split {
                    environments: 0.0,
                    backplane: 0.0,
                    host: 0.0,
                },
                vec![Split::default()],
            ),
            (
                vec![0.5],
                Split {
                    environments: 2.0,
                    backplane: 1.0,
                    host: 0.0,
                },
                vec![Split {
                    environments: 0.5,
                    backplane: 0.0,
                    host: 0.0,
                }],
            ),
        ];
        for (busy, used, expected) in cases {
            assert_eq!(split_processors(&busy, used), expected);
        }
    }

    #[test]
    fn splits_memory() {
        let meminfo = MemInfo {
            total: 100,
            available: 40,
            swap_total: 10,
            swap_free: 8,
        };
        let cases = [
            (
                Split {
                    environments: (30, 1),
                    backplane: (5, 0),
                    host: (0, 0),
                },
                (
                    Split {
                        environments: 30,
                        backplane: 5,
                        host: 25,
                    },
                    Split {
                        environments: 1,
                        backplane: 0,
                        host: 1,
                    },
                ),
            ),
            (
                Split {
                    environments: (70, 5),
                    backplane: (5, 0),
                    host: (0, 0),
                },
                (
                    Split {
                        environments: 60,
                        backplane: 0,
                        host: 0,
                    },
                    Split {
                        environments: 2,
                        backplane: 0,
                        host: 0,
                    },
                ),
            ),
        ];
        for (held, expected) in cases {
            assert_eq!(memory_split(&meminfo, &held), expected);
        }
    }
}
