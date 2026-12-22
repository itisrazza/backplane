//! virtio-vsock stream sockets, which carry the control API between the
//! management VM and `backplaned`. rustix knows the address family but has no
//! address type for it, so this module supplies one.

use std::{io, mem, os::fd::OwnedFd, ptr, slice};

use rustix::net::{
    AddressFamily, SocketAddrAny, SocketFlags, SocketType, acceptfrom_with,
    addr::{SocketAddrArg, SocketAddrLen, SocketAddrOpaque},
    bind, connect, listen, socket_with,
};

/// The host's address, as a guest sees it.
pub const HOST_CID: u32 = 2;

/// The management VM's address. `vm` gives it this one, and `backplaned`
/// accepts control connections from no other.
pub const MANAGER_CID: u32 = 3;

/// The port `backplaned` serves the control API on.
pub const CONTROL_PORT: u32 = 7300;

/// Binds to every address the machine has.
const ANY_CID: u32 = u32::MAX;

const BACKLOG: i32 = 8;

/// Linux's `struct sockaddr_vm`.
#[repr(C)]
struct RawAddress {
    family: u16,
    reserved: u16,
    port: u32,
    cid: u32,
    flags: u8,
    zero: [u8; 3],
}

/// Where `cid` and `port` sit in a `struct sockaddr_vm`.
const PORT_OFFSET: usize = mem::offset_of!(RawAddress, port);
const CID_OFFSET: usize = mem::offset_of!(RawAddress, cid);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Address {
    pub cid: u32,
    pub port: u32,
}

// SAFETY: `with_sockaddr` passes a pointer to a complete, initialised
// `sockaddr_vm` and its exact size, valid for the duration of the call.
unsafe impl SocketAddrArg for Address {
    unsafe fn with_sockaddr<R>(
        &self,
        f: impl FnOnce(*const SocketAddrOpaque, SocketAddrLen) -> R,
    ) -> R {
        let raw = RawAddress {
            family: AddressFamily::VSOCK.as_raw(),
            reserved: 0,
            port: self.port,
            cid: self.cid,
            flags: 0,
            zero: [0; 3],
        };
        #[expect(clippy::cast_possible_truncation, reason = "sockaddr_vm is 16 bytes")]
        let length = mem::size_of::<RawAddress>() as SocketAddrLen;
        f(ptr::from_ref(&raw).cast(), length)
    }
}

impl Address {
    /// Reads a vsock address the kernel returned. `None` if it is not one.
    fn from_any(address: &SocketAddrAny) -> Option<Self> {
        if address.address_family() != AddressFamily::VSOCK {
            return None;
        }
        // SAFETY: `as_ptr` points to the address's storage, of which the
        // first `addr_len` bytes were written by the kernel.
        let bytes = unsafe {
            slice::from_raw_parts(address.as_ptr().cast::<u8>(), address.addr_len() as usize)
        };
        let field = |offset: usize| {
            bytes
                .get(offset..offset + 4)
                .and_then(|field| field.try_into().ok())
                .map(u32::from_ne_bytes)
        };
        Some(Self {
            cid: field(CID_OFFSET)?,
            port: field(PORT_OFFSET)?,
        })
    }
}

/// Listens on `port` at every address. The listener does not block, so
/// [`accept_all`] can drain it after a poll.
///
/// # Errors
///
/// Fails if the machine has no vsock support or the port is taken.
pub fn listen_on(port: u32) -> io::Result<OwnedFd> {
    let listener = socket_with(
        AddressFamily::VSOCK,
        SocketType::STREAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )?;
    bind(&listener, &Address { cid: ANY_CID, port })?;
    listen(&listener, BACKLOG)?;
    Ok(listener)
}

/// Accepts every pending connection, each with its peer's address. The
/// connections block.
///
/// # Errors
///
/// Fails if accepting fails for any reason but there being no connection left.
pub fn accept_all(listener: &OwnedFd) -> io::Result<Vec<(OwnedFd, Option<Address>)>> {
    let mut accepted = Vec::new();
    loop {
        match acceptfrom_with(listener, SocketFlags::CLOEXEC) {
            Ok((stream, peer)) => {
                accepted.push((stream, peer.as_ref().and_then(Address::from_any)));
            }
            Err(rustix::io::Errno::AGAIN) => return Ok(accepted),
            Err(errno) => return Err(errno.into()),
        }
    }
}

/// Connects to `port` at `cid`.
///
/// # Errors
///
/// Fails if the machine has no vsock support or nothing listens there.
pub fn connect_to(cid: u32, port: u32) -> io::Result<OwnedFd> {
    let stream = socket_with(
        AddressFamily::VSOCK,
        SocketType::STREAM,
        SocketFlags::CLOEXEC,
        None,
    )?;
    connect(&stream, &Address { cid, port })?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use rustix::net::addr::SocketAddrArg;

    use super::Address;

    #[test]
    fn address_round_trips_through_the_kernel_form() {
        let cases = [
            Address { cid: 2, port: 7300 },
            Address {
                cid: 3,
                port: u32::MAX,
            },
            Address {
                cid: u32::MAX,
                port: 0,
            },
        ];
        for address in cases {
            assert_eq!(Address::from_any(&address.as_any()), Some(address));
        }
    }
}
