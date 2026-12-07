//! What only the platform can do for a screen: files saved where the user
//! says, the clipboard, links, passing messages, the small values screens
//! keep between runs. One [`Host`] per app, whatever screens it shows.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gldf_rs_ui::ui::{Effect, LinkPairs, Resource};

use crate::screen::ScreenUi;

/// How long a passing message shows (s).
const TOAST_SECS: f64 = 4.0;

/// The platform's side of an app's screens.
#[derive(Default)]
pub struct Host {
    /// A line about the last thing done for a screen (a file saved).
    pub note: String,
    /// Files are written here without asking (scripted runs); else the
    /// user is asked where to save.
    pub save_dir: Option<PathBuf>,
    /// The file the small values screens keep between runs are written to
    /// (they are in the environment's `stored`); `None`: kept for this run
    /// only.
    pub store: Option<PathBuf>,
    /// Passing messages of a screen and until when they show (s).
    toasts: Vec<(String, f64)>,
    /// The open screen's state as link keys, as it last said them.
    pub link: LinkPairs,
}

/// The values kept in `file` (a JSON object of strings); nothing when it is
/// not there or not that.
pub fn read_store(file: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Where an app named `app` keeps its small values on this system.
pub fn store_file(app: &str) -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let folder = if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support")
    } else if cfg!(windows) {
        var("APPDATA")?
    } else {
        var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?
    };
    Some(folder.join(app).join("store.json"))
}

/// Write `bytes` as `name`: into `dir` when given, else where the user says.
pub fn save(dir: &Option<PathBuf>, name: &str, bytes: &[u8]) -> String {
    let path = match dir {
        Some(dir) => Some(dir.join(name)),
        None => rfd::FileDialog::new().set_file_name(name).save_file(),
    };
    match path {
        Some(path) => match std::fs::write(&path, bytes) {
            Ok(()) => format!("{} ({} kB)", path.display(), bytes.len() / 1024),
            Err(e) => format!("{}: {e}", path.display()),
        },
        None => String::new(),
    }
}

impl Host {
    /// Write the kept values (`stored`, the environment's) to the store.
    pub fn write_store(&mut self, stored: &BTreeMap<String, String>) {
        if let Some(file) = &self.store {
            if let Some(folder) = file.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let text = serde_json::to_string_pretty(stored);
            if let Err(error) = std::fs::write(file, text.unwrap_or_default()) {
                self.note = format!("{}: {error}", file.display());
            }
        }
    }

    /// The screens' passing messages, at the foot of the window.
    pub fn show_toasts(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.toasts.retain(|(_, until)| *until > now);
        if self.toasts.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::unique("toasts"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                for (text, _) in &self.toasts {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.label(text.as_str());
                    });
                }
            });
        // (they go by themselves)
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }

    /// One effect of `screen`: done here, or handed back as the screen to
    /// go to (`Navigate`). `stored` is the environment's kept values.
    pub fn answer(
        &mut self,
        effect: Effect,
        screen: &mut ScreenUi,
        ctx: &egui::Context,
        stored: &mut BTreeMap<String, String>,
    ) -> Option<(String, LinkPairs)> {
        let now = ctx.input(|i| i.time);
        match effect {
            // (no reports: the app that makes them answers this itself)
            Effect::Report { name, .. } => {
                screen.tell(
                    "report",
                    serde_json::json!({"ok": false, "error": "no reports in this app"}),
                );
                self.note = name;
            }
            Effect::CopyText { text } => ctx.copy_text(text),
            Effect::OpenUrl { url } => ctx.open_url(egui::OpenUrl::new_tab(url)),
            // (a desktop shares a file by saving it where the user says)
            Effect::SaveFile {
                name,
                mime,
                resource,
            }
            | Effect::Share {
                name,
                mime,
                resource,
            } => {
                // (a picture drawn as SVG and wanted as a PNG is drawn)
                let drawn = (mime == "image/png")
                    .then(|| screen.picture_png(&resource, 2.0))
                    .flatten();
                let bytes = match (drawn, screen.resource(&resource)) {
                    (Some(png), _) => png,
                    (None, Some(Resource::Text { text, .. })) => text.into_bytes(),
                    (None, Some(Resource::Bytes { bytes, .. })) => bytes,
                    _ => return None,
                };
                self.note = save(&self.save_dir, &name, &bytes);
            }
            Effect::Toast { text, .. } => {
                self.toasts.push((text, now + TOAST_SECS));
                ctx.request_repaint();
            }
            Effect::Store { key, value } => {
                match value {
                    Some(value) => stored.insert(key, value),
                    None => stored.remove(&key),
                };
                self.write_store(stored);
            }
            Effect::OpenFile {
                node,
                accept,
                multiple,
            } => screen.pick_files(&node, &accept, multiple),
            Effect::Navigate { route, link } => return Some((route, link)),
            // (no address bar here: kept for whoever asks)
            Effect::SetLink { pairs } => self.link = pairs,
            // bytes for the screen are the renderer's own business
            Effect::ReadFile { .. } | Effect::Fetch { .. } => {}
            // a fragment's host would know: here it is only said
            Effect::Intent { name, arg } => self.note = format!("{name} {arg}"),
        }
        None
    }
}
