//! Serving the control API, to the management VM over vsock and to
//! backplanectl over the control socket.

use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use backplane_protocol::{
    self as protocol, Connection,
    control::{Message, Reply, Request, Update, VmStatus},
    vm,
    vsock::{self, MANAGER_CID},
};
use backplane_service::display_chain;
use tracing::{info, warn};

use super::State;
use crate::{
    Error,
    rules::{self, Switch},
};

/// A control API client.
pub(super) struct Control {
    connection: Connection,
    /// Whether it asked for updates.
    subscribed: bool,
    /// False once it has gone or failed; it is dropped at the next sweep.
    alive: bool,
}

impl Control {
    pub(super) fn new(stream: OwnedFd) -> Self {
        Self {
            connection: Connection::new(stream),
            subscribed: false,
            alive: true,
        }
    }

    pub(super) fn as_fd(&self) -> BorrowedFd<'_> {
        self.connection.as_fd()
    }

    fn receive(&mut self) -> Option<Request> {
        match self.connection.receive::<Request>() {
            Ok(received) => Some(received.message),
            Err(protocol::Error::Closed) => None,
            Err(error) => {
                warn!(error = %display_chain(&error), "dropping control client");
                None
            }
        }
    }

    fn send(&mut self, message: &Message) {
        if !self.alive {
            return;
        }
        if let Err(error) = self.connection.send(message, &[]) {
            warn!(error = %display_chain(&error), "dropping control client");
            self.alive = false;
        }
    }
}

impl State {
    /// Accepts the management VM's connections. Any other guest is refused:
    /// the control API is for the management VM alone.
    pub(super) fn accept_managers(&mut self, listener: &OwnedFd) -> Result<(), Error> {
        let accepted = vsock::accept_all(listener).map_err(Error::Accept)?;
        for (stream, peer) in accepted {
            match peer {
                Some(peer) if peer.cid == MANAGER_CID => {
                    info!(port = peer.port, "management VM connected");
                    self.controls.push(Control::new(stream));
                }
                peer => warn!(
                    ?peer,
                    "refusing a vsock connection not from the management VM"
                ),
            }
        }
        Ok(())
    }

    /// Answers the control clients that are readable, then drops those that
    /// have gone.
    pub(super) fn serve_controls(&mut self, readable: &[bool]) {
        let requests: Vec<(usize, Option<Request>)> = self
            .controls
            .iter_mut()
            .enumerate()
            .filter(|(index, _)| readable.get(*index).copied().unwrap_or(false))
            .map(|(index, control)| (index, control.receive()))
            .collect();
        for (index, request) in requests {
            match request {
                Some(request) => self.answer(index, &request),
                None => self.controls[index].alive = false,
            }
        }
        self.controls.retain(|control| control.alive);
    }

    fn answer(&mut self, index: usize, request: &Request) {
        info!(?request, "control request");
        let reply = self.perform_control(request);
        let control = &mut self.controls[index];
        control.send(&Message::Reply(reply));
        if *request == Request::Subscribe {
            control.subscribed = true;
            let updates: Vec<Update> = [
                Update::Vms {
                    vms: self.vm_statuses(),
                },
                Update::Usb {
                    devices: self.usb_entries(),
                },
            ]
            .into_iter()
            .chain(self.environments_updates())
            .chain(self.devices_updates())
            .chain(self.system_updates())
            .chain(self.network_updates())
            .chain(self.tray_updates())
            .collect();
            let control = &mut self.controls[index];
            for update in updates {
                control.send(&Message::Update(update));
            }
        }
    }

