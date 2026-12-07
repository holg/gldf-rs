//! Shared screens (`gldf_rs_ui::ui`) drawn with egui.
//!
//! egui draws every frame anew, so this renderer is a walk of the node
//! table: each node becomes widgets, what the user did this frame becomes
//! events, and the events go to the session after the walk (the tree does
//! not change while it is drawn). What a control shows while the user is at
//! it (a slider being dragged, text being typed) is kept here as a draft;
//! everything else is the node's.
//!
//! In process the session's own types are used; `wire` sends every event
//! and patch through JSON, as to a renderer in another language.

mod graphic;
mod table;

use std::collections::HashMap;

use egui::{Color32, RichText};
use gldf_rs_ui::ui::node::*;
use gldf_rs_ui::ui::{
    DynSession, Effect, Env, EventKind, LinkPairs, Patch, Phase, Resource, Screen, Session,
    UiEvent, Value, ROOT,
};

/// What a control shows while the user is at it.
enum Draft {
    Number(f64),
    Text(String),
}

/// SVG resources as textures, by resource, revision and size.
#[derive(Default)]
struct Pictures {
    made: HashMap<(String, u64, [u32; 2], bool), egui::TextureHandle>,
    fonts: Option<(std::sync::Arc<resvg::usvg::fontdb::Database>, String)>,
}

/// Families for a picture's text that names none (resvg's own default is
/// a serif, the web's is the page's sans-serif): the first the system has.
const PLAIN_FAMILIES: [&str; 6] = [
    "Helvetica Neue",
    "Segoe UI",
    "Arial",
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
];

impl Pictures {
    /// The system's fonts and the family for text that names none.
    fn fonts(&mut self) -> (std::sync::Arc<resvg::usvg::fontdb::Database>, String) {
        self.fonts
            .get_or_insert_with(|| {
                let mut db = resvg::usvg::fontdb::Database::new();
                db.load_system_fonts();
                let has = |family: &str| {
                    db.faces()
                        .any(|face| face.families.iter().any(|f| f.0 == family))
                };
                let plain = PLAIN_FAMILIES
                    .into_iter()
                    .find(|f| has(f))
                    .unwrap_or("sans-serif")
                    .to_string();
                db.set_sans_serif_family(plain.clone());
                (std::sync::Arc::new(db), plain)
            })
            .clone()
    }

    /// The SVG of `res` at `size` pixels, text drawn in the theme's ink.
    fn get(
        &mut self,
        ctx: &egui::Context,
        session: &dyn DynSession,
        res: &gldf_rs_ui::ui::ResRef,
        size: [u32; 2],
        dark: bool,
    ) -> Option<egui::TextureHandle> {
        // never larger than the GPU takes (egui panics beyond it): a picture
        // filling a big window can be wider than 2048 pixels
        let max = ctx.input(|i| i.max_texture_side).max(256) as u32;
        let size = held_to(size, max);
        let key = (res.id.clone(), res.rev, size, dark);
        if let Some(texture) = self.made.get(&key) {
            return Some(texture.clone());
        }
        // a picture that is a file (PNG, JPEG): its own pixels, one size
        let whole = (res.id.clone(), res.rev, [0, 0], false);
        if let Some(texture) = self.made.get(&whole) {
            return Some(texture.clone());
        }
        let text = match session.resource(&res.id)? {
            Resource::Text { mime, text } if mime == "image/svg+xml" => text,
            Resource::Bytes { mime, bytes } if mime.starts_with("image/") => {
                let mut decoded = image::load_from_memory(&bytes).ok()?.to_rgba8();
                let [w, h] = held_to([decoded.width(), decoded.height()], max);
                if [w, h] != [decoded.width(), decoded.height()] {
                    decoded = image::imageops::resize(
                        &decoded,
                        w,
                        h,
                        image::imageops::FilterType::Triangle,
                    );
                }
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [decoded.width() as usize, decoded.height() as usize],
                    decoded.as_raw(),
                );
                let texture = ctx.load_texture(
                    format!("{}@{}", res.id, res.rev),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                self.made.retain(|k, _| k.0 != res.id);
                self.made.insert(whole, texture.clone());
                return Some(texture);
            }
            _ => return None,
        };
        if size[0] == 0 || size[1] == 0 {
            return None;
        }
        use resvg::{tiny_skia, usvg};
        let ink = if dark { "#9aa4b2" } else { "#5b6472" };
        let (fontdb, font_family) = self.fonts();
        let options = usvg::Options {
            fontdb,
            font_family,
            style_sheet: Some(format!("svg {{ color: {ink}; }}")),
            ..Default::default()
        };
        let tree = usvg::Tree::from_str(&text, &options).ok()?;
        let mut pixmap = tiny_skia::Pixmap::new(size[0], size[1])?;
        let k = (size[0] as f32 / tree.size().width()).min(size[1] as f32 / tree.size().height());
        // whole, its shape kept, in the middle of the box (a box of the
        // picture's own shape, as a graphic's, is filled)
        let dx = (size[0] as f32 - tree.size().width() * k) / 2.0;
        let dy = (size[1] as f32 - tree.size().height() * k) / 2.0;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_row(k, 0.0, 0.0, k, dx, dy),
            &mut pixmap.as_mut(),
        );
        let image = egui::ColorImage::from_rgba_premultiplied(
            [size[0] as usize, size[1] as usize],
            pixmap.data(),
        );
        let texture = ctx.load_texture(
            format!("{}@{}", res.id, res.rev),
            image,
            egui::TextureOptions::LINEAR,
        );
        // older revisions and sizes of the same resource go
        self.made.retain(|k, _| k.0 != res.id);
        self.made.insert(key, texture.clone());
        Some(texture)
    }
}

/// `size` made smaller, its shape kept, until no side is longer than `max`.
fn held_to(size: [u32; 2], max: u32) -> [u32; 2] {
    let longest = size[0].max(size[1]);
    if longest <= max {
        return size;
    }
    let k = f64::from(max) / f64::from(longest);
    [
        ((f64::from(size[0]) * k).floor() as u32).max(1),
        ((f64::from(size[1]) * k).floor() as u32).max(1),
    ]
}

