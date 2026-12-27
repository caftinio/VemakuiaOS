//! Native Pulse protocol (v35) client: what `pactl` does, without a process per question.
//!
//! - [`wire`]: packet framing and the tagstruct codec.
//! - [`info`]: typed server, device and stream records.
//! - [`client`]: blocking [`Client`] and non-blocking, subscribed [`Session`].
//! - [`model`]: volume arithmetic that keeps the channel balance.
//! - [`fake`]: an in-process stand-in server for tests.
//!
//! Works against PulseAudio and pipewire-pulse alike; the property lists are the ones `pactl`
//! shows, so app keys and remembered routes stay the same.

pub mod client;
pub mod fake;
pub mod info;
pub mod model;
pub mod wire;

pub use client::{server_path, Client, Incoming, Reply, Request, Session, Snapshot, Target};
pub use info::{ServerInfo, SinkInfo, SinkInputInfo, SourceInfo, SourceOutputInfo};
pub use model::Vol;
pub use wire::{mask, EventKind, Facility, Proplist};

#[cfg(test)]
#[path = "../../tests/unit/src/pulse/mod__tests.rs"]
mod tests;
