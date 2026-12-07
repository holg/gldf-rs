//! A view per node kind. Every node is one `<div class="ui-n ui-<kind>"
//! data-node data-kind>`; what is inside depends on the kind. Controls
//! carry `data-part` (what the root's listeners look for), their elements
//! are built once and follow the node through small reactive pieces.

use gldf_rs_app::ui::node::*;
// `Action` is also a Leptos name: ours
use gldf_rs_app::ui::{Action, ROOT};
use leptos::html;
use leptos::prelude::*;

use super::{events, graphics, tables, Cell, Renderer};

/// Read a node's own properties: `props!(node, Number, |n, p| p.text.clone())`.
macro_rules! props {
    ($node:expr, $variant:ident, |$n:ident, $p:ident| $body:expr) => {
        $node.with(|$n| match &$n.kind {
            Kind::$variant($p) => $body,
            _ => Default::default(),
        })
    };
}

/// The screen: its root element with the listeners, and the tree in it.
pub(crate) fn screen_root(r: Renderer) -> AnyView {
    let route = r.route;
    let on = {
        let r = r.clone();
        std::sync::Arc::new(move |ev: &web_sys::Event| events::on_event(&r, ev))
    };
    // a slider or a graphic's handle let go anywhere on the page
    let release = {
        let r = r.clone();
        window_event_listener(leptos::ev::pointerup, move |ev| {
            r.drag(None);
            events::on_release(&r, &ev);
        })
    };
    let cancel = {
        let r = r.clone();
        window_event_listener(leptos::ev::pointercancel, move |ev| {
            r.drag(None);
            events::on_release(&r, &ev);
        })
    };
    on_cleanup(move || {
        release.remove();
        cancel.remove();
    });
    // one listener function for every kind of event
    macro_rules! on {
        () => {{
            let on = on.clone();
            move |ev| on(AsRef::<web_sys::Event>::as_ref(&ev))
        }};
    }
    view! {
        <div class="ui-root" data-screen=route
            on:click=on!()
            on:dblclick=on!()
            on:input=on!()
            on:change=on!()
            on:focusin=on!()
            on:focusout=on!()
            on:keydown=on!()
            on:pointerdown=on!()
            on:pointermove=on!()
            on:pointerup=on!()
            on:pointercancel=on!()
            on:wheel=on!()
            on:compositionend=on!()
            on:dragover=on!()
            on:drop=on!()
        >
            {node_view(r, ROOT.to_string())}
        </div>
    }
    .into_any()
}

/// The classes a node's element carries besides `ui-n ui-<kind>`.
fn classes(n: &Node) -> String {
    let mut c = format!("ui-n ui-{}", n.kind.name());
    let mut add = |class: &str| {
        c.push(' ');
        c.push_str(class);
    };
    match n.tone {
        Tone::Normal => {}
        Tone::Muted => add("ui-tone-muted"),
        Tone::Accent => add("ui-tone-accent"),
        Tone::Good => add("ui-tone-good"),
        Tone::Warning => add("ui-tone-warning"),
        Tone::Error => add("ui-tone-error"),
    }
    if !n.enabled {
        add("ui-off");
    }
    if !n.hook.is_empty() {
        add(&n.hook);
    }
    match &n.kind {
        Kind::Stack(p) => {
            add(match p.axis {
                Axis::Row => "ui-row",
                Axis::Column => "ui-col",
                Axis::Grid => "ui-grid",
            });
            if p.wrap {
                add("ui-wrap");
            }
            if p.tight {
                add("ui-tight");
            }
        }
        Kind::Label(p) => add(match p.style {
            LabelStyle::Title => "ui-label-title",
            LabelStyle::Heading => "ui-label-heading",
            LabelStyle::Body => "ui-label-body",
            LabelStyle::Caption => "ui-label-caption",
            LabelStyle::Mono => "ui-label-mono",
        }),
        Kind::Number(p) => add(match p.widget {
            NumberWidget::Field => "ui-number-field",
            NumberWidget::Slider => "ui-number-slider",
            NumberWidget::Stepper => "ui-number-stepper",
        }),
        Kind::Choice(p) => {
            add(match p.widget {
                ChoiceWidget::Menu => "ui-choice-menu",
                ChoiceWidget::Segmented => "ui-choice-segmented",
                ChoiceWidget::Radio => "ui-choice-radio",
                ChoiceWidget::Chips => "ui-choice-chips",
            });
            if n.label.is_empty() {
                add("ui-bare");
            }
        }
        Kind::Toggle(p) => {
            if p.widget == ToggleWidget::Switch {
                add("ui-switch");
            }
        }
        Kind::Text(_) => {
            if n.label.is_empty() {
                add("ui-bare");
            }
        }
        Kind::TextArea(p) => {
            if p.mono {
                add("ui-mono");
            }
        }
        Kind::Button(p) => add(match p.style {
            ButtonStyle::Default => "ui-button-default",
            ButtonStyle::Primary => "ui-button-primary",
            ButtonStyle::Danger => "ui-button-danger",
            ButtonStyle::Link => "ui-button-link",
            ButtonStyle::Plain => "ui-button-plain",
        }),
        Kind::Value(p) => add(match p.style {
            ValueStyle::Row => "ui-value-row",
            ValueStyle::Card => "ui-value-card",
            ValueStyle::Big => "ui-value-big",
        }),
        Kind::Dialog(p) => add(match p.presentation {
            Presentation::Sheet => "ui-dialog-sheet",
            Presentation::Modal => "ui-dialog-modal",
            Presentation::Popover => "ui-dialog-popover",
        }),
        _ => {}
    }
    c
}

