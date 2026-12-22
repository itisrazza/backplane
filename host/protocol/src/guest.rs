//! Guest services: messages between `backplaned` and the agent running inside
//! a guest, over vsock or an emulated serial port.
//!
//! Frames are those of every other Backplane link, a 4-byte little-endian
//! length and then the postcard message, but they carry no file descriptors.
//! A serial port is a plain byte stream, so [`Decoder`] takes bytes as they
//! arrive and gives back whole messages, and never blocks.
//!
//! The guest speaks first with [`FromGuest::Hello`], which the host answers
//! with [`ToGuest::Welcome`]. The host then sends a [`ToGuest::Heartbeat`]
//! every [`HEARTBEAT_INTERVAL`], each answered with [`FromGuest::Alive`]
//! before the next is due. Over a serial port neither side sees the other
//! come and go, so an agent that hears nothing for [`SILENCE_TIMEOUT`] says
//! hello again, as it does when it cannot decode what arrives.

use std::time::Duration;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// The version of this protocol, exchanged in `Hello` and `Welcome`.
pub const PROTOCOL: u16 = 1;

/// How often the host sends a heartbeat, and so how long the guest has to
/// answer it.
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(2);

/// How long an agent waits, hearing nothing, before saying hello again.
pub const SILENCE_TIMEOUT: Duration = Duration::from_secs(6);

/// Guest messages are small; anything larger is a bug or a hostile guest.
pub const MAX_MESSAGE_BYTES: u32 = 64 * 1024;

const HEADER_BYTES: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to encode message")]
    Encode(#[source] postcard::Error),
    #[error("failed to decode message")]
    Decode(#[source] postcard::Error),
    #[error("message of {bytes} bytes exceeds the {MAX_MESSAGE_BYTES} byte limit")]
    TooLarge { bytes: usize },
    #[error("message has {bytes} bytes left over after decoding")]
    Trailing { bytes: usize },
}

/// What the agent inside a guest sends the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FromGuest {
    /// The first message on a link, and the start of a new session if sent
    /// again.
    Hello {
        protocol: u16,
        /// The agent's name and version, such as `Backplane Agent 0.1.0`.
        agent: String,
        /// The guest's operating system, such as `Linux 6.18.1`.
        os: String,
    },
    /// The answer to [`ToGuest::Heartbeat`] with the same `seq`.
    Alive { seq: u32 },
    /// Make another VM foreground, as the interrupt menu's **Switch to…**
    /// does.
    SwitchTo { vm: String },
    /// Show the management VM, as the interrupt menu's **Settings** does.
    OpenSettings,
}

/// What the host sends the agent inside a guest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToGuest {
    /// The answer to [`FromGuest::Hello`].
    Welcome {
        protocol: u16,
        /// The VM's id.
        vm: String,
    },
    /// Answer with [`FromGuest::Alive`] carrying the same `seq`.
    Heartbeat { seq: u32 },
    /// The machine's power button was pressed while the guest was
    /// foreground and responsive. Not sent yet.
    PowerButton,
    /// The host's displays and their sizes.
    Displays(Displays),
}

/// The host's displays. The display list is being added separately; for now
/// this carries nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Displays {}

/// Encodes `message` as one frame.
///
/// # Errors
///
/// Fails if the message cannot be encoded or is too large.
pub fn encode<T: Serialize>(message: &T) -> Result<Vec<u8>, Error> {
    let payload = postcard::to_stdvec(message).map_err(Error::Encode)?;
    let length = u32::try_from(payload.len())
        .ok()
        .filter(|&length| length <= MAX_MESSAGE_BYTES)
        .ok_or(Error::TooLarge {
            bytes: payload.len(),
        })?;
    Ok([length.to_le_bytes().as_slice(), &payload].concat())
}

/// Collects bytes as they arrive and splits them into messages.
#[derive(Debug, Default)]
pub struct Decoder {
    buffer: Vec<u8>,
}

impl Decoder {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// Forgets any partial message, as when a serial link is resynchronised.
    pub fn clear(&mut self) {
        self.buffer.clear();
    }

