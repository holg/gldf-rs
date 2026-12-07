//! Shared screens (`gldf_rs_app::ui`) drawn with Leptos.
//!
//! One renderer for every screen: it knows the node kinds of the protocol,
//! not the tools. A screen runs in a [`ScreenHandle`]; its tree lives in a
//! store with one reactive cell per node, so a patch touches only the nodes
//! that changed and every control's element is built once and kept (a
//! slider survives its own drag, a field its typing).
//!
//! - `nodes`: a view per node kind.
//! - `graphics`: the `graphic` node: its overlay, handles and camera.
//! - `tables`: the `table` node: cells written in place, cells to edit.
//! - `events`: the listeners on the screen's root element; they turn DOM
//!   events into the protocol's events (elements carry `data-node`,
//!   `data-kind`, `data-part`).
//! - `services`: what the web does for any screen without its host (files,
//!   the clipboard, saving and sharing, messages, kept values).
//!
//! A host that mounts a screen inside an older component (a fragment):
//!
//! ```text
//! let panel = ScreenHandle::new(web_env(), LightScenePanel::default());
//! Effect::new({ let panel = panel.clone(); move |_| { let s = settings.get(); panel.update(move |m| m.s = s) } });
//! panel.on_change(move |m| if settings.get_untracked() != m.s { set_settings.set(m.s.clone()) });
//! panel.on_effect(move |effect| { … });
//! view! { {panel.view()} }
//! ```

mod events;
mod graphics;
mod nodes;
mod services;
mod tables;

use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use gldf_rs_app::ui::{
    DynSession, Effect as ShellEffect, Env, EventKind, LinkPairs, Node, NodeId, Patch, Resource,
    Screen, Session, UiEvent,
};
use leptos::leptos_dom::helpers::TimeoutHandle;
use leptos::prelude::*;

/// A lock that outlives a panic elsewhere (one thread: nothing is half
/// written).
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// One node's reactive state.
#[derive(Clone)]
pub(crate) struct Cell {
    pub node: ArcRwSignal<Node>,
    /// The user is at this control (dragging, typing): what the control
    /// shows is theirs until they are done, the node's value waits.
    pub editing: ArcRwSignal<bool>,
    /// A graphic's camera and held handle (made when it is first drawn).
    graphic: Arc<OnceLock<graphics::GraphicCell>>,
}

impl Cell {
    fn new(node: Node) -> Self {
        Self {
            node: ArcRwSignal::new(node),
            editing: ArcRwSignal::new(false),
            graphic: Arc::new(OnceLock::new()),
        }
    }

    pub(crate) fn graphic(&self) -> graphics::GraphicCell {
        self.graphic.get_or_init(graphics::GraphicCell::new).clone()
    }
}

type Cells = Arc<Mutex<HashMap<NodeId, Cell>>>;

fn apply(cells: &Cells, patch: &Patch) {
    // signals are set after the map is let go
    let mut updates = Vec::new();
    {
        let mut map = lock(cells);
        for node in &patch.changed {
            match map.get(&node.id) {
                Some(cell) => updates.push((cell.node.clone(), node.clone())),
                None => {
                    map.insert(node.id.clone(), Cell::new(node.clone()));
                }
            }
        }
        for id in &patch.removed {
            map.remove(id);
        }
    }
    for (signal, node) in updates {
        signal.set(node);
    }
}

/// Typed text of a live field waiting for its pause.
struct Pending {
    node: NodeId,
    text: String,
    timer: TimeoutHandle,
}

/// Fetches a resource of the screen by its id.
type Fetch = Arc<dyn Fn(&str) -> Option<Resource> + Send + Sync>;

/// A host's listener for what a screen asks its shell to do.
type EffectHook = Arc<dyn Fn(&ShellEffect) + Send + Sync>;

/// What the node views and the event listeners share: the tree and the way
/// back to the screen.
#[derive(Clone)]
pub struct Renderer {
    pub(crate) route: &'static str,
    cells: Cells,
    dispatch: Arc<dyn Fn(UiEvent) + Send + Sync>,
    resource: Fetch,
    seq: Arc<AtomicU64>,
    /// The button that asked "sure?" and waits for its second click.
    pub(crate) armed: ArcRwSignal<Option<NodeId>>,
    /// The slider being dragged.
    dragging: Arc<Mutex<Option<NodeId>>>,
    /// What a pointer is doing on a graphic.
    pub(crate) gesture: Arc<Mutex<Option<graphics::Gesture>>>,
    pending: Arc<Mutex<Option<Pending>>>,
    /// Picked files by token, until the host takes them.
    files: Files,
}

