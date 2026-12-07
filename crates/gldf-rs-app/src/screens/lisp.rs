//! The Lisp console: AutoLISP (acadlisp, the interpreter of gldf.icu and
//! bimifc.de) on the app's GLDF product, through gldf-rs-lisp's functions
//! (`GLDF-NEW`, `GLDF-ADD-…`, `GLDF-SET-…`, the scene's `CAMERA-…`).
//!
//! One Lisp environment per app ([`AppCtx::kept`](crate::app::AppCtx::kept)):
//! what a script defines stays for the next, and a console opened again has
//! its history and code as they were. Each run starts on the GLDF editor's
//! product; a script's edits are the editor's reducer actions, applied to
//! that document afterwards. Camera moves, tilts and pauses wait for a 3D
//! view to play them.
//!
//! (Candelabra's console is this one with its luminaire functions added.)

use std::sync::{Arc, Mutex, MutexGuard};

use acadlisp::Interpreter;

use crate::ui::{fill, Cx, Effect, Env, LinkPairs, Opt, Screen, Tone, Ui};

/// One run: the code, what it printed, its value (or why it failed).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub code: String,
    pub output: String,
    pub value: Result<String, String>,
    /// What it asked of the app, said in words.
    pub said: Vec<String>,
}

/// The app's Lisp environment: the interpreter (made on the first run),
/// the code being written, what was run.
#[derive(Default)]
pub struct Console {
    lisp: Option<Interpreter>,
    /// The code in the editor.
    pub input: String,
    /// What was run, the newest last (200 at most).
    pub history: Vec<Entry>,
    /// Scene commands (camera moves, tilts, pauses) waiting for a 3D view.
    pub queued: Vec<gldf_rs_lisp::SceneCommand>,
    /// The files given to the console for scripts to name
    /// (`(NEEDS-FILES …)`, `(GLDF-ADD-PHOTOMETRY "x.ldt")`).
    pub files: std::collections::HashMap<String, Vec<u8>>,
    /// The files the last run named and nobody had.
    pub missing: Vec<String>,
    /// Files being read: token, name.
    reading: Vec<(String, String)>,
}

/// The files of the built-in demo script (gldf.icu's own).
pub const DEMO_FILES: [(&str, &[u8]); 8] = [
    (
        "middle.ldt",
        include_bytes!("../../assets/lisp-demo/middle.ldt"),
    ),
    (
        "narrow.ldt",
        include_bytes!("../../assets/lisp-demo/narrow.ldt"),
    ),
    (
        "wide.ldt",
        include_bytes!("../../assets/lisp-demo/wide.ldt"),
    ),
    (
        "emergency.ldt",
        include_bytes!("../../assets/lisp-demo/emergency.ldt"),
    ),
    (
        "sensor.ldt",
        include_bytes!("../../assets/lisp-demo/sensor.ldt"),
    ),
    (
        "example_007.l3d",
        include_bytes!("../../assets/lisp-demo/example_007.l3d"),
    ),
    (
        "spectrum_2700K.spd",
        include_bytes!("../../assets/lisp-demo/spectrum_2700K.spd"),
    ),
    (
        "product_picture.jpg",
        include_bytes!("../../assets/lisp-demo/product_picture.jpg"),
    ),
];

/// gldf.icu's two demos: a whole luminaire built from files, then shown
/// and moved in 3D; the 3D choreography alone.
const DEMO_BUILD: &str = include_str!("../../assets/lisp-demo/build.lsp");
const DEMO_SCENE: &str = include_str!("../../assets/lisp-demo/scene.lsp");

/// The console screen: a view of the app's [`Console`].
#[derive(Clone)]
pub struct LispConsole {
    core: Arc<Mutex<Console>>,
}

/// Where the app keeps its console.
const KEPT: &str = "lisp-console";

/// Example scripts: what the menu says, the code.
const EXAMPLES: [(&str, &str); 6] = [
    ("Demo: build a luminaire", DEMO_BUILD),
    ("Demo: 3D choreography", DEMO_SCENE),
    (
        "GLDF-NEW",
        "(GLDF-NEW \"ACME\" \"Scripted luminaire\")\n(GLDF-MANUFACTURER)",
    ),
    (
        "GLDF-ADD-PHOTOMETRY",
        "(GLDF-ADD-PHOTOMETRY \"luminaire.ldt\")",
    ),
    ("GLDF-VARIANT-COUNT", "(GLDF-VARIANT-COUNT)"),
    ("CAMERA-SET", "(CAMERA-SET 0 1.6 8  0 0 0)\n(SLEEP 500)"),
];

