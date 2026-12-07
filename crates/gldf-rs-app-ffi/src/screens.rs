//! Screens of shared Rust (`gldf_rs_app::ui`) for the native renderers
//! (SwiftUI, Compose, ArkUI).
//!
//! A [`ScreenSession`] is one running screen. The renderer starts from
//! [`ScreenSession::snapshot`], sends what the user does with
//! [`ScreenSession::dispatch`] and applies the reply; a change the screen
//! makes by itself (its host brought new data) is announced through the
//! [`SessionObserver`], and fetched with [`ScreenSession::take_changes`].
//!
//! Everything crosses as JSON text, the protocol of `gldf_rs_app::ui`:
//! an event `{"seq":7,"node":"placement/height","e":"change","value":2.5,
//! "phase":"live"}`, a reply `{"patch":{"rev":12,"ack":7,"root":"root",
//! "changed":[…],"removed":[…]},"effects":[…]}`. The session is thread
//! safe: a renderer may send from a queue of its own and never block its
//! UI thread.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use gldf_rs_app::ui::{DynSession, Effect, Env, Patch, Resource, Screen, Session, UiEvent};

use crate::render::{render_svg_inked, RgbaImage};
use crate::GldfAppError;

/// Told when a screen changed without the renderer having asked: fetch
/// with [`ScreenSession::take_changes`]. Called on a Rust thread; hop to
/// your own.
#[uniffi::export(with_foreign)]
pub trait SessionObserver: Send + Sync {
    fn changed(&self);
}

/// A resource a node names (an SVG's text, a file's bytes).
#[derive(Debug, Clone, uniffi::Record)]
pub struct ResourceData {
    /// `image/svg+xml`, `application/pdf`, `image/x-rgba` (then `width` ×
    /// `height` straight RGBA in `bytes`) …
    pub mime: String,
    pub text: String,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Where a screen runs, as the shell says it.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
struct EnvSpec {
    lang: String,
    dark: bool,
    compact: bool,
    decimal_comma: bool,
    /// `"YYYY-MM-DD"`, the device's local date.
    today: String,
    caps: Vec<String>,
    /// The small values the app kept between runs (given when a screen
    /// opens; a later `set_env` leaves them as they are).
    stored: std::collections::BTreeMap<String, String>,
}

/// `{"lang":"de","dark":true,"compact":false,"today":"2026-12-02","caps":[],"stored":{}}`.
pub(crate) fn env_from_json(json: &str) -> Result<Env, GldfAppError> {
    let spec: EnvSpec = serde_json::from_str(json).map_err(|e| GldfAppError::InvalidInput {
        field: "env".into(),
        message: e.to_string(),
    })?;
    // a language's strings are read once
    static LOCALES: OnceLock<Mutex<HashMap<String, Arc<gldf_rs_app::i18n::Locale>>>> =
        OnceLock::new();
    let lang = if spec.lang.is_empty() {
        "en"
    } else {
        spec.lang.as_str()
    };
    let locale = LOCALES
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .entry(lang.to_string())
        .or_insert_with(|| Arc::new(gldf_rs_app::i18n::Locale::for_code(lang)))
        .clone();
    let mut env = Env::with_locale(lang, locale);
    env.dark = spec.dark;
    env.compact = spec.compact;
    env.decimal_comma = spec.decimal_comma;
    env.today = spec.today;
    env.caps = spec.caps;
    env.stored = spec.stored;
    // every screen of this process is a tool of the one app
    env.app = app();
    Ok(env)
}

/// Add `next` to the changes waiting in `waiting`.
fn merge(waiting: &mut Option<Patch>, next: Patch) {
    let Some(all) = waiting.as_mut() else {
        *waiting = Some(next);
        return;
    };
    all.rev = next.rev;
    all.ack = next.ack;
    for node in next.changed {
        all.removed.retain(|id| *id != node.id);
        match all.changed.iter_mut().find(|n| n.id == node.id) {
            Some(slot) => *slot = node,
            None => all.changed.push(node),
        }
    }
    for id in next.removed {
        all.changed.retain(|n| n.id != id);
        if !all.removed.contains(&id) {
            all.removed.push(id);
        }
    }
}

#[derive(serde::Serialize)]
struct Reply {
    patch: Patch,
    effects: Vec<Effect>,
}

struct Inner {
    session: Box<dyn DynSession>,
    /// Changes the renderer has not fetched yet.
    waiting: Option<Patch>,
    /// Effects for the shell that have not been fetched yet.
    effects: Vec<Effect>,
}

type AfterHook = Box<dyn Fn(&mut dyn DynSession) + Send>;
type EffectHook = Box<dyn Fn(&Effect) -> bool + Send>;

/// One running screen.
#[derive(uniffi::Object)]
pub struct ScreenSession {
    inner: Mutex<Inner>,
    observer: Mutex<Option<Arc<dyn SessionObserver>>>,
    /// Runs after every event: a host in Rust that follows the model (the
    /// Light scene's viewer follows its panel).
    after: Mutex<Option<AfterHook>>,
    /// An effect a host in Rust answers itself (true = done, the shell
    /// does not get it).
    effect_hook: Mutex<Option<EffectHook>>,
}

impl ScreenSession {
    pub(crate) fn new(mut session: Box<dyn DynSession>) -> Arc<Self> {
        Arc::new_cyclic(|this: &std::sync::Weak<Self>| {
            // work beside the UI runs on threads; when it has something new
            // the renderer is told, and fetches it with `take_changes`
            let this = this.clone();
            session.set_runner(gldf_rs_app::ui::Runner::threads(move || {
                let observer = this
                    .upgrade()
                    .and_then(|s| s.observer.lock().ok().and_then(|o| o.clone()));
                if let Some(observer) = observer {
                    observer.changed();
                }
            }));
            Self {
                inner: Mutex::new(Inner {
                    session,
                    waiting: None,
                    effects: Vec::new(),
                }),
                observer: Mutex::new(None),
                after: Mutex::new(None),
                effect_hook: Mutex::new(None),
            }
        })
    }

