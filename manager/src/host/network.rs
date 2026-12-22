//! The Network page: the host's interfaces and how each environment reaches the network.

use std::net::IpAddr;

use backplane_protocol::{
    control::{
        Class, Request,
        network::{self, Environment, Interface, InterfaceKind, State, UserNetwork},
    },
    display,
};
use slint::{ComponentHandle, Image, ModelRc, SharedString};
use tracing::warn;

use super::Link;
use crate::{
    Data, HostCommands, Icons, ListRow, Manager, NetworkAdapter, TopologyKind, TopologyNode,
    VirtualNetwork, WifiNetwork, sample::model,
};

pub(super) fn connect(manager: &Manager, link: &Link) {
    let commands = manager.global::<HostCommands>();
    let sender = link.clone();
    commands.on_join_wifi(move |ssid| {
        sender.send(Request::Network(network::Request::JoinWifi {
            ssid: ssid.to_string(),
        }));
    });
    let sender = link.clone();
    commands.on_set_wifi(move |enabled| {
        sender.send(Request::Network(network::Request::SetWifi { enabled }));
    });
}

/// Empties what the page shows live, until `backplaned` sends it. The
/// firewall rules and diagnostics have nothing on the host behind them yet,
/// so they stay empty.
pub(super) fn clear(manager: &Manager) {
    let data = manager.global::<Data>();
    let empty = || model(Vec::new());
    data.set_connection_status(SharedString::new());
    data.set_internet_status(SharedString::new());
    data.set_interfaces(empty());
    data.set_environment_routes(empty());
    data.set_wifi_interface(SharedString::new());
    data.set_has_wifi(false);
    show_wifi(manager, None);
    data.set_wifi_adapters(model(Vec::new()));
    data.set_ethernet_summary(SharedString::new());
    data.set_ethernet_adapters(model(Vec::new()));
    data.set_virtual_networks(model(Vec::new()));
    data.set_topology_uplink(model(Vec::new()));
    data.set_topology_environments(model(Vec::new()));
    data.set_topology_portables(model(Vec::new()));
    data.set_firewall_rules(empty());
    data.set_diagnostics(model(Vec::new()));
    data.set_diagnostics_output(SharedString::new());
}

pub(super) fn show(weak: &slint::Weak<Manager>, update: network::Update) {
    let shown = weak.upgrade_in_event_loop(move |manager| match update {
        network::Update::State(state) => show_state(&manager, &state),
        network::Update::Wifi(wifi) => show_wifi(&manager, wifi.as_ref()),
    });
    if let Err(error) = shown {
        warn!(%error, "failed to show the network");
    }
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "a stub until a request has a reply of its own"
)]
pub(super) fn replied(
    _weak: &slint::Weak<Manager>,
    _request: network::Request,
    reply: network::Reply,
) {
    match reply {}
}

/// What `request` asked for, after "Could not".
pub(super) fn describe(request: &network::Request) -> String {
    match request {
        network::Request::JoinWifi { ssid } => format!("join {ssid}"),
        network::Request::SetWifi { enabled: true } => "turn on Wi-Fi".to_owned(),
        network::Request::SetWifi { enabled: false } => "turn off Wi-Fi".to_owned(),
    }
}

/// Shows the saved Wi-Fi networks in range, on the page and in the top bar's
/// flyout.
fn show_wifi(manager: &Manager, wifi: Option<&display::Network>) {
    let data = manager.global::<Data>();
    let icons = manager.global::<Icons>();
    let icon = |signal: u8| -> Image {
        match signal {
            60.. => icons.get_wifi(),
            30..60 => icons.get_wifi_2(),
            0..30 => icons.get_wifi_1(),
        }
    };
    data.set_wifi_on(wifi.is_some_and(|wifi| wifi.wifi_enabled));
    let networks = wifi.map(|wifi| wifi.wifi.as_slice()).unwrap_or_default();
    data.set_wifi_networks(model(
        networks
            .iter()
            .map(|network| ListRow {
                icon: icon(network.signal),
                cells: model(wifi_row(network).map(SharedString::from).to_vec()),
                depth: 0,
            })
            .collect(),
    ));
    data.set_nearby_networks(model(
        networks
            .iter()
            .map(|network| WifiNetwork {
                icon: icon(network.signal),
                name: network.ssid.as_str().into(),
                secured: network.secured,
                status: wifi_state(network).into(),
            })
            .collect(),
    ));
}