impl LispConsole {
    /// A console of its own (not the app's: tests, a second window).
    pub fn alone() -> Self {
        Self {
            core: Arc::new(Mutex::new(Console::default())),
        }
    }

    /// The app's console.
    pub fn of(env: &Env) -> Self {
        Self {
            core: env.app.kept::<Mutex<Console>>(KEPT),
        }
    }

    /// The scene commands scripts left for a 3D view (camera moves, tilts,
    /// pauses, the variant to show), taken by the shell that plays them.
    pub fn take_queued(env: &Env) -> Vec<gldf_rs_lisp::SceneCommand> {
        std::mem::take(&mut Self::of(env).console().queued)
    }

    /// The console's state (for reading; a run goes through [`run`]).
    ///
    /// [`run`]: LispConsole::run
    pub fn console(&self) -> MutexGuard<'_, Console> {
        self.core.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Run `code` on the app's GLDF product; do what it asks of the app.
    pub fn run(&mut self, code: &str, cx: &mut Cx<'_, Self>) {
        let code = code.trim().to_string();
        if code.is_empty() {
            return;
        }
        // (the console is let go before the app is told: a watcher may look)
        let (value, output, commands) = {
            let mut console = self.console();
            let interp = console
                .lisp
                .get_or_insert_with(gldf_rs_lisp::create_gldf_interpreter);
            gldf::before(interp, cx.env);
            let value = interp.eval_str(&code).map(|v| v.to_string());
            let output = interp.take_output();
            (value, output, gldf::taken(interp))
        };
        // what it did to the GLDF product: through the GLDF editor's reducer
        let given = self.console().files.clone();
        let (said, queued, missing) = gldf::after(commands, given, cx.env);
        // what is for the 3D view (camera moves, tilts) is seen there: where
        // a shell has one
        if !queued.is_empty() {
            cx.effect(Effect::Navigate {
                route: crate::screens::catalog::GLDF_3D.into(),
                link: Vec::new(),
            });
        }
        let mut console = self.console();
        console.missing = missing;
        console.queued.extend(queued);
        console.history.push(Entry {
            code,
            output,
            value,
            said,
        });
        // a long session keeps the last 200 runs
        if console.history.len() > 200 {
            console.history.remove(0);
        }
    }
}

/// GLDF in the console: gldf-rs-lisp's functions read the app's GLDF
/// product (the GLDF editor's document) and their edits are the editor's
/// reducer actions, applied to that document.
mod gldf {
    use std::collections::HashMap;

    use acadlisp::Interpreter;
    use gldf_rs_lisp::{GldfState as LispState, SceneCommand};

    use crate::app::AppExt as _;
    use crate::screens::gldf::doc_of;
    use crate::ui::{fill, Env};

    /// The files a script names (`{"@file":"name"}`): the luminaire in
    /// work as `luminaire.ldt`, else (natively) a path.
    struct Files(HashMap<String, Vec<u8>>);

    impl Files {
        /// Whether `path` can be had (given, bundled, in the product, on disk).
        fn has(&self, path: &str) -> bool {
            use gldf_rs_editor::FileResolver as _;
            self.resolve(path).is_ok()
        }
    }

    impl gldf_rs_editor::FileResolver for Files {
        fn resolve(&self, path: &str) -> anyhow::Result<Vec<u8>> {
            if let Some(bytes) = self.0.get(path) {
                return Ok(bytes.clone());
            }
            if let Some((_, bytes)) = super::DEMO_FILES.iter().find(|(n, _)| *n == path) {
                return Ok(bytes.to_vec());
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                std::fs::read(path).map_err(|e| anyhow::anyhow!("{path}: {e}"))
            }
            #[cfg(target_arch = "wasm32")]
            {
                Err(anyhow::anyhow!("file not provided: {path}"))
            }
        }
    }