    /// A screen with its model (a fragment whose host brings the state).
    #[allow(dead_code)]
    pub(crate) fn with_model<S: Screen>(env: Env, model: S) -> Arc<Self> {
        Self::new(Box::new(Session::with_model(env, model)))
    }

    // (the Light scene's panel follows its tracer)
    #[allow(dead_code)]
    pub(crate) fn set_after(&self, hook: AfterHook) {
        *self.after.lock().unwrap() = Some(hook);
    }

    #[allow(dead_code)]
    pub(crate) fn set_effect_hook(&self, hook: EffectHook) {
        *self.effect_hook.lock().unwrap() = Some(hook);
    }

    /// What the screen asked for since the last look, minus what the Rust
    /// host answered itself.
    fn collect_effects(&self, inner: &mut Inner) {
        let fresh = inner.session.take_effects();
        if fresh.is_empty() {
            return;
        }
        let hook = self.effect_hook.lock().unwrap();
        for effect in fresh {
            if !hook.as_ref().is_some_and(|h| h(&effect)) {
                inner.effects.push(effect);
            }
        }
    }

    fn reply(inner: &mut Inner) -> String {
        let (rev, ack) = (inner.session.rev(), inner.session.ack());
        let patch = inner.waiting.take().unwrap_or_else(|| Patch {
            rev,
            ack,
            root: gldf_rs_app::ui::ROOT.to_string(),
            changed: Vec::new(),
            removed: Vec::new(),
        });
        let reply = Reply {
            patch,
            effects: std::mem::take(&mut inner.effects),
        };
        serde_json::to_string(&reply).unwrap_or_else(|_| "{}".into())
    }

