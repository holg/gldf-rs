//! What the web does for a screen whoever hosts it: the bytes of a picked
//! or fetched file, the clipboard, a page to open, a file to save or share,
//! the system's file dialog, a passing message, small values kept in
//! localStorage.
//!
//! What stays with the host (the shell, or the older view a fragment lives
//! in): a report, the address bar, going to another screen, a fragment's
//! intents.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gldf_rs_app::ui::node::Tone;
use gldf_rs_app::ui::{Effect as ShellEffect, EventKind, Resource};
use leptos::prelude::set_timeout;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

use super::{lock, take_in, AnySession, Cells, Files, Hooks};
use crate::shell::file_handler;

/// A value a screen keeps under `key` lies in localStorage under this
/// prefix + `key` (the names the older views use, so a setting made there
/// is the same setting here).
const STORE_PREFIX: &str = "gldf_app_";

/// Values of the older views longer than this are no settings (a whole
/// luminaire, a saved scene): they are not brought to screens. What a
/// screen stored itself comes back whatever its size ([`SCREEN_KEYS`]).
const STORE_MAX: usize = 4096;

/// localStorage: the keys of longer values that screens stored (a JSON
/// list), so they are told from the older views' big values.
const SCREEN_KEYS: &str = "gldf_app_screen_keys";

/// Keys the older views wrote and shared screens took over with their
/// values, however long (saved weighting curves, the curve editor's text).
const TAKEN_OVER: [&str; 2] = ["weighting_curves", "weighting_draft"];

/// The keys whose values come to screens whatever their size.
fn whole_keys(storage: &web_sys::Storage) -> Vec<String> {
    let mut keys: Vec<String> = storage
        .get_item(SCREEN_KEYS)
        .ok()
        .flatten()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();
    keys.extend(TAKEN_OVER.iter().map(|k| k.to_string()));
    keys
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

/// The small values the app has kept, as a screen's environment gets them.
pub(super) fn stored() -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let Some(storage) = storage() else {
        return found;
    };
    let whole = whole_keys(&storage);
    for i in 0..storage.length().unwrap_or(0) {
        let Some(name) = storage.key(i).ok().flatten() else {
            continue;
        };
        let Some(key) = name.strip_prefix(STORE_PREFIX) else {
            continue;
        };
        if name == SCREEN_KEYS {
            continue;
        }
        if let Some(value) = storage.get_item(&name).ok().flatten() {
            if value.len() <= STORE_MAX || whole.iter().any(|k| k == key) {
                found.insert(key.to_string(), value);
            }
        }
    }
    found
}

/// A token for a file the user picked.
pub(super) fn keep_file(files: &Files, file: web_sys::File) -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let token = format!("file-{}", COUNT.fetch_add(1, Ordering::Relaxed) + 1);
    lock(files).insert(token.clone(), send_wrapper::SendWrapper::new(file));
    token
}

