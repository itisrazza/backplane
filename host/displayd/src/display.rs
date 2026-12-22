use std::{
    fs::{self, File, OpenOptions},
    io,
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
};

use backplane_protocol::display as protocol;
use drm::{
    Device as _, DriverCapability,
    buffer::DrmFourcc,
    control::{
        Device as _, Event, Mode, ModeTypeFlags, PageFlipFlags, ResourceHandles, connector, crtc,
        dumbbuffer::DumbBuffer, framebuffer,
    },
};
use tracing::{error, info};

use crate::frame::Frame;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to open DRM device {path}")]
    Open {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to list DRM devices in {path}")]
    ListCards {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("no DRM cards found in {path}")]
    NoCard { path: PathBuf },
    #[error("failed to become DRM master on {path}; is another display server running?")]
    NotMaster {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("DRM device {path} does not support dumb buffers")]
    NoDumbBuffers { path: PathBuf },
    #[error("no connected display found on {path}")]
    NoConnector { path: PathBuf },
    #[error("connector {connector} reports no modes")]
    NoModes { connector: String },
    #[error("no CRTC can drive connector {connector}")]
    NoCrtc { connector: String },
    #[error("cannot present while a page flip is still pending")]
    FlipPending,
    #[error("DRM operation failed: {operation}")]
    Drm {
        operation: &'static str,
        #[source]
        source: io::Error,
    },
}

fn drm_error(operation: &'static str) -> impl FnOnce(io::Error) -> Error {
    move |source| Error::Drm { operation, source }
}

struct Card(File);

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl drm::Device for Card {}
impl drm::control::Device for Card {}

struct Buffer {
    dumb: DumbBuffer,
    framebuffer: framebuffer::Handle,
}

struct Output {
    connector: connector::Handle,
    name: String,
    mode: Mode,
    crtc: crtc::Handle,
}

/// A single display output, double-buffered with dumb buffers.
pub struct Display {
    card: Card,
    output: Output,
    /// Every connector, as `backplaned` is told about them.
    screens: Vec<protocol::Output>,
    buffers: [Buffer; 2],
    front: usize,
    mode_set: bool,
    flip_pending: bool,
    saved_crtc: crtc::Info,
}

impl Display {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|source| Error::Open {
                path: path.to_owned(),
                source,
            })?;
        let card = Card(file);

        card.acquire_master_lock()
            .map_err(|source| Error::NotMaster {
                path: path.to_owned(),
                source,
            })?;

        let dumb_buffers = card
            .get_driver_capability(DriverCapability::DumbBuffer)
            .map_err(drm_error("query dumb buffer capability"))?;
        if dumb_buffers == 0 {
            return Err(Error::NoDumbBuffers {
                path: path.to_owned(),
            });
        }

        let resources = card
            .resource_handles()
            .map_err(drm_error("get resource handles"))?;
        let connectors: Vec<connector::Info> = resources
            .connectors()
            .iter()
            .map(|&handle| card.get_connector(handle, true))
            .collect::<Result<_, _>>()
            .map_err(drm_error("get connector"))?;
        let output = find_output(&card, &resources, &connectors, path)?;
        let screens = connectors
            .iter()
            .map(|info| describe(info, &output))
            .collect();
        let saved_crtc = card
            .get_crtc(output.crtc)
            .map_err(drm_error("get current CRTC state"))?;

        let (width, height) = output.mode.size();
        let buffers = [
            create_buffer(&card, width.into(), height.into())?,
            create_buffer(&card, width.into(), height.into())?,
        ];

        info!(
            connector = output.name,
            width,
            height,
            refresh = output.mode.vrefresh(),
            "display opened"
        );

        Ok(Self {
            card,
            output,
            screens,
            buffers,
            front: 0,
            mode_set: false,
            flip_pending: false,
            saved_crtc,
        })
    }

    /// Every connector of the card, and which one is drawn on.
    pub fn screens(&self) -> &[protocol::Output] {
        &self.screens
    }

    pub fn is_flip_pending(&self) -> bool {
        self.flip_pending
    }

    /// Draws into the back buffer and shows it on the next vblank.
    pub fn present(&mut self, draw: impl FnOnce(&mut Frame)) -> Result<(), Error> {
        if self.flip_pending {
            return Err(Error::FlipPending);
        }

        let back = 1 - self.front;
        let buffer = &mut self.buffers[back];
        let (width, height) = drm::buffer::Buffer::size(&buffer.dumb);
        let pitch = drm::buffer::Buffer::pitch(&buffer.dumb);
        let mut mapping = self
            .card
            .map_dumb_buffer(&mut buffer.dumb)
            .map_err(drm_error("map dumb buffer"))?;
        draw(&mut Frame::new(width, height, pitch, mapping.as_mut()));
        drop(mapping);

        let framebuffer = self.buffers[back].framebuffer;
        if self.mode_set {
            self.card
                .page_flip(self.output.crtc, framebuffer, PageFlipFlags::EVENT, None)
                .map_err(drm_error("queue page flip"))?;
            self.flip_pending = true;
        } else {
            self.card
                .set_crtc(
                    self.output.crtc,
                    Some(framebuffer),
                    (0, 0),
                    &[self.output.connector],
                    Some(self.output.mode),
                )
                .map_err(drm_error("set CRTC"))?;
            self.mode_set = true;
            self.front = back;
        }
        Ok(())
    }

    /// Processes pending DRM events. Call when the device is readable.
    pub fn dispatch(&mut self) -> Result<(), Error> {
        let events = self
            .card
            .receive_events()
            .map_err(drm_error("receive events"))?;
        for event in events {
            if let Event::PageFlip(flip) = event
                && flip.crtc == self.output.crtc
            {
                self.flip_pending = false;
                self.front = 1 - self.front;
            }
        }
        Ok(())
    }
}