/// One node: its element, and inside it the view of its kind.
pub(crate) fn node_view(r: Renderer, id: NodeId) -> AnyView {
    let Some(cell) = r.cell(&id) else {
        return ().into_any();
    };
    let node = cell.node.clone();
    let kind = Memo::new({
        let node = node.clone();
        move |_| node.with(|n| n.kind.name())
    });
    let top = NodeRef::<html::Div>::new();
    // facts for tests and automation: data-<key>, taken away when gone
    Effect::new({
        let node = node.clone();
        move |before: Option<Vec<String>>| {
            let facts = node.with(|n| n.facts.clone());
            let Some(el) = top.get() else {
                return before.unwrap_or_default();
            };
            for key in before.unwrap_or_default() {
                if !facts.contains_key(&key) {
                    let _ = el.remove_attribute(&format!("data-{key}"));
                }
            }
            for (key, value) in &facts {
                let _ = el.set_attribute(&format!("data-{key}"), value);
            }
            facts.into_keys().collect()
        }
    });
    let class = {
        let node = node.clone();
        move || node.with(classes)
    };
    let help = {
        let node = node.clone();
        move || node.with(|n| (!n.help.is_empty()).then(|| n.help.clone()))
    };
    let style = {
        let node = node.clone();
        move || {
            node.with(|n| match &n.kind {
                Kind::Stack(p) if p.axis == Axis::Grid && p.min_column > 0.0 => {
                    Some(format!("--ui-min: {}px", p.min_column))
                }
                _ => None,
            })
        }
    };
    let body = move || {
        // re-made only when the node's kind changes
        kind.track();
        kind_view(&r, &cell)
    };
    view! {
        <div node_ref=top class=class style=style data-node=id data-kind=move || kind.get() title=help>
            {body}
        </div>
    }
    .into_any()
}

fn kind_view(r: &Renderer, cell: &Cell) -> AnyView {
    // every kind of the protocol, no wildcard: a new kind does not compile
    // until it is drawn here
    let view: fn(&Renderer, &Cell) -> AnyView = cell.node.with_untracked(|n| match &n.kind {
        Kind::Screen(_) => screen,
        Kind::Split(_) => children_only,
        Kind::Section(_) => section,
        Kind::Stack(_) => children_only,
        Kind::Tabs(_) => tabs,
        Kind::List(_) => list,
        Kind::Divider => divider,
        Kind::Number(_) => number,
        Kind::Choice(_) => choice,
        Kind::Toggle(_) => toggle,
        Kind::Text(_) => text,
        Kind::TextArea(_) => text_area,
        Kind::Button(_) => button,
        Kind::FilePick(_) => file_pick,
        Kind::Label(_) => label,
        Kind::Value(_) => value,
        Kind::Notice(_) => notice,
        Kind::Progress(_) => progress,
        Kind::Table(_) => tables::view,
        Kind::Card(_) => card,
        Kind::Document(_) => document,
        Kind::Graphic(_) => graphics::view,
        Kind::Viewport(_) => viewport,
        Kind::Dialog(_) => dialog,
    });
    view(r, cell)
}

/// A node's children, each kept as long as its id is in the list.
fn children(r: &Renderer, cell: &Cell) -> impl IntoView {
    let node = cell.node.clone();
    let r = r.clone();
    view! {
        <For
            each=move || node.with(|n| n.children.clone())
            key=|id| id.clone()
            children=move |id| node_view(r.clone(), id)
        />
    }
}

fn children_only(r: &Renderer, cell: &Cell) -> AnyView {
    children(r, cell).into_any()
}

/// The node's label as a reactive text.
fn label_of(cell: &Cell) -> impl Fn() -> String + Clone + Send + Sync + 'static {
    let node = cell.node.clone();
    move || node.with(|n| n.label.clone())
}

