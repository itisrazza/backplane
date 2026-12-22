//! The Activity page's summary, process tree and charts, from the host's
//! samples.

use std::fmt::Write;

use backplane_protocol::control::system::{Activity, Group, GroupKind, ProcessState, Split};
use slint::Color;

use super::format;
use crate::{ChartLine, Meter, Process, Series};

/// How many characters of the pixel font a summary line holds.
const METER_WIDTH: usize = 31;

/// How many samples a chart spans, a second apart.
const CHART_SAMPLES: usize = 61;

/// A summary line, its bars split by shares of the whole, from 0 to 1.
fn meter(label: String, shares: Split<f32>, value: String) -> Meter {
    let capacity = METER_WIDTH.saturating_sub(label.chars().count() + value.chars().count() + 2);
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "a few dozen bars"
    )]
    let bars = |share: f32| (share.clamp(0.0, 1.0) * capacity as f32).round() as i32;
    // Rounded as running totals, so the parts never overrun the line.
    let environments = bars(shares.environments);
    let backplane = bars(shares.environments + shares.backplane) - environments;
    let kernel =
        bars(shares.environments + shares.backplane + shares.host) - environments - backplane;
    Meter {
        label: label.into(),
        environments,
        backplane,
        kernel,
        value: value.into(),
    }
}

fn label(text: String) -> Meter {
    Meter {
        label: text.into(),
        ..Meter::default()
    }
}

#[allow(clippy::cast_precision_loss, reason = "a share")]
fn shares(used: Split<u64>, total: u64) -> Split<f32> {
    if total == 0 {
        return Split::default();
    }
    let share = |bytes: u64| bytes as f32 / total as f32;
    Split {
        environments: share(used.environments),
        backplane: share(used.backplane),
        host: share(used.host),
    }
}

fn total<T: std::ops::Add<Output = T>>(split: Split<T>) -> T {
    split.environments + split.backplane + split.host
}

pub fn cpu_meters(activity: &Activity) -> Vec<Meter> {
    activity
        .processors
        .iter()
        .enumerate()
        .map(|(index, &split)| {
            meter(
                format!("CPU{index}"),
                split,
                format!("{:.0}%", total(split) * 100.0),
            )
        })
        .collect()
}

pub fn memory_meters(activity: &Activity) -> Vec<Meter> {
    let usage = |name: &str, used: Split<u64>, all: u64| {
        meter(
            name.to_owned(),
            shares(used, all),
            format!(
                "{}/{}",
                format::short_size(total(used)),
                format::short_size(all)
            ),
        )
    };
    let [one, five, fifteen] = activity.load;
    let vms = activity
        .groups
        .iter()
        .filter(|group| matches!(group.kind, GroupKind::Environment { .. }))
        .count();
    vec![
        usage("Mem", activity.memory_used, activity.memory_total),
        usage("Swap", activity.swap_used, activity.swap_total),
        label(format!("Load {one:.2} {five:.2} {fifteen:.2}")),
        label(format!(
            "Up {}  {vms} VMs on",
            format::clock_duration(activity.uptime)
        )),
    ]
}

fn state(state: ProcessState) -> &'static str {
    match state {
        ProcessState::Running => "Running",
        ProcessState::Sleeping => "Sleeping",
        ProcessState::Waiting => "Waiting",
        ProcessState::Stopped => "Stopped",
        ProcessState::Zombie => "Zombie",
        ProcessState::Idle => "Idle",
        ProcessState::Other => "",
    }
}

fn percent(cpu: f32) -> String {
    format!("{:.1}", cpu * 100.0)
}

/// Each VM and Backplane with its processes beneath, busiest first.
pub fn processes(groups: &[Group]) -> Vec<Process> {
    let mut groups: Vec<&Group> = groups.iter().collect();
    groups.sort_by(|a, b| b.usage.cpu.total_cmp(&a.usage.cpu));
    groups.into_iter().flat_map(group_rows).collect()
}

