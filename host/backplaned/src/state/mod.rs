use std::{
    fs, mem,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

mod control;
mod devices;
mod environments;
mod guest;
mod network;
mod system;
mod tray;
mod usb;

use backplane_config::{Settings, UsbId, Vm};
use backplane_protocol::{
    self as protocol, Connection,
    display::{Action, Report, Update, VmEntry},
    vm::Request,
};
use backplane_service::display_chain;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
};
use tracing::{error, info, warn};

use crate::{
    Error,
    rules::{self, Running, Switch},
    usb::{Device, Watcher},
    vm::RunningVm,
};

use self::{
    control::Control, devices::Devices, environments::Environments, guest::Guests,
    network::Network, system::System, tray::Tray, usb::Tracked,
};

pub(crate) use self::guest::leave_out_cid_clashes;

const SIGNALS: usize = 0;
const DISPLAY_LISTENER: usize = 1;
const CONTROL_LISTENER: usize = 2;
const MANAGER_LISTENER: usize = 3;
const USB: usize = 4;
const GUEST_LISTENER: usize = 5;
/// The running VMs come next, then the displayd connections, then the
/// control API ones, then the guest services links.
const VMS: usize = 6;

/// The sockets `backplaned` serves.
pub struct Sockets {
    pub signals: UnixStream,
    pub displays: UnixListener,
    pub controls: UnixListener,
    /// The control API for the management VM, on vsock.
    pub managers: OwnedFd,
    /// Guest services links from guests set to vsock.
    pub guests: OwnedFd,
}

pub struct State {
    /// Holds the configuration files.
    home: PathBuf,
    runtime: PathBuf,
    vms: Vec<Vm>,
    /// The VM that starts when the machine does.
    default_vm: String,
    running: Vec<RunningVm>,
    foreground: Option<String>,
    /// A primary VM to start once the running one has shut down.
    queued: Option<String>,
    displays: Vec<Connection>,
    controls: Vec<Control>,
    /// USB devices the host keeps.
    keep: Vec<UsbId>,
    watcher: Watcher,
    usb: Vec<Tracked>,
    power_off_when_idle: bool,
    /// What each page of the control API keeps.
    environments: Environments,
    devices: Devices,
    system: System,
    network: Network,
    guests: Guests,
    tray: Tray,
    /// What to do with the host once every VM has shut down, when the menu
    /// asked for it.
    host_power: Option<HostPower>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostPower {
    PowerOff,
    Reboot,
}

impl State {
    /// Takes over the VMs already `running`, and the USB devices they hold.
    pub fn new(
        (home, runtime): (&Path, &Path),
        vms: Vec<Vm>,
        running: Vec<RunningVm>,
        settings: Settings,
        (watcher, devices): (Watcher, Vec<Device>),
        power_off_when_idle: bool,
    ) -> Self {
        let mut state = Self {
            home: home.to_owned(),
            runtime: runtime.to_owned(),
            vms,
            default_vm: settings.default_vm,
            running,
            foreground: None,
            queued: None,
            displays: Vec::new(),
            controls: Vec::new(),
            keep: settings.usb.keep,
            watcher,
            usb: devices.into_iter().map(Tracked::new).collect(),
            power_off_when_idle,
            environments: Environments::default(),
            devices: Devices::default(),
            system: System::default(),
            network: Network::default(),
            guests: Guests::default(),
            tray: Tray::default(),
            host_power: None,
        };
        state.foreground = rules::fallback_foreground(&state.running_rules()).map(str::to_owned);
        state.adopt_usb();
        state.reconcile_usb();
        state
    }

    /// Starts the default VM and the portable VMs marked to autostart, and
    /// shows the default VM, unless they were started already. That happens
    /// when backplaned restarts while VMs are running.
    pub fn start_boot_vms_once(&mut self) -> Result<(), Error> {
        let default = self.default_vm.clone();
        let default = default.as_str();
        let marker = self.marker();
        if marker.exists() {
            return Ok(());
        }
        info!("Backplane starting; starting the boot VMs");
        let ids: Vec<String> = rules::boot_vms(&self.vms, default)
            .into_iter()
            .map(|vm| vm.id.clone())
            .collect();
        for id in &ids {
            self.start(id);
        }
        self.foreground = if self.is_running(default) {
            Some(default.to_owned())
        } else {
            rules::fallback_foreground(&self.running_rules()).map(str::to_owned)
        };
        fs::write(&marker, b"").map_err(|source| Error::Marker {
            path: marker,
            source,
        })
    }

