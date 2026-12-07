//! The web shell around shared screens (`gldf_rs_app::screens`): the page
//! that shows them (`?screen=<route>#key=value&…`), its bar (the tools,
//! the language, the appearance), and what only this platform can do for
//! a screen (the address bar).
//!
//! gldf.icu's own pages (`components/`) are the page without `?screen=`;
//! both live side by side.

use std::sync::Arc;

use gldf_rs_app::app::AppCtx;
use gldf_rs_app::screens::catalog::{catalog, Group};
use gldf_rs_app::ui::{Effect as ShellEffect, LinkPairs};
use leptos::prelude::*;

use crate::screen::{web_env, ScreenHandle};

// (eulumdat-wasm's, whole: the renderer uses a part of it)
#[allow(dead_code)]
pub mod file_handler;
// the Light scene (the path tracer), the 3D view of the screens
pub mod light_scene;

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

/// Where the shell keeps its own small values (the renderer's prefix, so
/// screens see them as kept values too).
const KEPT_LANGUAGE: &str = "gldf_app_shell.language";
const KEPT_THEME: &str = "gldf_app_shell.theme";

thread_local! {
    static APP: AppCtx = AppCtx::new();
    /// The screens are shown inside gldf.icu's own pages: the address bar
    /// is not theirs.
    static EMBEDDED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A shared screen as a part of gldf.icu's own pages ([`embedded`]): what
/// the page around it gives and wants to hear.
#[derive(Clone)]
pub struct Embed {
    /// The page's language.
    pub language: Signal<String>,
    /// Called after each event of the screen (the app's document may have
    /// changed).
    pub changed: Arc<dyn Fn() + Send + Sync>,
    /// A screen asks for another one (`route`): true when the page around
    /// shows it itself (one of its own pages, say).
    pub navigate: Arc<dyn Fn(&str) -> bool + Send + Sync>,
}

/// The shared screen of `route`, opened in the state of `link`, as a view
/// for gldf.icu's own pages: no bar, the address bar untouched. It shows
/// the app's documents ([`app`]), which the caller fills before.
pub fn embedded(route: &str, link: LinkPairs, embed: Embed) -> AnyView {
    EMBEDDED.with(|e| e.set(true));
    page(route.to_string(), link, Some(embed))
}

/// The page's app state: every shared screen's environment carries it (the
/// GLDF document, the luminaire in work).
pub fn app() -> AppCtx {
    APP.with(Clone::clone)
}

/// A parameter of the page's address (`?screen=gldf`).
pub fn url_param(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    web_sys::UrlSearchParams::new_with_str(&search)
        .ok()?
        .get(name)
}

fn kept(name: &str) -> Option<String> {
    web_sys::window()?
        .local_storage()
        .ok()??
        .get_item(name)
        .ok()?
}

fn keep(name: &str, value: &str) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(name, value);
    }
}

/// The language the page starts in: asked for (`?lang=de`), kept, the
/// browser's.
fn first_language() -> String {
    let known = |code: &str| LANGUAGES.iter().any(|(c, _)| *c == code);
    let browser = || {
        let language = web_sys::window()?.navigator().language()?;
        Some(language.split('-').next()?.to_lowercase())
    };
    url_param("lang")
        .or_else(|| kept(KEPT_LANGUAGE))
        .or_else(browser)
        .filter(|code| known(code))
        .unwrap_or_else(|| "en".to_string())
}

/// The appearance the page starts in: kept, else the system's.
fn first_dark() -> bool {
    match kept(KEPT_THEME).as_deref() {
        Some("dark") => true,
        Some("light") => false,
        _ => web_sys::window()
            .and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten())
            .is_some_and(|m| m.matches()),
    }
}

/// The link keys after `#` in the address bar (`#page=geometry`).
pub fn hash_pairs() -> LinkPairs {
    let hash = web_sys::window()
        .and_then(|w| w.location().hash().ok())
        .unwrap_or_default();
    hash.trim_start_matches('#')
        .split('&')
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            let v = js_sys::decode_uri_component(v)
                .ok()
                .and_then(|s| s.as_string())
                .unwrap_or_else(|| v.to_string());
            Some((k.to_string(), v))
        })
        .collect()
}

/// The pairs after `?` in the address bar (`?screen=gldf&url=…`).
pub fn query_pairs() -> LinkPairs {
    let search = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default();
    search
        .trim_start_matches('?')
        .split('&')
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            let v = js_sys::decode_uri_component(v)
                .ok()
                .and_then(|s| s.as_string())
                .unwrap_or_else(|| v.to_string());
            Some((k.to_string(), v))
        })
        .collect()
}

/// The pairs as the address bar's fragment (`#key=value&…`; nothing for
/// none).
fn hash_of(pairs: &LinkPairs) -> String {
    if pairs.is_empty() {
        return String::new();
    }
    let text = pairs
        .iter()
        .map(|(k, v)| {
            let v = js_sys::encode_uri_component(v)
                .as_string()
                .unwrap_or_else(|| v.clone());
            format!("{k}={v}")
        })
        .collect::<Vec<_>>()
        .join("&");
    format!("#{text}")
}

