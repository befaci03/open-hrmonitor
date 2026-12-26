#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod base91;
#[cfg(feature = "client")]
mod client;
mod protocol;

pub use base91::{from_base91, to_base91};
#[cfg(feature = "client")]
pub use client::{BadLink, HeartRate, Options, SignalError, Signals};
pub use protocol::{Alert, BadName, Decoder, Hello, Message, PING, Reading, Zone, encode_signal};