    /// Present once the boot VMs have been started, until every VM has shut
    /// down. It lives in the runtime directory, which is emptied when the host
    /// restarts.
    fn marker(&self) -> PathBuf {
        self.runtime.join("backplaned.started")
    }

    /// Serves displayd and the control API until a signal arrives. VMs keep
    /// running after backplaned exits; it reconnects to them when it starts
    /// again.
    pub fn serve(&mut self, sockets: &Sockets) -> Result<(), Error> {
        loop {
            let readable = self.wait(sockets)?;
            let is_readable = |index| readable.get(index).copied().unwrap_or(false);

            if is_readable(SIGNALS) {
                info!("signal received, exiting");
                return Ok(());
            }
            let displays_start = VMS + self.running.len();
            let controls_start = displays_start + self.displays.len();
            let guests_start = controls_start + self.controls.len();
            let vms_readable = readable.get(VMS..displays_start).unwrap_or_default();
            let displays_readable = readable
                .get(displays_start..controls_start)
                .unwrap_or_default();
            let controls_readable = readable
                .get(controls_start..guests_start)
                .unwrap_or_default();
            let guests_readable = readable.get(guests_start..).unwrap_or_default();

            let actions = self.receive_actions(displays_readable);
            let guest_requests = self.receive_guests(guests_readable);
            self.check_vms(vms_readable);
            for action in actions {
                self.perform(action);
            }
            for (vm, request) in guest_requests {
                self.perform_guest_request(&vm, request);
            }
            if is_readable(USB) {
                self.handle_usb_events();
            }
            self.serve_controls(controls_readable);
            self.tick();

            // New connections come last, so the indices above still match.
            if is_readable(DISPLAY_LISTENER) {
                let accepted =
                    backplane_service::accept_all(&sockets.displays).map_err(Error::Accept)?;
                accepted
                    .into_iter()
                    .map(Connection::new)
                    .for_each(|display| self.add_display(display));
            }
            if is_readable(CONTROL_LISTENER) {
                let accepted =
                    backplane_service::accept_all(&sockets.controls).map_err(Error::Accept)?;
                info!(count = accepted.len(), "backplanectl connected");
                self.controls.extend(
                    accepted
                        .into_iter()
                        .map(|stream| Control::new(stream.into())),
                );
            }
            if is_readable(MANAGER_LISTENER) {
                self.accept_managers(&sockets.managers)?;
            }
            if is_readable(GUEST_LISTENER) {
                self.accept_guests(&sockets.guests)?;
            }
        }
    }

