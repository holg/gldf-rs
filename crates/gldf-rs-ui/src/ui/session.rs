//! A screen and its running session: events in, patches out.
//!
//! A screen is plain data with three phases. `derive` refreshes what is
//! computed from the inputs (and is the only place that computes), `view`
//! describes the screen from the data (cheap, no computation), and the
//! handlers registered by `view` change the data when an event arrives.
//! After each event the session runs derive → view, compares the nodes with
//! the ones before and hands the renderer only what changed.

use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eulumdat_i18n::Locale;

use crate::app::{AppCtx, Watch};

use super::builder::{Build, Ui};
use super::effect::Effect;
use super::event::{EventKind, Phase, UiEvent, Value};
use super::job::{Completion, Job, Runner, Spawn, Wake};
use super::node::{Kind, Node, NodeId, ScreenProps, Tone};
use super::patch::{Patch, Table};
use super::resource::Resource;

/// A screen's state as link keys (`[("scene", "office"), ("height", "2.6")]`).
pub type LinkPairs = Vec<(String, String)>;

/// The id of every screen's root node (reserved).
pub const ROOT: &str = "root";

/// Where a screen runs: language, appearance, what the platform can do.
#[derive(Clone)]
pub struct Env {
    pub locale: Arc<Locale>,
    /// Language code (`"en"`, `"de"`, `"zh"` …).
    pub lang: String,
    pub dark: bool,
    /// A narrow screen (a phone).
    pub compact: bool,
    /// Numbers read with a decimal comma.
    pub decimal_comma: bool,
    /// The local date, `"YYYY-MM-DD"` (shared code has no clock; the shell
    /// keeps it current).
    pub today: String,
    /// What the platform offers: `"webgpu"`, `"share"`, `"camera"` …
    pub caps: Vec<String>,
    /// The small values the app keeps between runs (a setting, a draft: the
    /// web's localStorage, a native app's defaults), as they were when the
    /// screen opened and with what it stored since ([`Effect::Store`]).
    pub stored: BTreeMap<String, String>,
    /// What the tools of the app share: the luminaire in work, the sensors
    /// at hand, the units. A screen reads it when it is refreshed and
    /// changes it from its handlers; every open screen is refreshed when it
    /// changes. (Its own for a screen opened without an app: tests.)
    pub app: AppCtx,
}

impl Env {
    pub fn new(lang: &str) -> Self {
        Self::with_locale(lang, Arc::new(Locale::for_code(lang)))
    }

    /// With strings that are already loaded.
    pub fn with_locale(lang: &str, locale: Arc<Locale>) -> Self {
        Self {
            locale,
            lang: lang.to_string(),
            dark: false,
            compact: false,
            decimal_comma: false,
            today: String::new(),
            caps: Vec::new(),
            stored: BTreeMap::new(),
            app: AppCtx::new(),
        }
    }

    /// In the app whose state is `app`.
    pub fn in_app(mut self, app: &AppCtx) -> Self {
        self.app = app.clone();
        self
    }

    /// A value the app kept ([`Cx::store`]).
    pub fn stored(&self, key: &str) -> Option<&str> {
        self.stored.get(key).map(String::as_str)
    }

    /// With these capabilities too (what a shell can do beyond the usual).
    pub fn with_caps(mut self, caps: &[&str]) -> Self {
        for cap in caps {
            if !self.has(cap) {
                self.caps.push(cap.to_string());
            }
        }
        self
    }

    pub fn has(&self, cap: &str) -> bool {
        self.caps.iter().any(|c| c == cap)
    }
}

/// What a handler (or `derive`) can do besides changing the model.
pub struct Cx<'a, M: ?Sized> {
    pub env: &'a Env,
    /// The event's phase: `Live` while a slider is dragged or text typed.
    pub phase: Phase,
    pub(crate) effects: &'a mut Vec<Effect>,
    pub(crate) rejected: &'a mut Option<String>,
    /// Jobs asked for and slots to stop, taken by the session afterwards.
    pub(crate) spawned: Vec<Spawn<M>>,
    pub(crate) cancelled: Vec<String>,
}