/// Do what the effect asks when it is the renderer's own business. False:
/// the host's.
pub(super) fn answer(
    session: &AnySession,
    cells: &Cells,
    hooks: &Arc<Hooks>,
    effect: &ShellEffect,
) -> bool {
    match effect {
        ShellEffect::ReadFile { .. } | ShellEffect::Fetch { .. } => {
            bytes(session, cells, hooks, effect)
        }
        ShellEffect::CopyText { text } => {
            if let Some(window) = web_sys::window() {
                // (a page without the focus is refused: the refusal is
                // taken, not left uncaught)
                let promise = window.navigator().clipboard().write_text(text);
                wasm_bindgen_futures::spawn_local(async move {
                    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
                });
            }
        }
        ShellEffect::OpenUrl { url } => {
            if let Some(window) = web_sys::window() {
                let _ = window.open_with_url_and_target(url, "_blank");
            }
        }
        ShellEffect::SaveFile {
            name,
            mime,
            resource,
        } => {
            // a picture drawn as SVG and wanted as a PNG or JPEG is drawn
            // (twice its size)
            let svg = match lock(session).resource(resource) {
                Some(Resource::Text { mime: is, text }) if is == "image/svg+xml" => Some(text),
                _ => None,
            };
            match (svg, mime.as_str()) {
                (Some(svg), "image/png") => file_handler::export_svg_as_png(name, &svg, 2.0),
                (Some(svg), "image/jpeg") => {
                    file_handler::export_svg_as_jpeg(name, &svg, 2.0, 0.92)
                }
                _ => match content(session, resource) {
                    Some(bytes) => file_handler::download_bytes(name, &bytes, mime),
                    None => return false,
                },
            }
        }
        ShellEffect::Share {
            name,
            mime,
            resource,
        } => {
            let Some(bytes) = content(session, resource) else {
                return false;
            };
            let (name, mime) = (name.clone(), mime.clone());
            wasm_bindgen_futures::spawn_local(async move {
                // a browser that cannot share files saves it
                if !share(&name, &mime, &bytes).await {
                    file_handler::download_bytes(&name, &bytes, &mime);
                }
            });
        }
        ShellEffect::Toast { text, tone } => toast(text, *tone),
        ShellEffect::Store { key, value } => {
            if let Some(storage) = storage() {
                let name = format!("{STORE_PREFIX}{key}");
                let _ = match value {
                    Some(value) => storage.set_item(&name, value),
                    None => storage.remove_item(&name),
                };
                // a longer value is marked as a screen's: it comes back
                if value.as_ref().is_some_and(|v| v.len() > STORE_MAX) {
                    let mut keys = whole_keys(&storage);
                    keys.retain(|k| !TAKEN_OVER.contains(&k.as_str()));
                    if !keys.iter().any(|k| k == key) {
                        keys.push(key.clone());
                        if let Ok(json) = serde_json::to_string(&keys) {
                            let _ = storage.set_item(SCREEN_KEYS, &json);
                        }
                    }
                }
            }
        }
        ShellEffect::OpenFile {
            node,
            accept,
            multiple,
        } => pick_files(hooks, node, accept, *multiple),
        _ => return false,
    }
    true
}

/// A resource as a file's content.
fn content(session: &AnySession, resource: &str) -> Option<Vec<u8>> {
    match lock(session).resource(resource)? {
        Resource::Text { text, .. } => Some(text.into_bytes()),
        Resource::Bytes { bytes, .. } => Some(bytes),
        // (pixels are no file)
        Resource::Rgba { .. } => None,
    }
}

/// Bytes the screen asked for: a picked file's, a fetched file's. They are
/// given to the screen when they are there (empty when they could not be
/// had).
fn bytes(session: &AnySession, cells: &Cells, hooks: &Arc<Hooks>, effect: &ShellEffect) {
    let (name, promise) = match effect {
        ShellEffect::ReadFile { token } => {
            let file = lock(&hooks.files).get(token).map(|f| (**f).clone());
            (format!("file:{token}"), file.map(|f| f.array_buffer()))
        }
        // (without a scheme: beside the app, where its own files lie)
        ShellEffect::Fetch { id, url } => {
            (id.clone(), web_sys::window().map(|w| w.fetch_with_str(url)))
        }
        _ => return,
    };
    let fetched = matches!(effect, ShellEffect::Fetch { .. });
    let (session, cells, hooks) = (session.clone(), cells.clone(), hooks.clone());
    wasm_bindgen_futures::spawn_local(async move {
        let bytes = async {
            let mut value = JsFuture::from(promise?).await.ok()?;
            if fetched {
                // a response: its body
                let response: web_sys::Response = value.dyn_into().ok()?;
                if !response.ok() {
                    return None;
                }
                value = JsFuture::from(response.array_buffer().ok()?).await.ok()?;
            }
            Some(js_sys::Uint8Array::new(&value).to_vec())
        }
        .await
        .unwrap_or_default();
        let patch = lock(&session).give(&name, bytes);
        take_in(&session, &cells, &hooks, patch);
    });
}

