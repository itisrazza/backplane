//! The Network page's part of the control API: the host's interfaces and
//! default routes, read from sysfs, procfs and `getifaddrs`, and how each VM
//! reaches the network.

use std::{
    collections::HashMap,
    fs, io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use backplane_config::Vm;
use backplane_protocol::{
    control::{
        Update,
        network::{
            self, Address, DefaultRoute, Environment, Interface, InterfaceKind, UserNetwork,
        },
    },
    display::Action,
};
use backplane_service::display_chain;
use nix::ifaddrs::getifaddrs;
use tracing::warn;

use super::{State, tray};

/// How often the page's state is read again while a client follows it.
const REFRESH: Duration = Duration::from_secs(3);

const NET: &str = "/sys/class/net";
const IPV4_ROUTES: &str = "/proc/net/route";
const IPV6_ROUTES: &str = "/proc/net/ipv6_route";
const WIRELESS: &str = "/proc/net/wireless";

/// What `-nic user` in host/vm/src/qemu.rs gives each VM: QEMU's defaults for
/// user-mode networking.
const USER_NETWORK: UserNetwork = UserNetwork {
    subnet: Ipv4Addr::new(10, 0, 2, 0),
    prefix: 24,
    gateway: Ipv4Addr::new(10, 0, 2, 2),
    dns: Ipv4Addr::new(10, 0, 2, 3),
    guest: Ipv4Addr::new(10, 0, 2, 15),
};

const ARPHRD_ETHER: u16 = 1;
const ARPHRD_LOOPBACK: u16 = 772;
const RTF_UP: u32 = 0x0001;
const RTF_GATEWAY: u32 = 0x0002;
const RTF_REJECT: u32 = 0x0200;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("failed to list the interfaces in {path}")]
    List {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to list the interfaces' addresses")]
    Addresses(#[source] nix::Error),
}

/// What the page's ticks keep between them.
#[derive(Debug, Default)]
pub(super) struct Network {
    /// What subscribers were last sent, while there are any.
    published: Option<network::State>,
    due: Option<Instant>,
}

impl State {
    pub(super) fn network_request(
        &mut self,
        request: &network::Request,
    ) -> Result<(), tray::Error> {
        self.change_tray(match request {
            network::Request::JoinWifi { ssid } => Action::JoinWifi { ssid: ssid.clone() },
            network::Request::SetWifi { enabled } => Action::SetWifi { enabled: *enabled },
        })
    }

    /// The updates a client gets when it subscribes.
    pub(super) fn network_updates(&self) -> Vec<Update> {
        self.network_state()
            .map(|state| Update::Network(network::Update::State(Box::new(state))))
            .into_iter()
            .collect()
    }

    /// When [`Self::network_tick`] next has work to do, if ever. The main loop
    /// wakes by then.
    pub(super) fn network_next_tick(&self) -> Option<Instant> {
        self.has_subscribers()
            .then(|| self.network.due.unwrap_or_else(Instant::now))
    }

    /// Called on every pass of the main loop, at `now`; reads the state again
    /// when due, and publishes it if it changed.
    pub(super) fn network_tick(&mut self, now: Instant) {
        if !self.has_subscribers() {
            self.network.published = None;
            return;
        }
        if self.network.due.is_some_and(|due| now < due) {
            return;
        }
        self.network.due = Some(now + REFRESH);
        let Some(state) = self.network_state() else {
            return;
        };
        // With nothing published, every subscriber is new since the last
        // tick and was sent the state when it subscribed.
        let Some(published) = self.network.published.replace(state.clone()) else {
            return;
        };
        if published != state {
            self.publish(&Update::Network(network::Update::State(Box::new(state))));
        }
    }

    /// The page's whole state, or nothing if the host's could not be read;
    /// the failure is logged.
    fn network_state(&self) -> Option<network::State> {
        let host = read_host()
            .inspect_err(|error| {
                warn!(error = %display_chain(error), "failed to read the host's network state");
            })
            .ok()?;
        let environments = self
            .vms
            .iter()
            .map(|vm| environment(vm, self.is_running(&vm.id)))
            .collect();
        Some(network::State {
            environments,
            ..host
        })
    }
}

fn environment(vm: &Vm, running: bool) -> Environment {
    Environment {
        id: vm.id.clone(),
        name: vm.definition.name.clone(),
        class: vm.definition.class,
        running,
        network: vm.definition.network.as_ref().map(|_| USER_NETWORK),
    }
}

/// The host's interfaces and default routes, with no environments.
fn read_host() -> Result<network::State, Error> {
    let mut addresses = addresses()?;
    let signals: HashMap<String, i32> = parse_wireless(&read_optional(Path::new(WIRELESS))?)
        .into_iter()
        .collect();
    let mut interfaces: Vec<Interface> = interface_names()?
        .into_iter()
        .filter_map(|name| {
            let addresses = addresses.remove(&name).unwrap_or_default();
            let signal = signals.get(&name).copied();
            interface(name, addresses, signal)
        })
        .collect();
    interfaces.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(network::State {
        interfaces,
        ipv4_route: parse_ipv4_default(&read(Path::new(IPV4_ROUTES))?),
        ipv6_route: parse_ipv6_default(&read_optional(Path::new(IPV6_ROUTES))?),
        environments: Vec::new(),
    })
}

fn read(path: &Path) -> Result<String, Error> {
    fs::read_to_string(path).map_err(|source| Error::Read {
        path: path.to_owned(),
        source,
    })
}

/// The file's text, or nothing when the kernel lacks it, such as
/// `/proc/net/wireless` with no Wi-Fi driver loaded.
fn read_optional(path: &Path) -> Result<String, Error> {
    match fs::read_to_string(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        result => result.map_err(|source| Error::Read {
            path: path.to_owned(),
            source,
        }),
    }
}

fn interface_names() -> Result<Vec<String>, Error> {
    let list_error = |source| Error::List {
        path: PathBuf::from(NET),
        source,
    };
    fs::read_dir(NET)
        .map_err(list_error)?
        .map(|entry| {
            entry
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .map_err(list_error)
        })
        .collect()
}

/// The interface `name` as sysfs describes it, unless it is loopback or has
/// gone since it was listed.
fn interface(name: String, addresses: Vec<Address>, signal: Option<i32>) -> Option<Interface> {
    let dir = Path::new(NET).join(&name);
    let kind_code = attribute(&dir, "type")?.parse().ok()?;
    let kind = kind(
        kind_code,
        dir.join("wireless").exists() || dir.join("phy80211").exists(),
        dir.join("bridge").exists(),
        dir.join("device").exists(),
    )?;
    Some(Interface {
        kind,
        up: attribute(&dir, "operstate").is_some_and(|state| state == "up"),
        carrier: attribute(&dir, "carrier").is_some_and(|carrier| carrier == "1"),
        speed: attribute(&dir, "speed").and_then(|speed| parse_speed(&speed)),
        mac: attribute(&dir, "address").filter(|mac| is_mac(mac)),
        driver: fs::read_link(dir.join("device/driver"))
            .ok()
            .and_then(|driver| Some(driver.file_name()?.to_string_lossy().into_owned())),
        signal,
        addresses,
        name,
    })
}

/// A sysfs attribute's value, or nothing when the kernel does not report it:
/// many, such as `speed` and `carrier`, fail to read while the link is down.
fn attribute(dir: &Path, name: &str) -> Option<String> {
    fs::read_to_string(dir.join(name))
        .ok()
        .map(|value| value.trim().to_owned())
}

fn kind(code: u16, wireless: bool, bridge: bool, has_device: bool) -> Option<InterfaceKind> {
    Some(match code {
        ARPHRD_LOOPBACK => return None,
        _ if wireless => InterfaceKind::WiFi,
        _ if bridge => InterfaceKind::Bridge,
        _ if !has_device => InterfaceKind::Virtual,
        ARPHRD_ETHER => InterfaceKind::Ethernet,
        _ => InterfaceKind::Other,
    })
}

/// The link speed in Mb/s; the kernel gives -1 when it is unknown.
fn parse_speed(text: &str) -> Option<u32> {
    text.parse::<i64>()
        .ok()
        .and_then(|speed| u32::try_from(speed).ok())
        .filter(|&speed| speed > 0)
}

fn is_mac(text: &str) -> bool {
    !text.is_empty() && text.split(':').any(|octet| octet != "00")
}

/// Every interface's IPv4 and IPv6 addresses, IPv4 first.
fn addresses() -> Result<HashMap<String, Vec<Address>>, Error> {
    let mut found: Vec<(String, Address)> = getifaddrs()
        .map_err(Error::Addresses)?
        .filter_map(|entry| {
            let address = entry.address.as_ref()?;
            let netmask = entry.netmask.as_ref();
            let address = if let Some(v4) = address.as_sockaddr_in() {
                Address {
                    ip: IpAddr::V4(v4.ip()),
                    prefix: netmask
                        .and_then(|mask| mask.as_sockaddr_in())
                        .map_or(32, |mask| prefix(&mask.ip().octets())),
                }
            } else {
                let v6 = address.as_sockaddr_in6()?;
                Address {
                    ip: IpAddr::V6(v6.ip()),
                    prefix: netmask
                        .and_then(|mask| mask.as_sockaddr_in6())
                        .map_or(128, |mask| prefix(&mask.ip().octets())),
                }
            };
            Some((entry.interface_name, address))
        })
        .collect();
    found.sort_by_key(|(_, address)| address.ip.is_ipv6());
    Ok(found
        .into_iter()
        .fold(HashMap::new(), |mut map, (name, address)| {
            map.entry(name).or_insert_with(Vec::new).push(address);
            map
        }))
}

fn prefix(mask: &[u8]) -> u8 {
    let ones: u32 = mask.iter().map(|byte| byte.count_ones()).sum();
    u8::try_from(ones).unwrap_or(u8::MAX)
}

/// The IPv4 default route with the lowest metric, from `/proc/net/route`.
fn parse_ipv4_default(text: &str) -> Option<DefaultRoute> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [
                interface,
                destination,
                gateway,
                flags,
                _,
                _,
                metric,
                mask,
                ..,
            ] = fields.as_slice()
            else {
                return None;
            };
            let flags = u32::from_str_radix(flags, 16).ok()?;
            let is_default = hex_u32(destination)? == 0 && hex_u32(mask)? == 0;
            if !is_default || flags & RTF_UP == 0 {
                return None;
            }
            let gateway = (flags & RTF_GATEWAY != 0)
                .then(|| hex_u32(gateway))
                .flatten()
                .map(|gateway| IpAddr::V4(Ipv4Addr::from(gateway.to_ne_bytes())));
            let metric: u32 = metric.parse().ok()?;
            Some((metric, *interface, gateway))
        })
        .min_by_key(|(metric, ..)| *metric)
        .map(|(_, interface, gateway)| DefaultRoute {
            interface: interface.to_owned(),
            gateway,
        })
}