/// Name, secured, state.
fn wifi_row(network: &display::WifiNetwork) -> [&str; 3] {
    let secured = if network.secured { "yes" } else { "" };
    [&network.ssid, secured, wifi_state(network)]
}

fn wifi_state(network: &display::WifiNetwork) -> &'static str {
    if network.connected {
        "Connected"
    } else {
        "Saved"
    }
}

fn show_state(manager: &Manager, state: &State) {
    let data = manager.global::<Data>();
    data.set_has_wifi(of_kind(state, InterfaceKind::WiFi).next().is_some());
    data.set_connection_status(connection_status(state).into());
    data.set_internet_status(internet_status(state).into());
    data.set_interfaces(list(interface_rows(state)));
    data.set_environment_routes(list(environment_routes(state)));
    data.set_wifi_interface(summary(state, InterfaceKind::WiFi).into());
    data.set_wifi_adapters(adapters(state, InterfaceKind::WiFi));
    data.set_ethernet_summary(summary(state, InterfaceKind::Ethernet).into());
    data.set_ethernet_adapters(adapters(state, InterfaceKind::Ethernet));
    data.set_virtual_networks(model(
        networked(state)
            .map(|(environment, network)| virtual_network(environment, network))
            .collect(),
    ));
    data.set_topology_uplink(model(uplink(state)));
    data.set_topology_environments(model(topology_environments(state)));
}

fn list<const N: usize>(rows: Vec<[String; N]>) -> ModelRc<ListRow> {
    model(
        rows.into_iter()
            .map(|row| ListRow {
                cells: model(row.into_iter().map(SharedString::from).collect()),
                ..ListRow::default()
            })
            .collect(),
    )
}

fn adapters(state: &State, kind: InterfaceKind) -> ModelRc<NetworkAdapter> {
    model(
        of_kind(state, kind)
            .map(|interface| NetworkAdapter {
                name: interface.name.as_str().into(),
                details: list(
                    details(interface)
                        .into_iter()
                        .map(|(label, value)| [label.to_owned(), value])
                        .collect(),
                ),
            })
            .collect(),
    )
}

fn virtual_network(environment: &Environment, network: &UserNetwork) -> VirtualNetwork {
    let address = if environment.running {
        network.guest.to_string()
    } else {
        "Not running".to_owned()
    };
    VirtualNetwork {
        name: environment.name.as_str().into(),
        kind: "NAT".into(),
        subnet: format!("{}/{}", network.subnet, network.prefix).into(),
        gateway: network.gateway.to_string().into(),
        connected: list(vec![[environment.name.clone(), address]]),
    }
}

fn of_kind(state: &State, kind: InterfaceKind) -> impl Iterator<Item = &Interface> {
    state
        .interfaces
        .iter()
        .filter(move |interface| interface.kind == kind)
}

/// Every environment, leaving out the management VM.
fn environments(state: &State) -> impl Iterator<Item = &Environment> {
    state
        .environments
        .iter()
        .filter(|environment| environment.class != Class::Management)
}

/// The environments with a network adapter, and their networks.
fn networked(state: &State) -> impl Iterator<Item = (&Environment, &UserNetwork)> {
    environments(state).filter_map(|environment| Some((environment, environment.network.as_ref()?)))
}

fn kind_label(kind: InterfaceKind) -> &'static str {
    match kind {
        InterfaceKind::Ethernet => "Ethernet",
        InterfaceKind::WiFi => "Wi-Fi",
        InterfaceKind::Bridge => "Bridge",
        InterfaceKind::Virtual => "Virtual",
        InterfaceKind::Other => "Other",
    }
}

fn link_state(interface: &Interface) -> &'static str {
    match (interface.carrier, interface.up, interface.kind) {
        (true, true, _) => "Connected",
        (true, false, _) => "Link up",
        (false, _, InterfaceKind::Ethernet) => "No cable",
        (false, _, _) => "Not connected",
    }
}

/// The addresses worth showing: link-local IPv6 ones are left out.
fn shown_addresses(interface: &Interface) -> impl Iterator<Item = &network::Address> {
    interface
        .addresses
        .iter()
        .filter(|address| match address.ip {
            IpAddr::V4(_) => true,
            IpAddr::V6(ip) => !ip.is_unicast_link_local(),
        })
}

/// The interface's main address: its first IPv4 one, or else its first
/// IPv6 one.
fn main_address(interface: &Interface) -> Option<IpAddr> {
    shown_addresses(interface).next().map(|address| address.ip)
}