fn off(cell: &Cell) -> impl Fn() -> bool + Clone + Send + Sync + 'static {
    let node = cell.node.clone();
    move || node.with(|n| !n.enabled)
}

/// Small buttons of a screen / notice / dialog.
fn actions(list: Vec<Action>) -> impl IntoView {
    list.into_iter()
        .map(|a| {
            let class = match a.style {
                ButtonStyle::Primary => "ui-btn ui-btn-primary",
                ButtonStyle::Danger => "ui-btn ui-btn-danger",
                ButtonStyle::Link => "ui-btn ui-btn-link",
                ButtonStyle::Plain => "ui-btn ui-btn-plain",
                ButtonStyle::Default => "ui-btn",
            };
            view! {
                <button type="button" class=class data-part="action" data-key=a.id disabled=!a.enabled>
                    {(!a.icon.is_empty()).then(|| view! { <span class="ui-icon">{a.icon}</span> })}
                    {a.title}
                </button>
            }
        })
        .collect_view()
}

// ------------------------------------------------------------------ layout

fn screen(r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let head = move || {
        let (title, list) = props!(node, Screen, |_n, p| (p.title.clone(), p.actions.clone()));
        (!title.is_empty() || !list.is_empty()).then(|| {
            view! {
                <header class="ui-screen-head">
                    <h2 class="ui-screen-title">{title}</h2>
                    <div class="ui-actions">{actions(list)}</div>
                </header>
            }
        })
    };
    view! {
        {head}
        {children(r, cell)}
    }
    .into_any()
}

fn section(r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    // folded or not: the screen's when it keeps it, else kept here
    let local = RwSignal::new(props!(node.clone(), Section, |_n, p| p.start_open));
    let folding = {
        let node = node.clone();
        move || props!(node, Section, |_n, p| p.collapsible)
    };
    let open = {
        let node = node.clone();
        move || {
            props!(node, Section, |_n, p| !p.collapsible
                || p.open.unwrap_or_else(|| local.get()))
        }
    };
    let title = label_of(cell);
    let head = {
        let (open, title) = (open.clone(), title.clone());
        move || {
            let (open, mark, title) = (open.clone(), open.clone(), title.clone());
            if folding() {
                view! {
                    <button type="button" class="ui-section-head" data-part="fold"
                        aria-expanded=move || if open() { "true" } else { "false" }
                        on:click=move |_| local.update(|v| *v = !*v)>
                        <span class="ui-section-title">{title}</span>
                        <span class="ui-section-mark" aria-hidden="true">{move || if mark() { "−" } else { "+" }}</span>
                    </button>
                }
                .into_any()
            } else {
                view! { <div class="ui-section-head"><span class="ui-section-title">{title}</span></div> }.into_any()
            }
        }
    };
    view! {
        {head}
        <div class="ui-section-body" hidden=move || !open()>{children(r, cell)}</div>
    }
    .into_any()
}

fn tabs(r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let options = Memo::new({
        let node = node.clone();
        move |_| props!(node, Tabs, |_n, p| p.options.clone())
    });
    let bar = move || {
        options
            .get()
            .into_iter()
            .map(|o| {
                let key = o.key.clone();
                let on = {
                    let (node, key) = (node.clone(), key.clone());
                    move || props!(node, Tabs, |_n, p| p.value == key)
                };
                let pressed = {
                    let on = on.clone();
                    move || if on() { "true" } else { "false" }
                };
                view! {
                    <button type="button" class="ui-tab" class:on=on role="tab" aria-selected=pressed
                        data-part="option" data-key=key disabled=!o.enabled>
                        {(!o.icon.is_empty()).then(|| view! { <span class="ui-icon">{o.icon.clone()}</span> })}
                        {o.label}
                    </button>
                }
            })
            .collect_view()
    };
    view! {
        <div class="ui-tab-bar" role="tablist">{bar}</div>
        <div class="ui-tab-body">{children(r, cell)}</div>
    }
    .into_any()
}

fn list(r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let empty = move || {
        let text = node.with(|n| match &n.kind {
            Kind::List(p) if n.children.is_empty() => p.empty.clone(),
            _ => String::new(),
        });
        (!text.is_empty()).then(|| view! { <div class="ui-empty">{text}</div> })
    };
    view! {
        {children(r, cell)}
        {empty}
    }
    .into_any()
}

fn divider(_r: &Renderer, _cell: &Cell) -> AnyView {
    view! { <hr class="ui-rule"/> }.into_any()
}

// ---------------------------------------------------------------- controls