/// A shared screen in an egui app.
pub struct ScreenUi {
    session: Box<dyn DynSession>,
    nodes: HashMap<NodeId, Node>,
    root: NodeId,
    seq: u64,
    /// Events and patches go through JSON.
    pub wire: bool,
    drafts: HashMap<NodeId, Draft>,
    /// Sections the renderer keeps folded or open.
    folded: HashMap<NodeId, bool>,
    /// The button that asked "sure?" and until when it waits.
    armed: Option<(NodeId, f64)>,
    /// Typed text of a live field waiting for its pause: node, text, due.
    waiting: Option<(NodeId, String, f64)>,
    pictures: Pictures,
    /// Each graphic's camera and what the pointer holds on it.
    graphics: HashMap<NodeId, graphic::GraphicState>,
    effects: Vec<Effect>,
    /// The context to repaint when work beside the UI has something new
    /// (known from the first frame on).
    waker: std::sync::Arc<std::sync::Mutex<Option<egui::Context>>>,
    /// Where the app's own files lie (what a screen fetches without a
    /// scheme: `ocr/det.onnx`), in the order they are looked in.
    pub assets: Vec<std::path::PathBuf>,
    /// What the next file dialog answers instead of being shown (a
    /// scripted run, a test).
    pub scripted_files: Option<Vec<std::path::PathBuf>>,
}

/// A picked file as the screen is told of it: its path is its token.
fn file_event(node: &str, path: &std::path::Path) -> UiEvent {
    UiEvent::new(
        node,
        EventKind::File {
            token: path.to_string_lossy().into_owned(),
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size: std::fs::metadata(path).map_or(0, |m| m.len()),
        },
    )
}

/// The system's file dialog.
fn ask_for_files(accept: &[String], multiple: bool) -> Vec<std::path::PathBuf> {
    let mut dialog = rfd::FileDialog::new();
    let extensions: Vec<&str> = accept.iter().filter_map(|a| a.strip_prefix('.')).collect();
    if !extensions.is_empty() {
        dialog = dialog.add_filter("", &extensions);
    }
    if multiple {
        dialog.pick_files().unwrap_or_default()
    } else {
        dialog.pick_file().into_iter().collect()
    }
}

/// The folders the app's own files are looked for in: `GLDF_APP_ASSETS`
/// (several divided as in `PATH`), then `assets` beside the program and,
/// in a macOS bundle, its `Resources`, and last, for a program run from
/// the repository (`cargo run`), the web app's static folder, where
/// `scripts/fetch-ocr-models.py` puts the text recognition's models.
pub fn asset_folders() -> Vec<std::path::PathBuf> {
    let mut folders: Vec<std::path::PathBuf> = std::env::var_os("GLDF_APP_ASSETS")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    if let Some(beside) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
    {
        folders.push(beside.join("assets"));
        folders.push(beside.join("../Resources/assets"));
    }
    let repository =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../gldf-rs-wasm/src/static");
    if repository.is_dir() {
        folders.push(repository);
    }
    folders
}

impl ScreenUi {
    pub fn new(mut session: Box<dyn DynSession>) -> Self {
        // work beside the UI runs on threads; a frame is asked for when it
        // has something new
        let waker: std::sync::Arc<std::sync::Mutex<Option<egui::Context>>> = Default::default();
        session.set_runner(gldf_rs_ui::ui::Runner::threads({
            let waker = waker.clone();
            move || {
                if let Some(ctx) = waker.lock().ok().and_then(|w| w.clone()) {
                    ctx.request_repaint();
                }
            }
        }));
        let mut ui = Self {
            session,
            nodes: HashMap::new(),
            root: ROOT.to_string(),
            seq: 0,
            wire: false,
            drafts: HashMap::new(),
            folded: HashMap::new(),
            armed: None,
            waiting: None,
            pictures: Pictures::default(),
            graphics: HashMap::new(),
            effects: Vec::new(),
            waker,
            assets: asset_folders(),
            scripted_files: None,
        };
        let first = ui.session.snapshot();
        ui.apply(first);
        ui
    }

    /// A screen with its model (a fragment whose host brings the state).
    pub fn with_model<S: Screen>(env: Env, model: S) -> Self {
        Self::new(Box::new(Session::with_model(env, model)))
    }

    pub fn route(&self) -> &'static str {
        self.session.route()
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.get(id)
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// The screen's state as link keys.
    pub fn link(&self) -> LinkPairs {
        self.session.link()
    }

    /// What the screen asked its shell to do since the last call.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    /// Change the model from the host; false when the screen is another.
    pub fn update<S: Screen>(&mut self, change: impl FnOnce(&mut S)) -> bool {
        let Some(typed) = self.session.as_any_mut().downcast_mut::<Session<S>>() else {
            return false;
        };
        let patch = typed.update(|m, _| change(m));
        self.apply(patch);
        self.take_in_effects();
        true
    }

    /// Read the model.
    pub fn model<S: Screen, R>(&self, read: impl FnOnce(&S) -> R) -> Option<R> {
        self.session
            .as_any()
            .downcast_ref::<Session<S>>()
            .map(|s| read(s.model()))
    }

    /// Tell the screen something from its shell (the answer to an effect).
    pub fn tell(&mut self, name: &str, data: serde_json::Value) {
        self.send(UiEvent::new(
            ROOT,
            EventKind::Data {
                name: name.to_string(),
                data,
            },
        ));
    }

    /// Another language or appearance.
    pub fn set_env(&mut self, env: Env) {
        let patch = self.session.set_env(env);
        self.apply(patch);
    }

    /// A resource a node names.
    pub fn resource(&self, id: &str) -> Option<Resource> {
        self.session.resource(id)
    }

    /// An SVG resource as a PNG file, `scale` times its own size (what a
    /// `save_file` with `image/png` asks for); `None` when the resource is
    /// no SVG picture.
    pub fn picture_png(&mut self, id: &str, scale: f32) -> Option<Vec<u8>> {
        use resvg::{tiny_skia, usvg};
        let Resource::Text { mime, text } = self.session.resource(id)? else {
            return None;
        };
        if mime != "image/svg+xml" {
            return None;
        }
        let (fontdb, font_family) = self.pictures.fonts();
        let options = usvg::Options {
            fontdb,
            font_family,
            style_sheet: Some("svg { color: #1f2328; }".into()),
            ..Default::default()
        };
        let tree = usvg::Tree::from_str(&text, &options).ok()?;
        let scale = scale.clamp(0.25, 8.0);
        let (width, height) = (
            (tree.size().width() * scale).ceil() as u32,
            (tree.size().height() * scale).ceil() as u32,
        );
        if width > 16384 || height > 16384 {
            return None;
        }
        let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        pixmap.encode_png().ok()
    }

    fn apply(&mut self, patch: Patch) {
        self.root = patch.root;
        for node in patch.changed {
            self.nodes.insert(node.id.clone(), node);
        }
        for id in patch.removed {
            self.nodes.remove(&id);
            self.drafts.remove(&id);
            self.folded.remove(&id);
            self.graphics.remove(&id);
        }
    }