fn group_rows(group: &Group) -> Vec<Process> {
    let row = Process {
        name: group.name.as_str().into(),
        depth: 0,
        expanded: true,
        has_children: !group.processes.is_empty(),
        state: match group.kind {
            GroupKind::Environment { .. } => "Running",
            GroupKind::Backplane => "",
        }
        .into(),
        cpu: percent(group.usage.cpu).into(),
        memory: format::short_size(group.usage.memory).into(),
        disk: format::rate(group.usage.disk).into(),
        net: "".into(),
    };
    let mut processes: Vec<_> = group.processes.iter().collect();
    processes.sort_by(|a, b| b.usage.cpu.total_cmp(&a.usage.cpu));
    std::iter::once(row)
        .chain(processes.into_iter().map(|process| Process {
            name: process.name.as_str().into(),
            depth: 1,
            expanded: false,
            has_children: false,
            state: state(process.state).into(),
            cpu: percent(process.usage.cpu).into(),
            memory: format::short_size(process.usage.memory).into(),
            disk: format::rate(process.usage.disk).into(),
            net: "".into(),
        }))
        .collect()
}

fn color(colors: &[Color], index: usize) -> Color {
    colors
        .get(index % colors.len().max(1))
        .copied()
        .unwrap_or_default()
}

/// Path commands for `values`, each from 0 to 1, the newest at the right
/// edge of the chart's box and one a second before it.
fn path(values: &[f32]) -> String {
    let count = values.len().min(CHART_SAMPLES);
    let skipped = values.len() - count;
    let mut commands = String::new();
    for (index, value) in values.iter().skip(skipped).enumerate() {
        #[allow(clippy::cast_precision_loss, reason = "a few dozen samples")]
        let x = 1000.0 - (count - 1 - index) as f32 * 1000.0 / (CHART_SAMPLES - 1) as f32;
        let y = 100.0 - value.clamp(0.0, 1.0) * 100.0;
        let verb = if index == 0 { 'M' } else { 'L' };
        write!(commands, "{verb} {x:.1} {y:.1} ").expect("writing to a String cannot fail");
    }
    commands.trim_end().to_owned()
}

fn lines(
    groups: &[Group],
    colors: &[Color],
    values: impl Fn(&Group) -> Vec<f32>,
) -> Vec<ChartLine> {
    groups
        .iter()
        .enumerate()
        .map(|(index, group)| ChartLine {
            color: color(colors, index),
            commands: path(&values(group)).into(),
        })
        .collect()
}

/// Each group's share of all the processors, over the last minute.
pub fn cpu_lines(groups: &[Group], processors: usize, colors: &[Color]) -> Vec<ChartLine> {
    #[allow(clippy::cast_precision_loss, reason = "a few processors")]
    let processors = processors.max(1) as f32;
    lines(groups, colors, |group| {
        group
            .cpu_history
            .iter()
            .map(|cpu| cpu / processors)
            .collect()
    })
}

/// Each group's share of the memory, over the last minute.
pub fn memory_lines(groups: &[Group], memory: u64, colors: &[Color]) -> Vec<ChartLine> {
    #[allow(clippy::cast_precision_loss, reason = "a share")]
    let memory = memory.max(1) as f32;
    lines(groups, colors, |group| {
        #[allow(clippy::cast_precision_loss, reason = "a share")]
        let shares = group
            .memory_history
            .iter()
            .map(|&bytes| bytes as f32 / memory)
            .collect();
        shares
    })
}