impl Renderer {
    pub(crate) fn cell(&self, id: &str) -> Option<Cell> {
        lock(&self.cells).get(id).cloned()
    }

    /// The node as it stands (not tracked).
    pub(crate) fn node(&self, id: &str) -> Option<Node> {
        self.cell(id).map(|c| c.node.get_untracked())
    }

    /// Send an event to the screen. Typed text that was waiting goes first.
    pub(crate) fn send(&self, node: &str, kind: EventKind) {
        self.flush();
        self.send_now(node, kind);
    }

    fn send_now(&self, node: &str, kind: EventKind) {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        (self.dispatch)(UiEvent {
            seq,
            node: node.to_string(),
            kind,
        });
    }

    /// Show the node's own state again in its control (after an event the
    /// screen did not take: a checkbox that must stay off).
    pub(crate) fn touch(&self, id: &str) {
        if let Some(cell) = self.cell(id) {
            cell.node.notify();
        }
    }

    pub(crate) fn set_editing(&self, id: &str, on: bool) {
        if let Some(cell) = self.cell(id) {
            if cell.editing.get_untracked() != on {
                cell.editing.set(on);
            }
        }
    }

    /// A slider was grabbed / let go.
    pub(crate) fn drag(&self, id: Option<&str>) {
        let before = std::mem::replace(&mut *lock(&self.dragging), id.map(str::to_string));
        if let Some(old) = before.filter(|old| Some(old.as_str()) != id) {
            self.set_editing(&old, false);
        }
        if let Some(id) = id {
            self.set_editing(id, true);
        }
    }

    /// Typed text of a live field: sent after `wait_ms` without more typing.
    pub(crate) fn send_later(&self, node: &str, text: String, wait_ms: u32) {
        let mut pending = lock(&self.pending);
        if let Some(old) = pending.take() {
            old.timer.clear();
            if old.node != node {
                drop(pending);
                self.send_text(&old.node, old.text);
                pending = lock(&self.pending);
            }
        }
        let this = self.clone();
        let timer = set_timeout_with_handle(
            move || this.flush(),
            Duration::from_millis(u64::from(wait_ms)),
        );
        if let Ok(timer) = timer {
            *pending = Some(Pending {
                node: node.to_string(),
                text,
                timer,
            });
        }
    }

    /// Send typed text that is still waiting.
    pub(crate) fn flush(&self) {
        let waiting = lock(&self.pending).take();
        if let Some(p) = waiting {
            p.timer.clear();
            self.send_text(&p.node, p.text);
        }
    }

    /// Forget typed text that is waiting (its field sends the final text).
    pub(crate) fn forget_pending(&self, node: &str) {
        let mut pending = lock(&self.pending);
        if pending.as_ref().is_some_and(|p| p.node == node) {
            if let Some(p) = pending.take() {
                p.timer.clear();
            }
        }
    }

    fn send_text(&self, node: &str, text: String) {
        self.send_now(
            node,
            EventKind::Change {
                value: gldf_rs_app::ui::Value::Text(text),
                phase: gldf_rs_app::ui::Phase::Live,
            },
        );
    }

    /// A resource a node names.
    pub(crate) fn resource(&self, id: &str) -> Option<Resource> {
        (self.resource)(id)
    }

    /// Keep a picked file; the screen gets its token.
    pub(crate) fn keep_file(&self, file: web_sys::File) -> String {
        services::keep_file(&self.files, file)
    }
}

/// A session whose screen type is not known here.
type AnySession = Arc<Mutex<Box<dyn DynSession>>>;

/// Picked files by their token.
type Files = Arc<Mutex<HashMap<String, send_wrapper::SendWrapper<web_sys::File>>>>;

/// Sends an event to the screen (for what the renderer does by itself: the
/// files of a dialog it opened).
type SendEvent = Arc<dyn Fn(&str, EventKind) + Send + Sync>;