    /// Change the model from a host in Rust (new data for the screen); the
    /// renderer is told when something shows.
    #[allow(dead_code)]
    pub(crate) fn update<S: Screen>(&self, change: impl FnOnce(&mut S)) {
        let tell = {
            let mut inner = self.inner.lock().unwrap();
            let Some(session) = inner.session.as_any_mut().downcast_mut::<Session<S>>() else {
                return;
            };
            let patch = session.update(|m, _| change(m));
            let shows = !patch.is_empty();
            if shows {
                merge(&mut inner.waiting, patch);
            }
            self.collect_effects(&mut inner);
            shows || !inner.effects.is_empty()
        };
        if tell {
            // outside the lock: the observer may fetch at once
            let observer = self.observer.lock().unwrap().clone();
            if let Some(observer) = observer {
                observer.changed();
            }
        }
    }

    /// Read the model from a host in Rust.
    #[allow(dead_code)]
    pub(crate) fn read<S: Screen, R>(&self, read: impl FnOnce(&S) -> R) -> Option<R> {
        self.read_env(|m: &S, _| read(m))
    }

    /// Read the model and the screen's environment from a host in Rust.
    #[allow(dead_code)]
    pub(crate) fn read_env<S: Screen, R>(&self, read: impl FnOnce(&S, &Env) -> R) -> Option<R> {
        let inner = self.inner.lock().unwrap();
        inner
            .session
            .as_any()
            .downcast_ref::<Session<S>>()
            .map(|s| read(s.model(), s.env()))
    }
}

#[uniffi::export]
impl ScreenSession {
    pub fn route(&self) -> String {
        self.inner.lock().unwrap().session.route().to_string()
    }

    /// The whole tree, as a reply whose patch holds every node. A renderer
    /// starts from it.
    pub fn snapshot(&self) -> String {
        let mut inner = self.inner.lock().unwrap();
        inner.waiting = Some(inner.session.snapshot());
        self.collect_effects(&mut inner);
        Self::reply(&mut inner)
    }

    /// An event from the renderer (JSON); gives the reply: what changed and
    /// what the screen asks its shell to do.
    pub fn dispatch(&self, event: String) -> Result<String, GldfAppError> {
        let event: UiEvent =
            serde_json::from_str(&event).map_err(|e| GldfAppError::InvalidInput {
                field: "event".into(),
                message: e.to_string(),
            })?;
        let mut inner = self.inner.lock().unwrap();
        let patch = inner.session.dispatch(event);
        if let Some(after) = self.after.lock().unwrap().as_ref() {
            after(inner.session.as_mut());
        }
        // an empty patch still carries the event's ack
        merge(&mut inner.waiting, patch);
        self.collect_effects(&mut inner);
        Ok(Self::reply(&mut inner))
    }

    /// What changed since the last reply (after the observer's `changed`):
    /// what a host in Rust changed, what work beside the UI brought.
    pub fn take_changes(&self) -> String {
        let mut inner = self.inner.lock().unwrap();
        let patch = inner.session.poll();
        if !patch.is_empty() {
            merge(&mut inner.waiting, patch);
        }
        self.collect_effects(&mut inner);
        Self::reply(&mut inner)
    }

    /// True while the screen works beside the UI (a job runs, or its
    /// result waits for [`ScreenSession::take_changes`]).
    pub fn working(&self) -> bool {
        self.inner.lock().unwrap().session.working()
    }

    /// Bytes for the screen: a file it asked to read (the effect
    /// `read_file` with a token: `name` is `"file:<token>"`), a fetched
    /// file (`fetch` with an id: `name` is the id). Empty when the shell
    /// could not get them. Gives the reply.
    pub fn give(&self, name: String, bytes: Vec<u8>) -> String {
        let mut inner = self.inner.lock().unwrap();
        let patch = inner.session.give(&name, bytes);
        merge(&mut inner.waiting, patch);
        self.collect_effects(&mut inner);
        Self::reply(&mut inner)
    }

    /// Another language or appearance
    /// (`{"lang":"de","dark":true,"compact":false,"today":"2026-12-02","caps":[]}`);
    /// gives the reply.
    pub fn set_env(&self, env: String) -> Result<String, GldfAppError> {
        let env = env_from_json(&env)?;
        let mut inner = self.inner.lock().unwrap();
        let patch = inner.session.set_env(env);
        merge(&mut inner.waiting, patch);
        Ok(Self::reply(&mut inner))
    }

