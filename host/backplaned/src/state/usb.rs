//! Keeping each host USB device in the VM the policy gives it.

use backplane_config::Class;
use backplane_protocol::{
    control::{Assignment, UsbEntry},
    vm::Request,
};
use backplane_service::display_chain;
use tracing::{error, info};

use super::State;
use crate::{
    rules,
    usb::{self, Device, Event, Kind},
};

/// A host USB device and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracked {
    pub device: Device,
    /// The VM it was redirected to by hand.
    pub redirect: Option<String>,
    /// The VM it was last given to.
    pub owner: Option<String>,
    /// Whether passing it through to `owner` worked.
    pub attached: bool,
}

impl Tracked {
    pub fn new(device: Device) -> Self {
        Self {
            device,
            redirect: None,
            owner: None,
            attached: false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RedirectError {
    #[error("no USB device at port {device}")]
    NoDevice { device: String },
    #[error("no VM {vm}")]
    NoVm { vm: String },
    #[error("VM {vm} is not running")]
    NotRunning { vm: String },
    #[error("{vm} is the management VM, which takes no USB devices")]
    Management { vm: String },
    #[error("USB device {device} is a root hub, part of the host's USB controller")]
    RootHub { device: String },
    #[error("USB device {device} is not redirected")]
    NotRedirected { device: String },
    #[error("failed to pass USB device {device} through to {vm}; see backplaned's log")]
    AttachFailed { device: String, vm: String },
}

impl State {
    /// Learns which devices the running VMs already hold, as they do when
    /// backplaned restarts. A device held by a portable VM, or held against
    /// the rules, was redirected to it. A VM holding a device that has gone
    /// lets it go. Redirected hubs are forgotten: their devices are adopted
    /// one by one.
    pub(super) fn adopt_usb(&mut self) {
        let held: Vec<(String, Vec<String>)> = self
            .running
            .iter_mut()
            .filter_map(|vm| match vm.list_usb() {
                Ok(ports) => Some((vm.id.clone(), ports)),
                Err(error) => {
                    error!(id = vm.id, error = %display_chain(&error), "failed to list the VM's USB devices");
                    None
                }
            })
            .collect();
        let keep = self.keep.clone();
        for (id, ports) in held {
            let portable = self
                .find(&id)
                .is_some_and(|vm| vm.definition.class == Class::Portable);
            for port in ports {
                let Some(tracked) = self.tracked_mut(&port) else {
                    self.request(&id, &Request::DetachUsb { device: port });
                    continue;
                };
                info!(port, id, "VM already holds USB device");
                let redirected =
                    portable || usb::rule(&tracked.device, &keep) != Assignment::Primary;
                tracked.owner = Some(id.clone());
                tracked.attached = true;
                tracked.redirect = redirected.then(|| id.clone());
            }
        }
    }

    pub(super) fn handle_usb_events(&mut self) {
        for event in self.watcher.events() {
            match event {
                Event::Added(device) => self.add_usb(device),
                Event::Removed { port } => self.remove_usb(&port),
            }
        }
        self.reconcile_usb();
    }

    fn add_usb(&mut self, device: Device) {
        info!(
            port = device.port,
            id = %device.id,
            name = device.name,
            kind = ?device.kind,
            "USB device plugged in"
        );
        match self.tracked_mut(&device.port) {
            // Bound again, with the same device still there.
            Some(tracked) if tracked.device == device => {}
            Some(_) => {
                self.remove_usb(&device.port);
                self.usb.push(Tracked::new(device));
            }
            None => self.usb.push(Tracked::new(device)),
        }
    }

    fn remove_usb(&mut self, port: &str) {
        let Some(index) = self
            .usb
            .iter()
            .position(|tracked| tracked.device.port == port)
        else {
            return;
        };
        let tracked = self.usb.remove(index);
        info!(port, owner = tracked.owner, "USB device unplugged");
        if let (Some(owner), true) = (tracked.owner, tracked.attached) {
            self.request(
                &owner,
                &Request::DetachUsb {
                    device: port.to_owned(),
                },
            );
        }
    }

    /// Forgets what the VMs that `stopped` held: QEMU let their devices go
    /// as it exited. Devices redirected to them go back to where the rules
    /// put them.
    pub(super) fn release_usb(&mut self, stopped: &[String]) {
        let is_stopped = |vm: &Option<String>| vm.as_ref().is_some_and(|vm| stopped.contains(vm));
        for tracked in &mut self.usb {
            if is_stopped(&tracked.redirect) {
                tracked.redirect = None;
            }
            if is_stopped(&tracked.owner) {
                tracked.owner = None;
                tracked.attached = false;
            }
        }
    }

    /// Moves every device whose policy owner has changed.
    pub(super) fn reconcile_usb(&mut self) {
        let primary = rules::running_primary(&self.running_rules()).map(str::to_owned);
        let moves: Vec<(String, Option<String>)> = self
            .usb
            .iter()
            .filter_map(|tracked| {
                let redirect = self.redirect_of(tracked).map(|(vm, _)| vm);
                let assignment = usb::assignment(&tracked.device, &self.keep, redirect.is_some());
                let owner = usb::owner(
                    tracked.device.kind,
                    assignment,
                    primary.as_deref(),
                    redirect,
                )
                .map(str::to_owned);
                (owner != tracked.owner).then(|| (tracked.device.port.clone(), owner))
            })
            .collect();
        for (port, owner) in moves {
            self.move_usb(&port, owner);
        }
        self.publish_usb();
        self.publish_device_rules();
    }

    fn move_usb(&mut self, port: &str, owner: Option<String>) {
        let Some(tracked) = self.tracked_mut(port).cloned() else {
            return;
        };
        if let (Some(previous), true) = (&tracked.owner, tracked.attached) {
            info!(port, vm = previous, "taking USB device from VM");
            self.request(
                previous,
                &Request::DetachUsb {
                    device: port.to_owned(),
                },
            );
        }
        let attached = owner.as_ref().is_some_and(|vm| {
            info!(port, vm, "passing USB device through");
            self.request(
                vm,
                &Request::AttachUsb {
                    device: port.to_owned(),
                    bus: tracked.device.bus,
                    address: tracked.device.address,
                },
            )
        });
        if let Some(tracked) = self.tracked_mut(port) {
            tracked.owner = owner;
            tracked.attached = attached;
        }
    }

    /// Where `tracked` was redirected to, by itself or with the nearest
    /// redirected hub it is behind, and that hub's port path in that case.
    fn redirect_of<'a>(&'a self, tracked: &'a Tracked) -> Option<(&'a str, Option<&'a str>)> {
        if let Some(vm) = &tracked.redirect {
            return Some((vm, None));
        }
        usb::hubs_above(&tracked.device.port).find_map(|hub| {
            self.usb
                .iter()
                .find(|above| above.device.port == hub)
                .and_then(|above| above.redirect.as_deref())
                .map(|vm| (vm, Some(hub)))
        })
    }

    fn tracked_mut(&mut self, port: &str) -> Option<&mut Tracked> {
        self.usb
            .iter_mut()
            .find(|tracked| tracked.device.port == port)
    }

    pub(super) fn usb_entries(&self) -> Vec<UsbEntry> {
        self.usb
            .iter()
            .map(|tracked| {
                let redirect = self.redirect_of(tracked);
                let is_hub = matches!(tracked.device.kind, Kind::RootHub | Kind::Hub);
                UsbEntry {
                    device: tracked.device.port.clone(),
                    id: tracked.device.id,
                    name: tracked.device.name.clone(),
                    kind: tracked.device.kind,
                    assignment: usb::assignment(&tracked.device, &self.keep, redirect.is_some()),
                    rule: usb::rule(&tracked.device, &self.keep),
                    through_hub: redirect.and_then(|(_, hub)| hub).map(str::to_owned),
                    owner: if is_hub {
                        redirect.map(|(vm, _)| vm.to_owned())
                    } else {
                        tracked.owner.clone()
                    },
                    attached: if is_hub {
                        redirect.is_some()
                    } else {
                        tracked.attached
                    },
                    super_speed: tracked.device.super_speed,
                }
            })
            .collect()
    }

    /// Moves `device` to the running VM `vm`, whatever the rules say. A hub
    /// takes the devices behind it.
    pub(super) fn redirect_usb(&mut self, device: &str, vm: &str) -> Result<(), RedirectError> {
        let class = self
            .find(vm)
            .map(|found| found.definition.class)
            .ok_or_else(|| RedirectError::NoVm { vm: vm.to_owned() })?;
        if class == Class::Management {
            return Err(RedirectError::Management { vm: vm.to_owned() });
        }
        if !self.is_running(vm) {
            return Err(RedirectError::NotRunning { vm: vm.to_owned() });
        }
        let tracked = self
            .tracked_mut(device)
            .ok_or_else(|| RedirectError::NoDevice {
                device: device.to_owned(),
            })?;
        if tracked.device.kind == Kind::RootHub {
            return Err(RedirectError::RootHub {
                device: device.to_owned(),
            });
        }
        tracked.redirect = Some(vm.to_owned());
        info!(device, vm, "redirecting USB device");
        self.reconcile_usb();
        self.attach_result(device)
    }

    /// Sends a redirected `device` back to where the rules put it.
    pub(super) fn return_usb(&mut self, device: &str) -> Result<(), RedirectError> {
        let tracked = self
            .tracked_mut(device)
            .ok_or_else(|| RedirectError::NoDevice {
                device: device.to_owned(),
            })?;
        if tracked.redirect.take().is_none() {
            return Err(RedirectError::NotRedirected {
                device: device.to_owned(),
            });
        }
        info!(device, "returning USB device");
        self.reconcile_usb();
        self.attach_result(device)
    }

    /// Fails if `device`, or for a hub any device behind it, should be in a
    /// VM but passing it through failed.
    fn attach_result(&self, device: &str) -> Result<(), RedirectError> {
        let behind = |tracked: &&Tracked| {
            tracked.device.port == device
                || usb::hubs_above(&tracked.device.port).any(|hub| hub == device)
        };
        let failed = self
            .usb
            .iter()
            .filter(behind)
            .find_map(|tracked| match tracked {
                Tracked {
                    owner: Some(vm),
                    attached: false,
                    ..
                } => Some((tracked.device.port.clone(), vm.clone())),
                _ => None,
            });
        match failed {
            Some((device, vm)) => Err(RedirectError::AttachFailed { device, vm }),
            None => Ok(()),
        }
    }
}