/// The address bar shows `route` in the state of `link`, without loading
/// the page again (the app's state lives in it). The page's other switches
/// stay (`wire=1`, `dev=1`).
fn write_address(route: &str, link: &LinkPairs) {
    if EMBEDDED.with(std::cell::Cell::get) {
        return;
    }
    let Some(window) = web_sys::window() else {
        return;
    };
    let location = window.location();
    let before = location.search().unwrap_or_default();
    let mut search = format!("?screen={route}");
    for kv in before.trim_start_matches('?').split('&') {
        if !kv.is_empty() && !kv.starts_with("screen=") {
            search.push('&');
            search.push_str(kv);
        }
    }
    let url = format!(
        "{}{search}{}",
        location.pathname().unwrap_or_default(),
        hash_of(link)
    );
    if let Ok(history) = window.history() {
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url));
    }
}

/// What the shell does for a screen that the renderer does not do by
/// itself (`screen::services`: files, the clipboard, saving, messages, kept
/// values). False for what it does not know.
fn run_effect<S: 'static>(handle: &ScreenHandle<S>, effect: &ShellEffect) -> bool {
    match effect {
        // (no reports yet: the GLDF tools make none)
        ShellEffect::Report { .. } => handle.data(
            "report",
            serde_json::json!({"ok": false, "error": "no reports in this app"}),
        ),
        ShellEffect::SetLink { pairs } => write_address(handle.route(), pairs),
        _ => return false,
    }
    true
}

/// Start the page with the shared screen of `route` (the caller read it
/// from `?screen=`).
pub fn mount(route: String) {
    // gldf.icu's own stylesheet styles every input and button of the page:
    // the shared screens bring their own (static/screen.css)
    if let Some(document) = web_sys::window().and_then(|w| w.document()) {
        if let Ok(Some(old)) = document.query_selector("link[rel=stylesheet][href*='styles-']") {
            old.remove();
        }
        if let Some(body) = document.body() {
            let _ = body.style().set_property("margin", "0");
        }
    }
    leptos::mount::mount_to_body(move || {
        // the screen shown and the state it opens in
        // gldf.icu's old links name a product before the `#` (`?url=…`, `?file=…`)
        let mut link = hash_pairs();
        for (k, v) in query_pairs() {
            if (k == "url" || k == "file") && !link.iter().any(|(l, _)| *l == k) {
                link.push((k, v));
            }
        }
        page(route.clone(), link, None)
    });
}

