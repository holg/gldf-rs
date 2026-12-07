//! The bridge between native apps (SwiftUI on iPhone, iPad and Mac;
//! Compose on Android; C hosts) and the shared screens of `gldf-rs-app`:
//! uniffi namespace `gldf_app`.
//!
//! The architecture is eulumdat-rs's (`eulumdat-app-ffi`), held the same
//! way: a tool's screen comes from shared Rust as a
//! [`screens::ScreenSession`], the app's renderer draws its nodes and sends
//! back what the user does, all as JSON text of the UI protocol. Long work
//! runs as a [`job::Work`] on Rust threads; pictures come as SVG and are
//! rasterised by [`render::render_svg`]. `gldf-rs-ffi` stays the data API.

uniffi::setup_scaffolding!("gldf_app");

pub mod c_abi;
pub mod error;
pub mod job;
pub mod render;
pub mod screens;

pub use error::GldfAppError;

/// The library's version (the workspace version), for the app's About.
#[uniffi::export]
pub fn library_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