impl<'a, M: ?Sized> Cx<'a, M> {
    pub(crate) fn new(
        env: &'a Env,
        phase: Phase,
        effects: &'a mut Vec<Effect>,
        rejected: &'a mut Option<String>,
    ) -> Self {
        Self {
            env,
            phase,
            effects,
            rejected,
            spawned: Vec::new(),
            cancelled: Vec::new(),
        }
    }

    /// The jobs asked for and the slots to stop, for the session (or the
    /// context this one is a part of).
    pub(crate) fn take_jobs(&mut self) -> (Vec<Spawn<M>>, Vec<String>) {
        (
            std::mem::take(&mut self.spawned),
            std::mem::take(&mut self.cancelled),
        )
    }
}

impl<M: ?Sized + 'static> Cx<'_, M> {
    /// Start work beside the UI in `slot`. `work` runs where the platform
    /// runs such work and may tell its progress (`job.progress`); `done`
    /// gets its result and the model when it is back. A job already in the
    /// slot is told to stop and its result is dropped: the latest wins.
    ///
    /// ```ignore
    /// cx.spawn("trace", move |job| trace(&picture, job), |m, curve, _| m.curve = curve);
    /// ```
    pub fn spawn<T: Send + 'static>(
        &mut self,
        slot: &str,
        work: impl FnOnce(&Job) -> T + Send + 'static,
        done: impl FnOnce(&mut M, T, &mut Cx<'_, M>) + Send + 'static,
    ) {
        self.spawned.push(Spawn {
            slot: slot.to_string(),
            work: Box::new(move |job: &Job| {
                let result = work(job);
                let finish: Completion<M> = Box::new(move |m, cx| done(m, result, cx));
                finish
            }),
        });
    }

    /// Stop the job in `slot` (its result is dropped).
    pub fn cancel(&mut self, slot: &str) {
        self.spawned.retain(|s| s.slot != slot);
        self.cancelled.push(slot.to_string());
    }

    /// Run something of a part of the model with the part's own context
    /// (its `derive`, its `bytes`): the jobs it starts become jobs of the
    /// whole (`part`: from this model to the part).
    pub fn with_part<S: ?Sized + 'static, R>(
        &mut self,
        part: fn(&mut M) -> &mut S,
        run: impl FnOnce(&mut Cx<'_, S>) -> R,
    ) -> R {
        let (result, spawned, cancelled) = {
            let mut sub = self.scoped();
            let result = run(&mut sub);
            let (spawned, cancelled) = sub.take_jobs();
            (result, spawned, cancelled)
        };
        self.lift(spawned, cancelled, Arc::new(part));
        result
    }

    /// Take over what a part's handlers asked for (`part`: from this model
    /// to the part).
    pub(crate) fn lift<S: ?Sized + 'static, G>(
        &mut self,
        spawned: Vec<Spawn<S>>,
        cancelled: Vec<String>,
        part: Arc<G>,
    ) where
        G: Fn(&mut M) -> &mut S + Send + Sync + 'static,
    {
        self.cancelled.extend(cancelled);
        self.spawned
            .extend(spawned.into_iter().map(|job| job.lift(part.clone())));
    }
}

