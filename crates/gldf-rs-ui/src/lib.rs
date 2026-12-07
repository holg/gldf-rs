//! Screens described once, drawn everywhere: the UI protocol of gldf.icu
//! and the native GLDF apps.
//!
//! A tool's screen is plain Rust: a model, a `view` that describes it with
//! nodes, handlers that change the model. A renderer per platform (Leptos
//! on the web, egui on the desktop, SwiftUI / Compose / ArkUI through a
//! bridge) draws the nodes; none of them knows a tool. No browser, toolkit
//! or OS code here.
//!
//! The protocol is the one of eulumdat-rs's Candelabra (`eulumdat-app`'s
//! `ui` module, the same [`ui::PROTOCOL`] and the same wire form: the files
//! of `tests/golden/` are byte for byte its files), so a renderer written
//! for one draws the other's screens.
//!
//! - [`ui`]: the nodes, the builder, sessions, events, patches, effects.
//! - [`app`]: what the screens of a running app share ([`app::AppCtx`]).
//! - [`screens::gallery`] (feature `gallery`): every node kind, for
//!   renderers and the golden files.

pub mod app;
pub mod ui;

pub mod screens {
    //! Screens of the protocol itself (the tools' screens are in
    //! `gldf-rs-app`).
    #[cfg(feature = "gallery")]
    pub mod gallery;
}

/// The strings of the app's languages (a screen's [`ui::Env`] holds one).
pub use eulumdat_i18n as i18n;
