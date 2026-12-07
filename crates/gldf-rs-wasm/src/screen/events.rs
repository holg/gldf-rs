//! The listeners on a screen's root element. A DOM event is traced to the
//! control it came from (`data-part` on the control's element, `data-node`
//! on its node's element) and becomes an event of the protocol.
//!
//! Listening at the root, not on each control, keeps a control's listener
//! alive whatever the event does to the tree: a button that removes its own
//! section, a dialog that closes itself.

use std::time::Duration;

use gldf_rs_app::ui::node::{Kind, Node, NumberWidget};
use gldf_rs_app::ui::{EventKind, Phase, Value};
use leptos::prelude::*;
use wasm_bindgen::JsCast;

use super::{graphics, tables, Renderer};

/// How long a button that asked "sure?" waits for its second click.
const CONFIRM_SECS: u64 = 4;

/// What a field holds (an `<input>` or a `<textarea>`).
fn field_text(el: &web_sys::Element) -> Option<String> {
    if let Some(input) = el.dyn_ref::<web_sys::HtmlInputElement>() {
        return Some(input.value());
    }
    el.dyn_ref::<web_sys::HtmlTextAreaElement>()
        .map(|area| area.value())
}

fn change(value: Value, phase: Phase) -> EventKind {
    EventKind::Change { value, phase }
}