/// The page: the bar, and under it the screen shown. Another tool is
/// another screen in the same page, so what the tools share stays.
fn page(first: String, link: LinkPairs, embed: Option<Embed>) -> AnyView {
    let known = |code: &str| LANGUAGES.iter().any(|(c, _)| *c == code);
    let language = RwSignal::new(match &embed {
        Some(embed) => Some(embed.language.get_untracked())
            .filter(|code| known(code))
            .unwrap_or_else(|| "en".to_string()),
        None => first_language(),
    });
    // (gldf.icu's own pages are dark)
    let dark = RwSignal::new(embed.is_some() || first_dark());
    if let Some(embed) = &embed {
        let theirs = embed.language;
        Effect::new(move |_| {
            let code = theirs.get();
            if LANGUAGES.iter().any(|(c, _)| *c == code) && language.get_untracked() != code {
                language.set(code);
            }
        });
    }
    let bar = embed.is_none();
    let navigate = embed.as_ref().map(|e| e.navigate.clone());
    let changed = embed.map(|e| e.changed);
    let developer = url_param("dev").is_some();
    let shown = RwSignal::new((first, link));
    let env = move || {
        let code = language.get();
        let locale = Arc::new(gldf_rs_app::i18n::Locale::for_code(&code));
        web_env(&code, locale, dark.get())
    };
    // what the shell cannot do itself is listed under the screen (checks
    // read it there)
    let asked = RwSignal::new(Vec::<String>::new());
    // the variant the Light scene shows, and whether it is seen (the 3D
    // view's panel shows the model alone unless told)
    let scene_shown: light_scene::Shown = RwSignal::new(None);
    let in_scene = RwSignal::new(false);

    let screen = move || {
        let (route, link) = shown.get();
        // (the viewer's tool is its panel, the canvas under it)
        let opened = if light_scene::is_viewer(&route) {
            light_scene::ROUTE
        } else {
            route.as_str()
        };
        let Some(handle) = ScreenHandle::open(opened, untrack(env), &link) else {
            return view! { <p class="shell-missing">"There is no screen “"{route}"”."</p> }
                .into_any();
        };
        // the screen follows the page's language and appearance
        Effect::new({
            let handle = handle.clone();
            move |first: Option<()>| {
                let env = env();
                if first.is_some() {
                    handle.set_env(env);
                }
            }
        });
        // the 3D viewer shows the panel's variant of the document
        let on_viewer = light_scene::is_viewer(&route);
        let variant_of = |link: &LinkPairs| {
            link.iter()
                .find(|(k, _)| k == "variant")
                .and_then(|(_, v)| v.parse().ok())
                .unwrap_or(0)
        };
        let view_3d = move |env: &gldf_rs_app::ui::Env, link: &LinkPairs| {
            let scene = link.iter().any(|(k, v)| k == "view" && v == "scene");
            in_scene.set(scene);
            if scene {
                light_scene::show(env, variant_of(link), scene_shown);
            }
        };
        if on_viewer {
            view_3d(&untrack(env), &handle.link());
        }
        handle.on_effect({
            let handle = handle.clone();
            let navigate = navigate.clone();
            move |effect| {
                if let ShellEffect::Navigate { route, link } = effect {
                    if let Some(navigate) = &navigate {
                        let (navigate, route) = (navigate.clone(), route.clone());
                        if matches!(route.as_str(), "gldf" | "l3d")
                            || light_scene::is_viewer(&route)
                        {
                            set_timeout(
                                move || {
                                    navigate(&route);
                                },
                                std::time::Duration::ZERO,
                            );
                            return;
                        }
                    }
                    // (after this event: the screen that asked is still at work)
                    let to = (route.clone(), link.clone());
                    set_timeout(
                        move || {
                            write_address(&to.0, &to.1);
                            shown.set(to);
                        },
                        std::time::Duration::ZERO,
                    );
                    return;
                }
                if !run_effect(&handle, effect) {
                    let text = serde_json::to_string(effect).unwrap_or_default();
                    asked.update(|list| list.push(text));
                }
            }
        });
        // the screen's link follows what the user does
        handle.on_event({
            let handle = handle.clone();
            let changed = changed.clone();
            move || {
                write_address(handle.route(), &handle.link());
                if let Some(changed) = &changed {
                    changed();
                }
                let env = untrack(env);
                if on_viewer {
                    view_3d(&env, &handle.link());
                }
                // what a script left for the 3D view is played there
                let commands = gldf_rs_app::screens::lisp::LispConsole::take_queued(&env);
                if !commands.is_empty() {
                    let to_scene = move |variant: usize| {
                        let to = (
                            light_scene::ROUTE.to_string(),
                            vec![
                                ("variant".to_string(), variant.to_string()),
                                ("view".to_string(), "scene".to_string()),
                            ],
                        );
                        write_address(&to.0, &to.1);
                        shown.set(to);
                    };
                    let variant = if on_viewer {
                        variant_of(&handle.link())
                    } else {
                        0
                    };
                    set_timeout(move || to_scene(variant), std::time::Duration::ZERO);
                    light_scene::play(commands, to_scene);
                }
            }
        });
        handle.view()
    };

    let tools = move || {
        let env = env();
        let tools = catalog(&env, developer);
        let current = shown.with(|(route, _)| {
            if light_scene::is_viewer(route) {
                light_scene::ROUTE.to_string()
            } else {
                route.clone()
            }
        });
        Group::ALL
            .into_iter()
            .flat_map(|group| tools.iter().filter(move |t| t.group == group))
            .map(|tool| {
                let route = tool.route;
                let class = if current == route {
                    "shell-tool shell-tool-on"
                } else {
                    "shell-tool"
                };
                view! {
                    <button
                        class=class
                        title=tool.about.clone()
                        data-route=route
                        on:click=move |_| {
                            write_address(route, &Vec::new());
                            shown.set((route.to_string(), Vec::new()));
                        }
                    >
                        {format!("{} {}", tool.icon, tool.title)}
                    </button>
                }
            })
            .collect_view()
    };

    view! {
        <div class=move || {
            format!(
                "{} shell-page{}",
                if dark.get() { "theme-dark" } else { "theme-light" },
                if bar { "" } else { " shell-embedded" },
            )
        }>
            <nav class="shell-bar" style:display=move || if bar { "" } else { "none" }>
                <a class="shell-back" href="./">"← gldf.icu"</a>
                <span class="shell-tools">{tools}</span>
                <select
                    class="shell-language"
                    aria-label="Language"
                    on:change=move |ev| {
                        let code = event_target_value(&ev);
                        keep(KEPT_LANGUAGE, &code);
                        language.set(code);
                    }
                    prop:value=move || language.get()
                >
                    {LANGUAGES
                        .iter()
                        .map(|(code, name)| {
                            view! {
                                <option value=*code selected=move || language.get() == *code>
                                    {*name}
                                </option>
                            }
                        })
                        .collect_view()}
                </select>
                <button
                    class="shell-theme"
                    aria-label="Light / dark"
                    on:click=move |_| {
                        let now = !dark.get_untracked();
                        keep(KEPT_THEME, if now { "dark" } else { "light" });
                        dark.set(now);
                    }
                >
                    {move || if dark.get() { "☀" } else { "🌙" }}
                </button>
            </nav>
            <main class="shell-screen">{screen}</main>
            {light_scene::view(
                Signal::derive(move || {
                    in_scene.get() && shown.with(|(route, _)| light_scene::is_viewer(route))
                }),
                scene_shown,
                env,
            )}
            <pre class="shell-asked" data-count=move || asked.with(Vec::len).to_string()>
                {move || asked.get().join("\n")}
            </pre>
        </div>
    }
    .into_any()
}