    /// Send an event to the screen and take in what changed.
    pub fn send(&mut self, mut event: UiEvent) {
        fn through_json<T: serde::Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
            let text = serde_json::to_string(value).expect("the protocol's types are JSON");
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("wire mode: {e} in {text}"))
        }
        self.seq += 1;
        event.seq = self.seq;
        if self.wire {
            event = through_json(&event);
        }
        let mut patch = self.session.dispatch(event);
        if self.wire {
            patch = through_json(&patch);
        }
        self.apply(patch);
        self.take_in_effects();
    }

    /// What the screen asked for: what any shell does the same way is done
    /// here (a picked file read: its token is its path), the rest is kept
    /// for the app.
    fn take_in_effects(&mut self) {
        for _ in 0..8 {
            let fresh = self.session.take_effects();
            if fresh.is_empty() {
                break;
            }
            for effect in fresh {
                match effect {
                    Effect::ReadFile { token } => {
                        let bytes = std::fs::read(&token).unwrap_or_default();
                        let patch = self.session.give(&format!("file:{token}"), bytes);
                        self.apply(patch);
                    }
                    // one of the app's own files (elsewhere: not fetched here)
                    Effect::Fetch { id, url } => {
                        let bytes = self.asset(&url).unwrap_or_default();
                        let patch = self.session.give(&id, bytes);
                        self.apply(patch);
                    }
                    other => self.effects.push(other),
                }
            }
        }
    }

    /// One of the app's own files (`ocr/det.onnx`), from the first of the
    /// asset folders that has it. A path that leaves the folders is none.
    fn asset(&self, path: &str) -> Option<Vec<u8>> {
        let relative = std::path::Path::new(path);
        let inside = relative
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
        if !inside || path.contains("://") {
            return None;
        }
        self.assets
            .iter()
            .find_map(|folder| std::fs::read(folder.join(relative)).ok())
    }

    /// True when the screen takes a dropped file of this name itself (what
    /// it does not take is the app's to open).
    pub fn takes_file(&self, name: &str) -> bool {
        matches!(
            self.nodes.get(&self.root).map(|n| &n.kind),
            Some(Kind::Screen(screen)) if screen.takes(name, "")
        )
    }

    /// True while the screen works beside the UI (a picture of it waits).
    pub fn working(&self) -> bool {
        self.session.working()
    }

    /// The system's file dialog (or what a scripted run answers for it);
    /// each picked file goes to `node` as a `file` event, its path as the
    /// token the screen asks its bytes by.
    pub fn pick_files(&mut self, node: &str, accept: &[String], multiple: bool) {
        let picked = match self.scripted_files.take() {
            Some(files) => files,
            None => ask_for_files(accept, multiple),
        };
        for path in picked {
            self.send(file_event(node, &path));
        }
    }

    /// A file for the screen, as its file dialog would tell it: it goes to
    /// the screen's first file picker (the path is the token the screen
    /// asks the bytes by). False when the screen has none.
    pub fn open_file(&mut self, path: &std::path::Path) -> bool {
        let mut pickers: Vec<&NodeId> = self
            .nodes
            .values()
            .filter(|n| matches!(n.kind, Kind::FilePick(_)) && n.enabled)
            .map(|n| &n.id)
            .collect();
        pickers.sort();
        let Some(node) = pickers.first().map(|id| (*id).clone()) else {
            return false;
        };
        self.send(file_event(&node, path));
        true
    }

    /// Bytes for the screen from the app (a fetched file).
    pub fn give(&mut self, name: &str, bytes: Vec<u8>) {
        let patch = self.session.give(name, bytes);
        self.apply(patch);
        self.take_in_effects();
    }

    /// Take in what work beside the UI brought since the last look. True
    /// when something changed.
    pub fn poll(&mut self) -> bool {
        let patch = self.session.poll();
        let changed = !patch.changed.is_empty() || !patch.removed.is_empty();
        self.apply(patch);
        self.take_in_effects();
        changed
    }

    /// Draw the screen and take what the user did.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if let Ok(mut waker) = self.waker.lock() {
            if waker.is_none() {
                *waker = Some(ui.ctx().clone());
            }
        }
        self.poll();
        let now = ui.input(|i| i.time);
        let mut events = Vec::new();
        // files dropped on the window: a screen that takes files gets those
        // it takes, like picked ones
        let dropped: Vec<std::path::PathBuf> = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(Kind::Screen(screen)) = self.nodes.get(&self.root).map(|n| &n.kind) {
            for path in dropped {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if screen.takes(&name, "") {
                    events.push(file_event(&self.root, &path));
                }
            }
        }
        {
            let mut walk = Walk {
                nodes: &self.nodes,
                session: &*self.session,
                drafts: &mut self.drafts,
                folded: &mut self.folded,
                armed: &mut self.armed,
                waiting: &mut self.waiting,
                pictures: &mut self.pictures,
                graphics: &mut self.graphics,
                scripted_files: &mut self.scripted_files,
                events: &mut events,
                now,
                form: false,
            };
            walk.node(ui, &self.root);
            walk.send_waiting_when_due(ui.ctx());
        }
        if !events.is_empty() {
            for event in events {
                self.send(event);
            }
            ui.ctx().request_repaint();
        }
    }
}

/// How long a button that asked "sure?" waits for its second click (s).
const CONFIRM_SECS: f64 = 4.0;

/// The fill of a primary button (white text reads on it in both themes).
const PRIMARY: Color32 = Color32::from_rgb(37, 99, 235);

/// One frame's walk of the tree.
struct Walk<'a> {
    nodes: &'a HashMap<NodeId, Node>,
    session: &'a dyn DynSession,
    drafts: &'a mut HashMap<NodeId, Draft>,
    folded: &'a mut HashMap<NodeId, bool>,
    armed: &'a mut Option<(NodeId, f64)>,
    waiting: &'a mut Option<(NodeId, String, f64)>,
    pictures: &'a mut Pictures,
    graphics: &'a mut HashMap<NodeId, graphic::GraphicState>,
    scripted_files: &'a mut Option<Vec<std::path::PathBuf>>,
    events: &'a mut Vec<UiEvent>,
    now: f64,
    /// In a cell of a grid: a form, where a control's name stands over its
    /// field and the field is as wide as the cell.
    form: bool,
}