fn hex_u32(text: &str) -> Option<u32> {
    u32::from_str_radix(text, 16).ok()
}

/// The IPv6 default route with the lowest metric, from
/// `/proc/net/ipv6_route`. Loopback's unreachable default is no route out.
fn parse_ipv6_default(text: &str) -> Option<DefaultRoute> {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [
                destination,
                length,
                _,
                _,
                next_hop,
                metric,
                _,
                _,
                flags,
                interface,
            ] = fields.as_slice()
            else {
                return None;
            };
            let flags = hex_u32(flags)?;
            let is_default = u128::from_str_radix(destination, 16).ok()? == 0
                && hex_u32(length)? == 0
                && *interface != "lo";
            if !is_default || flags & RTF_UP == 0 || flags & RTF_REJECT != 0 {
                return None;
            }
            let gateway = Some(u128::from_str_radix(next_hop, 16).ok()?)
                .filter(|&next_hop| next_hop != 0)
                .map(|next_hop| IpAddr::V6(Ipv6Addr::from(next_hop)));
            Some((hex_u32(metric)?, *interface, gateway))
        })
        .min_by_key(|(metric, ..)| *metric)
        .map(|(_, interface, gateway)| DefaultRoute {
            interface: interface.to_owned(),
            gateway,
        })
}

