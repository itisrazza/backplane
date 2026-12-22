//! The System page's sample data.

use std::fmt::Write;

use slint::Color;

use super::{model, plain};
use crate::{ChartLine, Data, Meter, Process, Series};

const SELECTION: Color = Color::from_rgb_u8(0x00, 0x00, 0x80);
const ACCENT: Color = Color::from_rgb_u8(0x00, 0x80, 0x80);
const WARNING: Color = Color::from_rgb_u8(0x9a, 0x4a, 0x00);
const MUTED: Color = Color::from_rgb_u8(0x80, 0x80, 0x80);

pub fn show(data: &Data) {
    activity(data);
    history(data);
    data.set_machine_model("[Laptop model]".into());
    data.set_machine_info(plain(&[
        &["Processor", "Intel Core i5-6300U, 4 threads"],
        &["Memory", "8 GiB"],
        &["Storage", "512 GB SSD"],
        &["Firmware", "UEFI, Secure Boot off"],
    ]));
    data.set_backplane_info(plain(&[
        &["Version", "1.00 (fbd78ff)"],
        &["Host", "NixOS 25.11, Linux 6.12"],
        &["KVM", "Available, Intel VT-x"],
        &["Up", "3 hours 12 minutes"],
    ]));
    data.set_screens(plain(&[
        &[
            "eDP-1",
            "Built-in panel, 1366×768 at 60 Hz, 309×174 mm, in use",
        ],
        &["HDMI-A-1", "Nothing connected"],
    ]));
    storage(data);
    data.set_date_long("Tuesday 22 December 2026, 21:38".into());
    data.set_events(plain(&[
        &["21:36:02", "backplaned", "Windows XP started"],
        &["21:35:58", "displayd", "Splash shown"],
        &["21:30:11", "vm", "Proxy VM: QMP connected"],
        &["19:02:40", "backplaned", "USB 1a86:7523 kept on the host"],
        &["18:55:03", "displayd", "Restarted after a crash"],
    ]));
    data.set_event_log(
        "18:55:03 displayd: lost DRM master\n\
         18:55:03 supervisord: displayd exited (signal 11)\n\
         18:55:04 supervisord: restarting displayd\n\
         18:55:04 displayd: reattached to 3 displays"
            .into(),
    );
}

fn meter(label: &str, environments: i32, backplane: i32, kernel: i32, value: &str) -> Meter {
    Meter {
        label: label.into(),
        environments,
        backplane,
        kernel,
        value: value.into(),
    }
}

fn activity(data: &Data) {
    data.set_cpu_meters(model(vec![
        meter("CPU0", 9, 2, 1, "48%"),
        meter("CPU1", 5, 2, 0, "31%"),
        meter("CPU2", 3, 1, 1, "22%"),
        meter("CPU3", 1, 2, 0, "12%"),
    ]));
    data.set_memory_meters(model(vec![
        meter("Mem", 7, 2, 1, "3.1G/7.6G"),
        meter("Swap", 0, 0, 0, "0K/0K"),
        meter("Load 0.84 0.71 0.66", 0, 0, 0, ""),
        meter("Up 3:12:45  3 envs on", 0, 0, 0, ""),
    ]));
    let process = |name: &str, depth, cells: [&str; 5]| Process {
        name: name.into(),
        depth,
        expanded: false,
        has_children: false,
        state: cells[0].into(),
        cpu: cells[1].into(),
        memory: cells[2].into(),
        disk: cells[3].into(),
        net: cells[4].into(),
    };
    let group = |name: &str, expanded, cells| Process {
        expanded,
        has_children: true,
        ..process(name, 0, cells)
    };
    data.set_processes(model(vec![
        group(
            "Windows XP",
            true,
            ["Running", "38.2", "512M", "1.2M/s", "14K/s"],
        ),
        process("vm", 1, ["Sleeping", "0.1", "6M", "0", "0"]),
        process(
            "qemu-system-i386",
            1,
            ["Running", "38.1", "541M", "1.2M/s", "14K/s"],
        ),
        group(
            "Management VM",
            false,
            ["Running", "6.4", "384M", "40K/s", "0"],
        ),
        group("Proxy VM", false, ["Running", "2.1", "256M", "0", "3K/s"]),
        group("Backplane", true, ["", "3.6", "68M", "8K/s", "0"]),
        process("supervisord", 1, ["Sleeping", "0.0", "4M", "0", "0"]),
        process("displayd", 1, ["Running", "3.1", "42M", "0", "0"]),
        process("backplaned", 1, ["Sleeping", "0.5", "22M", "8K/s", "0"]),
    ]));
}

/// A minute of samples, one a second, as path commands in the chart's box.
fn line(color: Color, sample: impl Fn(f32) -> f32) -> ChartLine {
    let mut commands = String::new();
    for second in 0..=60u8 {
        let t = f32::from(second);
        let x = t * 1000.0 / 60.0;
        let y = 100.0 - sample(t);
        let verb = if second == 0 { 'M' } else { 'L' };
        write!(commands, "{verb} {x:.1} {y:.1} ").expect("writing to a String cannot fail");
    }
    ChartLine {
        color,
        commands: commands.trim_end().into(),
    }
}

fn history(data: &Data) {
    data.set_cpu_history(model(vec![
        line(SELECTION, |t| 45.0 + 10.0 * (t / 5.0).sin()),
        line(ACCENT, |t| 8.0 + 3.0 * (t / 7.0 + 1.0).sin()),
        line(WARNING, |t| 3.0 + 1.5 * (t / 4.0).cos()),
    ]));
    data.set_memory_history(model(vec![
        line(SELECTION, |t| 82.0 + 0.04 * t),
        line(ACCENT, |_| 45.0),
        line(WARNING, |_| 41.0),
    ]));
    let legend = |label: &str, color| Series {
        label: label.into(),
        color,
        share: 0.0,
    };
    data.set_history_legend(model(vec![
        legend("Windows XP", SELECTION),
        legend("Management VM", ACCENT),
        legend("Proxy VM", WARNING),
    ]));
    data.set_memory_total("7.6G".into());
    data.set_memory_half("3.8G".into());
}

fn storage(data: &Data) {
    let series = |label: &str, color, share| Series {
        label: label.into(),
        color,
        share,
    };
    data.set_storage_use(model(vec![
        series("Environments", SELECTION, 0.34),
        series("Disc images", ACCENT, 0.12),
        series("Snapshots", WARNING, 0.06),
        series("Backplane", MUTED, 0.02),
    ]));
    data.set_storage_summary("System volume · 512 GB".into());
    data.set_storage_free("412 GiB free".into());
    data.set_storage_items(plain(&[
        &["Windows XP", "20.4 GiB", "3 snapshots"],
        &["Windows 7", "31.0 GiB", ""],
        &["Windows 2000", "8.2 GiB", ""],
        &["Disc images", "8.0 GiB", "5 files"],
        &["Proxy VM", "4.1 GiB", ""],
    ]));
}
