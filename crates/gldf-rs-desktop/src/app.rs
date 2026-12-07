//! The desktop app around the screens: the top bar (File, language,
//! appearance), the list of tools (the app core's catalogue), the screen
//! shown, the state all tools share (the GLDF document, the luminaire in
//! work), and what only the platform can do for a screen (the clipboard,
//! links, saving files).
//!
//! (Candelabra's desktop app, trimmed to the GLDF tools; its top bar is a
//! shared screen there, here still the shell's own.)

use gldf_rs_app::app::{AppCtx, AppExt as _};
use gldf_rs_app::screens::catalog::{catalog, Group, Tool};
use gldf_rs_app::ui::{Env, LinkPairs};
use gldf_rs_ui_egui::host::{read_store, Host};

use crate::screen::ScreenUi;

/// The languages the app's texts are written in: code, its own name.
pub const LANGUAGES: [(&str, &str); 7] = [
    ("en", "English"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("it", "Italiano"),
    ("es", "Español"),
    ("ru", "Русский"),
    ("zh", "中文"),
];

/// Keys of the values the shell keeps between runs.
const KEPT_LANGUAGE: &str = "shell.language";
const KEPT_THEME: &str = "shell.theme";

/// The app's state.
pub struct DesktopApp {
    env: Env,
    /// The tools offered (the developer's gallery with them).
    pub developer: bool,
    screen: Option<ScreenUi>,
    /// The Light scene under the 3D view's panel, once it was asked for.
    light: Option<crate::light_scene::LightSceneTool>,
    /// The Light scene is in the window this frame (it traces then).
    light_seen: bool,
    /// The platform's side: files saved, messages, values kept.
    pub host: Host,
    /// Events and patches go through JSON.
    pub wire: bool,
    /// Folders with the app's own files, looked in before the usual ones
    /// (`--assets DIR`).
    pub assets: Vec<std::path::PathBuf>,
}

/// The screen a file opened by the app is shown on: the L3D editor for a
/// 3D file, else the GLDF editor.
pub fn route_for(path: &std::path::Path) -> &'static str {
    let l3d = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("l3d"));
    if l3d {
        "l3d"
    } else {
        "gldf"
    }
}

impl DesktopApp {
    pub fn new(env: Env) -> Self {
        Self {
            env,
            developer: true,
            screen: None,
            light: None,
            light_seen: false,
            host: Host::default(),
            wire: false,
            assets: Vec::new(),
        }
    }

    /// Keep the screens' small values in `file`: what it holds now is the
    /// environment's from here on.
    pub fn keep_in(&mut self, file: std::path::PathBuf) {
        self.env.stored = read_store(&file);
        self.host.store = Some(file);
    }

    /// The language kept from the last run.
    pub fn kept_language(&self) -> Option<String> {
        self.env.stored.get(KEPT_LANGUAGE).cloned()
    }

    /// The appearance kept from the last run.
    pub fn kept_theme(&self) -> egui::ThemePreference {
        match self.env.stored.get(KEPT_THEME).map(String::as_str) {
            Some("light") => egui::ThemePreference::Light,
            Some("dark") => egui::ThemePreference::Dark,
            _ => egui::ThemePreference::System,
        }
    }

    /// Show the screen of `route`, in the state of a link.
    pub fn open(&mut self, route: &str, link: &LinkPairs) -> bool {
        self.screen = gldf_rs_app::screens::open(route, self.env.clone(), link).map(ScreenUi::new);
        if let Some(screen) = &mut self.screen {
            screen.wire = self.wire;
            screen.assets.splice(0..0, self.assets.iter().cloned());
        }
        self.screen.is_some()
    }

    /// What the tools share: the GLDF document, the luminaire in work.
    pub fn app(&self) -> &AppCtx {
        &self.env.app
    }

    /// Every screen in another language (the top bar's language menu).
    pub fn set_language(&mut self, code: &str) {
        let mut env = Env::new(code);
        env.dark = self.env.dark;
        env.compact = self.env.compact;
        env.decimal_comma = self.env.decimal_comma;
        env.today = self.env.today.clone();
        env.caps = self.env.caps.clone();
        env.stored = self.env.stored.clone();
        env.app = self.env.app.clone();
        self.env = env;
        if let Some(screen) = &mut self.screen {
            screen.set_env(self.env.clone());
        }
        if let Some(light) = &mut self.light {
            light.set_env(self.env.clone());
        }
    }

