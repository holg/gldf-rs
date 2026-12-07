//! Screens described once, drawn everywhere.
//!
//! A tool's screen is written here, in shared Rust: a plain-data model, a
//! `view` that describes it with the nodes of [`node`], and handlers that
//! change the model. A renderer per platform (the web's Leptos renderer,
//! SwiftUI, egui; later Compose and ArkUI) draws those nodes; none of them
//! knows a tool.
//!
//! - [`node`]: the 24 kinds of nodes (protocol v1) and their properties.
//! - [`builder`]: how `view` is written ([`Ui`]).
//! - [`session`]: a running screen ([`Screen`], [`Session`]): events in,
//!   patches out.
//! - [`event`], [`patch`], [`effect`], [`resource`]: what crosses between a
//!   screen and its renderer / shell (all JSON-able).
//! - [`fmt`]: numbers and texts as they read (renderers never format).

/// The protocol's version: what crosses between a screen and its renderer
/// (nodes, events, patches, effects, resources). A renderer is written for
/// one; `tests/golden/` holds this one's wire form. Raised when a change
/// would break a renderer written for the version before.
pub const PROTOCOL: u32 = 1;

pub mod builder;
pub mod effect;
pub mod event;
pub mod fmt;
pub mod job;
pub mod node;
pub mod patch;
pub mod resource;
pub mod session;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_jobs;

pub use builder::{Build, Grab, PickedFile, Pointer, Ui};
pub use effect::Effect;
pub use event::{parse_number, EventKind, Phase, PointerPhase, UiEvent, Value};
pub use fmt::fill;
pub use job::{Clock, Job, JobStatus, Runner};
pub use node::{
    Action, Align, Axis, ButtonStyle, Column, DrawOp, Kind, Node, NodeId, Opt, Row, Space, Tone,
};
pub use patch::{Patch, Table};
pub use resource::{fnv1a, key_of, ResRef, Resource};
pub use session::{
    read_whole, Cx, DynSession, Env, FileStream, Handler, LinkPairs, ResMaker, Screen, Session,
    ROOT,
};