    /// The product the script sees: the editor's, when one is open.
    pub(super) fn before(interp: &mut Interpreter, env: &Env) {
        let Some(state) = interp.user_data.downcast_mut::<LispState>() else {
            return;
        };
        let doc = doc_of(env);
        let doc = doc.lock().unwrap_or_else(|e| e.into_inner());
        state.product = doc.open.then(|| doc.state.product.clone());
        state.log.clear();
    }

    /// What the GLDF functions asked for.
    pub(super) fn taken(interp: &mut Interpreter) -> Vec<SceneCommand> {
        interp
            .user_data
            .downcast_mut::<LispState>()
            .map(|s| std::mem::take(&mut s.log))
            .unwrap_or_default()
    }

    /// Apply the edits to the editor's document; what to say, and the
    /// scene commands left for a 3D view.
    pub(super) fn after(
        commands: Vec<SceneCommand>,
        given: HashMap<String, Vec<u8>>,
        env: &Env,
    ) -> (Vec<String>, Vec<SceneCommand>, Vec<String>) {
        let t = &env.locale.ui.lisp;
        let mut said = Vec::new();
        let mut queued = Vec::new();
        if commands.is_empty() {
            return (said, queued, Vec::new());
        }
        // the files a script can name: those given to the console, the
        // product's own (by name), the luminaire in work, the demo's
        let mut files = given;
        if let Some(l) = env.app.luminaire() {
            files.insert("luminaire.ldt".to_string(), l.ldt.to_ldt().into_bytes());
        }
        let doc = doc_of(env);
        let mut doc = doc.lock().unwrap_or_else(|e| e.into_inner());
        for f in &doc.state.product.general_definitions.files.file {
            if let Some(bytes) = doc.state.embedded_files.get(&f.id) {
                files
                    .entry(f.file_name.clone())
                    .or_insert_with(|| bytes.clone());
            }
        }
        let files = Files(files);
        // a script that says what it needs runs only with all of it
        let missing: Vec<String> = commands
            .iter()
            .filter_map(|c| match c {
                SceneCommand::NeedFiles { names } => Some(names.clone()),
                _ => None,
            })
            .flatten()
            .filter(|n| !files.has(n))
            .collect();
        if !missing.is_empty() {
            said.push(format!(
                "GLDF: {} — {}",
                crate::screens::gldf::g("gldf.lisp.missing_files", &env.lang),
                missing.join(", ")
            ));
            return (said, queued, missing);
        }
        let mut edits = 0;
        for c in commands {
            match c {
                SceneCommand::EditorAction { action_json } => {
                    let action = serde_json::from_str::<serde_json::Value>(&action_json)
                        .map_err(|e| e.to_string())
                        .and_then(|mut v| {
                            gldf_rs_editor::expand_file_refs(&mut v, &files)
                                .map_err(|e| format!("{e:#}"))?;
                            serde_json::from_value::<gldf_rs_editor::GldfAction>(v)
                                .map_err(|e| e.to_string())
                        });
                    match action {
                        Ok(action) => {
                            if !doc.open {
                                doc.open = true;
                                doc.name = "product.gldf".into();
                            }
                            doc.state.apply(action);
                            doc.rev += 1;
                            edits += 1;
                            if let Some(e) = doc.state.last_error.clone() {
                                said.push(format!("GLDF: {e}"));
                            }
                        }
                        Err(e) => said.push(format!("GLDF: {e}")),
                    }
                }
                SceneCommand::WizardApply { draft_json } => {
                    let draft = serde_json::from_str::<serde_json::Value>(&draft_json)
                        .map_err(|e| e.to_string())
                        .and_then(|mut v| {
                            gldf_rs_editor::expand_file_refs(&mut v, &files)
                                .map_err(|e| format!("{e:#}"))?;
                            serde_json::from_value::<gldf_rs_editor::WizardDraft>(v)
                                .map_err(|e| e.to_string())
                        });
                    match draft {
                        Ok(draft) => {
                            gldf_rs_editor::apply_wizard(&mut doc.state, &draft);
                            if let Some(e) = doc.state.last_error.clone() {
                                said.push(format!("GLDF: {e}"));
                            }
                            doc.open = true;
                            if doc.name.is_empty() {
                                doc.name = "product.gldf".into();
                            }
                            doc.rev += 1;
                            edits += 1;
                        }
                        Err(e) => said.push(format!("GLDF: {e}")),
                    }
                }
                SceneCommand::NeedFiles { .. } => {}
                other => {
                    said.push(fill(&t.queued, &[("{what}", format!("{other:?}"))]));
                    queued.push(other);
                }
            }
        }
        drop(doc);
        if edits > 0 {
            said.push(fill(&t.gldf_edits, &[("{n}", edits.to_string())]));
            // the editor's screens show the product as it is now
            env.app.touch();
        }
        (said, queued, Vec::new())
    }
}