pub(crate) fn on_event(r: &Renderer, ev: &web_sys::Event) {
    let kind = ev.type_();
    let Some(target) = ev
        .target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
    else {
        return;
    };
    if kind == "keydown" {
        on_key(r, ev, &target);
        return;
    }
    if kind == "dragover" || kind == "drop" {
        on_drop(r, ev);
        return;
    }
    // pointers on a graphic: its handles, its camera, taps for the screen
    let pointer = matches!(
        kind.as_str(),
        "pointerdown" | "pointermove" | "pointerup" | "pointercancel" | "wheel" | "dblclick"
    );
    // (a pointer going down elsewhere may still mean a slider, below)
    if pointer && (graphics::on_pointer(r, ev, &target) || kind != "pointerdown") {
        return;
    }
    let Ok(Some(part_el)) = target.closest("[data-part]") else {
        return;
    };
    let Ok(Some(node_el)) = part_el.closest("[data-node]") else {
        return;
    };
    let (Some(id), Some(part)) = (
        node_el.get_attribute("data-node"),
        part_el.get_attribute("data-part"),
    ) else {
        return;
    };
    let Some(node) = r.node(&id) else {
        return;
    };
    if !node.enabled {
        return;
    }
    let key = || part_el.get_attribute("data-key").unwrap_or_default();
    match (kind.as_str(), part.as_str()) {
        // ---- sliders: the node's value waits while one is dragged
        ("pointerdown", "slider") => r.drag(Some(&id)),
        ("input", "slider") => {
            r.drag(Some(&id));
            if let (Kind::Number(p), Some(input)) =
                (&node.kind, part_el.dyn_ref::<web_sys::HtmlInputElement>())
            {
                if p.live {
                    r.send(
                        &id,
                        change(Value::Num(input.value_as_number()), Phase::Live),
                    );
                }
            }
        }
        ("change", "slider") => {
            r.drag(None);
            if let Some(input) = part_el.dyn_ref::<web_sys::HtmlInputElement>() {
                r.send(
                    &id,
                    change(Value::Num(input.value_as_number()), Phase::Commit),
                );
            }
            r.touch(&id);
        }
        // ---- fields: what is typed stays the user's while they are in it
        ("focusin", "field") => r.set_editing(&id, true),
        ("focusout", "field") => {
            r.flush();
            r.set_editing(&id, false);
        }
        ("input" | "compositionend", "field") => {
            // text being composed (an input method) is not text yet
            let composing = kind == "input"
                && ev
                    .dyn_ref::<web_sys::InputEvent>()
                    .is_some_and(|e| e.is_composing());
            if composing {
                return;
            }
            let (live, wait) = match &node.kind {
                Kind::Number(p) => (p.live, 0),
                Kind::Text(p) => (p.live, p.debounce_ms),
                // a text area tells after a pause when it has one set
                Kind::TextArea(p) => (p.debounce_ms > 0, p.debounce_ms),
                _ => (false, 0),
            };
            if let (true, Some(text)) = (live, field_text(&part_el)) {
                if wait > 0 {
                    r.send_later(&id, text, wait);
                } else {
                    r.send(&id, change(Value::Text(text), Phase::Live));
                }
            }
        }
        ("change", "field") => {
            r.forget_pending(&id);
            if let Some(text) = field_text(&part_el) {
                r.send(&id, change(Value::Text(text), Phase::Commit));
            }
        }
        // ---- discrete controls: afterwards they show the node's state
        // again (the screen may not have taken the change)
        ("change", "check") => {
            if let Some(input) = part_el.dyn_ref::<web_sys::HtmlInputElement>() {
                r.send(&id, change(Value::Bool(input.checked()), Phase::Commit));
            }
            r.touch(&id);
        }
        ("change", "select") => {
            if let Some(select) = part_el.dyn_ref::<web_sys::HtmlSelectElement>() {
                r.send(&id, change(Value::Text(select.value()), Phase::Commit));
            }
            r.touch(&id);
        }
        ("click", "option") => {
            let key = key();
            match &node.kind {
                Kind::Choice(p) if p.multi => {
                    let mut keys = p.values.clone();
                    match keys.iter().position(|k| *k == key) {
                        Some(i) => {
                            keys.remove(i);
                        }
                        None => keys.push(key),
                    }
                    r.send(&id, change(Value::List(keys), Phase::Commit));
                }
                _ => r.send(&id, change(Value::Text(key), Phase::Commit)),
            }
        }
        ("click", "step") => {
            if let Kind::Number(p) = &node.kind {
                let dir: f64 = key().parse().unwrap_or(1.0);
                let step = p.step.filter(|s| *s > 0.0).unwrap_or(1.0);
                r.send(&id, change(Value::Num(p.value + dir * step), Phase::Commit));
                r.touch(&id);
            }
        }
        ("click", "button") => press(r, &node),
        ("click", "action") => r.send(&id, EventKind::Press { item: key() }),
        ("click", "menu-item") => {
            // the menu folds away
            if let Ok(Some(menu)) = part_el.closest("details") {
                let _ = menu.remove_attribute("open");
            }
            if node.enabled {
                r.send(&id, EventKind::Press { item: key() });
            }
        }
        ("click", "fold") => {
            // a section the screen keeps: it is told (one kept here folds
            // by itself)
            if let Kind::Section(p) = &node.kind {
                if let Some(open) = p.open {
                    r.send(&id, EventKind::Open { open: !open });
                }
            }
        }
        ("click", "sort") => {
            if let Kind::Table(p) = &node.kind {
                let column = key();
                let descending = p.sort == column && !p.descending;
                r.send(&id, EventKind::Sort { column, descending });
            }
        }
        ("click", "row") => r.send(&id, EventKind::Select { keys: vec![key()] }),
        ("click", "backdrop") => {
            // on the backdrop itself, not inside the dialog
            let dismissable = matches!(&node.kind, Kind::Dialog(p) if p.dismissable);
            if dismissable && target == part_el {
                r.send(&id, EventKind::Dismiss);
            }
        }
        ("click", "close") => r.send(&id, EventKind::Dismiss),
        // ---- a table's cells to edit
        ("focusin", "cell") => tables::entered(&part_el),
        ("change", "cell") => tables::committed(r, &id, &part_el),
        ("click", "camera") => graphics::camera_button(r, &id, &key(), &part_el),
        ("change", "file") => {
            if let Some(input) = part_el.dyn_ref::<web_sys::HtmlInputElement>() {
                if let Some(files) = input.files() {
                    for i in 0..files.length() {
                        if let Some(file) = files.get(i) {
                            let (name, size) = (file.name(), file.size() as u64);
                            let token = r.keep_file(file);
                            r.send(&id, EventKind::File { token, name, size });
                        }
                    }
                }
                // the same file can be picked again
                input.set_value("");
            }
        }
        _ => {}
    }
}

/// Files dragged over the screen or dropped on it: a screen that takes
/// files (`accept` of its root) gets those it takes as `file` events, like
/// picked ones.
fn on_drop(r: &Renderer, ev: &web_sys::Event) {
    let Some(root) = r.node(gldf_rs_app::ui::ROOT) else {
        return;
    };
    let Kind::Screen(screen) = &root.kind else {
        return;
    };
    if screen.accept.is_empty() {
        return;
    }
    let Some(drag) = ev.dyn_ref::<web_sys::DragEvent>() else {
        return;
    };
    // (without this the browser opens the file instead)
    ev.prevent_default();
    if ev.type_() != "drop" {
        return;
    }
    let Some(files) = drag.data_transfer().and_then(|d| d.files()) else {
        return;
    };
    for i in 0..files.length() {
        let Some(file) = files.get(i) else {
            continue;
        };
        if !screen.takes(&file.name(), &file.type_()) {
            continue;
        }
        let (name, size) = (file.name(), file.size() as u64);
        let token = r.keep_file(file);
        r.send(&root.id, EventKind::File { token, name, size });
    }
}