/// Each Wi-Fi interface's signal level in dBm, from `/proc/net/wireless`.
/// Only an interface that has joined a network is listed.
fn parse_wireless(text: &str) -> Vec<(String, i32)> {
    text.lines()
        .skip(2)
        .filter_map(|line| {
            let (name, rest) = line.split_once(':')?;
            let level = rest.split_whitespace().nth(2)?;
            let level = level.trim_end_matches('.').parse().ok()?;
            Some((name.trim().to_owned(), level))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    use backplane_protocol::control::network::{DefaultRoute, InterfaceKind};

    use super::{
        kind, parse_ipv4_default, parse_ipv6_default, parse_speed, parse_wireless, prefix,
    };

    const ROUTE_HEADER: &str =
        "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n";

    fn route(interface: &str, gateway: Option<IpAddr>) -> DefaultRoute {
        DefaultRoute {
            interface: interface.to_owned(),
            gateway,
        }
    }

    #[test]
    fn ipv4_default_route() {
        let gateway = Some(IpAddr::V4(Ipv4Addr::new(192, 168, 0, 1)));
        let cases = [
            ("no routes", String::new(), None),
            (
                "a default through a gateway",
                "wlp3s0\t00000000\t0100A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
                 wlp3s0\t0000A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0\n"
                    .to_owned(),
                Some(route("wlp3s0", gateway)),
            ),
            (
                "only the local subnet",
                "wlp3s0\t0000A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0\n".to_owned(),
                None,
            ),
            (
                "the lowest metric wins",
                "wlp3s0\t00000000\t0100A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
                 enp0s31f6\t00000000\t0100A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n"
                    .to_owned(),
                Some(route("enp0s31f6", gateway)),
            ),
            (
                "a point-to-point default with no gateway",
                "wg0\t00000000\t00000000\t0001\t0\t0\t0\t00000000\t0\t0\t0\n".to_owned(),
                Some(route("wg0", None)),
            ),
            (
                "a route that is down",
                "wlp3s0\t00000000\t0100A8C0\t0002\t0\t0\t600\t00000000\t0\t0\t0\n".to_owned(),
                None,
            ),
        ];
        for (name, routes, expected) in cases {
            let text = format!("{ROUTE_HEADER}{routes}");
            assert_eq!(parse_ipv4_default(&text), expected, "{name}");
        }
    }

    #[test]
    fn ipv6_default_route() {
        let local = "fdf93b37fcdb428f0000000000000000 40 00000000000000000000000000000000 00 00000000000000000000000000000000 00000258 00000002 00000000 00000001   wlp3s0\n";
        let unreachable = "00000000000000000000000000000000 00 00000000000000000000000000000000 00 00000000000000000000000000000000 ffffffff 00000001 00000000 00200200       lo\n";
        let default = "00000000000000000000000000000000 00 00000000000000000000000000000000 00 fe800000000000000000000000000001 00000400 00000002 00000000 00450003   wlp3s0\n";
        let gateway = Some(IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1)));
        let cases = [
            ("no routes", String::new(), None),
            (
                "only local routes and loopback's unreachable default",
                format!("{local}{unreachable}"),
                None,
            ),
            (
                "a default through a router",
                format!("{local}{default}{unreachable}"),
                Some(route("wlp3s0", gateway)),
            ),
        ];
        for (name, text, expected) in cases {
            assert_eq!(parse_ipv6_default(&text), expected, "{name}");
        }
    }

    #[test]
    fn wireless_signal() {
        let header = "Inter-| sta-|   Quality        |   Discarded packets               | Missed | WE\n \
                      face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22\n";
        let cases = [
            ("not joined", String::new(), vec![]),
            (
                "joined",
                "wlp3s0: 0000   61.  -49.  -256        0      0      0      0      3        0\n"
                    .to_owned(),
                vec![("wlp3s0".to_owned(), -49)],
            ),
        ];
        for (name, rows, expected) in cases {
            assert_eq!(
                parse_wireless(&format!("{header}{rows}")),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn interface_kind() {
        let cases = [
            ("loopback", (772, false, false, false), None),
            ("Wi-Fi", (1, true, false, true), Some(InterfaceKind::WiFi)),
            (
                "Ethernet",
                (1, false, false, true),
                Some(InterfaceKind::Ethernet),
            ),
            (
                "bridge",
                (1, false, true, false),
                Some(InterfaceKind::Bridge),
            ),
            (
                "veth",
                (1, false, false, false),
                Some(InterfaceKind::Virtual),
            ),
            (
                "WireGuard",
                (65534, false, false, false),
                Some(InterfaceKind::Virtual),
            ),
            (
                "WWAN modem",
                (519, false, false, true),
                Some(InterfaceKind::Other),
            ),
        ];
        for (name, (code, wireless, bridge, device), expected) in cases {
            assert_eq!(kind(code, wireless, bridge, device), expected, "{name}");
        }
    }

    #[test]
    fn link_speed() {
        let cases = [("1000", Some(1000)), ("-1", None), ("0", None), ("", None)];
        for (text, expected) in cases {
            assert_eq!(parse_speed(text), expected, "{text:?}");
        }
    }

    #[test]
    fn netmask_prefix() {
        let cases: [(&[u8], u8); 3] = [
            (&[255, 255, 255, 0], 24),
            (&[255, 255, 255, 255], 32),
            (&[0xff; 8], 64),
        ];
        for (mask, expected) in cases {
            assert_eq!(prefix(mask), expected, "{mask:?}");
        }
    }
}
