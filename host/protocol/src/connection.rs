use std::{
    io::{self, IoSlice, IoSliceMut, Read, Write},
    mem::MaybeUninit,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
};

use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
};
use serde::{Serialize, de::DeserializeOwned};

/// Messages are small; anything larger is a bug or a hostile peer.
const MAX_MESSAGE_BYTES: u32 = 1024 * 1024;

/// The most file descriptors one message can carry.
const MAX_FDS: usize = 4;

const HEADER_BYTES: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("socket I/O failed")]
    Io(#[from] io::Error),
    #[error("failed to encode message")]
    Encode(#[source] postcard::Error),
    #[error("failed to decode message")]
    Decode(#[source] postcard::Error),
    #[error("message of {bytes} bytes exceeds the {MAX_MESSAGE_BYTES} byte limit")]
    TooLarge { bytes: usize },
    #[error("message carries {count} file descriptors; at most {MAX_FDS} are allowed")]
    TooManyFds { count: usize },
    #[error("peer closed the connection")]
    Closed,
}

/// A message and the file descriptors that came with it.
#[derive(Debug)]
pub struct Received<T> {
    pub message: T,
    pub fds: Vec<OwnedFd>,
}

/// A Unix stream carrying length-prefixed postcard messages, each optionally
/// with file descriptors attached.
///
/// Reads block until a whole message has arrived, so poll the connection for
/// readability before calling [`Connection::receive`].
pub struct Connection {
    stream: UnixStream,
}

impl Connection {
    #[must_use]
    pub fn new(stream: UnixStream) -> Self {
        Self { stream }
    }

    /// Sends `message` with `fds` attached.
    ///
    /// # Errors
    ///
    /// Fails if the message cannot be encoded or is too large, if there are
    /// too many descriptors, or if the socket write fails.
    pub fn send<T: Serialize>(&mut self, message: &T, fds: &[BorrowedFd]) -> Result<(), Error> {
        if fds.len() > MAX_FDS {
            return Err(Error::TooManyFds { count: fds.len() });
        }
        let payload = postcard::to_stdvec(message).map_err(Error::Encode)?;
        let length = u32::try_from(payload.len())
            .ok()
            .filter(|&length| length <= MAX_MESSAGE_BYTES)
            .ok_or(Error::TooLarge {
                bytes: payload.len(),
            })?;
        let frame = [length.to_le_bytes().as_slice(), &payload].concat();

        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_FDS))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        if !fds.is_empty() {
            control.push(SendAncillaryMessage::ScmRights(fds));
        }
        let sent = sendmsg(
            &self.stream,
            &[IoSlice::new(&frame)],
            &mut control,
            SendFlags::NOSIGNAL,
        )
        .map_err(io::Error::from)?;
        self.stream.write_all(&frame[sent..])?;
        Ok(())
    }

    /// Receives the next message and any descriptors sent with it.
    ///
    /// # Errors
    ///
    /// Fails with [`Error::Closed`] when the peer has gone, and otherwise if
    /// the socket read fails or the message is too large or cannot be decoded.
    pub fn receive<T: DeserializeOwned>(&mut self) -> Result<Received<T>, Error> {
        let mut header = [0; HEADER_BYTES];
        let (read, fds) = self.receive_first(&mut header)?;
        self.read_exact(&mut header[read..])?;

        let length = u32::from_le_bytes(header);
        if length > MAX_MESSAGE_BYTES {
            return Err(Error::TooLarge {
                bytes: length as usize,
            });
        }
        let mut payload = vec![0; length as usize];
        self.read_exact(&mut payload)?;
        let message = postcard::from_bytes(&payload).map_err(Error::Decode)?;
        Ok(Received { message, fds })
    }

    /// Reads the start of a message, along with any file descriptors, which
    /// the kernel delivers with its first bytes.
    fn receive_first(&self, buffer: &mut [u8]) -> Result<(usize, Vec<OwnedFd>), Error> {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_FDS))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let received = recvmsg(
            &self.stream,
            &mut [IoSliceMut::new(buffer)],
            &mut control,
            RecvFlags::CMSG_CLOEXEC,
        )
        .map_err(io::Error::from)?;
        if received.bytes == 0 {
            return Err(Error::Closed);
        }
        let fds = control
            .drain()
            .filter_map(|message| match message {
                RecvAncillaryMessage::ScmRights(fds) => Some(fds),
                _ => None,
            })
            .flatten()
            .collect();
        Ok((received.bytes, fds))
    }

    fn read_exact(&mut self, buffer: &mut [u8]) -> Result<(), Error> {
        self.stream.read_exact(buffer).map_err(|error| {
            if error.kind() == io::ErrorKind::UnexpectedEof {
                Error::Closed
            } else {
                Error::Io(error)
            }
        })
    }
}

impl AsFd for Connection {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }
}