impl Screen for LispConsole {
    const ROUTE: &'static str = "lisp-console";

    fn open(env: &Env, link: &LinkPairs) -> Self {
        let console = Self::of(env);
        if let Some((_, code)) = link.iter().find(|(k, _)| k == "code") {
            console.console().input = code.clone();
        }
        console
    }

    fn bytes(&mut self, name: &str, bytes: Vec<u8>, _cx: &mut Cx<'_, Self>) {
        let mut console = self.console();
        let Some(at) = console
            .reading
            .iter()
            .position(|(token, _)| name == format!("file:{token}"))
        else {
            return;
        };
        let (_, file) = console.reading.remove(at);
        if !bytes.is_empty() {
            console.missing.retain(|m| *m != file);
            console.files.insert(file, bytes);
        }
    }

    fn view(&self, ui: &mut Ui<'_, Self>) {
        let env = ui.env();
        let t = &env.locale.ui.lisp;
        let console = self.console();
        // files dropped onto the console are what scripts can name
        fn take(m: &mut LispConsole, name: &str, token: &str, cx: &mut Cx<'_, LispConsole>) {
            m.console()
                .reading
                .push((token.to_string(), name.to_string()));
            cx.effect(Effect::ReadFile {
                token: token.to_string(),
            });
        }
        ui.screen()
            .title(&t.title)
            .accept(&crate::screens::gldf::FILES)
            .on_file(|m, file, cx| take(m, file.name, file.token, cx));
        ui.hint(&t.intro).id("intro");
        // what was run
        ui.group("history", |ui| {
            if console.history.is_empty() {
                ui.hint(&t.nothing).id("nothing");
            }
            for (i, e) in console.history.iter().enumerate() {
                ui.group(&format!("r{i}"), |ui| {
                    ui.mono(format!("> {}", e.code)).id("code");
                    if !e.output.trim().is_empty() {
                        ui.mono(e.output.trim_end()).id("output");
                    }
                    match &e.value {
                        Ok(v) => {
                            ui.mono(fill(&t.value, &[("{value}", v.clone())]))
                                .id("value")
                                .tone(Tone::Good);
                        }
                        Err(why) => {
                            ui.mono(why).id("value").tone(Tone::Error);
                        }
                    }
                    for (j, s) in e.said.iter().enumerate() {
                        ui.hint(s).id(&format!("said{j}"));
                    }
                })
                .fact("ok", e.value.is_ok());
            }
        })
        .hook("lisp-history")
        .fact("runs", console.history.len());
        // the editor and what to do with it
        ui.text_area("code", "", &console.input)
            .mono()
            .rows(6)
            .debounce(200)
            .placeholder(&t.placeholder)
            .hook("lisp-code")
            .on_change(|m, text, _| m.console().input = text.to_string());
        let examples: Vec<Opt> = EXAMPLES
            .iter()
            .map(|(key, _)| Opt::new(*key, *key))
            .collect();
        let has_history = !console.history.is_empty();
        let lang = env.lang.as_str();
        let g = crate::screens::gldf::g;
        // the files the last run wanted and did not get; those it has
        if !console.missing.is_empty() {
            ui.notice(
                "missing",
                format!(
                    "{}: {}",
                    g("gldf.lisp.missing_files", lang),
                    console.missing.join(", ")
                ),
            )
            .tone(Tone::Warning);
        }
        let mut given: Vec<(String, usize)> = console
            .files
            .iter()
            .map(|(n, b)| (n.clone(), b.len()))
            .collect();
        given.sort();
        let queued = console.queued.len();
        drop(console);
        ui.row(|ui| {
            ui.file_pick("files", g("gldf.lisp.give_files", lang))
                .multiple()
                .on_file(|m, file, cx| take(m, file.name, file.token, cx));
            for (k, (name, size)) in given.iter().enumerate() {
                let file = name.clone();
                ui.button(
                    &format!("file{k}"),
                    format!("{name} · {} kB ✕", size.div_ceil(1000)),
                )
                .on_press(move |m, _| {
                    m.console().files.remove(&file);
                });
            }
        })
        .wrap()
        .id("given")
        .fact("files", given.len());
        if queued > 0 {
            ui.hint(fill(
                &g("gldf.lisp.waiting", lang),
                &[("{n}", queued.to_string())],
            ))
            .id("queued");
        }
        ui.row(|ui| {
            ui.button("run", &t.run)
                .primary()
                .hook("lisp-run")
                .on_press(|m, cx| {
                    let code = m.console().input.clone();
                    m.run(&code, cx);
                });
            ui.button("examples", &t.examples)
                .menu(examples)
                .on_item(|m, key, _| {
                    if let Some((_, code)) = EXAMPLES.iter().find(|(k, _)| *k == key) {
                        m.console().input = code.to_string();
                    }
                });
            ui.button("functions", &t.help).on_press(|m, cx| {
                let lines = [
                    "(NEEDS-FILES \"a.ldt\" \"b.l3d\" …) first: the script runs only with all \
                     of them (given to the console, in the product, or the demo's own)",
                    "(GLDF-WIZARD manufacturer name author photometry geometry variant sensor \
                     emergency) builds a whole product; \"\" skips a field",
                    "GLDF-SET-MANUFACTURER / -AUTHOR / -NAME, GLDF-ADD-PHOTOMETRY \"x.ldt\", \
                     GLDF-ADD-SENSOR, GLDF-SET-GEOMETRY \"x.l3d\", GLDF-ADD-SPECTRUM \"x.spd\" \
                     \"source\", GLDF-ADD-LIGHTSOURCE id name cct [W], GLDF-ADD-EMITTER id \
                     photometry source [LEO] [lm], GLDF-ADD-SENSOR-EMITTER, GLDF-SENSOR-CHARS",
                    "GLDF-ADD-VARIANT, GLDF-RENAME-VARIANT, GLDF-VARIANT-GTIN, \
                     GLDF-VARIANT-GEOMETRY n geometry emitter LEO …, GLDF-HOUSING-COLOR n ral \
                     name, GLDF-APPROVAL, GLDF-APPLICATIONS, GLDF-MARKET, GLDF-ELECTRICAL, \
                     GLDF-MECHANICAL, GLDF-SIZE, GLDF-EMERGENCY, GLDF-PRODUCT-PICTURE (scope -1 = \
                     the product, 0… = a variant)",
                    "L3D-OPEN, L3D-PARTS, L3D-ADD-PART, L3D-MOVE, L3D-ADD-LEO, L3D-DOCTOR, \
                     L3D-REPAIR, L3D-SAVE … the 3D model",
                    "GLDF-SHOW-3D, GLDF-VARIANT-SET n, RESET-TILTS, ANIMATE-TILT \"l3d://LEO0\" \
                     x y z ms, ANIMATE-CAMERA … for a 3D view",
                    "GLDF-NEW, GLDF-WIZARD, GLDF-SET-NAME, GLDF-ADD-PHOTOMETRY \"luminaire.ldt\", \
                     GLDF-ADD-VARIANT, GLDF-SET-GEOMETRY, GLDF-HOUSING-COLOR … edit the product \
                     (through the GLDF editor)",
                    "GLDF-MANUFACTURER, GLDF-VARIANT-COUNT, GLDF-EMITTER-IDS, GLDF-EXPORT-XML … \
                     read it",
                    "CAMERA-SET, LUMINAIRE-TILT, ANIMATE-…, SLEEP … for a 3D view",
                    "\"luminaire.ldt\" as a file name is the luminaire in work",
                ];
                let functions = cx.env.locale.ui.lisp.functions.clone();
                m.console().history.push(Entry {
                    code: functions,
                    output: lines.join("\n"),
                    value: Ok("T".into()),
                    said: Vec::new(),
                });
            });
            ui.button("clear", &t.clear)
                .enabled(has_history)
                .on_press(|m, _| {
                    let mut console = m.console();
                    console.history.clear();
                    console.queued.clear();
                    console.missing.clear();
                });
        })
        .wrap()
        .id("actions");
    }
}

#[cfg(test)]
mod tests;