fn number(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let editing = cell.editing.clone();
    let widget = Memo::new({
        let node = node.clone();
        move |_| props!(node, Number, |_n, p| p.widget)
    });
    let input = NodeRef::<html::Input>::new();
    // the control follows the node, except while the user is at it
    Effect::new({
        let node = node.clone();
        move |_| {
            let (value, text, min, max, step, widget) = props!(node, Number, |_n, p| (
                p.value,
                p.text.clone(),
                p.min,
                p.max,
                p.step,
                p.widget
            ));
            let busy = editing.get();
            let Some(el) = input.get() else {
                return;
            };
            if widget == NumberWidget::Slider {
                // range first: the value is held to it
                el.set_min(&min.unwrap_or(0.0).to_string());
                el.set_max(&max.unwrap_or(100.0).to_string());
                el.set_step(&step.map_or("any".to_string(), |s| s.to_string()));
                if !busy {
                    el.set_value(&value.to_string());
                }
            } else if !busy && el.value() != text {
                el.set_value(&text);
            }
        }
    });
    let text = {
        let node = node.clone();
        move || props!(node, Number, |_n, p| p.text.clone())
    };
    let unit = {
        let node = node.clone();
        move || props!(node, Number, |_n, p| p.unit.clone())
    };
    let error = {
        let node = node.clone();
        move || props!(node, Number, |_n, p| p.error.clone())
    };
    let label = label_of(cell);
    let disabled = off(cell);
    let body = move || {
        let (label, text, unit, error, disabled) = (
            label.clone(),
            text.clone(),
            unit.clone(),
            error.clone(),
            disabled.clone(),
        );
        match widget.get() {
            NumberWidget::Slider => {
                let aria = label.clone();
                view! {
                    <div class="ui-number-head">
                        <span class="ui-control-label">{label}</span>
                        <span class="ui-number-text">{text}" "<span class="ui-unit">{unit}</span></span>
                    </div>
                    <input type="range" node_ref=input data-part="slider" aria-label=aria disabled=disabled/>
                }
                .into_any()
            }
            NumberWidget::Field | NumberWidget::Stepper => {
                let stepper = widget.get() == NumberWidget::Stepper;
                let aria = label.clone();
                let bad = {
                    let error = error.clone();
                    move || !error().is_empty()
                };
                let why = move || {
                    let e = error();
                    (!e.is_empty()).then_some(e)
                };
                view! {
                    <span class="ui-control-label">{label}</span>
                    <span class="ui-field-box">
                        {stepper.then(|| view! { <button type="button" class="ui-step" data-part="step" data-key="-1" aria-label="−">"−"</button> })}
                        <input type="text" inputmode="decimal" autocomplete="off" node_ref=input data-part="field"
                            class:ui-invalid=bad title=why aria-label=aria disabled=disabled/>
                        {stepper.then(|| view! { <button type="button" class="ui-step" data-part="step" data-key="1" aria-label="+">"+"</button> })}
                        <span class="ui-unit">{unit}</span>
                    </span>
                }
                .into_any()
            }
        }
    };
    view! { {body} }.into_any()
}

/// The options of a choice as buttons (segmented, chips, radio).
fn option_buttons(node: ArcRwSignal<Node>, options: Memo<Vec<Opt>>) -> impl IntoView {
    move || {
        options
            .get()
            .into_iter()
            .map(|o| {
                let key = o.key.clone();
                let on = {
                    let (node, key) = (node.clone(), key.clone());
                    move || {
                        props!(node, Choice, |_n, p| if p.multi {
                            p.values.contains(&key)
                        } else {
                            p.value == key
                        })
                    }
                };
                let pressed = {
                    let on = on.clone();
                    move || if on() { "true" } else { "false" }
                };
                let swatch = (!o.color.is_empty()).then(|| {
                    let style = format!("background: {}", o.color);
                    view! { <span class="ui-swatch" style=style></span> }
                });
                view! {
                    <button type="button" class="ui-option" class:on=on aria-pressed=pressed
                        data-part="option" data-key=key disabled=!o.enabled>
                        {swatch}
                        {(!o.icon.is_empty()).then(|| view! { <span class="ui-icon">{o.icon.clone()}</span> })}
                        {o.label}
                    </button>
                }
            })
            .collect_view()
    }
}

/// The style of a menu entry that stands for a colour (`#rrggbb`): that
/// colour behind it, its words in black or white, whichever reads.
fn option_paint(colour: &str) -> Option<String> {
    let hex = colour.strip_prefix('#').filter(|h| h.len() == 6)?;
    let v = u32::from_str_radix(hex, 16).ok()?;
    let (r, g, b) = ((v >> 16) & 255, (v >> 8) & 255, v & 255);
    let ink = if 299 * r + 587 * g + 114 * b > 140_000 {
        "#000"
    } else {
        "#fff"
    };
    Some(format!("background-color: {colour}; color: {ink}"))
}