    /// The tools on offer, in the user's language.
    pub fn tools(&self) -> Vec<Tool> {
        catalog(&self.env, self.developer)
    }

    /// Open a file for the app (a document handed to it, a file dropped on
    /// a screen that takes none): a GLDF becomes the editor's product, a
    /// luminaire the one in work. Says what happened in the note.
    pub fn open_file(&mut self, path: &std::path::Path) -> bool {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let opened = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| self.env.app.open_file(&name, &bytes));
        match opened {
            Ok(_) => {
                self.host.note = name;
                true
            }
            Err(why) => {
                self.host.note = why;
                false
            }
        }
    }

    pub fn screen(&self) -> Option<&ScreenUi> {
        self.screen.as_ref()
    }

    pub fn screen_mut(&mut self) -> Option<&mut ScreenUi> {
        self.screen.as_mut()
    }

    /// Something is still being made for a screen.
    pub fn busy(&self) -> bool {
        // (the Light scene's picture still gathers)
        self.scene_done() == Some(false)
    }

    /// Keep a small value of the shell's own (as a screen's `Store` effect).
    fn keep(&mut self, key: &str, value: &str) {
        self.env.stored.insert(key.to_string(), value.to_string());
        self.host.write_store(&self.env.stored);
    }

    /// The top bar: File, the language, the appearance.
    fn bar(&mut self, ui: &mut egui::Ui) {
        let mut open = false;
        let mut language: Option<&'static str> = None;
        let mut theme: Option<(&'static str, egui::ThemePreference)> = None;
        ui.horizontal(|ui| {
            // (the words of the GLDF editor's own buttons)
            let t = &self.env.locale.ui.gldf;
            if ui.button(format!("📂 {}", t.open)).clicked() {
                open = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dark = ui.visuals().dark_mode;
                if ui.button(if dark { "☀" } else { "🌙" }).clicked() {
                    theme = Some(if dark {
                        ("light", egui::ThemePreference::Light)
                    } else {
                        ("dark", egui::ThemePreference::Dark)
                    });
                }
                let current = LANGUAGES
                    .iter()
                    .find(|(code, _)| *code == self.env.lang)
                    .map_or(self.env.lang.as_str(), |(_, name)| name);
                egui::ComboBox::from_id_salt("language")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (code, name) in LANGUAGES {
                            if ui.selectable_label(self.env.lang == code, name).clicked() {
                                language = Some(code);
                            }
                        }
                    });
            });
        });
        if open {
            let picked = rfd::FileDialog::new()
                .add_filter(
                    "GLDF, L3D, EULUMDAT, IES",
                    &["gldf", "l3d", "ldt", "ies", "xml"],
                )
                .pick_file();
            if let Some(path) = picked {
                if self.open_file(&path) {
                    self.open(route_for(&path), &Vec::new());
                }
            }
        }
        if let Some(code) = language {
            self.set_language(code);
            self.keep(KEPT_LANGUAGE, code);
        }
        if let Some((name, preference)) = theme {
            ui.ctx().set_theme(preference);
            self.keep(KEPT_THEME, name);
        }
    }

    /// The whole window: the top bar, the tools on the left, the screen
    /// beside them.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let dark = ui.visuals().dark_mode;
        if dark != self.env.dark {
            // the diagrams follow the theme
            self.env.dark = dark;
            if let Some(screen) = &mut self.screen {
                screen.set_env(self.env.clone());
            }
            if let Some(light) = &mut self.light {
                light.set_env(self.env.clone());
            }
        }
        egui::Panel::top("app_bar").show(ui, |ui| {
            ui.add_space(4.0);
            self.bar(ui);
            ui.add_space(2.0);
        });
        // files dropped on the window that the screen shown does not take
        // are the app's: a GLDF to edit, a luminaire to make one from
        let dropped: Vec<std::path::PathBuf> = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        for path in dropped {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !self.screen.as_ref().is_some_and(|s| s.takes_file(&name)) && self.open_file(&path) {
                self.open(route_for(&path), &Vec::new());
            }
        }
        let mut wanted: Option<&'static str> = None;
        let tools = self.tools();
        let luminaire = self.env.app.luminaire().map(|l| l.name);
        egui::Panel::left("tools")
            .resizable(false)
            .exact_size(190.0)
            .show(ui, |ui| {
                ui.add_space(6.0);
                ui.strong("GLDF");
                // the luminaire in work (what a product is made from)
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(luminaire.as_deref().unwrap_or("–"))
                            .small()
                            .weak(),
                    )
                    .truncate(),
                );
                let current = self.screen.as_ref().map(ScreenUi::route);
                for group in Group::ALL {
                    let of_group: Vec<&Tool> = tools.iter().filter(|t| t.group == group).collect();
                    if of_group.is_empty() {
                        continue;
                    }
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(
                        egui::RichText::new(group.title(&self.env)).small().weak(),
                    ));
                    for tool in of_group {
                        let label = format!("{} {}", tool.icon, tool.title);
                        let button = egui::Button::selectable(current == Some(tool.route), label);
                        if ui.add(button).on_hover_text(&tool.about).clicked() {
                            wanted = Some(tool.route);
                        }
                    }
                }
                if !self.host.note.is_empty() {
                    ui.add_space(12.0);
                    ui.add(
                        egui::Label::new(egui::RichText::new(&self.host.note).small().weak())
                            .wrap(),
                    );
                }
            });
        egui::CentralPanel::default().show(ui, |ui| self.content(ui));
        if let Some(route) = wanted {
            self.open(route, &Vec::new());
        }
        self.run_effects(ui.ctx());
        self.host.show_toasts(ui.ctx());
    }

    /// The screen alone (no list of tools), scrolled.
    pub fn content(&mut self, ui: &mut egui::Ui) {
        self.light_seen = false;
        // the 3D view on its Light scene: its panel above, the scene (the
        // path tracer's picture, its own panel) in the rest of the window
        let scene_of = self.screen.as_ref().and_then(|screen| {
            use gldf_rs_app::screens::gldf3d::Gldf3dPanel;
            screen
                .model(|m: &Gldf3dPanel| m.in_scene(&self.env).then_some(m.variant))
                .flatten()
        });
        if let (Some(variant), Some(screen)) = (scene_of, &mut self.screen) {
            let light = self
                .light
                .get_or_insert_with(|| crate::light_scene::LightSceneTool::new(&self.env));
            let lit = light.follow(&self.env, variant);
            // (as high as it is: the scene takes what is left)
            egui::Panel::top("scene_head")
                .resizable(false)
                .show(ui, |ui| screen.show(ui));
            if lit {
                ui.add_space(6.0);
                light.show(ui);
                self.light_seen = true;
            }
            return;
        }
        match &mut self.screen {
            Some(screen) => {
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| screen.show(ui));
            }
            None => {
                ui.weak("Choose a tool on the left.");
            }
        }
    }

    /// The Light scene traces a pass, while it is in the window (after the
    /// window's frame was drawn: the next frame shows it).
    pub fn trace(&mut self, gpu: &crate::paint::Gpu, painter: &mut crate::paint::Painter) {
        if let (true, Some(light)) = (self.light_seen, &mut self.light) {
            light.trace(gpu, painter);
        }
    }

    /// The Light scene is shown and its picture has all its samples.
    pub fn scene_done(&self) -> Option<bool> {
        self.light_seen
            .then(|| self.light.as_ref().map(|l| l.converged()))
            .flatten()
    }

    /// What the screen asked for since the last frame.
    pub fn run_effects(&mut self, ctx: &egui::Context) {
        let mut go: Option<(String, LinkPairs)> = None;
        if let Some(mut screen) = self.screen.take() {
            for effect in screen.take_effects() {
                if let Some(asked) =
                    self.host
                        .answer(effect, &mut screen, ctx, &mut self.env.stored)
                {
                    go = Some(asked);
                }
            }
            if self.screen.is_none() {
                self.screen = Some(screen);
            }
        }
        if let Some((route, link)) = go {
            if !self.open(&route, &link) {
                self.host.note = format!("no screen {route}");
            }
        }
    }
}

impl gldf_rs_ui_egui::window::WindowApp for DesktopApp {
    fn ui(&mut self, ui: &mut egui::Ui) {
        DesktopApp::ui(self, ui);
    }

    /// The Light scene traces a pass (the next frame shows it).
    fn after_frame(&mut self, gpu: &crate::paint::Gpu, painter: &mut crate::paint::Painter) {
        self.trace(gpu, painter);
    }

    /// The appearance kept.
    fn theme(&self) -> egui::ThemePreference {
        self.kept_theme()
    }

    fn node_count(&self) -> usize {
        self.screen().map_or(0, |s| s.node_count())
    }
}