fn interface_rows(state: &State) -> Vec<[String; 3]> {
    state
        .interfaces
        .iter()
        .map(|interface| {
            let address = main_address(interface)
                .map_or_else(|| link_state(interface).to_owned(), |ip| ip.to_string());
            [
                interface.name.clone(),
                kind_label(interface.kind).to_owned(),
                address,
            ]
        })
        .collect()
}

/// The interface the host's default route leaves by, IPv4's first.
fn uplink_interface(state: &State) -> Option<&Interface> {
    let route = state.ipv4_route.as_ref().or(state.ipv6_route.as_ref())?;
    state
        .interfaces
        .iter()
        .find(|interface| interface.name == route.interface)
}

fn connection_status(state: &State) -> String {
    if let Some(interface) = uplink_interface(state) {
        return format!(
            "Connected through {} {}",
            kind_label(interface.kind),
            interface.name
        );
    }
    let linked = state.interfaces.iter().find(|interface| {
        interface.carrier
            && matches!(
                interface.kind,
                InterfaceKind::Ethernet | InterfaceKind::WiFi
            )
    });
    match linked {
        Some(interface) => format!("Connected to {}, with no route out", interface.name),
        None => "Not connected".to_owned(),
    }
}

/// Whether the host has somewhere to send traffic for the internet. Nothing
/// is sent to find out whether it arrives.
fn internet_status(state: &State) -> &'static str {
    match (&state.ipv4_route, &state.ipv6_route) {
        (Some(_), Some(_)) => "Default routes for IPv4 and IPv6",
        (Some(_), None) => "Default route for IPv4, none for IPv6",
        (None, Some(_)) => "Default route for IPv6, none for IPv4",
        (None, None) => "No default route",
    }
}

fn environment_routes(state: &State) -> Vec<[String; 2]> {
    environments(state)
        .map(|environment| {
            let route = match (&environment.network, environment.running) {
                (None, _) => "No network adapter",
                (Some(_), true) => "Through the host (NAT)",
                (Some(_), false) => "Not running (NAT)",
            };
            [environment.name.clone(), route.to_owned()]
        })
        .collect()
}

/// The page header's summary of the interfaces of `kind`.
fn summary(state: &State, kind: InterfaceKind) -> String {
    let found: Vec<&Interface> = of_kind(state, kind).collect();
    match found.as_slice() {
        [] => format!("No {} adapter", kind_label(kind)),
        [interface] => format!("{} · {}", interface.name, link_state(interface)),
        all => {
            let connected = all.iter().filter(|interface| interface.carrier).count();
            format!("{} adapters, {connected} connected", all.len())
        }
    }
}

fn details(interface: &Interface) -> Vec<(&'static str, String)> {
    let state = Some(("State", link_state(interface).to_owned()));
    let speed = interface
        .speed
        .map(|speed| ("Speed", format!("{speed} Mb/s")));
    let signal = interface
        .signal
        .map(|level| ("Signal", format!("{} ({level} dBm)", strength(level))));
    let addresses = shown_addresses(interface).map(|address| {
        let label = if address.ip.is_ipv4() { "IPv4" } else { "IPv6" };
        (label, format!("{}/{}", address.ip, address.prefix))
    });
    let mac = interface.mac.clone().map(|mac| ("MAC", mac));
    let driver = interface.driver.clone().map(|driver| ("Driver", driver));
    [state, speed, signal]
        .into_iter()
        .flatten()
        .chain(addresses)
        .chain([mac, driver].into_iter().flatten())
        .collect()
}

fn strength(level: i32) -> &'static str {
    match level {
        -55.. => "Strong",
        -70..-55 => "Fair",
        _ => "Weak",
    }
}

fn node(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    kind: TopologyKind,
) -> TopologyNode {
    TopologyNode {
        title: title.into(),
        detail: detail.into(),
        kind,
    }
}

/// The chain from the internet down to the host, when it has a way out.
fn uplink(state: &State) -> Vec<TopologyNode> {
    let host_title = "Host · NAT per environment";
    let Some(interface) = uplink_interface(state) else {
        return vec![node(host_title, "No route out", TopologyKind::Host)];
    };
    let route = state.ipv4_route.as_ref().or(state.ipv6_route.as_ref());
    let via = route.and_then(|route| route.gateway).map_or_else(
        || format!("via {}", interface.name),
        |gateway| format!("via {gateway}"),
    );
    let address = main_address(interface)
        .map(|ip| ip.to_string())
        .unwrap_or_default();
    let gateways: Vec<String> = networked(state)
        .map(|(_, network)| network.gateway.to_string())
        .collect();
    let host_detail = match gateways.first() {
        Some(gateway) if gateways.iter().all(|other| other == gateway) => {
            format!("{gateway} to each")
        }
        _ => String::new(),
    };
    vec![
        node("Internet", via, TopologyKind::Outside),
        node(
            format!("{} {}", kind_label(interface.kind), interface.name),
            address,
            TopologyKind::Running,
        ),
        node(host_title, host_detail, TopologyKind::Host),
    ]
}