/// A menu whose options stand for colours: what is chosen with its colour,
/// and, opened, every option with its colour before its words.
fn colour_menu(
    node: ArcRwSignal<Node>,
    label: impl Fn() -> String + Clone + Send + Sync + 'static,
) -> AnyView {
    let details = NodeRef::<leptos::html::Details>::new();
    let chosen = {
        let node = node.clone();
        move || {
            let (colour, words) = props!(node, Choice, |_n, p| p
                .options
                .iter()
                .find(|o| o.key == p.value)
                .map(|o| (o.color.clone(), o.label.clone()))
                .unwrap_or_default());
            let swatch = (!colour.is_empty()).then(|| {
                let style = format!("background: {colour}");
                view! { <span class="ui-swatch ui-swatch-chosen" data-part="swatch" style=style></span> }
            });
            view! { {swatch}<span class="ui-pick-words">{words}</span> }
        }
    };
    let items = move || {
        let (value, list) = props!(node, Choice, |_n, p| (p.value.clone(), p.options.clone()));
        let mut group = String::new();
        let mut out: Vec<AnyView> = Vec::new();
        for o in list {
            if o.group != group {
                group = o.group.clone();
                if !group.is_empty() {
                    out.push(view! { <div class="ui-pick-group">{group.clone()}</div> }.into_any());
                }
            }
            let on = o.key == value;
            let style = format!(
                "background: {}",
                if o.color.is_empty() {
                    "transparent"
                } else {
                    &o.color
                }
            );
            out.push(
                view! {
                    <button type="button" class="ui-pick-item" class:on=on role="option"
                        aria-selected=if on { "true" } else { "false" }
                        data-part="option" data-key=o.key.clone() disabled=!o.enabled>
                        <span class="ui-swatch ui-swatch-chosen" style=style></span>
                        {o.label.clone()}
                    </button>
                }
                .into_any(),
            );
        }
        out.collect_view()
    };
    // (chosen: the list closes)
    let close = move |_| {
        if let Some(details) = details.get_untracked() {
            details.set_open(false);
        }
    };
    view! {
        <details node_ref=details class="ui-pick" data-part="pick">
            <summary class="ui-select ui-pick-chosen" aria-label=label>{chosen}</summary>
            <div class="ui-pick-list" role="listbox" on:click=close>{items}</div>
        </details>
    }
    .into_any()
}

fn choice(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let widget = Memo::new({
        let node = node.clone();
        move |_| props!(node, Choice, |_n, p| p.widget)
    });
    let options = Memo::new({
        let node = node.clone();
        move |_| props!(node, Choice, |_n, p| p.options.clone())
    });
    // its options stand for colours (RAL): a list of its own shows them,
    // which a browser's own menu does not on every system
    let coloured = Memo::new({
        let node = node.clone();
        move |_| {
            props!(node, Choice, |_n, p| p
                .options
                .iter()
                .any(|o| !o.color.is_empty()))
        }
    });
    let label = label_of(cell);
    let disabled = off(cell);
    let caption = {
        let label = label.clone();
        move || {
            let text = label();
            (!text.is_empty()).then(|| view! { <span class="ui-control-label">{text}</span> })
        }
    };
    let body = move || {
        let node = node.clone();
        match widget.get() {
            ChoiceWidget::Menu if coloured.get() => colour_menu(node, label.clone()),
            ChoiceWidget::Menu => {
                // The options are written with the chosen one marked, and
                // the element is then told its value: a select the user has
                // changed keeps its own selection whatever its options'
                // `selected` attributes say (a choice the screen did not
                // take, or one the screen made later, would not show).
                let select = NodeRef::<leptos::html::Select>::new();
                Effect::new({
                    let node = node.clone();
                    move |_| {
                        let value = props!(node, Choice, |_n, p| {
                            let known = p.options.iter().any(|o| o.key == p.value);
                            if known {
                                p.value.clone()
                            } else {
                                String::new()
                            }
                        });
                        // (after the options of this change are there; the
                        // screen may be gone by then: its host was rebuilt)
                        queue_microtask(move || {
                            if let Some(select) = select.try_get_untracked().flatten() {
                                if select.value() != value {
                                    select.set_value(&value);
                                }
                            }
                        });
                    }
                });
                let aria = label.clone();
                // the colour the chosen option stands for (a RAL colour),
                // shown beside the menu: a closed select shows only words
                let chosen = {
                    let node = node.clone();
                    move || {
                        let colour = props!(node, Choice, |_n, p| p
                            .options
                            .iter()
                            .find(|o| o.key == p.value)
                            .map(|o| o.color.clone())
                            .unwrap_or_default());
                        (!colour.is_empty()).then(|| {
                            let style = format!("background: {colour}");
                            view! { <span class="ui-swatch ui-swatch-chosen" data-part="swatch" style=style></span> }
                        })
                    }
                };
                let items = move || {
                    let (value, list) =
                        props!(node, Choice, |_n, p| (p.value.clone(), p.options.clone()));
                    let known = list.iter().any(|o| o.key == value);
                    let mut out: Vec<AnyView> = Vec::new();
                    if !known {
                        // nothing chosen yet: an empty first entry, not the first option
                        out.push(view! { <option value="" selected=true disabled=true hidden=true></option> }.into_any());
                    }
                    let mut i = 0;
                    while i < list.len() {
                        let group = list[i].group.clone();
                        let mut entries = Vec::new();
                        while i < list.len() && list[i].group == group {
                            let o = &list[i];
                            let selected = o.key == value;
                            // (where the browser draws the list itself, an
                            // option is painted in its colour)
                            let style = option_paint(&o.color);
                            entries.push(view! { <option value=o.key.clone() selected=selected disabled=!o.enabled style=style>{o.label.clone()}</option> });
                            i += 1;
                        }
                        if group.is_empty() {
                            out.push(entries.collect_view().into_any());
                        } else {
                            out.push(
                                view! { <optgroup label=group>{entries.collect_view()}</optgroup> }
                                    .into_any(),
                            );
                        }
                    }
                    out.collect_view()
                };
                view! {
                    {chosen}
                    <select node_ref=select class="ui-select" data-part="select" aria-label=aria disabled=disabled.clone()>{items}</select>
                }.into_any()
            }
            ChoiceWidget::Segmented | ChoiceWidget::Chips | ChoiceWidget::Radio => {
                view! { <div class="ui-options" role="group">{option_buttons(node, options)}</div> }
                    .into_any()
            }
        }
    };
    view! {
        {caption}
        {body}
    }
    .into_any()
}