/// What each chart line stands for.
pub fn legend(groups: &[Group], colors: &[Color]) -> Vec<Series> {
    groups
        .iter()
        .enumerate()
        .map(|(index, group)| Series {
            label: group.name.as_str().into(),
            color: color(colors, index),
            share: 0.0,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use backplane_protocol::control::system::{
        Activity, Group, GroupKind, Process as HostProcess, ProcessState, Split, Usage,
    };

    use super::*;

    fn group(name: &str, kind: GroupKind, cpu: f32, processes: Vec<HostProcess>) -> Group {
        Group {
            name: name.to_owned(),
            kind,
            usage: Usage {
                cpu,
                memory: 64 * 1024 * 1024,
                disk: 0,
            },
            processes,
            cpu_history: vec![0.5, 1.0],
            memory_history: vec![0, 1024],
        }
    }

    fn process(name: &str, cpu: f32) -> HostProcess {
        HostProcess {
            pid: 1,
            name: name.to_owned(),
            state: ProcessState::Sleeping,
            usage: Usage {
                cpu,
                memory: 6 * 1024 * 1024,
                disk: 40 * 1024,
            },
        }
    }

    fn environment(id: &str) -> GroupKind {
        GroupKind::Environment { id: id.to_owned() }
    }

    #[test]
    fn splits_meter_bars() {
        let split = |environments, backplane, host| Split {
            environments,
            backplane,
            host,
        };
        // "CPU0" and "50%" leave 22 bars.
        let cases = [
            (split(0.25, 0.125, 0.125), (6, 2, 3)),
            (split(0.0, 0.0, 0.0), (0, 0, 0)),
            (split(0.6, 0.3, 0.3), (13, 7, 2)),
        ];
        for (shares, (environments, backplane, kernel)) in cases {
            let meter = meter("CPU0".to_owned(), shares, "50%".to_owned());
            assert_eq!(
                (meter.environments, meter.backplane, meter.kernel),
                (environments, backplane, kernel),
                "{shares:?}"
            );
        }
    }

    #[test]
    fn summarises_memory() {
        let activity = Activity {
            processors: vec![],
            memory_total: 8 * 1024 * 1024 * 1024,
            memory_used: Split {
                environments: 2 * 1024 * 1024 * 1024,
                backplane: 0,
                host: 1024 * 1024 * 1024,
            },
            swap_total: 0,
            swap_used: Split::default(),
            load: [0.84, 0.71, 0.66],
            uptime: 11_565,
            groups: vec![
                group("Windows XP", environment("xp"), 0.0, vec![]),
                group("Backplane", GroupKind::Backplane, 0.0, vec![]),
            ],
        };
        let lines: Vec<(String, i32, String)> = memory_meters(&activity)
            .into_iter()
            .map(|meter| {
                (
                    meter.label.into(),
                    meter.environments + meter.backplane + meter.kernel,
                    meter.value.into(),
                )
            })
            .collect();
        assert_eq!(
            lines,
            vec![
                ("Mem".to_owned(), 8, "3G/8G".to_owned()),
                ("Swap".to_owned(), 0, "0/0".to_owned()),
                ("Load 0.84 0.71 0.66".to_owned(), 0, String::new()),
                ("Up 3:12:45  1 VMs on".to_owned(), 0, String::new()),
            ]
        );
    }

    #[test]
    fn lists_groups_busiest_first_with_their_processes() {
        let groups = [
            group(
                "Backplane",
                GroupKind::Backplane,
                0.01,
                vec![process("backplaned", 0.01)],
            ),
            group(
                "Windows XP",
                environment("xp"),
                0.382,
                vec![process("vm", 0.001), process("qemu-system-i386", 0.381)],
            ),
        ];
        let rows: Vec<(String, i32, String, String)> = processes(&groups)
            .into_iter()
            .map(|row| (row.name.into(), row.depth, row.state.into(), row.cpu.into()))
            .collect();
        let row = |name: &str, depth, state: &str, cpu: &str| {
            (name.to_owned(), depth, state.to_owned(), cpu.to_owned())
        };
        assert_eq!(
            rows,
            vec![
                row("Windows XP", 0, "Running", "38.2"),
                row("qemu-system-i386", 1, "Sleeping", "38.1"),
                row("vm", 1, "Sleeping", "0.1"),
                row("Backplane", 0, "", "1.0"),
                row("backplaned", 1, "Sleeping", "1.0"),
            ]
        );
    }

    #[test]
    fn draws_the_newest_samples_at_the_right() {
        let cases: [(&[f32], &str); 3] = [
            (&[], ""),
            (&[0.5], "M 1000.0 50.0"),
            (&[0.0, 1.0, 2.0], "M 966.7 100.0 L 983.3 0.0 L 1000.0 0.0"),
        ];
        for (values, expected) in cases {
            assert_eq!(path(values), expected);
        }
        let long: Vec<f32> = (0..70).map(|_| 0.0).collect();
        assert!(path(&long).starts_with("M 0.0 100.0 "));
    }

    #[test]
    fn scales_chart_lines() {
        let groups = [group("Windows XP", environment("xp"), 0.0, vec![])];
        let colors = [Color::from_rgb_u8(0, 0, 0x80)];
        assert_eq!(
            cpu_lines(&groups, 2, &colors),
            vec![ChartLine {
                color: colors[0],
                commands: "M 983.3 75.0 L 1000.0 50.0".into(),
            }]
        );
        assert_eq!(
            memory_lines(&groups, 2048, &colors),
            vec![ChartLine {
                color: colors[0],
                commands: "M 983.3 100.0 L 1000.0 50.0".into(),
            }]
        );
    }
}