    /// A resource a node names (a graphic's `base`, a document's `resource`,
    /// an image of an overlay).
    pub fn resource(&self, id: String) -> Option<ResourceData> {
        let resource = self.inner.lock().unwrap().session.resource(&id)?;
        Some(match resource {
            Resource::Text { mime, text } => ResourceData {
                mime,
                text,
                bytes: Vec::new(),
                width: 0,
                height: 0,
            },
            Resource::Bytes { mime, bytes } => ResourceData {
                mime,
                text: String::new(),
                bytes,
                width: 0,
                height: 0,
            },
            Resource::Rgba {
                width,
                height,
                pixels,
            } => ResourceData {
                mime: "image/x-rgba".into(),
                text: String::new(),
                bytes: pixels,
                width,
                height,
            },
        })
    }

    /// An SVG resource as pixels, `width` × `height`; what the SVG draws in
    /// `currentColor` gets `ink` (`"#9aa4b2"`: the text colour of the
    /// renderer's theme).
    pub fn rasterize(
        &self,
        id: String,
        width: u32,
        height: u32,
        ink: String,
    ) -> Result<RgbaImage, GldfAppError> {
        let resource = self.inner.lock().unwrap().session.resource(&id);
        match resource {
            Some(Resource::Text { mime, text }) if mime == "image/svg+xml" => {
                render_svg_inked(&text, width, height, &ink)
            }
            Some(other) => Err(GldfAppError::InvalidInput {
                field: "resource".into(),
                message: format!("{id} is {}, not an SVG", other.mime()),
            }),
            None => Err(GldfAppError::InvalidInput {
                field: "resource".into(),
                message: format!("no resource {id}"),
            }),
        }
    }

    /// An SVG resource as a PNG file, `scale` times its own size: what a
    /// `save_file` effect with `image/png` asks for when the resource is a
    /// picture drawn as SVG.
    pub fn picture_png(&self, id: String, scale: f32) -> Result<Vec<u8>, GldfAppError> {
        let resource = self.inner.lock().unwrap().session.resource(&id);
        match resource {
            Some(Resource::Text { mime, text }) if mime == "image/svg+xml" => {
                crate::render::svg_png(&text, scale)
            }
            Some(other) => Err(GldfAppError::InvalidInput {
                field: "resource".into(),
                message: format!("{id} is {}, not an SVG", other.mime()),
            }),
            None => Err(GldfAppError::InvalidInput {
                field: "resource".into(),
                message: format!("no resource {id}"),
            }),
        }
    }

    /// The screen's state as link keys (`scene=office&height=2.6`).
    pub fn link(&self) -> String {
        self.inner
            .lock()
            .unwrap()
            .session
            .link()
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&")
    }