/// A pointer let go (or taken away) anywhere on the page: what it held on a
/// graphic is let go too.
pub(crate) fn on_release(r: &Renderer, ev: &web_sys::PointerEvent) {
    graphics::release(r, ev, ev.type_() == "pointercancel");
}

/// A button: at once, or after its question when it has one.
fn press(r: &Renderer, node: &Node) {
    let asks = matches!(&node.kind, Kind::Button(p) if !p.confirm.is_empty());
    if asks && r.armed.get_untracked().as_deref() != Some(node.id.as_str()) {
        r.armed.set(Some(node.id.clone()));
        let (armed, id) = (r.armed.clone(), node.id.clone());
        set_timeout(
            move || {
                if armed.get_untracked().as_deref() == Some(id.as_str()) {
                    armed.set(None);
                }
            },
            Duration::from_secs(CONFIRM_SECS),
        );
        return;
    }
    if asks {
        r.armed.set(None);
    }
    r.send(
        &node.id,
        EventKind::Press {
            item: String::new(),
        },
    );
}

fn on_key(r: &Renderer, ev: &web_sys::Event, target: &web_sys::Element) {
    let Some(key) = ev.dyn_ref::<web_sys::KeyboardEvent>().map(|k| k.key()) else {
        return;
    };
    // a table's cell: Enter and the arrows walk the column, Escape undoes
    if target.get_attribute("data-part").as_deref() == Some("cell") {
        let id = target
            .closest("[data-node]")
            .ok()
            .flatten()
            .and_then(|n| n.get_attribute("data-node"));
        let shift = ev
            .dyn_ref::<web_sys::KeyboardEvent>()
            .is_some_and(|k| k.shift_key());
        if id.is_some_and(|id| tables::key(r, &id, target, &key, shift)) {
            ev.prevent_default();
            ev.stop_propagation();
        }
        return;
    }
    match key.as_str() {
        // Escape closes the dialog it is pressed in
        "Escape" => {
            let Ok(Some(dialog)) = target.closest("[data-kind=\"dialog\"]") else {
                return;
            };
            let Some(id) = dialog.get_attribute("data-node") else {
                return;
            };
            if matches!(r.node(&id).map(|n| n.kind), Some(Kind::Dialog(p)) if p.dismissable) {
                ev.stop_propagation();
                r.send(&id, EventKind::Dismiss);
            }
        }
        // a slider moved by keys is being edited too
        "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" | "Home" | "End" | "PageUp"
        | "PageDown" => {
            let slider = target.get_attribute("data-part").as_deref() == Some("slider");
            if let (true, Ok(Some(node_el))) = (slider, target.closest("[data-node]")) {
                if let Some(id) = node_el.get_attribute("data-node") {
                    r.drag(Some(&id));
                }
            }
            // arrows step a number field
            let field = target.get_attribute("data-part").as_deref() == Some("field");
            if !field || !matches!(key.as_str(), "ArrowUp" | "ArrowDown") {
                return;
            }
            let Ok(Some(node_el)) = target.closest("[data-node]") else {
                return;
            };
            let Some(node) = node_el
                .get_attribute("data-node")
                .and_then(|id| r.node(&id))
            else {
                return;
            };
            if let Kind::Number(p) = &node.kind {
                if p.widget == NumberWidget::Slider || !p.error.is_empty() {
                    return;
                }
                let step = p.step.filter(|s| *s > 0.0).unwrap_or(1.0);
                let dir = if key == "ArrowUp" { 1.0 } else { -1.0 };
                ev.prevent_default();
                r.send(
                    &node.id,
                    change(Value::Num(p.value + dir * step), Phase::Commit),
                );
                // the field shows the new value although the caret is in it
                if let (Some(Kind::Number(after)), Some(input)) = (
                    r.node(&node.id).map(|n| n.kind),
                    target.dyn_ref::<web_sys::HtmlInputElement>(),
                ) {
                    input.set_value(&after.text);
                }
            }
        }
        _ => {}
    }
}
