//! The Network page's sample data.

use super::{model, plain, rows};
use crate::{Check, Data, Icons, NetworkAdapter, TopologyKind, TopologyNode, VirtualNetwork};

pub fn show(data: &Data, icons: &Icons) {
    data.set_connection_status("[Connected to Wi-Fi network]".into());
    data.set_internet_status("[Reachable]".into());
    data.set_interfaces(plain(&[
        &["[wlan0]", "Wi-Fi", "[address]"],
        &["[eth0]", "Ethernet", "Not connected"],
    ]));
    data.set_environment_routes(plain(&[
        &["Windows XP", "Through the host (NAT)"],
        &["Proxy VM", "Through the management VM"],
        &["Ubuntu 10.04", "Not running"],
    ]));
    data.set_wifi_interface("[wlan0] · Connected to [Nistor]".into());
    data.set_wifi_networks(rows(&[
        (icons.get_wifi(), 0, &["[Nistor]", "yes", "Connected"]),
        (icons.get_wifi(), 0, &["[Nistor 5G]", "yes", "Saved"]),
        (icons.get_wifi_2(), 0, &["[Neighbour]", "yes", ""]),
        (icons.get_wifi_1(), 0, &["[Café free Wi-Fi]", "", ""]),
        (icons.get_wifi_1(), 0, &["[Printer setup]", "", ""]),
    ]));
    data.set_wifi_adapters(model(vec![NetworkAdapter {
        name: "[wlan0]".into(),
        details: plain(&[
            &["State", "Connected"],
            &["Signal", "Strong (-49 dBm)"],
            &["IPv4", "192.168.1.20/24"],
            &["MAC", "[38:ba:f8:56:f6:8a]"],
            &["Driver", "iwlwifi"],
        ]),
    }]));
    data.set_ethernet_summary("[eth0] · No cable".into());
    data.set_ethernet_adapters(model(vec![NetworkAdapter {
        name: "[eth0]".into(),
        details: plain(&[
            &["State", "No cable"],
            &["MAC", "[e8:6a:64:00:c5:f4]"],
            &["Driver", "e1000e"],
        ]),
    }]));
    data.set_virtual_networks(model(vec![VirtualNetwork {
        name: "BPnet0".into(),
        kind: "NAT".into(),
        subnet: "10.0.2.0/24".into(),
        gateway: "10.0.2.1".into(),
        connected: plain(&[
            &["Windows XP", "10.0.2.15"],
            &["Windows 2000", "Not running"],
        ]),
    }]));
    topology(data);
    data.set_firewall_rules(plain(&[
        &["In", "Windows XP", "TCP 3389 from 192.168.1.0/24", "Allow"],
        &["In", "Proxy VM", "TCP 8080 from host", "Allow"],
        &["Out", "Windows 2000", "Any", "Block"],
    ]));
    let check = |passed, text: &str| Check {
        passed,
        text: text.into(),
    };
    data.set_diagnostics(model(vec![
        check(true, "Wi-Fi [wlan0] is up"),
        check(true, "Gateway 192.168.1.1 answers"),
        check(true, "DNS resolves example.com"),
        check(false, "IPv6: no route"),
        check(true, "BPnet0 is forwarding"),
    ]));
    data.set_diagnostics_output(
        "$ ping -c 3 192.168.1.1\n\
         64 bytes from 192.168.1.1: seq=1 time=2.1 ms\n\
         64 bytes from 192.168.1.1: seq=2 time=1.8 ms\n\
         64 bytes from 192.168.1.1: seq=3 time=2.4 ms\n\
         3 sent, 3 received, 0% loss"
            .into(),
    );
}

fn topology(data: &Data) {
    let node = |title: &str, detail: &str, kind| TopologyNode {
        title: title.into(),
        detail: detail.into(),
        kind,
    };
    data.set_topology_uplink(model(vec![
        node("Internet", "via [Nistor]", TopologyKind::Outside),
        node("Wi-Fi [wlan0]", "192.168.1.20", TopologyKind::Running),
        node("Host · BPnet0 NAT", "10.0.2.1", TopologyKind::Host),
    ]));
    data.set_topology_environments(model(vec![
        node("Windows XP", "10.0.2.15 · primary", TopologyKind::Running),
        node("Windows 2000", "Not running", TopologyKind::Stopped),
        node("Management VM", "routes portables", TopologyKind::Running),
    ]));
    data.set_topology_portables(model(vec![node(
        "Proxy VM",
        "portable",
        TopologyKind::Outside,
    )]));
}