impl<M: ?Sized> Cx<'_, M> {
    /// Ask the shell for something.
    pub fn effect(&mut self, effect: Effect) {
        self.effects.push(effect);
    }

    /// Ask the host of a fragment for something by name.
    pub fn intent(&mut self, name: &str) {
        self.effects.push(Effect::intent(name));
    }

    /// The intents of these names raised so far in this turn, taken away
    /// (name and argument, in their order). A screen made of parts is its
    /// parts' host: it answers what they ask for itself, in its `derive`,
    /// and the shell never hears of it.
    pub fn take_intents(&mut self, names: &[&str]) -> Vec<(String, serde_json::Value)> {
        let mut taken = Vec::new();
        self.effects.retain(|effect| match effect {
            Effect::Intent { name, arg } if names.contains(&name.as_str()) => {
                taken.push((name.clone(), arg.clone()));
                false
            }
            _ => true,
        });
        taken
    }

    pub fn intent_with(&mut self, name: &str, arg: impl Into<serde_json::Value>) {
        self.effects.push(Effect::intent_with(name, arg));
    }

    /// Keep a small value between runs under `key` (`None` forgets it): a
    /// setting, a draft. It is in [`Env::stored`] from now on and the next
    /// time a screen opens.
    pub fn store(&mut self, key: &str, value: Option<&str>) {
        self.effects.push(Effect::Store {
            key: key.to_string(),
            value: value.map(str::to_string),
        });
    }

    /// A passing message.
    pub fn toast(&mut self, text: impl Into<String>) {
        self.effects.push(Effect::Toast {
            text: text.into(),
            tone: Tone::Normal,
        });
    }

    /// What the user typed cannot be taken: the control keeps it, marked,
    /// with this message, until a value is accepted.
    pub fn reject(&mut self, message: impl Into<String>) {
        *self.rejected = Some(message.into());
    }

    /// The user is still at it (dragging, typing).
    pub fn live(&self) -> bool {
        self.phase == Phase::Live
    }

    /// The same context for a sub-model's handlers.
    pub fn scoped<S: ?Sized>(&mut self) -> Cx<'_, S> {
        Cx {
            env: self.env,
            phase: self.phase,
            effects: self.effects,
            rejected: self.rejected,
            spawned: Vec::new(),
            cancelled: Vec::new(),
        }
    }
}

