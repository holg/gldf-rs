# gldf-rs-app

The GLDF app's core: what gldf.icu and the native GLDF apps share beyond the
domain crates. Every tool is a screen of
[gldf-rs-ui](../gldf-rs-ui)'s protocol, written once here and drawn by each
platform's renderer (Leptos on the web, egui on the desktop, SwiftUI / Compose
/ ArkUI through a bridge).

- `screens::gldf` — the GLDF editor: the pages of a product, every edit
  through `gldf-rs-editor`'s reducer, validation against the schema.
- `screens::gldf3d` — the 3D view of a variant: its model, and the Light
  scene where the shell hosts it.
- `screens::lisp` (feature `lisp`) — the Lisp console: AutoLISP with the GLDF
  functions of `gldf-rs-lisp`.
- `l3d_render` — an L3D model as a picture, the same on every platform.

No browser, toolkit or OS code: `tests/purity.rs` holds that line for every
target, the browser's included.

The architecture and the editor screen are those of
[eulumdat-rs](https://github.com/holg/eulumdat-rs)'s Candelabra.
