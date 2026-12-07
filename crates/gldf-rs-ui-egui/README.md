# gldf-rs-ui-egui

The egui renderer of the `gldf-rs-ui` screen protocol. A screen is written
once against the protocol; this crate draws any of them with egui and gives
a desktop app what it needs around them:

- `screen::ScreenUi`: one renderer for every screen.
- `window::run_window`: a window and its event loop (winit and wgpu, no
  eframe).
- `paint`: egui drawn with wgpu, into the window or off screen into a
  picture.
- `host::Host`: files saved where the user says, the clipboard, links,
  passing messages, the small values screens keep between runs.
- `setup`: the system fonts the screens' texts need.

The GLDF app (`gldf-rs-desktop`) and the L3D editor (`l3d-editor`, in
l3d-rs) are built on it.