struct Hooks {
    /// What any shell does the same way for a screen is done before the
    /// host hears of it: bytes of a picked file, of a fetched URL.
    files: Files,
    send: Mutex<Option<SendEvent>>,
    changed: Mutex<Vec<Arc<dyn Fn() + Send + Sync>>>,
    effects: Mutex<Vec<EffectHook>>,
    /// An event changed the model since the hooks last ran.
    dirty: AtomicBool,
    scheduled: AtomicBool,
    /// False once the host that made the screen is gone (its part of the
    /// page was rebuilt or left): its hooks hold its signals and are not
    /// run any more.
    alive: AtomicBool,
}

/// A screen of shared Rust running in this page. `S` is its model's type
/// when the host knows it (a fragment the host feeds), `()` when the screen
/// was opened by its route.
pub struct ScreenHandle<S = ()> {
    session: AnySession,
    hooks: Arc<Hooks>,
    renderer: Renderer,
    _model: PhantomData<fn() -> S>,
}

impl<S> Clone for ScreenHandle<S> {
    fn clone(&self) -> Self {
        Self {
            session: self.session.clone(),
            hooks: self.hooks.clone(),
            renderer: self.renderer.clone(),
            _model: PhantomData,
        }
    }
}

/// Run the host's hooks, once, after the DOM event that caused them is
/// over (a hook may unmount what the event is still passing through).
fn notify(session: &AnySession, cells: &Cells, hooks: &Arc<Hooks>) {
    if hooks.scheduled.swap(true, Ordering::AcqRel) {
        return;
    }
    let (session, cells, hooks) = (session.clone(), cells.clone(), hooks.clone());
    set_timeout(
        move || {
            hooks.scheduled.store(false, Ordering::Release);
            if !hooks.alive.load(Ordering::Acquire) {
                return;
            }
            let effects = answered(&session, &cells, &hooks);
            if hooks.dirty.swap(false, Ordering::AcqRel) {
                let changed = lock(&hooks.changed).clone();
                for hook in changed {
                    hook();
                }
            }
            tell_effects(&hooks, &effects);
        },
        Duration::ZERO,
    );
}

/// What the screen asked for since the last look: the renderer does what
/// is its own business (`services`), the rest is the host's and returned.
fn answered(session: &AnySession, cells: &Cells, hooks: &Arc<Hooks>) -> Vec<ShellEffect> {
    let effects = lock(session).take_effects();
    let wire = wire_mode();
    effects
        .into_iter()
        // (wire mode: as a native shell gets them)
        .map(|effect| if wire { through_json(&effect) } else { effect })
        .filter(|effect| !services::answer(session, cells, hooks, effect))
        .collect()
}

fn tell_effects(hooks: &Hooks, effects: &[ShellEffect]) {
    if effects.is_empty() || !hooks.alive.load(Ordering::Acquire) {
        return;
    }
    let listeners = lock(&hooks.effects).clone();
    for effect in effects {
        for hook in &listeners {
            hook(effect);
        }
    }
}

/// Take in what the session has (after bytes were given, after work beside
/// the UI): the changed nodes, then the host's hooks.
fn take_in(session: &AnySession, cells: &Cells, hooks: &Arc<Hooks>, patch: Patch) {
    apply(cells, &patch);
    hooks.dirty.store(true, Ordering::Release);
    notify(session, cells, hooks);
}