/// A control's name and its field: side by side, or the name on top in a
/// form's cell.
fn named<R>(form: bool, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    if form {
        ui.vertical(add).inner
    } else {
        ui.horizontal(add).inner
    }
}

fn tone_color(ui: &egui::Ui, tone: Tone) -> Option<Color32> {
    let dark = ui.visuals().dark_mode;
    Some(match tone {
        Tone::Normal => return None,
        Tone::Muted => ui.visuals().weak_text_color(),
        Tone::Accent => ui.visuals().hyperlink_color,
        Tone::Good => {
            if dark {
                Color32::from_rgb(74, 222, 128)
            } else {
                Color32::from_rgb(22, 163, 74)
            }
        }
        Tone::Warning => {
            if dark {
                Color32::from_rgb(251, 191, 36)
            } else {
                Color32::from_rgb(217, 119, 6)
            }
        }
        Tone::Error => {
            if dark {
                Color32::from_rgb(248, 113, 113)
            } else {
                Color32::from_rgb(220, 38, 38)
            }
        }
    })
}

fn with_icon(icon: &str, text: &str) -> String {
    if icon.is_empty() {
        text.to_string()
    } else {
        format!("{icon} {text}")
    }
}

/// A colour as the protocol writes it (`#rrggbb`, `#rrggbbaa`).
fn color_of(text: &str, fallback: Color32) -> Color32 {
    let hex = text.trim_start_matches('#');
    match (hex.len(), u32::from_str_radix(hex, 16)) {
        (6, Ok(v)) => Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8),
        (8, Ok(v)) => Color32::from_rgba_unmultiplied(
            (v >> 24) as u8,
            (v >> 16) as u8,
            (v >> 8) as u8,
            v as u8,
        ),
        _ => fallback,
    }
}

