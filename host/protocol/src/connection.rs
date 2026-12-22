use std::{
    io::{self, IoSlice, IoSliceMut},
    mem::MaybeUninit,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
};

use rustix::{
    io::{Errno, read},
    net::{
        RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
        SendAncillaryMessage, SendFlags, recvmsg, send, sendmsg,
    },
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

/// A stream socket carrying length-prefixed postcard messages. Over a Unix
/// socket each message can carry file descriptors; over vsock none can.
///
/// Reads block until a whole message has arrived, so poll the connection for
/// readability before calling [`Connection::receive`].
pub struct Connection {
    stream: OwnedFd,
}

impl Connection {
    /// Takes over a connected stream socket, which must block.
    #[must_use]
    pub fn new(stream: impl Into<OwnedFd>) -> Self {
        Self {
            stream: stream.into(),
        }
    }

    /// A second handle on the same connection, so one thread can send while
    /// another waits to receive.
    ///
    /// # Errors
    ///
    /// Fails if the socket cannot be duplicated.
    pub fn try_clone(&self) -> Result<Self, Error> {
        Ok(Self {
            stream: self.stream.try_clone()?,
        })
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
        self.write_all(&frame[sent..])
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

    fn read_exact(&self, buffer: &mut [u8]) -> Result<(), Error> {
        let mut filled = 0;
        while filled < buffer.len() {
            match read(&self.stream, &mut buffer[filled..]) {
                Ok(0) => return Err(Error::Closed),
                Ok(count) => filled += count,
                Err(Errno::INTR) => {}
                Err(errno) => return Err(Error::Io(errno.into())),
            }
        }
        Ok(())
    }

    fn write_all(&self, mut bytes: &[u8]) -> Result<(), Error> {
        while !bytes.is_empty() {
            match send(&self.stream, bytes, SendFlags::NOSIGNAL) {
                Ok(count) => bytes = &bytes[count..],
                Err(Errno::INTR) => {}
                Err(errno) => return Err(Error::Io(errno.into())),
            }
        }
        Ok(())
    }
}

impl AsFd for Connection {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;

    use super::{Connection, Error};
    use crate::control::{Message, Reply, Request};

    #[test]
    fn messages_arrive_whole_and_in_order() {
        let (left, right) = UnixStream::pair().expect("a socket pair");
        let mut sender = Connection::new(left);
        let mut receiver = Connection::new(right);
        let messages = [
            Message::Reply(Reply::Done),
            Message::Reply(Reply::Failed {
                reason: "x".repeat(100_000),
            }),
            Message::Reply(Reply::Vms { vms: Vec::new() }),
        ];
        for message in &messages {
            sender.send(message, &[]).expect("send");
        }
        for message in messages {
            let arrived = receiver.receive::<Message>().expect("receive");
            assert_eq!(arrived.message, message);
            assert!(arrived.fds.is_empty());
        }
    }

    #[test]
    fn a_clone_sends_on_the_same_connection() {
        let (left, right) = UnixStream::pair().expect("a socket pair");
        let original = Connection::new(left);
        let mut clone = original.try_clone().expect("clone");
        let mut receiver = Connection::new(right);
        clone.send(&Request::Subscribe, &[]).expect("send");
        assert_eq!(
            receiver.receive::<Request>().expect("receive").message,
            Request::Subscribe
        );
    }

    #[test]
    fn a_closed_peer_is_reported_as_closed() {
        let (left, right) = UnixStream::pair().expect("a socket pair");
        drop(left);
        let mut receiver = Connection::new(right);
        assert!(matches!(receiver.receive::<Request>(), Err(Error::Closed)));
    }
}