fn start<S>(route: &'static str, session: Box<dyn DynSession>) -> ScreenHandle<S> {
    let cells: Cells = Arc::new(Mutex::new(HashMap::new()));
    apply(&cells, &session.snapshot());
    let session: AnySession = Arc::new(Mutex::new(session));
    let files: Files = Arc::new(Mutex::new(HashMap::new()));
    let hooks = Arc::new(Hooks {
        files: files.clone(),
        send: Mutex::new(None),
        changed: Mutex::new(Vec::new()),
        effects: Mutex::new(Vec::new()),
        dirty: AtomicBool::new(false),
        scheduled: AtomicBool::new(false),
        alive: AtomicBool::new(true),
    });
    // (made inside a part of the page: gone with it)
    on_cleanup({
        let hooks = hooks.clone();
        move || hooks.alive.store(false, Ordering::Release)
    });
    // Work beside the UI: there are no threads here, so it runs in a later
    // turn of the event loop (the screen saying that it works is drawn
    // first); what it brought is taken in when it says so.
    {
        let (session2, cells, hooks) = (session.clone(), cells.clone(), hooks.clone());
        let wake = move || {
            let (session, cells, hooks) = (session2.clone(), cells.clone(), hooks.clone());
            set_timeout(
                move || {
                    let patch = lock(&session).poll();
                    take_in(&session, &cells, &hooks, patch);
                },
                Duration::ZERO,
            );
        };
        lock(&session).set_runner(
            gldf_rs_app::ui::Runner::new(|work| set_timeout(work, Duration::from_millis(30)), wake)
                // (Rust's own clock does not run in a browser)
                .with_clock(js_sys::Date::now),
        );
    }
    let wire = wire_mode();
    let dispatch = {
        let (session, cells, hooks) = (session.clone(), cells.clone(), hooks.clone());
        Arc::new(move |event: UiEvent| {
            // wire mode: events and patches go through JSON, as they do
            // to a native renderer
            let event = if wire { through_json(&event) } else { event };
            let patch = lock(&session).dispatch(event);
            let patch = if wire { through_json(&patch) } else { patch };
            apply(&cells, &patch);
            hooks.dirty.store(true, Ordering::Release);
            notify(&session, &cells, &hooks);
        })
    };
    let resource = {
        let session = session.clone();
        Arc::new(move |id: &str| lock(&session).resource(id))
    };
    let seq = Arc::new(AtomicU64::new(0));
    // (what the renderer does by itself tells the screen the same way)
    *lock(&hooks.send) = Some({
        let (dispatch, seq) = (dispatch.clone(), seq.clone());
        Arc::new(move |node: &str, kind: EventKind| {
            dispatch(UiEvent {
                seq: seq.fetch_add(1, Ordering::Relaxed) + 1,
                node: node.to_string(),
                kind,
            })
        })
    });
    // what the screen asked for while it opened (a product its link names)
    notify(&session, &cells, &hooks);
    ScreenHandle {
        session,
        hooks,
        renderer: Renderer {
            route,
            cells,
            dispatch,
            resource,
            seq,
            armed: ArcRwSignal::new(None),
            dragging: Arc::new(Mutex::new(None)),
            gesture: Arc::new(Mutex::new(None)),
            pending: Arc::new(Mutex::new(None)),
            files,
        },
        _model: PhantomData,
    }
}

impl ScreenHandle<()> {
    /// Open a screen by its route, in the state of a link.
    pub fn open(route: &str, env: Env, link: &LinkPairs) -> Option<Self> {
        let session = gldf_rs_app::screens::open(route, env, link)?;
        Some(start(session.route(), session))
    }
}

impl<S: Screen + Clone> ScreenHandle<S> {
    /// Start a screen from its model (a fragment: the host brings the
    /// state).
    pub fn new(env: Env, model: S) -> Self {
        start(S::ROUTE, Box::new(Session::with_model(env, model)))
    }

    /// Change the model from the host (its inputs: a status, a list).
    pub fn update(&self, change: impl FnOnce(&mut S)) {
        let (patch, effects) = {
            let mut s = lock(&self.session);
            let Some(typed) = s.as_any_mut().downcast_mut::<Session<S>>() else {
                return;
            };
            let patch = typed.update(|m, _| change(m));
            (patch, s.take_effects())
        };
        apply(&self.renderer.cells, &patch);
        let effects: Vec<ShellEffect> = effects
            .into_iter()
            .filter(|e| !services::answer(&self.session, &self.renderer.cells, &self.hooks, e))
            .collect();
        tell_effects(&self.hooks, &effects);
    }

    /// Read the model.
    pub fn model<R>(&self, read: impl FnOnce(&S) -> R) -> R {
        let s = lock(&self.session);
        let typed = s
            .as_any()
            .downcast_ref::<Session<S>>()
            .expect("the handle was made for this screen");
        read(typed.model())
    }