    /// The next whole message, or `None` until more bytes arrive.
    ///
    /// # Errors
    ///
    /// Fails if the next message is too large or cannot be decoded. The
    /// stream cannot be trusted after that, so drop or resynchronise the link.
    pub fn pop<T: DeserializeOwned>(&mut self) -> Result<Option<T>, Error> {
        let Some(header) = self.buffer.first_chunk::<HEADER_BYTES>() else {
            return Ok(None);
        };
        let length = u32::from_le_bytes(*header);
        if length > MAX_MESSAGE_BYTES {
            return Err(Error::TooLarge {
                bytes: length as usize,
            });
        }
        let end = HEADER_BYTES + length as usize;
        let Some(payload) = self.buffer.get(HEADER_BYTES..end) else {
            return Ok(None);
        };
        let (message, rest) = postcard::take_from_bytes(payload).map_err(Error::Decode)?;
        if !rest.is_empty() {
            return Err(Error::Trailing { bytes: rest.len() });
        }
        self.buffer.drain(..end);
        Ok(Some(message))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Decoder, Displays, Error, FromGuest, MAX_MESSAGE_BYTES, PROTOCOL, ToGuest, encode,
    };

    type IsExpected = fn(&Error) -> bool;

    fn guest_messages() -> Vec<FromGuest> {
        vec![
            FromGuest::Hello {
                protocol: PROTOCOL,
                agent: "Backplane Agent 0.1.0".to_owned(),
                os: "Linux 6.18.1".to_owned(),
            },
            FromGuest::Alive { seq: 0 },
            FromGuest::Alive { seq: u32::MAX },
            FromGuest::SwitchTo {
                vm: "xp".to_owned(),
            },
            FromGuest::OpenSettings,
        ]
    }

    fn host_messages() -> Vec<ToGuest> {
        vec![
            ToGuest::Welcome {
                protocol: PROTOCOL,
                vm: "linux".to_owned(),
            },
            ToGuest::Heartbeat { seq: 7 },
            ToGuest::PowerButton,
            ToGuest::Displays(Displays {}),
        ]
    }

    /// Feeds `bytes` to a decoder `chunk` bytes at a time, collecting every
    /// message.
    fn decode_in_chunks<T: serde::de::DeserializeOwned>(bytes: &[u8], chunk: usize) -> Vec<T> {
        let mut decoder = Decoder::default();
        let mut messages = Vec::new();
        for piece in bytes.chunks(chunk) {
            decoder.push(piece);
            while let Some(message) = decoder.pop().expect("decode") {
                messages.push(message);
            }
        }
        messages
    }

    #[test]
    fn messages_round_trip_however_they_are_split() {
        let guest = guest_messages();
        let host = host_messages();
        let guest_bytes: Vec<u8> = guest
            .iter()
            .flat_map(|message| encode(message).expect("encode"))
            .collect();
        let host_bytes: Vec<u8> = host
            .iter()
            .flat_map(|message| encode(message).expect("encode"))
            .collect();
        for chunk in [1, 2, 3, 5, 64, 4096] {
            assert_eq!(decode_in_chunks::<FromGuest>(&guest_bytes, chunk), guest);
            assert_eq!(decode_in_chunks::<ToGuest>(&host_bytes, chunk), host);
        }
    }

    #[test]
    fn frames_match_the_other_links() {
        let frame = encode(&ToGuest::Heartbeat { seq: 1 }).expect("encode");
        assert_eq!(frame, [2, 0, 0, 0, 1, 1]);
    }

    #[test]
    fn bad_frames_are_errors() {
        let too_large = (MAX_MESSAGE_BYTES + 1).to_le_bytes().to_vec();
        let unknown_variant = vec![1, 0, 0, 0, 200];
        let trailing = vec![3, 0, 0, 0, 1, 1, 0];
        let truncated_string = vec![2, 0, 0, 0, 2, 9];
        let cases: [(Vec<u8>, IsExpected); 4] = [
            (too_large, |error| matches!(error, Error::TooLarge { .. })),
            (unknown_variant, |error| matches!(error, Error::Decode(_))),
            (trailing, |error| {
                matches!(error, Error::Trailing { bytes: 1 })
            }),
            (truncated_string, |error| matches!(error, Error::Decode(_))),
        ];
        for (bytes, expected) in cases {
            let mut decoder = Decoder::default();
            decoder.push(&bytes);
            let error = decoder.pop::<FromGuest>().expect_err("an error");
            assert!(expected(&error), "{bytes:?}: {error:?}");
        }
    }

    #[test]
    fn partial_frames_wait_for_more() {
        let frame = encode(&FromGuest::SwitchTo {
            vm: "xp".to_owned(),
        })
        .expect("encode");
        for end in 0..frame.len() {
            let mut decoder = Decoder::default();
            decoder.push(&frame[..end]);
            assert!(
                decoder.pop::<FromGuest>().expect("no error").is_none(),
                "{end}"
            );
        }
    }
}