/// The environments with a network adapter, under the host. Portable ones
/// reach the network through the host as the others do.
fn topology_environments(state: &State) -> Vec<TopologyNode> {
    networked(state)
        .map(|(environment, network)| {
            if environment.running {
                node(
                    environment.name.as_str(),
                    format!("{} · NAT", network.guest),
                    TopologyKind::Running,
                )
            } else {
                node(
                    environment.name.as_str(),
                    "Not running",
                    TopologyKind::Stopped,
                )
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    use backplane_protocol::control::{
        Class,
        network::{
            Address, DefaultRoute, Environment, Interface, InterfaceKind, State, UserNetwork,
        },
    };

    use super::{
        connection_status, details, environment_routes, interface_rows, internet_status, node,
        summary, topology_environments, uplink,
    };
    use crate::TopologyKind;

    const NAT: UserNetwork = UserNetwork {
        subnet: Ipv4Addr::new(10, 0, 2, 0),
        prefix: 24,
        gateway: Ipv4Addr::new(10, 0, 2, 2),
        dns: Ipv4Addr::new(10, 0, 2, 3),
        guest: Ipv4Addr::new(10, 0, 2, 15),
    };

    fn v4(a: u8, b: u8, c: u8, d: u8, prefix: u8) -> Address {
        Address {
            ip: IpAddr::V4(Ipv4Addr::new(a, b, c, d)),
            prefix,
        }
    }

    fn wifi() -> Interface {
        Interface {
            name: "wlp3s0".to_owned(),
            kind: InterfaceKind::WiFi,
            up: true,
            carrier: true,
            speed: None,
            mac: Some("38:ba:f8:56:f6:8a".to_owned()),
            driver: Some("iwlwifi".to_owned()),
            signal: Some(-49),
            addresses: vec![
                v4(192, 168, 0, 20, 24),
                Address {
                    ip: IpAddr::V6(Ipv6Addr::new(0xfdf9, 0x3b37, 0, 0, 0, 0, 0, 1)),
                    prefix: 64,
                },
                Address {
                    ip: IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1)),
                    prefix: 64,
                },
            ],
        }
    }

    fn ethernet() -> Interface {
        Interface {
            name: "enp0s31f6".to_owned(),
            kind: InterfaceKind::Ethernet,
            up: false,
            carrier: false,
            speed: None,
            mac: Some("e8:6a:64:00:c5:f4".to_owned()),
            driver: Some("e1000e".to_owned()),
            signal: None,
            addresses: Vec::new(),
        }
    }

    fn environment(name: &str, class: Class, running: bool, networked: bool) -> Environment {
        Environment {
            id: name.to_lowercase(),
            name: name.to_owned(),
            class,
            running,
            network: networked.then_some(NAT),
        }
    }

    fn route(interface: &str) -> DefaultRoute {
        DefaultRoute {
            interface: interface.to_owned(),
            gateway: Some(IpAddr::V4(Ipv4Addr::new(192, 168, 0, 1))),
        }
    }

    /// The test laptop: on Wi-Fi with an IPv4 default route, Ethernet
    /// unplugged, and a few VMs.
    fn laptop() -> State {
        State {
            interfaces: vec![ethernet(), wifi()],
            ipv4_route: Some(route("wlp3s0")),
            ipv6_route: None,
            environments: vec![
                environment("Windows XP", Class::Primary, true, true),
                environment("Manager", Class::Management, true, false),
                environment("Windows 2000", Class::Primary, false, true),
                environment("DOS", Class::Portable, false, false),
            ],
        }
    }

    fn offline() -> State {
        State {
            ipv4_route: None,
            ..laptop()
        }
    }

    fn strings<const N: usize>(rows: &[[&str; N]]) -> Vec<[String; N]> {
        rows.iter().map(|row| row.map(str::to_owned)).collect()
    }

    #[test]
    fn connection() {
        let cases = [
            (
                "routed",
                laptop(),
                "Connected through Wi-Fi wlp3s0",
                "Default route for IPv4, none for IPv6",
            ),
            (
                "linked, no route",
                offline(),
                "Connected to wlp3s0, with no route out",
                "No default route",
            ),
            (
                "no link",
                State {
                    interfaces: vec![ethernet()],
                    ..offline()
                },
                "Not connected",
                "No default route",
            ),
            (
                "both families",
                State {
                    ipv6_route: Some(route("wlp3s0")),
                    ..laptop()
                },
                "Connected through Wi-Fi wlp3s0",
                "Default routes for IPv4 and IPv6",
            ),
        ];
        for (name, state, status, internet) in cases {
            assert_eq!(connection_status(&state), status, "{name}");
            assert_eq!(internet_status(&state), internet, "{name}");
        }
    }

    #[test]
    fn interface_list() {
        assert_eq!(
            interface_rows(&laptop()),
            strings(&[
                ["enp0s31f6", "Ethernet", "No cable"],
                ["wlp3s0", "Wi-Fi", "192.168.0.20"],
            ])
        );
    }

    #[test]
    fn routes_leave_out_the_management_vm() {
        assert_eq!(
            environment_routes(&laptop()),
            strings(&[
                ["Windows XP", "Through the host (NAT)"],
                ["Windows 2000", "Not running (NAT)"],
                ["DOS", "No network adapter"],
            ])
        );
    }

    #[test]
    fn adapter_details() {
        let owned = |rows: &[(&'static str, &str)]| -> Vec<(&'static str, String)> {
            rows.iter()
                .map(|&(label, value)| (label, value.to_owned()))
                .collect()
        };
        let cases = [
            (
                wifi(),
                owned(&[
                    ("State", "Connected"),
                    ("Signal", "Strong (-49 dBm)"),
                    ("IPv4", "192.168.0.20/24"),
                    ("IPv6", "fdf9:3b37::1/64"),
                    ("MAC", "38:ba:f8:56:f6:8a"),
                    ("Driver", "iwlwifi"),
                ]),
            ),
            (
                ethernet(),
                owned(&[
                    ("State", "No cable"),
                    ("MAC", "e8:6a:64:00:c5:f4"),
                    ("Driver", "e1000e"),
                ]),
            ),
            (
                Interface {
                    up: true,
                    carrier: true,
                    speed: Some(1000),
                    ..ethernet()
                },
                owned(&[
                    ("State", "Connected"),
                    ("Speed", "1000 Mb/s"),
                    ("MAC", "e8:6a:64:00:c5:f4"),
                    ("Driver", "e1000e"),
                ]),
            ),
        ];
        for (interface, expected) in cases {
            assert_eq!(details(&interface), expected, "{}", interface.name);
        }
    }

    #[test]
    fn summaries() {
        let two = State {
            interfaces: vec![
                ethernet(),
                Interface {
                    name: "enp5s0".to_owned(),
                    carrier: true,
                    ..ethernet()
                },
            ],
            ..laptop()
        };
        let cases = [
            (
                "one Wi-Fi",
                laptop(),
                InterfaceKind::WiFi,
                "wlp3s0 · Connected",
            ),
            (
                "one Ethernet",
                laptop(),
                InterfaceKind::Ethernet,
                "enp0s31f6 · No cable",
            ),
            (
                "two Ethernet",
                two.clone(),
                InterfaceKind::Ethernet,
                "2 adapters, 1 connected",
            ),
            ("no Wi-Fi", two, InterfaceKind::WiFi, "No Wi-Fi adapter"),
        ];
        for (name, state, kind, expected) in cases {
            assert_eq!(summary(&state, kind), expected, "{name}");
        }
    }

    #[test]
    fn topology() {
        let cases = [
            (
                "routed",
                laptop(),
                vec![
                    node("Internet", "via 192.168.0.1", TopologyKind::Outside),
                    node("Wi-Fi wlp3s0", "192.168.0.20", TopologyKind::Running),
                    node(
                        "Host · NAT per environment",
                        "10.0.2.2 to each",
                        TopologyKind::Host,
                    ),
                ],
            ),
            (
                "no route",
                offline(),
                vec![node(
                    "Host · NAT per environment",
                    "No route out",
                    TopologyKind::Host,
                )],
            ),
        ];
        for (name, state, expected) in cases {
            assert_eq!(uplink(&state), expected, "{name}");
        }
        assert_eq!(
            topology_environments(&laptop()),
            vec![
                node("Windows XP", "10.0.2.15 · NAT", TopologyKind::Running),
                node("Windows 2000", "Not running", TopologyKind::Stopped),
            ]
        );
    }
}