    /// Who is told about changes the screen makes by itself (`None` stops
    /// it; do so when the renderer goes away).
    pub fn set_observer(&self, observer: Option<Arc<dyn SessionObserver>>) {
        *self.observer.lock().unwrap() = observer;
    }
}

/// The routes [`open_screen`] knows.
/// The protocol the screens of this library speak (`docs/ui-protocol.md`):
/// a renderer written for another one must not draw them.
#[uniffi::export]
pub fn screen_protocol() -> u32 {
    gldf_rs_app::ui::PROTOCOL
}

/// What the tools of the app share (the luminaire in work, the sensors at
/// hand): one per process, carried by every screen's environment.
pub(crate) fn app() -> gldf_rs_app::app::AppCtx {
    static APP: OnceLock<gldf_rs_app::app::AppCtx> = OnceLock::new();
    APP.get_or_init(gldf_rs_app::app::AppCtx::new).clone()
}

/// Open a file for the app (a document the system hands it, a file the
/// shell picked): a GLDF container becomes the product the editor works
/// on, an L3D file the L3D editor's document, a luminaire (EULUMDAT, IES,
/// ATLA / TM-33) the one a product is made from, a spectrum is attached to
/// it. Gives `"luminaire"`, `"model"`, `"sensor"` or `"spectrum"`; every
/// open screen is refreshed.
#[uniffi::export]
pub fn app_open_file(name: String, bytes: Vec<u8>) -> Result<String, GldfAppError> {
    use gldf_rs_app::app::{AppExt as _, Opened};
    match app().open_file(&name, &bytes) {
        Ok(Opened::Luminaire) => Ok("luminaire".into()),
        Ok(Opened::Model) => Ok("model".into()),
        Ok(Opened::Sensor) => Ok("sensor".into()),
        Ok(Opened::Spectrum) => Ok("spectrum".into()),
        Err(message) => Err(GldfAppError::Parse { message }),
    }
}

/// The name of the luminaire in work (a file's, a sample's), if any.
#[uniffi::export]
pub fn app_luminaire_name() -> Option<String> {
    use gldf_rs_app::app::AppExt as _;
    app().luminaire().map(|l| l.name)
}

/// The tools a shell offers, in the order of its navigation, as JSON:
/// `[{"route":"diagrams","title":"Diagrams","icon":"📈","group":"analysis",
/// "about":"…","needs_luminaire":true}, …]` and the groups' headings
/// (`{"tools":[…],"groups":[{"id":"analysis","title":"Analysis"}, …]}`), in
/// the language of `env`. `developer`: with the renderer's gallery.
#[uniffi::export]
pub fn screen_catalog(env: String, developer: bool) -> Result<String, GldfAppError> {
    use gldf_rs_app::screens::catalog::{catalog, Group};
    let env = env_from_json(&env)?;
    let groups: Vec<serde_json::Value> = Group::ALL
        .iter()
        .map(|g| serde_json::json!({"id": g, "title": g.title(&env)}))
        .collect();
    Ok(serde_json::json!({
        "tools": catalog(&env, developer),
        "groups": groups,
    })
    .to_string())
}

#[uniffi::export]
pub fn screen_routes() -> Vec<String> {
    gldf_rs_app::screens::ROUTES
        .iter()
        .map(|r| r.to_string())
        .collect()
}

/// A link ("k=v&k=v", with or without a leading # or ?) as the screens
/// take it.
pub(crate) fn link_pairs(link: &str) -> Vec<(String, String)> {
    link.trim_start_matches(['#', '?'])
        .split('&')
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            Some((k.to_string(), v.to_string()))
        })
        .collect()
}