impl AsFd for Display {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.card.as_fd()
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        let saved = &self.saved_crtc;
        let restore = self.card.set_crtc(
            saved.handle(),
            saved.framebuffer(),
            saved.position(),
            &[self.output.connector],
            saved.mode(),
        );
        if let Err(error) = restore {
            error!(%error, "failed to restore previous CRTC state");
        }

        for buffer in &self.buffers {
            if let Err(error) = self.card.destroy_framebuffer(buffer.framebuffer) {
                error!(%error, "failed to destroy framebuffer");
            }
        }
    }
}

const DRI_DIR: &str = "/dev/dri";

/// The lowest-numbered card in /dev/dri.
// TODO: choose a card with a connected panel, or let configuration pick one.
pub fn first_card() -> Result<PathBuf, Error> {
    let dir = Path::new(DRI_DIR);
    let list_error = |source| Error::ListCards {
        path: dir.to_owned(),
        source,
    };
    let entries = fs::read_dir(dir)
        .map_err(list_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(list_error)?;
    entries
        .iter()
        .filter_map(|entry| {
            let name = entry.file_name();
            let number = name.to_str()?.strip_prefix("card")?.parse::<u32>().ok()?;
            Some((number, entry.path()))
        })
        .min_by_key(|&(number, _)| number)
        .map(|(_, path)| path)
        .ok_or_else(|| Error::NoCard {
            path: dir.to_owned(),
        })
}

fn connector_name(info: &connector::Info) -> String {
    format!("{}-{}", info.interface().as_str(), info.interface_id())
}

fn is_internal(info: &connector::Info) -> bool {
    matches!(
        info.interface(),
        connector::Interface::EmbeddedDisplayPort
            | connector::Interface::LVDS
            | connector::Interface::DSI
    )
}

fn preferred_mode(info: &connector::Info) -> Option<Mode> {
    info.modes()
        .iter()
        .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
        .or_else(|| info.modes().first())
        .copied()
}

/// A connector as `backplaned` is told about it.
fn describe(info: &connector::Info, output: &Output) -> protocol::Output {
    let in_use = info.handle() == output.connector;
    protocol::Output {
        name: connector_name(info),
        internal: is_internal(info),
        connected: info.state() == connector::State::Connected,
        in_use,
        size_mm: info
            .size()
            .filter(|&(width, height)| width > 0 && height > 0),
        modes: info.modes().iter().map(describe_mode).collect(),
        current: in_use.then(|| describe_mode(&output.mode)),
    }
}

fn describe_mode(mode: &Mode) -> protocol::Mode {
    let (width, height) = mode.size();
    protocol::Mode {
        width,
        height,
        refresh: mode.vrefresh(),
        preferred: mode.mode_type().contains(ModeTypeFlags::PREFERRED),
    }
}

/// Picks a connected connector, preferring the laptop's internal panel.
fn find_output(
    card: &Card,
    resources: &ResourceHandles,
    connectors: &[connector::Info],
    path: &Path,
) -> Result<Output, Error> {
    let connector = connectors
        .iter()
        .filter(|info| info.state() == connector::State::Connected)
        .max_by_key(|info| is_internal(info))
        .ok_or_else(|| Error::NoConnector {
            path: path.to_owned(),
        })?;

    let name = connector_name(connector);
    let mode = preferred_mode(connector).ok_or_else(|| Error::NoModes {
        connector: name.clone(),
    })?;
    let crtc = find_crtc(card, resources, connector)?.ok_or_else(|| Error::NoCrtc {
        connector: name.clone(),
    })?;

    Ok(Output {
        connector: connector.handle(),
        name,
        mode,
        crtc,
    })
}

/// Uses the CRTC already driving the connector, or else the first one its encoders can use.
fn find_crtc(
    card: &Card,
    resources: &ResourceHandles,
    connector: &connector::Info,
) -> Result<Option<crtc::Handle>, Error> {
    let current = connector
        .current_encoder()
        .map(|handle| card.get_encoder(handle))
        .transpose()
        .map_err(drm_error("get encoder"))?
        .and_then(|encoder| encoder.crtc());
    if current.is_some() {
        return Ok(current);
    }

    let encoders: Vec<_> = connector
        .encoders()
        .iter()
        .map(|&handle| card.get_encoder(handle))
        .collect::<Result<_, _>>()
        .map_err(drm_error("get encoder"))?;

    Ok(encoders
        .iter()
        .flat_map(|encoder| resources.filter_crtcs(encoder.possible_crtcs()))
        .next())
}

fn create_buffer(card: &Card, width: u32, height: u32) -> Result<Buffer, Error> {
    let dumb = card
        .create_dumb_buffer((width, height), DrmFourcc::Xrgb8888, 32)
        .map_err(drm_error("create dumb buffer"))?;
    let framebuffer = card
        .add_framebuffer(&dumb, 24, 32)
        .map_err(drm_error("add framebuffer"))?;
    Ok(Buffer { dumb, framebuffer })
}
