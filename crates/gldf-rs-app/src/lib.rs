//! The GLDF app's core: what gldf.icu (Leptos renderer) and the native
//! apps (egui on the desktop; SwiftUI, Compose and ArkUI through a bridge)
//! share beyond the domain crates. Every tool is a screen of
//! [`gldf_rs_ui`]'s protocol, written once here; no browser, toolkit or OS
//! code (a test keeps it so).
//!
//! The architecture is eulumdat-rs's (Candelabra's `eulumdat-app`), and the
//! GLDF editor here is the screen Candelabra shows: one editor for both
//! apps.
//!
//! - [`app`]: what the tools of a running app share (the luminaire in
//!   work, the files a tool hands to another).
//! - [`screens`]: the tools' screens (the GLDF editor, the 3D viewer's
//!   panel, the Lisp console) and the catalogue a shell lists them from.
//! - [`gldf_export`]: a luminaire file as a GLDF container.
//! - [`l3d_render`]: an L3D model as a picture, the same on every platform.
//! - [`l3d_scene`]: what the L3D editor's picture is made of, and what lies
//!   where in it (the emitters, the point under the pointer, a flat face).
//! - [`demo`]: the sample luminaires.

pub mod app;
pub mod demo;
pub mod gldf_export;
pub use l3d_rs_app::{l3d_render, l3d_scene};
pub mod screens;

/// The app's name as a product says it was made with (a shell of another
/// name sets its own before the first screen opens).
pub fn created_with() -> String {
    let name = APP_NAME.get().map_or("gldf.icu", String::as_str);
    format!("{name} {}", env!("CARGO_PKG_VERSION"))
}

/// Name the app (once, at a shell's start): what "created with" says.
pub fn set_app_name(name: &str) {
    let _ = APP_NAME.set(name.to_string());
}

static APP_NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The protocol: nodes, the builder, sessions, events, patches, effects.
pub use gldf_rs_ui::ui;

/// The strings of the app's languages (a screen's [`ui::Env`] holds one).
pub use gldf_rs_ui::i18n;