/// The system's share sheet with one file; false when the browser cannot
/// share files (the user closing the sheet is no failure).
async fn share(name: &str, mime: &str, bytes: &[u8]) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let navigator = window.navigator();
    let function = |name: &str| {
        js_sys::Reflect::get(&navigator, &name.into())
            .ok()
            .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
    };
    let (Some(can), Some(share)) = (function("canShare"), function("share")) else {
        return false;
    };
    let options = web_sys::FilePropertyBag::new();
    options.set_type(mime);
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let Ok(file) = web_sys::File::new_with_u8_array_sequence_and_options(&parts, name, &options)
    else {
        return false;
    };
    let data = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&data, &"files".into(), &js_sys::Array::of1(&file));
    let _ = js_sys::Reflect::set(&data, &"title".into(), &name.into());
    let able = can
        .call1(&navigator, &data)
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !able {
        return false;
    }
    match share.call1(&navigator, &data) {
        Ok(promise) => {
            let _ = JsFuture::from(js_sys::Promise::from(promise)).await;
            true
        }
        Err(_) => false,
    }
}

/// A passing message at the foot of the page.
fn toast(text: &str, tone: Tone) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let host = match document.query_selector(".ui-toasts") {
        Ok(Some(host)) => host,
        _ => {
            // (inside the app's themed element: its colours are defined there)
            let themed = document
                .query_selector(".theme-dark, .theme-light")
                .ok()
                .flatten()
                .or_else(|| document.body().map(Into::into));
            let (Ok(host), Some(parent)) = (document.create_element("div"), themed) else {
                return;
            };
            host.set_class_name("ui-toasts");
            let _ = host.set_attribute("aria-live", "polite");
            let _ = parent.append_child(&host);
            host
        }
    };
    let Ok(item) = document.create_element("div") else {
        return;
    };
    let tone = match tone {
        Tone::Normal => "",
        Tone::Muted => " ui-tone-muted",
        Tone::Accent => " ui-tone-accent",
        Tone::Good => " ui-tone-good",
        Tone::Warning => " ui-tone-warning",
        Tone::Error => " ui-tone-error",
    };
    item.set_class_name(&format!("ui-toast{tone}"));
    let _ = item.set_attribute("role", "status");
    item.set_text_content(Some(text));
    let _ = host.append_child(&item);
    set_timeout(move || item.remove(), Duration::from_secs(4));
}

/// The system's file dialog; the files the user picks go to `node` as
/// `file` events (their bytes when the screen asks for them).
fn pick_files(hooks: &Arc<Hooks>, node: &str, accept: &[String], multiple: bool) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let Some(input) = document
        .create_element("input")
        .ok()
        .and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok())
    else {
        return;
    };
    input.set_type("file");
    input.set_accept(&accept.join(","));
    input.set_multiple(multiple);
    input.set_class_name("ui-open-file");
    input.set_hidden(true);
    // (in the page while its dialog is open: some browsers tell nothing of
    // an input that is in no document)
    if let Some(body) = document.body() {
        let _ = body.append_child(&input);
    }
    let picked = {
        let (hooks, node, input) = (hooks.clone(), node.to_string(), input.clone());
        wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
            if let Some(files) = input.files() {
                let send = lock(&hooks.send).clone();
                for i in 0..files.length() {
                    let (Some(file), Some(send)) = (files.get(i), &send) else {
                        continue;
                    };
                    let (name, size) = (file.name(), file.size() as u64);
                    let token = keep_file(&hooks.files, file);
                    send(&node, EventKind::File { token, name, size });
                }
            }
            input.remove();
        })
    };
    let closed = {
        let input = input.clone();
        wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || input.remove())
    };
    let _ = input.add_event_listener_with_callback("change", picked.as_ref().unchecked_ref());
    let _ = input.add_event_listener_with_callback("cancel", closed.as_ref().unchecked_ref());
    // (they live as long as the page: a dialog is opened by hand, rarely)
    picked.forget();
    closed.forget();
    input.click();
}