    fn perform_control(&mut self, request: &Request) -> Reply {
        let result = match request {
            Request::Subscribe => Ok(()),
            Request::ListVms => {
                return Reply::Vms {
                    vms: self.vm_statuses(),
                };
            }
            Request::ListUsb => {
                return Reply::Usb {
                    devices: self.usb_entries(),
                };
            }
            Request::Start { vm } => self.start_requested(vm),
            Request::SwitchTo { vm } => self.known(vm).map(|()| self.switch_to(vm)),
            Request::ShutDown { vm } => self.power(vm, &vm::Request::PowerDown),
            Request::PowerOff { vm } => self.power(vm, &vm::Request::PowerOff),
            Request::Reset { vm } => self.power(vm, &vm::Request::Reset),
            Request::Redirect { device, vm } => {
                self.redirect_usb(device, vm).map_err(|e| display_chain(&e))
            }
            Request::Return { device } => self.return_usb(device).map_err(|e| display_chain(&e)),
            Request::Environments(request) => self
                .environments_request(request)
                .map_err(|e| display_chain(&e)),
            Request::Devices(request) => {
                self.devices_request(request).map_err(|e| display_chain(&e))
            }
            Request::System(request) => self.system_request(request).map_err(|e| display_chain(&e)),
            Request::Network(request) => {
                self.network_request(request).map_err(|e| display_chain(&e))
            }
        };
        match result {
            Ok(()) => Reply::Done,
            Err(reason) => Reply::Failed { reason },
        }
    }

    fn known(&self, id: &str) -> Result<(), String> {
        self.find(id)
            .map(|_| ())
            .ok_or_else(|| format!("there is no VM {id}"))
    }

    /// Starts a VM without changing what is shown. A primary VM replaces the
    /// running one, which is asked to shut down first.
    fn start_requested(&mut self, id: &str) -> Result<(), String> {
        let target = self
            .find(id)
            .ok_or_else(|| format!("there is no VM {id}"))?;
        match rules::switch(target, &self.running_rules()) {
            Switch::Show => Ok(()),
            Switch::Start => {
                self.start(id);
                if !self.is_running(id) {
                    return Err(format!("{id} failed to start; see backplaned's log"));
                }
                self.vms_changed();
                Ok(())
            }
            Switch::Replace { running } => {
                let running = running.to_owned();
                info!(
                    running,
                    next = id,
                    "shutting down the primary VM to start another"
                );
                self.queued = Some(id.to_owned());
                self.power(&running, &vm::Request::PowerDown)
            }
        }
    }

    fn power(&mut self, id: &str, request: &vm::Request) -> Result<(), String> {
        self.known(id)?;
        if !self.is_running(id) {
            return Err(format!("{id} is not running"));
        }
        if self.request(id, request) {
            Ok(())
        } else {
            Err(format!(
                "{id} did not take the request; see backplaned's log"
            ))
        }
    }

    pub(super) fn vm_statuses(&self) -> Vec<VmStatus> {
        self.vms
            .iter()
            .map(|vm| VmStatus {
                id: vm.id.clone(),
                name: vm.definition.name.clone(),
                class: vm.definition.class,
                running: self.is_running(&vm.id),
                default: vm.id == self.default_vm,
                details: self.vm_details(vm),
                guest: self.guest_status(&vm.id),
            })
            .collect()
    }

    /// The VMs have started or stopped: tells displayd and the subscribed
    /// control clients.
    pub(super) fn vms_changed(&mut self) {
        self.broadcast(Self::send_vms);
        self.publish_vms();
    }

    pub(super) fn publish_vms(&mut self) {
        let update = Update::Vms {
            vms: self.vm_statuses(),
        };
        self.publish(&update);
    }

    pub(super) fn publish_usb(&mut self) {
        let update = Update::Usb {
            devices: self.usb_entries(),
        };
        self.publish(&update);
    }

    /// Whether any client wants updates, so periodic work is worth doing.
    pub(super) fn has_subscribers(&self) -> bool {
        self.controls.iter().any(|control| control.subscribed)
    }

    /// Sends `update` to every subscribed client.
    pub(super) fn publish(&mut self, update: &Update) {
        let message = Message::Update(update.clone());
        self.controls
            .iter_mut()
            .filter(|control| control.subscribed)
            .for_each(|control| control.send(&message));
    }
}
