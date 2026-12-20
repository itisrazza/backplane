//! Messages between Backplane's host services, and the framing that carries
//! them over Unix sockets.

mod connection;
pub mod vm;

pub use connection::{Connection, Error, Received};