    /// Called with the model after the user changed something.
    pub fn on_change(&self, hook: impl Fn(&S) + Send + Sync + 'static) {
        let session = self.session.clone();
        lock(&self.hooks.changed).push(Arc::new(move || {
            // a copy: the hook may come back to the handle
            let model = lock(&session)
                .as_any()
                .downcast_ref::<Session<S>>()
                .map(|s| s.model().clone());
            if let Some(model) = model {
                hook(&model);
            }
        }));
    }
}

impl<S> ScreenHandle<S> {
    pub fn route(&self) -> &'static str {
        self.renderer.route
    }

    /// The same running screen (not another one of the same kind).
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.session, &other.session)
    }

    /// Another language or appearance.
    pub fn set_env(&self, env: Env) {
        let patch = lock(&self.session).set_env(env);
        apply(&self.renderer.cells, &patch);
    }

    /// Called after the user changed something (read what you need with
    /// the handle).
    pub fn on_event(&self, hook: impl Fn() + Send + Sync + 'static) {
        lock(&self.hooks.changed).push(Arc::new(hook));
    }

    /// Called with what the screen asks its host to do.
    pub fn on_effect(&self, hook: impl Fn(&ShellEffect) + Send + Sync + 'static) {
        lock(&self.hooks.effects).push(Arc::new(hook));
    }

    /// Tell the screen something from its shell (the answer to an effect:
    /// `Screen::data`).
    pub fn data(&self, name: &str, data: serde_json::Value) {
        self.renderer.send(
            gldf_rs_app::ui::ROOT,
            EventKind::Data {
                name: name.to_string(),
                data,
            },
        );
    }

    /// The screen's state as link keys.
    pub fn link(&self) -> LinkPairs {
        lock(&self.session).link()
    }

    /// A resource a node names.
    pub fn resource(&self, id: &str) -> Option<Resource> {
        lock(&self.session).resource(id)
    }

    /// Hand the screen a file as if it was dropped on it (its root takes
    /// it and asks to read it).
    pub fn give_file(&self, file: web_sys::File) {
        let (name, size) = (file.name(), file.size() as u64);
        let token = self.renderer.keep_file(file);
        self.renderer
            .send(gldf_rs_app::ui::ROOT, EventKind::File { token, name, size });
    }

    /// A file the user picked, by the token its `file` event carried.
    pub fn take_file(&self, token: &str) -> Option<web_sys::File> {
        lock(&self.renderer.files).remove(token).map(|f| f.take())
    }

    /// The screen's element.
    pub fn view(&self) -> AnyView {
        nodes::screen_root(self.renderer.clone())
    }
}

/// `?wire=1` in the page's address: every event and patch of a screen
/// passes through JSON, so what only works inside one process shows on the
/// web first.
fn wire_mode() -> bool {
    web_sys::window()
        .and_then(|w| w.location().search().ok())
        .is_some_and(|q| {
            q.trim_start_matches('?')
                .split('&')
                .any(|kv| kv == "wire=1")
        })
}

fn through_json<T: serde::Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
    let text = serde_json::to_string(value).expect("the protocol's types are JSON");
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("wire mode: {e} in {text}"))
}

/// Where a screen runs in this page: the app's language and appearance,
/// today's date.
pub fn web_env(lang: &str, locale: Arc<gldf_rs_app::i18n::Locale>, dark: bool) -> Env {
    let mut env = Env::with_locale(lang, locale);
    env.dark = dark;
    let now = js_sys::Date::new_0();
    env.today = format!(
        "{:04}-{:02}-{:02}",
        now.get_full_year(),
        now.get_month() + 1,
        now.get_date()
    );
    env.compact = web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|w| w.as_f64())
        .is_some_and(|w| w < 640.0);
    env.stored = services::stored();
    // pictures are drawn in the page's own colours: they follow its theme
    env = env.with_caps(&[
        gldf_rs_app::screens::CAP_CSS_VARIABLES,
        // (the demo products lie beside the app: index.html copies them)
        gldf_rs_app::screens::gldf::CAP_GLDF_DEMOS,
        // (the Light scene under the 3D view's panel: shell::light_scene)
        gldf_rs_app::screens::gldf3d::CAP_LIGHT_SCENE,
        gldf_rs_app::screens::light_scene::CAP_NO_PROJECTS,
    ]);
    // every screen of the page is a tool of the one app
    env.app = crate::shell::app();
    env
}