/// Open a screen by its route, in the state of a link
/// (`scene=office&mode=points`); `env` as for [`ScreenSession::set_env`].
#[uniffi::export]
pub fn open_screen(
    route: String,
    env: String,
    link: String,
) -> Result<Arc<ScreenSession>, GldfAppError> {
    let env = env_from_json(&env)?;
    let pairs = link_pairs(&link);
    gldf_rs_app::screens::open(&route, env, &pairs)
        .map(ScreenSession::new)
        .ok_or(GldfAppError::InvalidInput {
            field: "route".into(),
            message: route,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    const ENV: &str = r#"{"lang":"en","today":"2026-12-04"}"#;

    fn example(path: &str) -> Vec<u8> {
        let path = format!("{}/../../tests/{path}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn json(reply: &str) -> serde_json::Value {
        serde_json::from_str(reply).unwrap()
    }

    fn ids(reply: &str) -> Vec<String> {
        json(reply)["patch"]["changed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn the_tools_and_their_routes() {
        let catalog = json(&screen_catalog(ENV.into(), false).unwrap());
        let routes: Vec<&str> = catalog["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["route"].as_str().unwrap())
            .collect();
        assert!(
            routes.contains(&"gldf") && routes.contains(&"l3d"),
            "{routes:?}"
        );
        // every tool offered can be opened
        for route in &routes {
            assert!(
                open_screen(route.to_string(), ENV.into(), String::new()).is_ok(),
                "{route}"
            );
        }
        assert!(screen_routes().iter().any(|r| r == "gldf"));
        assert!(open_screen("nowhere".into(), ENV.into(), String::new()).is_err());
        assert!(open_screen("gldf".into(), "not json".into(), String::new()).is_err());
        assert_eq!(screen_protocol(), gldf_rs_app::ui::PROTOCOL);
    }

    struct Counter(AtomicU32);
    impl SessionObserver for Counter {
        fn changed(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// The bridge has one app per process: tests that change its documents
    /// take turns.
    fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
        static TURN: Mutex<()> = Mutex::new(());
        TURN.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn an_l3d_file_is_edited_through_the_bridge() {
        let _turn = one_at_a_time();
        let screen = open_screen("l3d".into(), ENV.into(), String::new()).unwrap();
        assert_eq!(screen.route(), "l3d");
        let observer = Arc::new(Counter(AtomicU32::new(0)));
        screen.set_observer(Some(observer.clone()));
        // the shell picked a file: the screen asks for its bytes, gets them
        let reply = json(
            &screen
                .dispatch(
                    r#"{"seq":1,"node":"open","e":"file","token":"t1","name":"example_007.l3d","size":1}"#
                        .into(),
                )
                .unwrap(),
        );
        assert_eq!(reply["patch"]["ack"], 1);
        assert_eq!(reply["effects"][0]["fx"], "read_file", "{reply}");
        let changed = ids(&screen.give("file:t1".into(), example("test-create/example_007.l3d")));
        assert!(!changed.is_empty());
        // (the whole screen: the app may hold this very file already, from
        // the test beside this one, and its tree is then as it was)
        let shown = ids(&screen.snapshot());
        assert!(shown.iter().any(|id| id == "page/tree"), "{shown:?}");
        // a part is picked and moved
        screen
            .dispatch(r#"{"seq":2,"node":"page/tree","e":"select","keys":["head-0"]}"#.into())
            .unwrap();
        let reply = screen
            .dispatch(r#"{"seq":3,"node":"page/node/pz","e":"change","value":-0.05}"#.into())
            .unwrap();
        assert_eq!(json(&reply)["patch"]["ack"], 3);
        // saved: the effect names the resource that holds the file
        let reply = json(
            &screen
                .dispatch(r#"{"seq":4,"node":"save","e":"press"}"#.into())
                .unwrap(),
        );
        let effect = &reply["effects"][0];
        assert_eq!(effect["fx"], "save_file", "{reply}");
        let file = screen
            .resource(effect["resource"].as_str().unwrap().to_string())
            .expect("the file");
        let saved = l3d_rs::from_buffer(&file.bytes).file.luminaire().unwrap();
        assert_eq!(saved.part("head-0").unwrap().position.z, -0.05);
        assert!(screen.dispatch("{".into()).is_err());
        screen.set_observer(None);
    }

    #[test]
    fn a_file_opened_for_the_app_reaches_the_screens() {
        let _turn = one_at_a_time();
        let editor = open_screen("gldf".into(), ENV.into(), String::new()).unwrap();
        let _ = editor.snapshot();
        assert_eq!(
            app_open_file("tria.gldf".into(), example("data/SLV - Tria 2.gldf")).unwrap(),
            "luminaire"
        );
        // the editor that was open shows the product now
        let changed = ids(&editor.take_changes());
        assert!(!changed.is_empty());
        assert!(editor.link().is_empty() || editor.link().contains('='));
        assert_eq!(
            app_open_file("x.l3d".into(), example("test-create/example_007.l3d")).unwrap(),
            "model"
        );
        assert!(app_open_file("notes.txt".into(), b"hello".to_vec()).is_err());
        // a picture of the product's page, drawn for the renderer
        let l3d = open_screen("l3d".into(), ENV.into(), String::new()).unwrap();
        let tree = ids(&l3d.snapshot());
        assert!(tree.iter().any(|id| id == "page/picture"), "{tree:?}");
    }
}