    fn wait(&self, sockets: &Sockets) -> Result<Vec<bool>, Error> {
        let fixed = [
            sockets.signals.as_fd(),
            sockets.displays.as_fd(),
            sockets.controls.as_fd(),
            sockets.managers.as_fd(),
            self.watcher.as_fd(),
            sockets.guests.as_fd(),
        ];
        let mut fds: Vec<PollFd> = fixed
            .into_iter()
            .chain(self.running.iter().map(AsFd::as_fd))
            .chain(self.displays.iter().map(AsFd::as_fd))
            .chain(self.controls.iter().map(Control::as_fd))
            .chain(self.guest_fds())
            .map(|fd: BorrowedFd| PollFd::from_borrowed_fd(fd, PollFlags::IN))
            .collect();
        let timeout = self.next_tick().map(|due| {
            let wait = due.saturating_duration_since(Instant::now());
            Timespec {
                tv_sec: wait.as_secs().try_into().unwrap_or(i64::MAX),
                tv_nsec: wait.subsec_nanos().into(),
            }
        });
        match poll(&mut fds, timeout.as_ref()) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(errno) => return Err(Error::Poll(errno)),
        }
        Ok(fds
            .iter()
            .map(|fd| {
                fd.revents()
                    .intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR)
            })
            .collect())
    }

    /// When the control API's pages next have periodic work to do.
    fn next_tick(&self) -> Option<Instant> {
        [
            self.devices_next_tick(),
            self.system_next_tick(),
            self.network_next_tick(),
            self.guests_next_tick(),
            self.tray_next_tick(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn tick(&mut self) {
        let now = Instant::now();
        self.devices_tick(now);
        self.system_tick(now);
        self.network_tick(now);
        self.guests_tick(now);
        self.tray_tick(now);
    }

    fn running_rules(&self) -> Vec<Running<'_>> {
        self.running
            .iter()
            .filter_map(|running| {
                self.find(&running.id).map(|vm| Running {
                    id: &vm.id,
                    class: vm.definition.class,
                })
            })
            .collect()
    }

    fn find(&self, id: &str) -> Option<&Vm> {
        self.vms.iter().find(|vm| vm.id == id)
    }

    fn is_running(&self, id: &str) -> bool {
        self.running.iter().any(|vm| vm.id == id)
    }

    fn running_mut(&mut self, id: &str) -> Option<&mut RunningVm> {
        self.running.iter_mut().find(|vm| vm.id == id)
    }

    /// Starts a VM. A failure is logged; the other VMs carry on.
    fn start(&mut self, id: &str) {
        if self.is_running(id) {
            return;
        }
        match RunningVm::start(id, &self.runtime) {
            Ok(vm) => {
                self.running.push(vm);
                self.reconcile_usb();
            }
            Err(error) => error!(id, error = %display_chain(&error), "failed to start VM"),
        }
    }

    fn add_display(&mut self, mut display: Connection) {
        info!("displayd connected");
        if self.send_vms(&mut display)
            && self.send_foreground(&mut display)
            && self.send_tray(&mut display)
        {
            self.displays.push(display);
        }
    }

    /// Sends an update to every displayd, dropping those that cannot take it.
    fn broadcast(&mut self, send: fn(&mut Self, &mut Connection) -> bool) {
        let mut displays = mem::take(&mut self.displays);
        displays.retain_mut(|display| send(self, display));
        self.displays.append(&mut displays);
    }

    fn send_vms(&mut self, display: &mut Connection) -> bool {
        let vms = self
            .vms
            .iter()
            .map(|vm| VmEntry {
                id: vm.id.clone(),
                name: vm.definition.name.clone(),
                class: vm.definition.class,
                running: self.is_running(&vm.id),
                agent: self
                    .guest_status(&vm.id)
                    .is_some_and(|guest| guest.responsive),
            })
            .collect();
        keep_display(display.send(&Update::Vms { vms }, &[]))
    }

    /// Tells `display` what to show.
    fn send_foreground(&mut self, display: &mut Connection) -> bool {
        let foreground = self.foreground.clone();
        let opened = foreground
            .as_deref()
            .and_then(|id| self.running_mut(id).map(|vm| (id, vm.open_display())));
        let result = match opened {
            Some((id, Ok(fd))) => {
                display.send(&Update::Foreground { vm: id.to_owned() }, &[fd.as_fd()])
            }
            Some((id, Err(error))) => {
                error!(id, error = %display_chain(&error), "failed to open the VM's display");
                display.send(&Update::NoForeground, &[])
            }
            None => display.send(&Update::NoForeground, &[]),
        };
        keep_display(result)
    }

    /// Reads what the displayd connections that are readable report, dropping
    /// those that have gone. Returns the menu choices, to perform once the VMs
    /// have been checked.
    fn receive_actions(&mut self, readable: &[bool]) -> Vec<Action> {
        let mut reports = Vec::new();
        let mut index = 0;
        self.displays.retain_mut(|display| {
            let is_readable = readable.get(index).copied().unwrap_or(false);
            index += 1;
            if !is_readable {
                return true;
            }
            match display.receive::<Report>() {
                Ok(received) => {
                    reports.push(received.message);
                    true
                }
                Err(protocol::Error::Closed) => {
                    info!("displayd disconnected");
                    false
                }
                Err(error) => {
                    warn!(error = %display_chain(&error), "dropping displayd");
                    false
                }
            }
        });
        reports
            .into_iter()
            .filter_map(|report| match report {
                Report::Action(action) => Some(action),
                Report::Screens { outputs } => {
                    self.set_screens(outputs);
                    None
                }
            })
            .collect()
    }

    fn perform(&mut self, action: Action) {
        info!(?action, "menu action");
        match action {
            Action::SwitchTo { vm } => self.switch_to(&vm),
            Action::ShutDownGuest { vm } => {
                self.request(&vm, &Request::PowerDown);
            }
            Action::PowerOffGuest { vm } => {
                self.request(&vm, &Request::PowerOff);
            }
            Action::ResetGuest { vm } => {
                self.request(&vm, &Request::Reset);
            }
            Action::ShutDownHost => self.shut_down_host(HostPower::PowerOff),
            Action::RestartHost => self.shut_down_host(HostPower::Reboot),
            Action::JoinWifi { .. }
            | Action::SetWifi { .. }
            | Action::SetVolume { .. }
            | Action::SetMute { .. } => {
                if let Err(error) = self.change_tray(action) {
                    warn!(error = %display_chain(&error), "failed to change the tray");
                }
            }
        }
    }

    /// Shuts every guest down; the host follows once they have.
    fn shut_down_host(&mut self, power: HostPower) {
        self.host_power = Some(power);
        let running: Vec<String> = self.running.iter().map(|vm| vm.id.clone()).collect();
        if running.is_empty() {
            self.on_idle();
        }
        for id in running {
            self.request(&id, &Request::PowerDown);
        }
    }

    /// Sends `request` to the running VM `id`. A failure is logged. Returns
    /// whether it succeeded.
    fn request(&mut self, id: &str, request: &Request) -> bool {
        let Some(vm) = self.running_mut(id) else {
            warn!(id, ?request, "VM is not running");
            return false;
        };
        vm.request(request.clone())
            .inspect_err(|error| {
                error!(id, ?request, error = %display_chain(error), "request to VM failed");
            })
            .is_ok()
    }

    fn switch_to(&mut self, id: &str) {
        let Some(target) = self.find(id) else {
            warn!(id, "no such VM to switch to");
            return;
        };
        match rules::switch(target, &self.running_rules()) {
            Switch::Show => {}
            Switch::Start => {
                self.start(id);
                self.vms_changed();
            }
            Switch::Replace { running } => {
                info!(
                    running,
                    next = id,
                    "shutting down the primary VM to start another"
                );
                let running = running.to_owned();
                self.queued = Some(id.to_owned());
                self.request(&running, &Request::PowerDown);
                return;
            }
        }
        if self.is_running(id) {
            self.show(Some(id.to_owned()));
        }
    }

    fn show(&mut self, foreground: Option<String>) {
        info!(foreground, "foreground changed");
        self.foreground = foreground;
        self.broadcast(Self::send_foreground);
    }

    /// Notices the VMs whose `vm` processes have gone.
    fn check_vms(&mut self, readable: &[bool]) {
        let mut index = 0;
        let mut stopped = Vec::new();
        self.running.retain_mut(|vm| {
            let is_readable = readable.get(index).copied().unwrap_or(false);
            index += 1;
            let keep = !is_readable || vm.check();
            if !keep {
                info!(id = vm.id, "VM has shut down");
                stopped.push(vm.id.clone());
            }
            keep
        });
        if !stopped.is_empty() {
            self.on_stopped(&stopped);
        }
    }

    fn on_stopped(&mut self, stopped: &[String]) {
        self.release_usb(stopped);
        self.guests_stopped(stopped);
        let primary_running = rules::running_primary(&self.running_rules()).is_some();
        let queued = self.queued.take_if(|_| !primary_running);
        if let Some(id) = &queued {
            info!(id, "starting the queued primary VM");
            self.start(id);
        }
        self.reconcile_usb();
        self.vms_changed();

        let next = queued
            .filter(|id| self.is_running(id))
            .or_else(|| self.foreground.clone().filter(|id| !stopped.contains(id)))
            .or_else(|| rules::fallback_foreground(&self.running_rules()).map(str::to_owned));
        if next != self.foreground {
            self.show(next);
        }
        if self.running.is_empty() {
            self.on_idle();
        }
    }

    /// Every VM has shut down.
    fn on_idle(&self) {
        let marker = self.marker();
        if let Err(error) = fs::remove_file(&marker) {
            error!(path = %marker.display(), %error, "failed to remove the started marker");
        }
        if !self.power_off_when_idle {
            info!(asked = ?self.host_power, "every VM has shut down; leaving the host running");
            return;
        }
        let command = match self.host_power {
            Some(HostPower::Reboot) => "reboot",
            Some(HostPower::PowerOff) | None => "poweroff",
        };
        info!(command, "every VM has shut down; powering off the host");
        match Command::new("systemctl").arg(command).status() {
            Ok(status) if status.success() => {}
            Ok(status) => error!(command, %status, "systemctl failed"),
            Err(error) => error!(command, %error, "failed to run systemctl"),
        }
    }
}

fn keep_display(result: Result<(), protocol::Error>) -> bool {
    match result {
        Ok(()) => true,
        Err(error) => {
            warn!(error = %display_chain(&error), "dropping displayd");
            false
        }
    }
}