/// One tool's screen: its data and how it shows.
pub trait Screen: Sized + Send + 'static {
    /// The screen's route id (`"light-scene"`, `"sensor"` …).
    const ROUTE: &'static str;

    /// A new screen from a link's keys.
    fn open(env: &Env, link: &LinkPairs) -> Self;

    /// Refresh what is computed from the inputs. Runs after every event,
    /// before `view`.
    fn derive(&mut self, _cx: &mut Cx<'_, Self>) {}

    /// Describe the screen. No computation here: read the model.
    fn view(&self, ui: &mut Ui<'_, Self>);

    /// The state worth keeping in a link.
    fn link(&self) -> LinkPairs {
        Vec::new()
    }

    /// Data from the host for the screen itself (a viewport's status, the
    /// answer to an effect).
    fn data(&mut self, _name: &str, _data: &serde_json::Value, _cx: &mut Cx<'_, Self>) {}

    /// Bytes from the shell: a file the screen asked to read
    /// (`Effect::ReadFile`, named `file:<token>`), a fetched URL
    /// (`Effect::Fetch`, named by its id). Empty when the shell could not.
    fn bytes(&mut self, _name: &str, _bytes: Vec<u8>, _cx: &mut Cx<'_, Self>) {}

    /// A file the screen asked to read (`Effect::ReadFile`, named
    /// `file:<token>`) handed over as a stream of `size` bytes instead of
    /// its bytes: what a native shell does with a file it opened, so a
    /// screen that reads big files in pieces never has them in memory.
    /// Read it in a job ([`Cx::spawn`]), not here. The default reads it
    /// whole and passes it to [`Screen::bytes`].
    fn stream(&mut self, name: &str, size: u64, reader: FileStream, cx: &mut Cx<'_, Self>) {
        let bytes = read_whole(reader, size);
        self.bytes(name, bytes, cx);
    }
}

/// A file a shell hands over as a stream ([`Screen::stream`]).
pub type FileStream = Box<dyn std::io::Read + Send>;

/// A stream read to its end (empty when it fails part way).
pub fn read_whole(mut reader: FileStream, size: u64) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(size.min(256 << 20) as usize);
    match reader.read_to_end(&mut bytes) {
        Ok(_) => bytes,
        Err(_) => Vec::new(),
    }
}

/// A handler a control registers: the model, the node as it stands (its
/// range, its options), the event.
pub type Handler<M> = Box<dyn Fn(&mut M, &Node, &UiEvent, &mut Cx<'_, M>) + Send>;

/// Makes a resource when a renderer asks for it.
pub type ResMaker<M> = Box<dyn Fn(&M, &Env) -> Resource + Send>;

/// A running screen.
pub struct Session<S: Screen> {
    env: Env,
    model: S,
    table: Table,
    handlers: HashMap<NodeId, Vec<Handler<S>>>,
    resources: HashMap<String, (u64, ResMaker<S>)>,
    /// Typed text a control's handler refused: (what was typed, why).
    rejected: HashMap<NodeId, (String, String)>,
    rev: u64,
    ack: u64,
    effects: Vec<Effect>,
    /// How many of `effects` were looked at for values to keep.
    stored_seen: usize,
    /// How work beside the UI runs here.
    runner: Runner,
    /// The jobs that run, by slot: which one (results of an older one in
    /// the slot are dropped) and its handle.
    jobs: HashMap<String, (u64, Job)>,
    tickets: u64,
    /// Results that are back: slot, which job, what to do with the model.
    inbox: Inbox<S>,
    /// A job has something new (a result, progress), or the app's shared
    /// state has changed.
    news: Arc<AtomicBool>,
    /// How the shell is woken (the runner's way, as it is now).
    wake: Arc<Mutex<Wake>>,
    /// Keeps the session told of changes to the app's shared state.
    app_watch: Watch,
}

/// Where finished jobs leave their results for the session.
type Inbox<S> = Arc<Mutex<Vec<(String, u64, Completion<S>)>>>;

impl<S: Screen> Session<S> {
    /// Open the screen and build its first tree.
    pub fn open(env: Env, link: &LinkPairs) -> Self {
        let model = S::open(&env, link);
        Self::with_model(env, model)
    }

    /// A session around a model made elsewhere (a fragment whose host
    /// brings the state).
    pub fn with_model(env: Env, model: S) -> Self {
        let runner = Runner::inline();
        let news: Arc<AtomicBool> = Arc::default();
        let wake = Arc::new(Mutex::new(runner.wake.clone()));
        let app_watch = Self::watch_app(&env.app, &news, &wake);
        let mut session = Self {
            env,
            model,
            table: Table::default(),
            handlers: HashMap::new(),
            resources: HashMap::new(),
            rejected: HashMap::new(),
            rev: 0,
            ack: 0,
            effects: Vec::new(),
            stored_seen: 0,
            runner,
            jobs: HashMap::new(),
            tickets: 0,
            inbox: Arc::default(),
            news,
            wake,
            app_watch,
        };
        session.cycle();
        session
    }

    /// When the app's shared state changes, the session has news and its
    /// shell is woken: the next [`Self::poll`] refreshes the screen.
    fn watch_app(app: &AppCtx, news: &Arc<AtomicBool>, wake: &Arc<Mutex<Wake>>) -> Watch {
        let (news, wake) = (news.clone(), wake.clone());
        app.watch(move || {
            news.store(true, Ordering::Release);
            let wake = wake.lock().map(|w| w.clone());
            if let Ok(wake) = wake {
                wake();
            }
        })
    }

    /// How work beside the UI runs on this platform, and how the shell is
    /// told to ask for what changed ([`Self::poll`]). Without it work runs
    /// at once, inside the event that started it.
    pub fn set_runner(&mut self, runner: Runner) {
        if let Ok(mut wake) = self.wake.lock() {
            *wake = runner.wake.clone();
        }
        self.runner = runner;
    }

    pub fn model(&self) -> &S {
        &self.model
    }

    pub fn env(&self) -> &Env {
        &self.env
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// The highest event `seq` seen.
    pub fn ack(&self) -> u64 {
        self.ack
    }

    /// The nodes as they stand.
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// The whole tree (what a renderer starts from).
    pub fn snapshot(&self) -> Patch {
        Patch {
            rev: self.rev,
            ack: self.ack,
            root: self.table.root.clone(),
            changed: self.table.nodes.clone(),
            removed: Vec::new(),
        }
    }

    /// An event from the renderer; gives what changed.
    pub fn dispatch(&mut self, event: UiEvent) -> Patch {
        self.ack = self.ack.max(event.seq);
        let mut effects = std::mem::take(&mut self.effects);
        let mut rejected = None;
        let asked = {
            let phase = match &event.kind {
                EventKind::Change { phase, .. } => *phase,
                _ => Phase::Commit,
            };
            let mut cx = Cx::new(&self.env, phase, &mut effects, &mut rejected);
            // what the shell answers is the screen's (`Screen::data`),
            // whatever the root takes itself (dropped files)
            let to_root = event.node == ROOT || event.node.is_empty();
            if let (true, EventKind::Data { name, data }) = (to_root, &event.kind) {
                self.model.data(name, data, &mut cx);
            } else if let (Some(handlers), Some(node)) =
                (self.handlers.get(&event.node), self.table.get(&event.node))
            {
                for handler in handlers {
                    handler(&mut self.model, node, &event, &mut cx);
                }
            }
            // (otherwise the node is gone, an event that was under way
            // while the screen changed, or takes no events: dropped)
            cx.take_jobs()
        };
        self.effects = effects;
        self.begin(asked);
        if let EventKind::Change { value, .. } = &event.kind {
            match rejected {
                Some(why) => {
                    let typed = match value {
                        Value::Text(t) => t.clone(),
                        Value::Num(v) => v.to_string(),
                        _ => String::new(),
                    };
                    self.rejected.insert(event.node.clone(), (typed, why));
                }
                None => {
                    self.rejected.remove(&event.node);
                }
            }
        }
        self.cycle()
    }

    /// Change the model from the host (a fragment's inputs); gives what
    /// changed.
    pub fn update(&mut self, change: impl FnOnce(&mut S, &mut Cx<'_, S>)) -> Patch {
        let mut effects = std::mem::take(&mut self.effects);
        let mut rejected = None;
        let asked = {
            let mut cx = Cx::new(&self.env, Phase::Commit, &mut effects, &mut rejected);
            change(&mut self.model, &mut cx);
            cx.take_jobs()
        };
        self.effects = effects;
        self.begin(asked);
        self.cycle()
    }

    /// Bytes from the shell for the screen (a file it asked to read, a
    /// fetched URL); gives what changed.
    pub fn give(&mut self, name: &str, bytes: Vec<u8>) -> Patch {
        self.update(|m, cx| m.bytes(name, bytes, cx))
    }

    /// A file the screen asked to read, as a stream of `size` bytes (a
    /// native shell's open file: [`Screen::stream`]); gives what changed.
    pub fn give_stream(&mut self, name: &str, size: u64, reader: FileStream) -> Patch {
        self.update(|m, cx| m.stream(name, size, reader, cx))
    }

    /// What changed since the last answer because of work beside the UI
    /// (a job's result, its progress). The shell calls this when it was
    /// woken; it costs nothing when there is nothing new.
    pub fn poll(&mut self) -> Patch {
        if !self.news.swap(false, Ordering::AcqRel) {
            return Patch {
                rev: self.rev,
                ack: self.ack,
                root: ROOT.to_string(),
                changed: Vec::new(),
                removed: Vec::new(),
            };
        }
        self.cycle()
    }

    /// True while work beside the UI runs or its result has not been taken
    /// in yet (a shell that draws on demand keeps looking; a test or a
    /// picture of the screen waits for it).
    pub fn working(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// Start the jobs handlers asked for, stop the slots they named.
    fn begin(&mut self, (spawned, cancelled): (Vec<Spawn<S>>, Vec<String>)) {
        for slot in cancelled {
            if let Some((_, job)) = self.jobs.remove(&slot) {
                job.cancel();
            }
        }
        for spawn in spawned {
            self.tickets += 1;
            let ticket = self.tickets;
            let job = Job::new(self.news.clone(), &self.runner);
            // the latest wins: what ran in the slot is told to stop
            if let Some((_, old)) = self.jobs.insert(spawn.slot.clone(), (ticket, job.clone())) {
                old.cancel();
            }
            let (inbox, slot, work) = (self.inbox.clone(), spawn.slot, spawn.work);
            (self.runner.spawn)(Box::new(move || {
                let done = work(&job);
                if let Ok(mut inbox) = inbox.lock() {
                    inbox.push((slot, ticket, done));
                }
                job.finished();
            }));
        }
    }

    /// Put the results that are back into the model. True when one was.
    fn take_arrived(&mut self) -> bool {
        let arrived = match self.inbox.lock() {
            Ok(mut inbox) => std::mem::take(&mut *inbox),
            Err(_) => return false,
        };
        let mut any = false;
        for (slot, ticket, done) in arrived {
            // a job that was replaced or stopped meanwhile: dropped
            if self.jobs.get(&slot).map(|j| j.0) != Some(ticket) {
                continue;
            }
            self.jobs.remove(&slot);
            any = true;
            let mut effects = std::mem::take(&mut self.effects);
            let mut rejected = None;
            let asked = {
                let mut cx = Cx::new(&self.env, Phase::Commit, &mut effects, &mut rejected);
                done(&mut self.model, &mut cx);
                cx.take_jobs()
            };
            self.effects = effects;
            self.begin(asked);
        }
        any
    }

    /// Another language or appearance.
    pub fn set_env(&mut self, env: Env) -> Patch {
        // (what the screen keeps between runs is as it was when it opened
        // and with what it stored since: another language does not change it)
        let stored = std::mem::take(&mut self.env.stored);
        let another_app = !env.app.same(&self.env.app);
        self.env = env;
        self.env.stored = stored;
        if another_app {
            self.app_watch = Self::watch_app(&self.env.app, &self.news, &self.wake);
        }
        self.cycle()
    }

    /// What the screen asked its shell to do since the last call.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        self.keep_stored();
        self.stored_seen = 0;
        std::mem::take(&mut self.effects)
    }

    /// What handlers asked to keep is the environment's from then on (the
    /// shell keeps it for the next run).
    fn keep_stored(&mut self) {
        for effect in self.effects.iter().skip(self.stored_seen) {
            if let Effect::Store { key, value } = effect {
                match value {
                    Some(value) => self.env.stored.insert(key.clone(), value.clone()),
                    None => self.env.stored.remove(key),
                };
            }
        }
        self.stored_seen = self.effects.len();
    }

    /// A resource a node named.
    pub fn resource(&self, id: &str) -> Option<Resource> {
        self.resources
            .get(id)
            .map(|(_, make)| make(&self.model, &self.env))
    }

    pub fn link(&self) -> LinkPairs {
        self.model.link()
    }

    fn cycle(&mut self) -> Patch {
        self.keep_stored();
        // results that are back go into the model, then what is computed
        // from it is refreshed; again while more come back (work that runs
        // at once), a few times at most
        for _ in 0..8 {
            let arrived = self.take_arrived();
            let mut effects = std::mem::take(&mut self.effects);
            let mut rejected = None;
            let asked = {
                let mut cx = Cx::new(&self.env, Phase::Commit, &mut effects, &mut rejected);
                self.model.derive(&mut cx);
                cx.take_jobs()
            };
            self.effects = effects;
            let started = !asked.0.is_empty();
            self.begin(asked);
            if !arrived && !started {
                break;
            }
        }
        self.take_arrived();
        self.keep_stored();

        let mut build = Build::new(Node::new(ROOT, Kind::Screen(ScreenProps::default())));
        build.jobs = Arc::new(
            self.jobs
                .iter()
                .map(|(slot, (_, job))| (slot.clone(), job.status()))
                .collect(),
        );
        {
            let mut ui = Ui::root(&mut build, &self.env);
            self.model.view(&mut ui);
        }
        // text a handler refused stays in its control, marked
        if !self.rejected.is_empty() {
            let nodes = &mut build.nodes;
            self.rejected.retain(|id, (typed, why)| {
                let Some(node) = nodes.iter_mut().find(|n| n.id == *id) else {
                    return false;
                };
                match &mut node.kind {
                    Kind::Number(p) => {
                        p.text = typed.clone();
                        p.error = why.clone();
                    }
                    Kind::Text(p) => {
                        p.value = typed.clone();
                        p.error = why.clone();
                    }
                    _ => return false,
                }
                true
            });
        }
        let table = Table::new(ROOT.to_string(), build.nodes);
        let (changed, removed) = table.diff(&self.table);
        if !changed.is_empty() || !removed.is_empty() {
            self.rev += 1;
        }
        self.table = table;
        self.handlers = build.handlers;
        self.resources = build.resources;
        Patch {
            rev: self.rev,
            ack: self.ack,
            root: ROOT.to_string(),
            changed,
            removed,
        }
    }
}

/// A session without its screen type: what the registry, the FFI and the
/// generic renderers hold.
pub trait DynSession: Send {
    fn route(&self) -> &'static str;
    fn snapshot(&self) -> Patch;
    fn dispatch(&mut self, event: UiEvent) -> Patch;
    fn set_env(&mut self, env: Env) -> Patch;
    fn take_effects(&mut self) -> Vec<Effect>;
    fn resource(&self, id: &str) -> Option<Resource>;
    fn link(&self) -> LinkPairs;
    fn rev(&self) -> u64;
    fn ack(&self) -> u64;
    /// Bytes for the screen: a file it asked to read, a fetched URL.
    fn give(&mut self, name: &str, bytes: Vec<u8>) -> Patch;
    /// A file it asked to read, as a stream ([`Screen::stream`]).
    fn give_stream(&mut self, name: &str, size: u64, reader: FileStream) -> Patch;
    /// What changed because of work beside the UI (after a wake).
    fn poll(&mut self) -> Patch;
    /// True while work beside the UI runs or waits to be taken in.
    fn working(&self) -> bool;
    /// How work beside the UI runs here, and how the shell is woken.
    fn set_runner(&mut self, runner: Runner);
    /// The typed session (`Session<S>`), for a host that knows the screen.
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<S: Screen> DynSession for Session<S> {
    fn route(&self) -> &'static str {
        S::ROUTE
    }
    fn snapshot(&self) -> Patch {
        Session::snapshot(self)
    }
    fn dispatch(&mut self, event: UiEvent) -> Patch {
        Session::dispatch(self, event)
    }
    fn set_env(&mut self, env: Env) -> Patch {
        Session::set_env(self, env)
    }
    fn take_effects(&mut self) -> Vec<Effect> {
        Session::take_effects(self)
    }
    fn resource(&self, id: &str) -> Option<Resource> {
        Session::resource(self, id)
    }
    fn link(&self) -> LinkPairs {
        Session::link(self)
    }
    fn rev(&self) -> u64 {
        Session::rev(self)
    }
    fn ack(&self) -> u64 {
        Session::ack(self)
    }
    fn give(&mut self, name: &str, bytes: Vec<u8>) -> Patch {
        Session::give(self, name, bytes)
    }
    fn give_stream(&mut self, name: &str, size: u64, reader: FileStream) -> Patch {
        Session::give_stream(self, name, size, reader)
    }
    fn poll(&mut self) -> Patch {
        Session::poll(self)
    }
    fn working(&self) -> bool {
        Session::working(self)
    }
    fn set_runner(&mut self, runner: Runner) {
        Session::set_runner(self, runner)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
