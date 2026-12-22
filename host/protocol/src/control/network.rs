//! The Network page: the host's interfaces and how each environment reaches the network.

use std::net::{IpAddr, Ipv4Addr};

use serde::{Deserialize, Serialize};

use super::Class;
use crate::display;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    /// Join the saved Wi-Fi network with this SSID.
    JoinWifi { ssid: String },
    /// Turn the host's Wi-Fi on or off.
    SetWifi { enabled: bool },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Reply {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Update {
    /// The host's interfaces and routes, and each environment's network.
    State(Box<State>),
    /// The host's Wi-Fi and the saved networks in range, or none when
    /// `NetworkManager` cannot tell.
    Wifi(Option<display::Network>),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// Every interface but loopback, by name.
    pub interfaces: Vec<Interface>,
    pub ipv4_route: Option<DefaultRoute>,
    pub ipv6_route: Option<DefaultRoute>,
    /// Every VM, in the order of the VM list.
    pub environments: Vec<Environment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Interface {
    pub name: String,
    pub kind: InterfaceKind,
    /// The kernel's operational state is up.
    pub up: bool,
    /// A cable is plugged in, or a Wi-Fi network joined.
    pub carrier: bool,
    /// In Mb/s, when the link reports one.
    pub speed: Option<u32>,
    pub mac: Option<String>,
    /// The kernel driver of its device, for a physical interface.
    pub driver: Option<String>,
    /// The signal level of the joined Wi-Fi network, in dBm.
    pub signal: Option<i32>,
    pub addresses: Vec<Address>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InterfaceKind {
    Ethernet,
    WiFi,
    Bridge,
    /// Created in software, such as a veth pair or a TAP device.
    Virtual,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    pub ip: IpAddr,
    pub prefix: u8,
}

/// Where the host sends traffic for which it has no more specific route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultRoute {
    pub interface: String,
    pub gateway: Option<IpAddr>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Environment {
    pub id: String,
    pub name: String,
    pub class: Class,
    pub running: bool,
    /// How it reaches the network, if it has a network adapter.
    pub network: Option<UserNetwork>,
}

/// QEMU's user-mode NAT: a private network of the VM's own, which QEMU
/// translates onto the host's connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserNetwork {
    pub subnet: Ipv4Addr,
    pub prefix: u8,
    /// The host, as the guest sees it.
    pub gateway: Ipv4Addr,
    pub dns: Ipv4Addr,
    /// The address QEMU's DHCP server gives the guest.
    pub guest: Ipv4Addr,
}