impl Walk<'_> {
    fn change(&mut self, node: &str, value: Value, phase: Phase) {
        self.events
            .push(UiEvent::new(node, EventKind::Change { value, phase }));
    }

    fn press(&mut self, node: &str, item: &str) {
        self.events.push(UiEvent::new(
            node,
            EventKind::Press {
                item: item.to_string(),
            },
        ));
    }

    /// Typed text of a live field goes when its pause is over (or at once
    /// when another event is on its way).
    fn send_waiting_when_due(&mut self, ctx: &egui::Context) {
        let Some((_, _, due)) = self.waiting.as_ref() else {
            return;
        };
        if *due <= self.now || !self.events.is_empty() {
            let (node, text, _) = self.waiting.take().expect("checked above");
            // before the events of this frame: the order the user made
            self.events.insert(
                0,
                UiEvent::new(
                    node,
                    EventKind::Change {
                        value: Value::Text(text),
                        phase: Phase::Live,
                    },
                ),
            );
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(due - self.now));
        }
    }

    fn children(&mut self, ui: &mut egui::Ui, node: &Node) {
        for child in &node.children {
            self.node(ui, child);
        }
    }

    fn node(&mut self, ui: &mut egui::Ui, id: &str) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        ui.push_id(id, |ui| {
            if !node.enabled {
                ui.disable();
            }
            // every kind of the protocol, no wildcard: a new kind does not
            // compile until it is drawn here
            match &node.kind {
                Kind::Screen(p) => self.screen(ui, node, p),
                Kind::Split(_) => self.split(ui, node),
                Kind::Section(p) => self.section(ui, node, p),
                Kind::Stack(p) => self.stack(ui, node, p),
                Kind::Tabs(p) => self.tabs(ui, node, p),
                Kind::List(p) => {
                    self.children(ui, node);
                    if node.children.is_empty() && !p.empty.is_empty() {
                        ui.weak(&p.empty);
                    }
                }
                Kind::Divider => {
                    ui.separator();
                }
                Kind::Number(p) => self.number(ui, node, p),
                Kind::Choice(p) => self.choice(ui, node, p),
                Kind::Toggle(p) => {
                    let mut on = p.value;
                    let response = ui.checkbox(&mut on, node.label.as_str());
                    if response.changed() {
                        self.change(&node.id, Value::Bool(on), Phase::Commit);
                    }
                    hover(response, &node.help);
                }
                Kind::Text(p) => self.text(ui, node, p),
                Kind::TextArea(p) => self.text_area(ui, node, p),
                Kind::Button(p) => self.button(ui, node, p),
                Kind::FilePick(p) => {
                    if ui.button(p.title.as_str()).clicked() {
                        self.pick_files(node, p);
                    }
                }
                Kind::Label(p) => {
                    let mut text = RichText::new(p.text.as_str());
                    text = match p.style {
                        LabelStyle::Title => text.heading().strong(),
                        LabelStyle::Heading => text.strong(),
                        LabelStyle::Body => text,
                        LabelStyle::Caption => text.small(),
                        LabelStyle::Mono => text.monospace(),
                    };
                    if let Some(color) = tone_color(ui, node.tone) {
                        text = text.color(color);
                    }
                    if matches!(node.tone, Tone::Good | Tone::Error) {
                        text = text.strong();
                    }
                    ui.add(egui::Label::new(text).wrap());
                }
                Kind::Value(p) => self.value(ui, node, p),
                Kind::Notice(p) => self.notice(ui, node, p),
                Kind::Progress(p) => {
                    ui.horizontal(|ui| {
                        match p.fraction {
                            Some(f) => {
                                ui.add(egui::ProgressBar::new(f).desired_width(160.0));
                            }
                            None => {
                                ui.spinner();
                            }
                        }
                        if !p.text.is_empty() {
                            ui.weak(&p.text);
                        }
                        if p.cancellable && ui.small_button("✕").clicked() {
                            self.press(&node.id, "");
                        }
                    });
                }
                Kind::Table(p) => self.table(ui, node, p),
                Kind::Card(p) if p.picture.is_some() => self.picture_card(ui, node, p),
                Kind::Card(p) => {
                    let text = with_icon(&p.icon, &p.title);
                    let label = if p.subtitle.is_empty() {
                        text
                    } else {
                        format!("{text}\n{}", p.subtitle)
                    };
                    let badge = if p.badge.is_empty() {
                        String::new()
                    } else {
                        format!("  · {}", p.badge)
                    };
                    if ui
                        .add(
                            egui::Button::new(format!("{label}{badge}"))
                                .min_size(egui::vec2(120.0, 44.0)),
                        )
                        .clicked()
                    {
                        self.press(&node.id, "");
                    }
                }
                Kind::Document(p) => {
                    ui.label(format!("📄 {}", p.name));
                }
                Kind::Graphic(p) => self.graphic(ui, node, p),
                Kind::Viewport(p) => {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.weak(format!("[{}]", p.engine));
                    });
                }
                Kind::Dialog(p) => self.dialog(ui, node, p),
            }
        });
    }

    // -------------------------------------------------------------- layout

    fn screen(&mut self, ui: &mut egui::Ui, node: &Node, p: &ScreenProps) {
        if !p.title.is_empty() || !p.actions.is_empty() {
            ui.horizontal(|ui| {
                ui.heading(&p.title);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.actions(ui, &node.id, p.actions.iter().rev());
                });
            });
            ui.add_space(4.0);
        }
        self.children(ui, node);
    }

    fn actions<'b>(
        &mut self,
        ui: &mut egui::Ui,
        node: &str,
        actions: impl Iterator<Item = &'b Action>,
    ) {
        for action in actions {
            let button = egui::Button::new(with_icon(&action.icon, &action.title));
            if ui.add_enabled(action.enabled, button).clicked() {
                self.press(node, &action.id);
            }
        }
    }

    fn split(&mut self, ui: &mut egui::Ui, node: &Node) {
        // side panel and main area; one above the other in a narrow window
        let (Some(side), true) = (node.children.first(), ui.available_width() > 640.0) else {
            self.children(ui, node);
            return;
        };
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(300.0);
                self.node(ui, side);
            });
            ui.separator();
            ui.vertical(|ui| {
                for child in node.children.iter().skip(1) {
                    self.node(ui, child);
                }
            });
        });
    }

    fn section(&mut self, ui: &mut egui::Ui, node: &Node, p: &SectionProps) {
        let title = RichText::new(node.label.to_uppercase()).small().weak();
        if !p.collapsible {
            ui.separator();
            ui.label(title);
            self.children(ui, node);
            return;
        }
        // folded or not: the screen's when it keeps it, else kept here
        let open = p
            .open
            .unwrap_or_else(|| *self.folded.entry(node.id.clone()).or_insert(p.start_open));
        ui.separator();
        let response = egui::CollapsingHeader::new(title)
            .id_salt("fold")
            .open(Some(open))
            .show(ui, |ui| self.children(ui, node));
        if response.header_response.clicked() {
            match p.open {
                Some(owned) => self
                    .events
                    .push(UiEvent::new(&node.id, EventKind::Open { open: !owned })),
                None => {
                    self.folded.insert(node.id.clone(), !open);
                }
            }
        }
    }

    fn stack(&mut self, ui: &mut egui::Ui, node: &Node, p: &StackProps) {
        match p.axis {
            Axis::Row => {
                // (things side by side are no form, also inside one)
                let outer = std::mem::replace(&mut self.form, false);
                if p.wrap {
                    ui.horizontal_wrapped(|ui| self.children(ui, node));
                } else {
                    ui.horizontal(|ui| self.children(ui, node));
                }
                self.form = outer;
            }
            Axis::Column => {
                ui.vertical(|ui| {
                    if p.tight {
                        ui.spacing_mut().item_spacing.y = 1.0;
                    }
                    self.children(ui, node);
                });
            }
            Axis::Grid => {
                let column = if p.min_column > 0.0 {
                    p.min_column
                } else {
                    160.0
                };
                // cells of one width, their tops in a line, on as many
                // lines as they need
                let layout = egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true);
                let outer = std::mem::replace(&mut self.form, true);
                ui.with_layout(layout, |ui| {
                    for child in &node.children {
                        ui.allocate_ui_with_layout(
                            egui::vec2(column, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(column);
                                self.node(ui, child);
                            },
                        );
                    }
                });
                self.form = outer;
            }
        }
    }

    /// A card with a picture over its text: framed, pressed anywhere.
    fn picture_card(&mut self, ui: &mut egui::Ui, node: &Node, p: &CardProps) {
        let Some(res) = &p.picture else { return };
        let width = ui.available_width().clamp(160.0, 520.0);
        let inner = width - 16.0;
        let height = (inner * 0.56).round();
        let frame = egui::Frame::group(ui.style())
            .inner_margin(8.0)
            .corner_radius(8.0);
        let response = frame
            .show(ui, |ui| {
                ui.set_width(inner);
                let ppp = ui.ctx().pixels_per_point();
                let pixels = [(inner * ppp) as u32, (height * ppp) as u32];
                let dark = ui.visuals().dark_mode;
                match self.pictures.get(ui.ctx(), self.session, res, pixels, dark) {
                    Some(texture) => {
                        // the picture whole, its shape kept, in the middle
                        let size = texture.resolution_vec2();
                        let k = (inner / size.x).min(height / size.y);
                        ui.allocate_ui(egui::vec2(inner, height), |ui| {
                            ui.centered_and_justified(|ui| {
                                ui.add(egui::Image::new(&texture).fit_to_exact_size(size * k));
                            });
                        });
                    }
                    None => {
                        ui.allocate_space(egui::vec2(inner, height));
                    }
                }
                ui.add_space(4.0);
                ui.label(RichText::new(with_icon(&p.icon, &p.title)).strong());
                if !p.subtitle.is_empty() {
                    ui.label(RichText::new(p.subtitle.as_str()).small().weak());
                }
                if !p.badge.is_empty() {
                    ui.label(RichText::new(p.badge.as_str()).small());
                }
            })
            .response
            .interact(egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            self.press(&node.id, "");
        }
    }

    fn tabs(&mut self, ui: &mut egui::Ui, node: &Node, p: &TabsProps) {
        // (many pages wrap onto a second line rather than leave the window)
        ui.horizontal_wrapped(|ui| {
            for option in &p.options {
                let label = with_icon(&option.icon, &option.label);
                let button = egui::Button::selectable(p.value == option.key, label)
                    .frame_when_inactive(true);
                if ui.add_enabled(option.enabled, button).clicked() && p.value != option.key {
                    self.change(&node.id, Value::Text(option.key.clone()), Phase::Commit);
                }
            }
        });
        ui.separator();
        self.children(ui, node);
    }

    fn dialog(&mut self, ui: &mut egui::Ui, node: &Node, p: &DialogProps) {
        let ctx = ui.ctx().clone();
        let response = egui::Modal::new(egui::Id::unique(("dialog", &node.id))).show(&ctx, |ui| {
            ui.set_min_width(280.0);
            ui.heading(&node.label);
            ui.add_space(4.0);
            self.children(ui, node);
            if !p.actions.is_empty() {
                ui.add_space(6.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.actions(ui, &node.id, p.actions.iter().rev());
                });
            }
        });
        // closed by a click outside or Escape
        if response.should_close() && p.dismissable {
            self.events.push(UiEvent::new(&node.id, EventKind::Dismiss));
        }
    }

    // ------------------------------------------------------------ controls

    /// A slider: its name and value above the track.
    fn slider(&mut self, ui: &mut egui::Ui, node: &Node, p: &NumberProps, shown: String) {
        let name = ui
            .horizontal(|ui| {
                let name = ui.weak(&node.label).id;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(shown).monospace());
                });
                name
            })
            .inner;
        let (low, high) = (
            p.min.unwrap_or(0.0),
            p.max.unwrap_or(100.0).max(p.min.unwrap_or(0.0)),
        );
        let mut value = match self.drafts.get(&node.id) {
            Some(Draft::Number(v)) => *v,
            _ => p.value,
        }
        .clamp(low, high);
        let before = value;
        ui.spacing_mut().slider_width = ui.available_width().min(520.0);
        // (egui's own clamping snaps a value that is not on the step as it
        // draws the slider and calls that a change: a room of 19.64 m was
        // kept as 19.5 m only by being shown; the value is held to its range
        // here and by the screen)
        let mut slider = egui::Slider::new(&mut value, low..=high)
            .show_value(false)
            .clamping(egui::SliderClamping::Never);
        if let Some(step) = p.step.filter(|s| *s > 0.0) {
            slider = slider.step_by(step);
        }
        let response = hover(ui.add(slider).labelled_by(name), &node.help);
        if response.dragged() || response.has_focus() {
            // the thumb is the user's while they hold it
            self.drafts.insert(node.id.clone(), Draft::Number(value));
        }
        if value != before && p.live {
            self.change(&node.id, Value::Num(value), Phase::Live);
        }
        if response.drag_stopped() || (value != before && !response.dragged()) {
            self.change(&node.id, Value::Num(value), Phase::Commit);
            self.drafts.remove(&node.id);
        } else if !response.dragged() && !response.has_focus() {
            self.drafts.remove(&node.id);
        }
    }

    fn number(&mut self, ui: &mut egui::Ui, node: &Node, p: &NumberProps) {
        let shown = if p.unit.is_empty() {
            p.text.clone()
        } else {
            format!("{} {}", p.text, p.unit)
        };
        match p.widget {
            // in a row a slider is a block of its own, as wide as one needs
            // (its name and value above the track)
            NumberWidget::Slider if ui.layout().is_horizontal() => {
                let width = ui.available_width().clamp(160.0, 260.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(width);
                        self.slider(ui, node, p, shown);
                    },
                );
            }
            NumberWidget::Slider => self.slider(ui, node, p, shown),
            NumberWidget::Field => {
                let form = self.form;
                named(form, ui, |ui| {
                    let name = (!node.label.is_empty()).then(|| ui.weak(&node.label).id);
                    // the field and its unit on one line
                    ui.horizontal(|ui| {
                        let unit = if p.unit.is_empty() {
                            0.0
                        } else {
                            8.0 * p.unit.chars().count() as f32 + 10.0
                        };
                        let width = if form {
                            (ui.available_width() - unit - 10.0).clamp(50.0, 200.0)
                        } else {
                            90.0
                        };
                        let (response, text) =
                            self.field(ui, node, &p.text, "", !p.error.is_empty(), width);
                        let response = match name {
                            Some(name) => response.labelled_by(name),
                            None => response,
                        };
                        let response = hover(
                            response,
                            if p.error.is_empty() {
                                &node.help
                            } else {
                                &p.error
                            },
                        );
                        if response.changed() && p.live {
                            self.change(&node.id, Value::Text(text.clone()), Phase::Live);
                        }
                        if response.lost_focus() && text != p.text {
                            self.change(&node.id, Value::Text(text), Phase::Commit);
                        }
                        if !p.unit.is_empty() {
                            ui.weak(&p.unit);
                        }
                    });
                });
            }
            NumberWidget::Stepper => {
                ui.horizontal(|ui| {
                    ui.weak(&node.label);
                    let step = p.step.filter(|s| *s > 0.0).unwrap_or(1.0);
                    if ui.small_button("−").clicked() {
                        self.change(&node.id, Value::Num(p.value - step), Phase::Commit);
                    }
                    ui.label(RichText::new(shown).monospace());
                    if ui.small_button("+").clicked() {
                        self.change(&node.id, Value::Num(p.value + step), Phase::Commit);
                    }
                });
            }
        }
    }

    /// A one-line field: the node's text unless the user is typing in it.
    fn field(
        &mut self,
        ui: &mut egui::Ui,
        node: &Node,
        text: &str,
        hint: &str,
        invalid: bool,
        width: f32,
    ) -> (egui::Response, String) {
        let mut draft = match self.drafts.get(&node.id) {
            Some(Draft::Text(t)) => t.clone(),
            _ => text.to_string(),
        };
        let response = ui
            .scope(|ui| {
                if invalid {
                    let red = tone_color(ui, Tone::Error).unwrap_or(Color32::RED);
                    let visuals = &mut ui.visuals_mut().widgets;
                    visuals.inactive.bg_stroke = egui::Stroke::new(1.5, red);
                    visuals.hovered.bg_stroke = egui::Stroke::new(1.5, red);
                }
                ui.add(
                    egui::TextEdit::singleline(&mut draft)
                        .hint_text(hint.to_string())
                        .desired_width(width),
                )
            })
            .inner;
        if response.has_focus() {
            self.drafts
                .insert(node.id.clone(), Draft::Text(draft.clone()));
        } else {
            self.drafts.remove(&node.id);
        }
        (response, draft)
    }

    fn choice(&mut self, ui: &mut egui::Ui, node: &Node, p: &ChoiceProps) {
        let is_on = |option: &Opt| {
            if p.multi {
                p.values.contains(&option.key)
            } else {
                p.value == option.key
            }
        };
        let mut picked: Option<String> = None;
        match p.widget {
            ChoiceWidget::Menu if !p.multi => {
                named(self.form, ui, |ui| {
                    if !node.label.is_empty() {
                        ui.weak(&node.label);
                    }
                    let current = p
                        .options
                        .iter()
                        .find(|o| o.key == p.value)
                        .map_or("", |o| o.label.as_str());
                    // named by its label, or by what it shows when it has none
                    let name = if node.label.is_empty() {
                        current
                    } else {
                        node.label.as_str()
                    };
                    // as wide as its longest option (no wider than the room
                    // it has): a menu in a row of a panel does not stretch
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    let widest = p
                        .options
                        .iter()
                        .map(|o| {
                            ui.painter()
                                .layout_no_wrap(
                                    with_icon(&o.icon, &o.label),
                                    font.clone(),
                                    Color32::WHITE,
                                )
                                .size()
                                .x
                        })
                        .fold(0.0_f32, f32::max);
                    let padding =
                        2.0 * ui.spacing().button_padding.x + ui.spacing().icon_width + 8.0;
                    let width = (widest + padding)
                        .max(60.0)
                        .min(ui.available_width().min(360.0));
                    // the colour the chosen option stands for (a RAL colour)
                    let ink = ui.visuals().text_color();
                    let paint = |ui: &mut egui::Ui, colour: &str, side: f32| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 2.0, color_of(colour, ink));
                        ui.painter().rect_stroke(
                            rect,
                            2.0,
                            egui::Stroke::new(0.5, ink.gamma_multiply(0.4)),
                            egui::StrokeKind::Inside,
                        );
                    };
                    let coloured = p.options.iter().any(|o| !o.color.is_empty());
                    if let Some(o) = p.options.iter().find(|o| is_on(o) && !o.color.is_empty()) {
                        paint(ui, &o.color, 18.0);
                    }
                    egui::ComboBox::from_id_salt("menu")
                        .selected_text(current)
                        .width(width)
                        .show_ui(ui, |ui| {
                            let mut group = "";
                            for option in &p.options {
                                if option.group != group {
                                    group = &option.group;
                                    if !group.is_empty() {
                                        ui.weak(group);
                                    }
                                }
                                let button = egui::Button::selectable(
                                    is_on(option),
                                    with_icon(&option.icon, &option.label),
                                );
                                let clicked = if coloured {
                                    ui.horizontal(|ui| {
                                        if option.color.is_empty() {
                                            ui.add_space(12.0 + ui.spacing().item_spacing.x);
                                        } else {
                                            paint(ui, &option.color, 12.0);
                                        }
                                        ui.add_enabled(option.enabled, button).clicked()
                                    })
                                    .inner
                                } else {
                                    ui.add_enabled(option.enabled, button).clicked()
                                };
                                if clicked {
                                    picked = Some(option.key.clone());
                                }
                            }
                        })
                        .response
                        .widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::ComboBox, true, name)
                        });
                });
            }
            ChoiceWidget::Radio if !p.multi => {
                if !node.label.is_empty() {
                    ui.weak(&node.label);
                }
                for option in &p.options {
                    ui.add_enabled_ui(option.enabled, |ui| {
                        if ui.radio(is_on(option), option.label.as_str()).clicked() {
                            picked = Some(option.key.clone());
                        }
                    });
                }
            }
            _ => {
                ui.horizontal_wrapped(|ui| {
                    // a chip that does not fit goes to the next line whole
                    // (its words would otherwise wrap inside it)
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    if !node.label.is_empty() {
                        ui.weak(&node.label);
                    }
                    for option in &p.options {
                        let label = with_icon(&option.icon, &option.label);
                        let clicked = if option.color.is_empty() {
                            let button = egui::Button::selectable(is_on(option), label)
                                .frame_when_inactive(true);
                            ui.add_enabled(option.enabled, button).clicked()
                        } else {
                            // the colour an option stands for (a curve's, a
                            // series'), as a swatch before its words
                            let swatch = egui::IdSalt::new("swatch");
                            let button = egui::Button::selectable(
                                is_on(option),
                                (egui::Atom::custom(swatch, egui::Vec2::splat(11.0)), label),
                            )
                            .frame_when_inactive(true);
                            // straight into the wrapping row: a child Ui
                            // would only get the rest of the current line
                            let made = if option.enabled {
                                button.atom_ui(ui)
                            } else {
                                ui.add_enabled_ui(false, |ui| button.atom_ui(ui)).inner
                            };
                            if let Some(rect) = made.rect(swatch) {
                                let ink = ui.visuals().text_color();
                                ui.painter()
                                    .rect_filled(rect, 2.0, color_of(&option.color, ink));
                                ui.painter().rect_stroke(
                                    rect,
                                    2.0,
                                    egui::Stroke::new(0.5, ink.gamma_multiply(0.4)),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            made.clicked()
                        };
                        if clicked {
                            picked = Some(option.key.clone());
                        }
                    }
                });
            }
        }
        let Some(key) = picked else {
            return;
        };
        if p.multi {
            let mut keys = p.values.clone();
            match keys.iter().position(|k| *k == key) {
                Some(i) => {
                    keys.remove(i);
                }
                None => keys.push(key),
            }
            self.change(&node.id, Value::List(keys), Phase::Commit);
        } else if key != p.value {
            self.change(&node.id, Value::Text(key), Phase::Commit);
        }
    }

    fn text(&mut self, ui: &mut egui::Ui, node: &Node, p: &TextProps) {
        let form = self.form;
        named(form, ui, |ui| {
            let name = (!node.label.is_empty()).then(|| ui.weak(&node.label).id);
            let width = if form {
                (ui.available_width() - 14.0).clamp(80.0, 420.0)
            } else {
                ui.available_width().clamp(80.0, 260.0)
            };
            let (response, text) = self.field(
                ui,
                node,
                &p.value,
                &p.placeholder,
                !p.error.is_empty(),
                width,
            );
            let response = match name {
                Some(name) => response.labelled_by(name),
                None => response,
            };
            let response = hover(
                response,
                if p.error.is_empty() {
                    &node.help
                } else {
                    &p.error
                },
            );
            if response.changed() && p.live {
                if p.debounce_ms > 0 {
                    // told after a pause in the typing
                    *self.waiting = Some((
                        node.id.clone(),
                        text.clone(),
                        self.now + f64::from(p.debounce_ms) / 1000.0,
                    ));
                } else {
                    self.change(&node.id, Value::Text(text.clone()), Phase::Live);
                }
            }
            if response.lost_focus() && text != p.value {
                if self.waiting.as_ref().is_some_and(|w| w.0 == node.id) {
                    *self.waiting = None;
                }
                self.change(&node.id, Value::Text(text), Phase::Commit);
            }
        });
    }

    fn text_area(&mut self, ui: &mut egui::Ui, node: &Node, p: &TextAreaProps) {
        let name = (!node.label.is_empty()).then(|| ui.weak(&node.label).id);
        let mut draft = match self.drafts.get(&node.id) {
            Some(Draft::Text(t)) => t.clone(),
            _ => p.text.clone(),
        };
        let mut edit = egui::TextEdit::multiline(&mut draft)
            .desired_rows(p.rows.max(3) as usize)
            .desired_width(ui.available_width().min(520.0))
            .hint_text(p.placeholder.clone());
        if p.mono {
            edit = edit.code_editor();
        }
        // as high as its rows: a longer text scrolls inside (a curve of
        // five hundred lines would push everything below out of sight)
        let rows = p.rows.max(3) as f32;
        let line = ui.text_style_height(&if p.mono {
            egui::TextStyle::Monospace
        } else {
            egui::TextStyle::Body
        });
        let response = egui::ScrollArea::vertical()
            .id_salt(("area", &node.id))
            .max_height(rows * line + 8.0)
            .show(ui, |ui| ui.add(edit))
            .inner;
        let response = match name {
            Some(name) => response.labelled_by(name),
            None => response,
        };
        if response.has_focus() {
            self.drafts
                .insert(node.id.clone(), Draft::Text(draft.clone()));
        } else {
            self.drafts.remove(&node.id);
        }
        if response.changed() && p.debounce_ms > 0 {
            *self.waiting = Some((
                node.id.clone(),
                draft.clone(),
                self.now + f64::from(p.debounce_ms) / 1000.0,
            ));
        }
        if response.lost_focus() && draft != p.text {
            if self.waiting.as_ref().is_some_and(|w| w.0 == node.id) {
                *self.waiting = None;
            }
            self.change(&node.id, Value::Text(draft), Phase::Commit);
        }
        for remark in &p.diagnostics {
            let tone = match remark.level {
                DiagLevel::Error => Tone::Error,
                DiagLevel::Warning => Tone::Warning,
                DiagLevel::Info => Tone::Muted,
            };
            let mut text = RichText::new(format!("{}  {}", remark.line, remark.message)).small();
            if let Some(color) = tone_color(ui, tone) {
                text = text.color(color);
            }
            ui.label(text);
        }
    }

    fn button(&mut self, ui: &mut egui::Ui, node: &Node, p: &ButtonProps) {
        if !p.menu.is_empty() {
            let title = with_icon(&p.icon, &p.title);
            ui.menu_button(title, |ui| {
                let mut group = "";
                for item in &p.menu {
                    // (a group's name stands above its first item)
                    if item.group != group {
                        group = &item.group;
                        if !group.is_empty() {
                            ui.weak(group);
                        }
                    }
                    let button = egui::Button::new(with_icon(&item.icon, &item.label));
                    if ui.add_enabled(item.enabled, button).clicked() {
                        self.press(&node.id, &item.key);
                        ui.close();
                    }
                }
            });
            return;
        }
        // asked "sure?": the question is the button until pressed again
        let waiting = self
            .armed
            .as_ref()
            .is_some_and(|(id, until)| *id == node.id && *until > self.now);
        let title = if waiting {
            p.confirm.clone()
        } else {
            with_icon(&p.icon, &p.title)
        };
        let mut text = RichText::new(title);
        let mut button = match p.style {
            ButtonStyle::Primary => {
                text = text.color(Color32::WHITE);
                egui::Button::new(text).fill(PRIMARY)
            }
            ButtonStyle::Danger => {
                if let Some(red) = tone_color(ui, Tone::Error) {
                    text = text.color(red);
                }
                egui::Button::new(text)
            }
            ButtonStyle::Link => {
                text = text.color(ui.visuals().hyperlink_color).underline();
                egui::Button::new(text).frame(false)
            }
            ButtonStyle::Plain => egui::Button::new(text).frame(false),
            ButtonStyle::Default => egui::Button::new(text),
        };
        if p.style == ButtonStyle::Primary && !node.enabled {
            button = button.fill(PRIMARY.gamma_multiply(0.5));
        }
        let response = hover(ui.add(button), &node.help);
        if !response.clicked() {
            return;
        }
        if !p.confirm.is_empty() && !waiting {
            *self.armed = Some((node.id.clone(), self.now + CONFIRM_SECS));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(CONFIRM_SECS));
            return;
        }
        *self.armed = None;
        self.press(&node.id, "");
    }

    /// The system's file dialog (or a scripted run's answer); each picked
    /// file's path is its token.
    fn pick_files(&mut self, node: &Node, p: &FilePickProps) {
        let picked = match self.scripted_files.take() {
            Some(files) => files,
            None => ask_for_files(&p.accept, p.multiple),
        };
        for path in picked {
            self.events.push(file_event(&node.id, &path));
        }
    }

    // -------------------------------------------------------------- output

    fn value(&mut self, ui: &mut egui::Ui, node: &Node, p: &ValueProps) {
        let shown = if p.unit.is_empty() {
            p.text.clone()
        } else {
            format!("{} {}", p.text, p.unit)
        };
        let mut text = RichText::new(shown);
        if let Some(color) = tone_color(ui, node.tone) {
            text = text.color(color);
        }
        match p.style {
            ValueStyle::Row => {
                ui.horizontal(|ui| {
                    ui.weak(&node.label);
                    ui.label(text.monospace());
                });
                if !p.detail.is_empty() {
                    ui.label(RichText::new(&p.detail).small().weak());
                }
            }
            ValueStyle::Card | ValueStyle::Big => {
                let content = |ui: &mut egui::Ui| {
                    ui.label(RichText::new(&node.label).small().weak());
                    ui.label(if p.style == ValueStyle::Big {
                        text.heading().strong()
                    } else {
                        text.strong()
                    });
                    if !p.detail.is_empty() {
                        ui.label(RichText::new(&p.detail).small().weak());
                    }
                };
                if p.style == ValueStyle::Card {
                    egui::Frame::group(ui.style()).show(ui, content);
                } else {
                    ui.vertical(content);
                }
            }
        }
    }

    fn notice(&mut self, ui: &mut egui::Ui, node: &Node, p: &NoticeProps) {
        let mut frame = egui::Frame::group(ui.style());
        if let Some(color) = tone_color(ui, node.tone).filter(|_| node.tone != Tone::Muted) {
            frame = frame.stroke(egui::Stroke::new(1.0, color));
        }
        frame.show(ui, |ui| {
            if !node.label.is_empty() {
                ui.strong(&node.label);
            }
            ui.add(egui::Label::new(RichText::new(&p.text).small()).wrap());
            if !p.actions.is_empty() {
                ui.horizontal(|ui| self.actions(ui, &node.id, p.actions.iter()));
            }
        });
    }
}

/// The node's explanation as a tooltip.
fn hover(response: egui::Response, help: &str) -> egui::Response {
    if help.is_empty() {
        response
    } else {
        response.on_hover_text(help)
    }
}
