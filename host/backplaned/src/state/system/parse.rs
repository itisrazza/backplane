//! Making sense of the text procfs, sysfs and cgroupfs give.

use std::collections::HashSet;

use backplane_protocol::control::system::{ProcessState, Virtualization};

/// A processor's time from `/proc/stat`, in clock ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuTimes {
    pub busy: u64,
    pub total: u64,
}

/// Each processor's times, in order, without the line totalling them.
pub fn cpu_times(stat: &str) -> Vec<CpuTimes> {
    stat.lines()
        .filter_map(|line| line.strip_prefix("cpu"))
        .filter(|rest| rest.starts_with(|first: char| first.is_ascii_digit()))
        .map(|rest| {
            // user nice system idle iowait irq softirq steal; guest time is
            // already counted in user and nice.
            let fields: Vec<u64> = rest
                .split_whitespace()
                .skip(1)
                .take(8)
                .map(|field| field.parse().unwrap_or(0))
                .collect();
            let total = fields.iter().sum();
            let idle = fields.get(3).copied().unwrap_or(0) + fields.get(4).copied().unwrap_or(0);
            CpuTimes {
                busy: total - idle.min(total),
                total,
            }
        })
        .collect()
}

/// The figures from `/proc/meminfo` the activity page uses, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemInfo {
    pub total: u64,
    pub available: u64,
    pub swap_total: u64,
    pub swap_free: u64,
}

pub fn meminfo(text: &str) -> Option<MemInfo> {
    let field = |name: &str| {
        text.lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(key, _)| *key == name)
            .and_then(|(_, value)| value.trim().trim_end_matches(" kB").parse::<u64>().ok())
            .map(|kib| kib * 1024)
    };
    Some(MemInfo {
        total: field("MemTotal")?,
        available: field("MemAvailable")?,
        swap_total: field("SwapTotal")?,
        swap_free: field("SwapFree")?,
    })
}

pub fn loadavg(text: &str) -> Option<[f32; 3]> {
    let mut fields = text.split_whitespace().map(str::parse::<f32>);
    Some([
        fields.next()?.ok()?,
        fields.next()?.ok()?,
        fields.next()?.ok()?,
    ])
}

/// Whole seconds from `/proc/uptime`.
pub fn uptime(text: &str) -> Option<u64> {
    let seconds = text.split_whitespace().next()?;
    seconds.split('.').next()?.parse().ok()
}

/// The unified hierarchy's path from `/proc/<pid>/cgroup`.
pub fn cgroup_path(text: &str) -> Option<&str> {
    text.lines().find_map(|line| line.strip_prefix("0::"))
}

/// `usage_usec` from a cgroup's `cpu.stat`.
pub fn cpu_usage(text: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix("usage_usec "))
        .and_then(|value| value.trim().parse().ok())
}

/// The page cache a cgroup's `memory.current` counts that the host could
/// reclaim, from its `memory.stat`: its file pages but for shared memory,
/// which a guest's RAM may be.
pub fn reclaimable(text: &str) -> Option<u64> {
    let field = |name: &str| {
        text.lines()
            .filter_map(|line| line.split_once(' '))
            .find(|(key, _)| *key == name)
            .and_then(|(_, value)| value.trim().parse::<u64>().ok())
    };
    Some(field("file")?.saturating_sub(field("shmem")?))
}

/// The process ids in a cgroup's `cgroup.procs`.
pub fn pids(text: &str) -> Vec<u32> {
    text.lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

/// What the activity page uses from `/proc/<pid>/stat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcStat {
    pub comm: String,
    pub state: ProcessState,
    /// User and system time, in clock ticks.
    pub ticks: u64,
    /// Resident memory, in pages.
    pub rss: u64,
}

pub fn proc_stat(text: &str) -> Option<ProcStat> {
    // The command name is in parentheses and may hold spaces or parentheses
    // itself, so the fields after it start after the last one.
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let comm = text.get(open + 1..close)?.to_owned();
    let fields: Vec<&str> = text.get(close + 1..)?.split_whitespace().collect();
    // Counting from the state, the third field of the line.
    let field = |number: usize| fields.get(number - 3)?.parse::<u64>().ok();
    Some(ProcStat {
        comm,
        state: process_state(fields.first()?),
        ticks: field(14)? + field(15)?,
        rss: field(24)?,
    })
}

fn process_state(code: &str) -> ProcessState {
    match code {
        "R" => ProcessState::Running,
        "S" => ProcessState::Sleeping,
        "D" => ProcessState::Waiting,
        "T" | "t" => ProcessState::Stopped,
        "Z" | "X" => ProcessState::Zombie,
        "I" => ProcessState::Idle,
        _ => ProcessState::Other,
    }
}

/// The bytes a process has read from and written to storage, from
/// `/proc/<pid>/io`.
pub fn io_bytes(text: &str) -> Option<u64> {
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|value| value.trim().parse::<u64>().ok())
    };
    Some(field("read_bytes:")? + field("write_bytes:")?)
}