fn toggle(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let input = NodeRef::<html::Input>::new();
    Effect::new({
        let node = node.clone();
        move |_| {
            let on = props!(node, Toggle, |_n, p| p.value);
            if let Some(el) = input.get() {
                el.set_checked(on);
            }
        }
    });
    view! {
        <label class="ui-toggle-box">
            <input type="checkbox" node_ref=input data-part="check" disabled=off(cell)/>
            <span class="ui-toggle-label">{label_of(cell)}</span>
        </label>
    }
    .into_any()
}

fn text(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let editing = cell.editing.clone();
    let input = NodeRef::<html::Input>::new();
    Effect::new({
        let node = node.clone();
        move |_| {
            let value = props!(node, Text, |_n, p| p.value.clone());
            let busy = editing.get();
            if let Some(el) = input.get() {
                if !busy && el.value() != value {
                    el.set_value(&value);
                }
            }
        }
    });
    let kind = {
        let node = node.clone();
        move || {
            props!(node, Text, |_n, p| match p.input {
                TextInput::Plain => "text",
                TextInput::Search => "search",
                TextInput::Date => "date",
            })
        }
    };
    let placeholder = {
        let node = node.clone();
        move || props!(node, Text, |_n, p| p.placeholder.clone())
    };
    let error = {
        let node = node.clone();
        move || props!(node, Text, |_n, p| p.error.clone())
    };
    let bad = {
        let error = error.clone();
        move || !error().is_empty()
    };
    let why = move || {
        let e = error();
        (!e.is_empty()).then_some(e)
    };
    let label = label_of(cell);
    let aria = {
        let (label, placeholder) = (label.clone(), placeholder.clone());
        move || {
            let l = label();
            if l.is_empty() {
                placeholder()
            } else {
                l
            }
        }
    };
    let caption = move || {
        let text = label();
        (!text.is_empty()).then(|| view! { <span class="ui-control-label">{text}</span> })
    };
    view! {
        {caption}
        <input type=kind node_ref=input data-part="field" class="ui-input" class:ui-invalid=bad title=why
            placeholder=placeholder aria-label=aria autocomplete="off" disabled=off(cell)/>
    }
    .into_any()
}

