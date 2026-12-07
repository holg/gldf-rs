# gldf-rs-ui

Screens described once, drawn everywhere: the UI protocol of gldf.icu and the
native GLDF apps.

A tool's screen is plain Rust (a model, a `view` made of nodes, handlers). A
renderer per platform draws the nodes: Leptos on the web, egui on the desktop,
SwiftUI / Compose / ArkUI through a bridge. The crate has no browser, toolkit
or OS code.

The protocol is the one of [eulumdat-rs](https://github.com/holg/eulumdat-rs)'s
Candelabra (same `PROTOCOL` version, same wire form), so a renderer written for
one app draws the other's screens. `tests/golden/` holds the wire form;
`tests/same_as_candelabra.rs` keeps the two copies in step.