/// A process's name: its first argument's file name, or the kernel's
/// shorter command name when it has none.
pub fn process_name(cmdline: &[u8], comm: &str) -> String {
    cmdline
        .split(|&byte| byte == 0)
        .next()
        .map(String::from_utf8_lossy)
        .and_then(|first| {
            first
                .rsplit('/')
                .next()
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| comm.to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Processor {
    pub model: String,
    pub cores: u32,
    pub threads: u32,
    pub virtualization: Option<Virtualization>,
}

pub fn cpuinfo(text: &str) -> Processor {
    let blocks: Vec<Vec<(&str, &str)>> = text
        .split("\n\n")
        .map(|block| {
            block
                .lines()
                .filter_map(|line| line.split_once(':'))
                .map(|(key, value)| (key.trim(), value.trim()))
                .collect::<Vec<_>>()
        })
        .filter(|block| block.iter().any(|(key, _)| *key == "processor"))
        .collect();
    let value = |block: &[(&str, &'_ str)], name: &str| {
        block
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_owned())
    };
    let first = blocks.first().map(Vec::as_slice).unwrap_or_default();
    let threads = u32::try_from(blocks.len()).unwrap_or(u32::MAX);
    let cores: HashSet<(Option<String>, Option<String>)> = blocks
        .iter()
        .map(|block| (value(block, "physical id"), value(block, "core id")))
        .collect();
    let flags = value(first, "flags").unwrap_or_default();
    let has_flag = |flag: &str| flags.split_whitespace().any(|item| item == flag);
    let virtualization = if has_flag("vmx") {
        Some(Virtualization::IntelVtx)
    } else if has_flag("svm") {
        Some(Virtualization::AmdV)
    } else {
        None
    };
    Processor {
        model: value(first, "model name").map_or_else(String::new, |model| tidy_cpu_model(&model)),
        cores: u32::try_from(cores.len()).unwrap_or(u32::MAX),
        threads,
        virtualization,
    }
}

/// Drops the trademarks, the word CPU and the clock speed, so
/// `Intel(R) Core(TM) i5-7300U CPU @ 2.60GHz` reads `Intel Core i5-7300U`.
fn tidy_cpu_model(model: &str) -> String {
    let model = model.split(" @ ").next().unwrap_or(model);
    model
        .replace("(R)", "")
        .replace("(TM)", "")
        .split_whitespace()
        .filter(|word| *word != "CPU" && *word != "Processor")
        .collect::<Vec<_>>()
        .join(" ")
}

/// `PRETTY_NAME` from `/etc/os-release`.
pub fn os_name(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .map(|value| value.trim_matches('"').to_owned())
}

/// The machine's maker and model from the DMI table. Lenovo keep the
/// model's name in the product version and a type number in its name.
pub fn machine_model(vendor: &str, name: &str, version: &str) -> (String, String) {
    let vendor = vendor.trim();
    let model = if vendor.eq_ignore_ascii_case("lenovo") && !version.trim().is_empty() {
        version.trim()
    } else {
        name.trim()
    };
    (tidy_vendor(vendor), model.to_owned())
}

/// `LENOVO` reads `Lenovo`; short or mixed-case names such as `HP` or
/// `Dell Inc.` stay as they are.
fn tidy_vendor(vendor: &str) -> String {
    let shouting = vendor.len() > 3 && !vendor.chars().any(char::is_lowercase);
    if !shouting {
        return vendor.to_owned();
    }
    vendor
        .split(' ')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first
                    .to_uppercase()
                    .chain(chars.flat_map(char::to_lowercase))
                    .collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use backplane_protocol::control::system::{ProcessState, Virtualization};

    use super::*;

    #[test]
    fn reads_each_processors_times() {
        let stat = "cpu  10 0 10 80 0 0 0 0 0 0\n\
                    cpu0 5 1 4 40 10 0 0 0 3 0\n\
                    cpu1 2 0 1 7 0 0 0 0 0 0\n\
                    intr 1 2 3\n";
        assert_eq!(
            cpu_times(stat),
            vec![
                CpuTimes {
                    busy: 10,
                    total: 60
                },
                CpuTimes { busy: 3, total: 10 },
            ]
        );
    }

    #[test]
    fn reads_meminfo() {
        let text = "MemTotal:       16112956 kB\nMemFree:        11078748 kB\n\
                    MemAvailable:   14654980 kB\nSwapTotal:      0 kB\nSwapFree:       0 kB\n";
        assert_eq!(
            meminfo(text),
            Some(MemInfo {
                total: 16_112_956 * 1024,
                available: 14_654_980 * 1024,
                swap_total: 0,
                swap_free: 0,
            })
        );
        assert_eq!(meminfo("MemTotal: 1 kB\n"), None);
    }

    #[test]
    fn reads_small_files() {
        assert_eq!(
            loadavg("0.49 0.38 0.29 1/186 10518\n"),
            Some([0.49, 0.38, 0.29])
        );
        assert_eq!(uptime("46809.60 183149.91\n"), Some(46809));
        assert_eq!(
            cgroup_path("0::/user.slice/app.slice/backplaned.service\n"),
            Some("/user.slice/app.slice/backplaned.service")
        );
        assert_eq!(
            cpu_usage("usage_usec 28766\nuser_usec 15868\n"),
            Some(28766)
        );
        assert_eq!(pids("10205\n10206\n"), vec![10205, 10206]);
        assert_eq!(
            reclaimable("anon 900\nfile 300\nkernel 20\nshmem 100\nfile_mapped 5\n"),
            Some(200)
        );
        assert_eq!(
            io_bytes("rchar: 1\nread_bytes: 166\nwrite_bytes: 333\ncancelled_write_bytes: 0\n"),
            Some(499)
        );
    }

    #[test]
    fn reads_proc_stat() {
        let cases = [
            (
                "10206 (.qemu-system-i3) S 10205 10205 10205 0 -1 138412160 18932 0 0 0 17725 9602 0 0 20 0 9 0 4463351 1655705600 149997 18446744073709551615",
                Some(ProcStat {
                    comm: ".qemu-system-i3".to_owned(),
                    state: ProcessState::Sleeping,
                    ticks: 27327,
                    rss: 149_997,
                }),
            ),
            (
                "42 (a (b) c) R 1 1 1 0 -1 0 0 0 0 0 3 4 0 0 20 0 1 0 1 1 7 0",
                Some(ProcStat {
                    comm: "a (b) c".to_owned(),
                    state: ProcessState::Running,
                    ticks: 7,
                    rss: 7,
                }),
            ),
            ("42 (short) S 1", None),
        ];
        for (text, expected) in cases {
            assert_eq!(proc_stat(text), expected, "{text}");
        }
    }

    #[test]
    fn names_processes() {
        let cases: [(&[u8], &str, &str); 4] = [
            (b"/nix/store/x/bin/vm\0/home/vm/xp\0", "vm", "vm"),
            (
                b"qemu-system-i386\0-name\0",
                ".qemu-system-i3",
                "qemu-system-i386",
            ),
            (b"", "kworker", "kworker"),
            (b"/\0", "init", "init"),
        ];
        for (cmdline, comm, expected) in cases {
            assert_eq!(process_name(cmdline, comm), expected);
        }
    }

    #[test]
    fn reads_cpuinfo() {
        let block = |processor: u32, core: u32| {
            format!(
                "processor\t: {processor}\nmodel name\t: Intel(R) Core(TM) i5-7300U CPU @ 2.60GHz\n\
                 physical id\t: 0\ncore id\t\t: {core}\nflags\t\t: fpu vme vmx sse\n"
            )
        };
        let text = [block(0, 0), block(1, 1), block(2, 0), block(3, 1)].join("\n");
        assert_eq!(
            cpuinfo(&text),
            Processor {
                model: "Intel Core i5-7300U".to_owned(),
                cores: 2,
                threads: 4,
                virtualization: Some(Virtualization::IntelVtx),
            }
        );
    }

    #[test]
    fn tidies_cpu_models() {
        let cases = [
            (
                "Intel(R) Core(TM) i5-7300U CPU @ 2.60GHz",
                "Intel Core i5-7300U",
            ),
            (
                "AMD Ryzen 7 5800U with Radeon Graphics",
                "AMD Ryzen 7 5800U with Radeon Graphics",
            ),
            (
                "Intel(R) Pentium(R) M processor 1.73GHz",
                "Intel Pentium M processor 1.73GHz",
            ),
        ];
        for (model, expected) in cases {
            assert_eq!(tidy_cpu_model(model), expected);
        }
    }

    #[test]
    fn reads_os_release() {
        let text = "NAME=NixOS\nPRETTY_NAME=\"NixOS 26.11 (Zebra)\"\n";
        assert_eq!(os_name(text), Some("NixOS 26.11 (Zebra)".to_owned()));
    }

    #[test]
    fn names_machines() {
        let cases = [
            (
                ("LENOVO", "20L6S0DH1C", "ThinkPad T480"),
                ("Lenovo", "ThinkPad T480"),
            ),
            (
                ("Dell Inc.", "Latitude D630", "A10"),
                ("Dell Inc.", "Latitude D630"),
            ),
            (("HP", "EliteBook 840 G3", ""), ("HP", "EliteBook 840 G3")),
            (
                ("FUJITSU SIEMENS", "LIFEBOOK", ""),
                ("Fujitsu Siemens", "LIFEBOOK"),
            ),
        ];
        for ((vendor, name, version), (expected_vendor, expected_model)) in cases {
            assert_eq!(
                machine_model(vendor, name, version),
                (expected_vendor.to_owned(), expected_model.to_owned())
            );
        }
    }
}