fn text_area(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let editing = cell.editing.clone();
    let area = NodeRef::<html::Textarea>::new();
    Effect::new({
        let node = node.clone();
        move |_| {
            let value = props!(node, TextArea, |_n, p| p.text.clone());
            let busy = editing.get();
            if let Some(el) = area.get() {
                if !busy && el.value() != value {
                    el.set_value(&value);
                }
            }
        }
    });
    let rows = {
        let node = node.clone();
        move || props!(node, TextArea, |_n, p| p.rows.max(3).to_string())
    };
    let placeholder = {
        let node = node.clone();
        move || props!(node, TextArea, |_n, p| p.placeholder.clone())
    };
    let remarks = {
        let node = node.clone();
        move || {
            let list = props!(node, TextArea, |_n, p| p.diagnostics.clone());
            (!list.is_empty()).then(|| {
                view! {
                    <ul class="ui-remarks">
                        {list
                            .into_iter()
                            .map(|d| {
                                let class = match d.level {
                                    DiagLevel::Error => "ui-remark ui-tone-error",
                                    DiagLevel::Warning => "ui-remark ui-tone-warning",
                                    DiagLevel::Info => "ui-remark",
                                };
                                view! { <li class=class data-line=d.line.to_string()><span class="ui-remark-line">{d.line}</span>" "{d.message}</li> }
                            })
                            .collect_view()}
                    </ul>
                }
            })
        }
    };
    let label = label_of(cell);
    let aria = label.clone();
    let caption = move || {
        let text = label();
        (!text.is_empty()).then(|| view! { <span class="ui-control-label">{text}</span> })
    };
    view! {
        {caption}
        <textarea node_ref=area data-part="field" class="ui-area" rows=rows placeholder=placeholder
            aria-label=aria spellcheck="false" disabled=off(cell)></textarea>
        {remarks}
    }
    .into_any()
}

fn button(r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let armed = r.armed.clone();
    let title = {
        let node = node.clone();
        move || {
            let waiting = armed.get();
            node.with(|n| match &n.kind {
                // asked "sure?": the question is the button until pressed again
                Kind::Button(p)
                    if !p.confirm.is_empty() && waiting.as_deref() == Some(n.id.as_str()) =>
                {
                    p.confirm.clone()
                }
                Kind::Button(p) => p.title.clone(),
                _ => String::new(),
            })
        }
    };
    let icon = {
        let node = node.clone();
        move || {
            let icon = props!(node, Button, |_n, p| p.icon.clone());
            (!icon.is_empty()).then(|| view! { <span class="ui-icon">{icon}</span> })
        }
    };
    let menu = Memo::new({
        let node = node.clone();
        move |_| props!(node, Button, |_n, p| p.menu.clone())
    });
    let disabled = off(cell);
    let body = move || {
        let (title, icon, disabled) = (title.clone(), icon.clone(), disabled.clone());
        let items = menu.get();
        if items.is_empty() {
            view! { <button type="button" class="ui-btn" data-part="button" disabled=disabled>{icon}{title}</button> }.into_any()
        } else {
            // (a group's name stands above its first item)
            let mut group = String::new();
            let entries = items
                .into_iter()
                .map(|o| {
                    let heading = (o.group != group && !o.group.is_empty())
                        .then(|| view! { <div class="ui-menu-group">{o.group.clone()}</div> });
                    group = o.group.clone();
                    view! {
                        {heading}
                        <button type="button" class="ui-menu-item" role="menuitem" data-part="menu-item" data-key=o.key disabled=!o.enabled>
                            {(!o.icon.is_empty()).then(|| view! { <span class="ui-icon">{o.icon.clone()}</span> })}
                            {o.label}
                        </button>
                    }
                })
                .collect_view();
            let off = disabled.clone();
            view! {
                <details class="ui-menu" class:is-off=off>
                    <summary class="ui-btn" aria-disabled=move || disabled().to_string()>{icon}{title}" ▾"</summary>
                    <div class="ui-menu-items" role="menu">{entries}</div>
                </details>
            }
            .into_any()
        }
    };
    view! { {body} }.into_any()
}

fn file_pick(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let accept = {
        let node = node.clone();
        move || props!(node, FilePick, |_n, p| p.accept.join(","))
    };
    let multiple = {
        let node = node.clone();
        move || props!(node, FilePick, |_n, p| p.multiple)
    };
    let capture = {
        let node = node.clone();
        move || {
            props!(node, FilePick, |_n, p| (p.source == FileSource::Camera)
                .then_some("environment"))
        }
    };
    let title = move || props!(node, FilePick, |_n, p| p.title.clone());
    view! {
        <label class="ui-btn ui-file">
            <input type="file" data-part="file" accept=accept multiple=multiple capture=capture hidden=true disabled=off(cell)/>
            {title}
        </label>
    }
    .into_any()
}

// ------------------------------------------------------------------ output

fn label(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let text = move || props!(node, Label, |_n, p| p.text.clone());
    view! { <span class="ui-words">{text}</span> }.into_any()
}

fn value(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let text = {
        let node = node.clone();
        move || props!(node, Value, |_n, p| p.text.clone())
    };
    let unit = {
        let node = node.clone();
        move || {
            let unit = props!(node, Value, |_n, p| p.unit.clone());
            (!unit.is_empty()).then(|| view! { " "<span class="ui-unit">{unit}</span> })
        }
    };
    let detail = move || {
        let detail = props!(node, Value, |_n, p| p.detail.clone());
        (!detail.is_empty()).then(|| view! { <span class="ui-value-detail">{detail}</span> })
    };
    view! {
        <span class="ui-value-label">{label_of(cell)}</span>
        <span class="ui-value-text">{text}{unit}</span>
        {detail}
    }
    .into_any()
}

