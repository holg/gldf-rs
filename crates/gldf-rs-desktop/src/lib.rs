//! The GLDF app on the desktop (Windows, Linux, macOS): the shared screens
//! of `gldf-rs-app` drawn with egui (the renderer is `gldf-rs-ui-egui`).
//!
//! - [`app`]: the app around the screens (the list of tools, the Light
//!   scene, what the platform does for a screen).
//! - [`run`]: its start: the arguments, a picture without a window, the
//!   window.

pub mod app;
pub mod light_scene;
pub mod run;

pub use gldf_rs_ui_egui::{paint, screen, setup};