fn notice(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let label = label_of(cell);
    let title = move || {
        let text = label();
        (!text.is_empty()).then(|| view! { <div class="ui-notice-title">{text}</div> })
    };
    let text = {
        let node = node.clone();
        move || props!(node, Notice, |_n, p| p.text.clone())
    };
    let buttons = Memo::new(move |_| props!(node, Notice, |_n, p| p.actions.clone()));
    let foot = move || {
        let list = buttons.get();
        (!list.is_empty()).then(|| view! { <div class="ui-actions">{actions(list)}</div> })
    };
    view! {
        {title}
        <div class="ui-words">{text}</div>
        {foot}
    }
    .into_any()
}

fn progress(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let bar = {
        let node = node.clone();
        move || match props!(node, Progress, |_n, p| p.fraction) {
            Some(f) => view! { <progress class="ui-bar" max="1" value=f.to_string()></progress> }
                .into_any(),
            None => view! { <progress class="ui-bar"></progress> }.into_any(),
        }
    };
    let text = {
        let node = node.clone();
        move || props!(node, Progress, |_n, p| p.text.clone())
    };
    let stop = move || {
        props!(node, Progress, |_n, p| p.cancellable).then(|| view! { <button type="button" class="ui-btn ui-btn-plain" data-part="button" aria-label="Stop">"✕"</button> })
    };
    view! {
        {bar}
        <span class="ui-words">{text}</span>
        {stop}
    }
    .into_any()
}

fn card(r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let r = r.clone();
    let body = move || {
        let p: CardProps = props!(node, Card, |_n, p| p.clone());
        // a picture over the text: an SVG inline (it takes the page's
        // colours), a file as an image
        let picture =
            p.picture
                .as_ref()
                .and_then(|res| r.resource(&res.id))
                .map(|resource| match (&resource, p.picture_kind) {
                    (
                        gldf_rs_app::ui::Resource::Text { text, .. },
                        gldf_rs_app::ui::node::BaseKind::Svg,
                    ) => {
                        let svg = text.clone();
                        view! { <span class="ui-card-pic" inner_html=svg></span> }.into_any()
                    }
                    _ => {
                        let url = super::graphics::data_url(&resource);
                        view! { <span class="ui-card-pic"><img src=url alt="" /></span> }.into_any()
                    }
                });
        view! {
            <button type="button" class="ui-card-box" data-part="button" class:with-picture=p.picture.is_some()>
                {picture}
                {(!p.icon.is_empty()).then(|| view! { <span class="ui-card-icon">{p.icon.clone()}</span> })}
                <span class="ui-card-title">{p.title.clone()}</span>
                {(!p.subtitle.is_empty()).then(|| view! { <span class="ui-card-sub">{p.subtitle.clone()}</span> })}
                {(!p.badge.is_empty()).then(|| view! { <span class="ui-badge">{p.badge.clone()}</span> })}
            </button>
        }
    };
    view! { {body} }.into_any()
}

fn document(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let name = move || props!(node, Document, |_n, p| p.name.clone());
    view! { <button type="button" class="ui-btn" data-part="document">"📄 "{name}</button> }
        .into_any()
}

// ---------------------------------------------------------------- graphics

fn viewport(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let engine = move || props!(node, Viewport, |_n, p| p.engine.clone());
    view! { <div class="ui-viewport-host" data-engine=engine></div> }.into_any()
}

// ----------------------------------------------------------------- overlay

fn dialog(r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let title = label_of(cell);
    let aria = title.clone();
    let closable = {
        let node = node.clone();
        move || {
            props!(node, Dialog, |_n, p| p.dismissable).then(|| view! { <button type="button" class="ui-btn ui-btn-plain ui-dialog-close" data-part="close" aria-label="Close">"✕"</button> })
        }
    };
    let buttons = Memo::new(move |_| props!(node, Dialog, |_n, p| p.actions.clone()));
    let foot = move || {
        let list = buttons.get();
        (!list.is_empty())
            .then(|| view! { <div class="ui-dialog-foot ui-actions">{actions(list)}</div> })
    };
    // made once per opening: the listeners are the root's, nothing here is
    // dropped while a click is still on its way
    view! {
        <div class="ui-dialog-backdrop" data-part="backdrop">
            <div class="ui-dialog-box" role="dialog" aria-modal="true" aria-label=aria>
                <div class="ui-dialog-head">
                    <h3 class="ui-dialog-title">{title}</h3>
                    {closable}
                </div>
                <div class="ui-dialog-body">{children(r, cell)}</div>
                {foot}
            </div>
        </div>
    }
    .into_any()
}
