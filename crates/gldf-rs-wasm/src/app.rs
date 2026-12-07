//! GLDF WASM Editor — Leptos shell (slice S).
//!
//! Goal of slice S: visually indistinguishable from the Yew app at gldf.icu
//! before any file is loaded. Sidebar with 16 nav items in 3 sections, top
//! toolbar with Edit Mode toggle + 4 export buttons + language picker + clear +
//! help, welcome screen with drop affordance and 4 demo file buttons, drop
//! zone with visual feedback. Every nav item routes to a placeholder until
//! its real content lands in slice 1+.
//!
//! Match the Yew side's class names exactly — `crates/gldf-rs-wasm/src/static/
//! styles.css` is shared. Match the i18n keys (`gldf.nav.*`, `gldf.sidebar.*`,
//! `gldf.welcome.*`, `gldf.toolbar.*`) exactly — `crates/gldf-rs-wasm/src/i18n/
//! ui.rs` is framework-agnostic.

use gldf_rs::GldfProduct;
use gldf_rs_wasm::components::{
    ApplicationsEditorPage, ApplicationsReadPage, BuilderWidget, ControlGearPage,
    CustomPropertiesPage, ElectricalEditorPage, ElectricalReadPage, EmergencyEditorPage,
    EmergencyReadPage, EmittersPage, EquipmentPage, FileViewerPage, FilesListPage, GeometriesPage,
    HeaderDashboardPage, HeaderEditorPage, HyperlinksEditorPage, HyperlinksReadPage,
    IdentityEditorPage, IfcViewerPage, LabelsEditorPage, LabelsReadPage, LightSourcesPage,
    LinkagePage, LinkageTarget, MarketingEditorPage, MechanicalEditorPage, MechanicalReadPage,
    NewGldfWizard, OverviewPage, PhotometryEditorPage, PhotometryReadPage, PicturesEditorPage,
    PicturesReadPage, PluginsPage, RawDataPage, SensorsEditorPage, SensorsReadPage, SpdViewer,
    StatisticsPage, VariantEditorPage, VariantsPage,
};
use gldf_rs_wasm::exports;
use gldf_rs_wasm::i18n::ui::t as ui_t;
use gldf_rs_wasm::state::{
    provide_active_scope, provide_gldf_state, ui_language_native_name, use_gldf, GldfAction,
    GldfContext, SUPPORTED_UI_LANGUAGES,
};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::collections::HashMap;
use std::sync::Arc;
use wasm_bindgen::JsCast;
use web_sys::{HtmlInputElement, HtmlSelectElement};

/// Browser entry — called by the thin `main.rs` dispatcher.
pub fn run() {
    _ = console_log::init_with_level(log::Level::Debug);
    console_error_panic_hook::set_once();
    // `?screen=<route>`: the shared screens (the editor of gldf-app) as the
    // page; else gldf.icu's own pages
    if let Some(route) = gldf_rs_wasm::shell::url_param("screen") {
        gldf_rs_wasm::shell::mount(route);
        return;
    }
    mount_to_body(App);
}

// --- Shell-level state ---

/// Which content page is currently visible in the main pane. Matches the
/// Yew `NavItem` enum 1:1 — the section/title/icon mapping below mirrors
/// `view_sidebar` + the section_title match in the Yew main.rs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NavItem {
    // File section
    Overview,
    Linkage,
    RawData,
    FileViewer,
    IfcViewer,
    // The page is routed, but no sidebar entry selects it yet.
    #[allow(dead_code)]
    Plugins,
    // Document metadata section
    Header,
    Electrical,
    Mechanical,
    Applications,
    Labels,
    Hyperlinks,
    Pictures,
    Emergency,
    CustomProperties,
    Photometry,
    Statistics,
    // Definitions section
    Builder,
    Files,
    LightSources,
    Emitters,
    Variants,
    Geometries,
    Spectra,
    Marketing,
    ControlGear,
    Equipment,
    Sensors,
    // The shared screens (gldf-app's), shown on the product loaded here
    L3dEditor,
    Variant3d,
}

impl NavItem {
    /// Stable kebab-case slug used as the sidebar `<li>`'s `data-testid`.
    /// E2E tests pin clicks to these — change them and the Playwright
    /// suite breaks deliberately.
    pub fn testid(&self) -> &'static str {
        match self {
            NavItem::Overview => "nav-overview",
            NavItem::Linkage => "nav-linkage",
            NavItem::RawData => "nav-raw-data",
            NavItem::FileViewer => "nav-file-viewer",
            NavItem::IfcViewer => "nav-ifc-viewer",
            NavItem::Plugins => "nav-plugins",
            NavItem::Header => "nav-header",
            NavItem::Electrical => "nav-electrical",
            NavItem::Mechanical => "nav-mechanical",
            NavItem::Applications => "nav-applications",
            NavItem::Labels => "nav-labels",
            NavItem::Hyperlinks => "nav-hyperlinks",
            NavItem::Pictures => "nav-pictures",
            NavItem::Emergency => "nav-emergency",
            NavItem::CustomProperties => "nav-custom-properties",
            NavItem::Photometry => "nav-photometry",
            NavItem::Statistics => "nav-statistics",
            NavItem::Builder => "nav-builder",
            NavItem::Files => "nav-files",
            NavItem::LightSources => "nav-light-sources",
            NavItem::Emitters => "nav-emitters",
            NavItem::Variants => "nav-variants",
            NavItem::Geometries => "nav-geometries",
            NavItem::Spectra => "nav-spectra",
            NavItem::Marketing => "nav-marketing",
            NavItem::ControlGear => "nav-control-gear",
            NavItem::Equipment => "nav-equipment",
            NavItem::Sensors => "nav-sensors",
            NavItem::L3dEditor => "nav-l3d-editor",
            NavItem::Variant3d => "nav-variant-3d",
        }
    }
}

/// View vs Edit mode. The Yew app's `ToggleEditor` flip lives here; each page
/// reads it to switch between its read view and its editor view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppMode {
    Viewer,
    Editor,
}

#[derive(Clone, Copy)]
pub struct ShellState {
    pub nav: RwSignal<NavItem>,
    pub mode: RwSignal<AppMode>,
    pub is_dragging: RwSignal<bool>,
    pub ui_language: RwSignal<String>,
    pub show_help: RwSignal<bool>,
    /// Whether the floating Lisp REPL overlay is visible. Toggled from
    /// the toolbar's `λ` button; rendered at the app root by `App`.
    pub show_lisp: RwSignal<bool>,
    /// Whether the Export GLDF options dialog is visible. Toggled
    /// by the toolbar's "Export GLDF" button. Owns the three opt-in
    /// flags (DIALux compat / inline spectrum / TM-33 merge); the
    /// overlay reads them and drives `export_gldf_with_options`.
    pub show_export_options: RwSignal<bool>,
    pub export_opt_dialux: RwSignal<bool>,
    pub export_opt_inline_spec: RwSignal<bool>,
    pub export_opt_tm33: RwSignal<bool>,
}

impl ShellState {
    fn new() -> Self {
        Self {
            nav: RwSignal::new(NavItem::Overview),
            mode: RwSignal::new(AppMode::Viewer),
            is_dragging: RwSignal::new(false),
            ui_language: RwSignal::new("en".to_string()),
            show_help: RwSignal::new(false),
            show_lisp: RwSignal::new(false),
            show_export_options: RwSignal::new(false),
            export_opt_dialux: RwSignal::new(false),
            export_opt_inline_spec: RwSignal::new(false),
            export_opt_tm33: RwSignal::new(false),
        }
    }
}

// --- Root component ---

// JS-callable bridge to dispatch GldfActions from outside the Leptos
// component tree (e.g. Playwright's `page.evaluate(...)` or DevTools).
// The GldfContext lives in Leptos's context system; we mirror a copy
// into a thread-local on app boot so wasm_bindgen functions can reach
// it without a component handle. Used by the Trahe ACME e2e to bypass
// the VariantModalHost race (#136) when rebinding variant geometry.
thread_local! {
    static GLDF_CTX: std::cell::OnceCell<GldfContext> = const { std::cell::OnceCell::new() };
}

/// JS entry: apply a single GldfAction encoded as JSON. Returns the
/// empty string on success, or the error message on failure.
///
///     window.gldf_apply_action_json(JSON.stringify({
///         "SetVariantGeometryModel": {
///             "variant_idx": 1,
///             "geometry_id": "geometry_1",
///             "bindings": [{ "emitter_id": "emitter_3", "external_name": "Primary", "target_model_type": "l3d" }]
///         }
///     }))
#[wasm_bindgen::prelude::wasm_bindgen(js_name = gldf_apply_action_json)]
pub fn apply_action_json(json: &str) -> String {
    let action: GldfAction = match serde_json::from_str(json) {
        Ok(a) => a,
        Err(e) => return format!("parse: {}", e),
    };
    let mut result = String::new();
    GLDF_CTX.with(|cell| match cell.get() {
        Some(ctx) => {
            ctx.update(|s| {
                s.apply(action);
                if let Some(err) = &s.last_error {
                    result = format!("apply: {}", err);
                }
            });
        }
        None => result = "GldfContext not yet initialised".to_string(),
    });
    result
}

/// JS read-only state probe: returns the current `GldfProduct` as a
/// JSON string so external callers (Playwright `page.evaluate`,
/// DevTools console) can inspect things like declared File ids
/// without scraping the DOM. The companion to
/// `gldf_apply_action_json`.
///
/// Returns `"null"` if the editor hasn't initialised yet, or the
/// serialized product on success. Errors during serialisation come
/// back as a JSON error object.
#[wasm_bindgen::prelude::wasm_bindgen(js_name = gldf_product_state)]
pub fn product_state() -> String {
    let mut out = "null".to_string();
    GLDF_CTX.with(|cell| {
        if let Some(ctx) = cell.get() {
            ctx.with(|s| match serde_json::to_string(&s.product) {
                Ok(j) => out = j,
                Err(e) => {
                    out = format!("{{\"error\":\"product_state: {}\"}}", e);
                }
            });
        }
    });
    out
}

#[component]
fn App() -> impl IntoView {
    let state = provide_gldf_state();
    // Mirror into the wasm_bindgen-reachable thread-local so the JS
    // bridge above can dispatch actions.
    GLDF_CTX.with(|cell| {
        let _ = cell.set(state);
    });
    // Attach the JSON-apply bridge to `window` so external JS (Playwright
    // page.evaluate, DevTools console) can call it directly without
    // importing the trunk-generated module. Done lazily on first App
    // mount so we capture a freshly-initialised GldfContext.
    if let Some(window) = web_sys::window() {
        let cb = wasm_bindgen::closure::Closure::wrap(Box::new(
            |json: wasm_bindgen::JsValue| -> wasm_bindgen::JsValue {
                let s = json.as_string().unwrap_or_default();
                apply_action_json(&s).into()
            },
        )
            as Box<dyn Fn(wasm_bindgen::JsValue) -> wasm_bindgen::JsValue>);
        let _ = js_sys::Reflect::set(
            &window,
            &wasm_bindgen::JsValue::from_str("gldf_apply_action_json"),
            cb.as_ref(),
        );
        cb.forget();
        // Read-only state probe — same pattern.
        let probe = wasm_bindgen::closure::Closure::wrap(Box::new(|| -> wasm_bindgen::JsValue {
            product_state().into()
        })
            as Box<dyn Fn() -> wasm_bindgen::JsValue>);
        let _ = js_sys::Reflect::set(
            &window,
            &wasm_bindgen::JsValue::from_str("gldf_product_state"),
            probe.as_ref(),
        );
        probe.forget();
    }
    let shell = ShellState::new();
    // Seed the shell signal from the reducer's resolved UI language so
    // both sources of truth agree at first paint. The reducer reads
    // localStorage via BrowserLangStore; without this seed the shell
    // hard-codes `"en"` while the reducer reflects whatever the user
    // last picked — which is why language switching only flipped the
    // sidebar/headers (driven by shell) while colors etc. (driven by
    // state.ui_language) stayed stuck on the persisted value.
    let initial_lang = state.with_untracked(|s| s.ui_language.clone());
    shell.ui_language.set(initial_lang);
    provide_context(shell);
    NAV.with(|n| n.set(Some(shell.nav)));
    // Shared scope signal — see `provide_active_scope`'s docs for why
    // this is shell-level instead of per-page.
    provide_active_scope();

    // Deep-link from the URL on first mount. Supports `?url=<absolute or
    // same-origin path>` — we fetch the bytes and feed them through the
    // same `try_load` pipeline that powers drag-and-drop. CORS applies:
    // cross-origin servers must send `Access-Control-Allow-Origin`. The
    // earlier `?file=<id>` shortcut for bundled samples is honoured too.
    if let Some(window) = web_sys::window() {
        if let Ok(search) = window.location().search() {
            if let Some(query) = search.strip_prefix('?') {
                if let Ok(params) = web_sys::UrlSearchParams::new_with_str(query) {
                    let url = params.get("url");
                    let file = params.get("file");
                    if let Some(target) = url.clone().or(file.clone()) {
                        spawn_local(async move {
                            match fetch_bytes(&target).await {
                                Ok(bytes) => {
                                    // Filename hint: last path segment (or the
                                    // whole param if it has none) — try_load
                                    // routes by extension.
                                    let name = target
                                        .rsplit('/')
                                        .next()
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or(&target)
                                        .to_string();
                                    if let Err(e) = try_load(state, &name, bytes) {
                                        log::error!("deep-link load failed for {target}: {e}");
                                    }
                                }
                                Err(e) => log::error!("deep-link fetch failed for {target}: {e}"),
                            }
                        });
                    }
                }
            }
        }
    }

    // Page-level drop handler — fires when the user drops anywhere in the
    // wrapper. The welcome screen has its own dedicated handler with visual
    // feedback; this one catches drops onto a loaded view (e.g. drop a new
    // file to swap the current document).
    let on_drop = move |e: web_sys::DragEvent| {
        e.prevent_default();
        shell.is_dragging.set(false);
        let Some(dt) = e.data_transfer() else { return };
        let Some(files) = dt.files() else { return };
        let Some(file) = files.get(0) else { return };
        load_browser_file(file, state);
    };

    let on_drag_over = move |e: web_sys::DragEvent| {
        e.prevent_default();
    };
    let on_drag_enter = move |e: web_sys::DragEvent| {
        e.prevent_default();
        shell.is_dragging.set(true);
    };
    let on_drag_leave = move |_e: web_sys::DragEvent| {
        shell.is_dragging.set(false);
    };

    view! {
        <div
            id="wrapper"
            on:dragover=on_drag_over
            on:dragenter=on_drag_enter
            on:dragleave=on_drag_leave
            on:drop=on_drop
        >
            <Sidebar />
            <MainArea />
            <Show when=move || shell.show_help.get() fallback=|| ().into_view()>
                <HelpOverlay />
            </Show>
            <Show when=move || shell.show_export_options.get() fallback=|| ().into_view()>
                <ExportOptionsOverlay />
            </Show>
            <gldf_rs_wasm::components::LispPanel
                open=shell.show_lisp
                is_3d_view=Signal::derive(|| false)
            />
        </div>
    }
}

// --- Sidebar ---

#[component]
fn Sidebar() -> impl IntoView {
    let shell = expect_context::<ShellState>();
    let state = use_gldf();

    // Local translator. Recomputes when the UI language changes — Leptos
    // signal subscriptions handle the rerender for us.
    let t = move |key: &str| ui_t(key, &shell.ui_language.get());

    // Derived signals for the right-hand badge counts. They re-read whenever
    // the GldfState signal updates.
    let files_count = move || state.with(|s| s.embedded_files.len());
    let light_sources_count = move || {
        state.with(|s| {
            s.product
                .general_definitions
                .light_sources
                .as_ref()
                .map(|ls| ls.fixed_light_source.len() + ls.changeable_light_source.len())
                .unwrap_or(0)
        })
    };
    let variants_count = move || {
        state.with(|s| {
            s.product
                .product_definitions
                .variants
                .as_ref()
                .map(|v| v.variant.len())
                .unwrap_or(0)
        })
    };
    let emitters_count = move || {
        state.with(|s| {
            s.product
                .general_definitions
                .emitters
                .as_ref()
                .map(|e| e.emitter.len())
                .unwrap_or(0)
        })
    };
    let has_file = move || {
        state.with(|s| {
            !s.embedded_files.is_empty()
                || s.product.product_definitions.product_meta_data.is_some()
        })
    };

    view! {
        <div class="sidebar">
            <div class="sidebar-header">
                <h1>
                    <span class="icon">{ "💡" }</span>
                    { move || t("gldf.app.title") }
                </h1>
            </div>

            <div class="sidebar-section">
                <div class="sidebar-section-title">{ move || t("gldf.sidebar.viewer") }</div>
                <ul class="sidebar-nav">
                    <NavItemView item=NavItem::Overview icon="📊" label_key="gldf.nav.overview" badge=None has_file=Signal::derive(has_file) />
                    <NavItemViewStaticLabel item=NavItem::Linkage icon="🧭" label="Linkage map" badge=None has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::RawData icon="{ }" label_key="gldf.nav.raw_data" badge=None has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::FileViewer icon="👁" label_key="gldf.nav.file_viewer" badge=Some(Signal::derive(files_count)) has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::IfcViewer icon="🏗️" label_key="gldf.nav.ifc_viewer" badge=None has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::Variant3d icon="🎬" label_key="gldf.nav.variant_3d" badge=None has_file=Signal::derive(has_file) />
                </ul>
            </div>

            <div class="sidebar-section">
                <div class="sidebar-section-title">{ move || t("gldf.sidebar.document") }</div>
                <ul class="sidebar-nav">
                    <NavItemView item=NavItem::Header icon="📄" label_key="gldf.nav.header" badge=None has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::Electrical icon="⚡" label_key="gldf.nav.electrical" badge=None has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::Mechanical icon="🔩" label_key="gldf.nav.mechanical" badge=None has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::Applications icon="🏢" label_key="gldf.nav.applications" badge=None has_file=Signal::derive(has_file) />
                    <NavItemViewStaticLabel item=NavItem::Labels icon="✅" label="Approval Marks" badge=None has_file=Signal::derive(has_file) />
                    <NavItemViewStaticLabel item=NavItem::Hyperlinks icon="🔗" label="Hyperlinks" badge=None has_file=Signal::derive(has_file) />
                    <NavItemViewStaticLabel item=NavItem::Pictures icon="🖼️" label="Pictures" badge=None has_file=Signal::derive(has_file) />
                    <NavItemViewStaticLabel item=NavItem::Marketing icon="🎨" label="Marketing" badge=None has_file=Signal::derive(has_file) />
                    <NavItemViewStaticLabel item=NavItem::Emergency icon="🚨" label="Emergency" badge=None has_file=Signal::derive(has_file) />
                    <NavItemViewStaticLabel item=NavItem::CustomProperties icon="📋" label="Custom Properties" badge=None has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::Photometry icon="🔬" label_key="gldf.nav.photometry" badge=None has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::Statistics icon="📈" label_key="gldf.nav.statistics" badge=None has_file=Signal::derive(has_file) />
                </ul>
            </div>

            <div class="sidebar-section">
                <div class="sidebar-section-title">{ move || t("gldf.sidebar.definitions") }</div>
                <ul class="sidebar-nav">
                    <NavItemViewStaticLabel item=NavItem::Builder icon="🏗️" label="Builder" badge=None has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::Files icon="📁" label_key="gldf.nav.files" badge=Some(Signal::derive(files_count)) has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::LightSources icon="💡" label_key="gldf.nav.light_sources" badge=Some(Signal::derive(light_sources_count)) has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::Emitters icon="🔆" label_key="gldf.nav.emitters" badge=Some(Signal::derive(emitters_count)) has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::Variants icon="📦" label_key="gldf.nav.variants" badge=Some(Signal::derive(variants_count)) has_file=Signal::derive(has_file) />
                    <NavItemViewStaticLabel item=NavItem::Geometries icon="📐" label="Geometries" badge=None has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::L3dEditor icon="🧊" label_key="gldf.nav.l3d_editor" badge=None has_file=Signal::derive(|| true) />
                    <NavItemViewStaticLabel item=NavItem::Spectra icon="🌈" label="Spectra" badge=None has_file=Signal::derive(has_file) />
                    <NavItemViewStaticLabel item=NavItem::ControlGear icon="⚡" label="Control Gear" badge=None has_file=Signal::derive(has_file) />
                    <NavItemViewStaticLabel item=NavItem::Equipment icon="🔌" label="Equipment" badge=None has_file=Signal::derive(has_file) />
                    <NavItemView item=NavItem::Sensors icon="📡" label_key="gldf.nav.sensors" badge=None has_file=Signal::derive(has_file) />
                </ul>
            </div>

            // Links section at bottom — matches Yew layout (margin-top: auto)
            <div style="margin-top: auto; padding: 16px;">
                <div style="font-size: 11px; color: var(--text-tertiary); margin-bottom: 8px;">
                    { move || t("gldf.sidebar.resources") }
                </div>
                <a href="https://github.com/holg/gldf-rs" target="_blank" style="display: block; font-size: 12px; margin-bottom: 4px;">{ "gldf-rs (GitHub)" }</a>
                <a href="https://gldf.io" target="_blank" style="display: block; font-size: 12px; margin-bottom: 4px;">{ "GLDF.io" }</a>
                <a href="https://eulumdat.icu/" target="_blank" style="display: block; font-size: 12px; margin-bottom: 8px;">{ "QLumEdit" }</a>
                <p class="privacy-note">{ move || t("gldf.sidebar.privacy_note") }</p>
            </div>
        </div>
    }
}

/// One sidebar nav item — i18n label.
#[component]
fn NavItemView(
    item: NavItem,
    icon: &'static str,
    label_key: &'static str,
    /// Optional badge count; pass `Some(signal)` to show a count chip.
    #[prop(default = None)]
    badge: Option<Signal<usize>>,
    has_file: Signal<bool>,
) -> impl IntoView {
    let shell = expect_context::<ShellState>();
    let is_active = move || shell.nav.get() == item;
    let enabled = move || has_file.get();
    let label = move || ui_t(label_key, &shell.ui_language.get());
    let on_click = move |_| {
        if enabled() {
            shell.nav.set(item);
        }
    };
    let class = move || {
        let mut c = String::from("sidebar-nav-item");
        if is_active() {
            c.push_str(" active");
        }
        if !enabled() {
            c.push_str(" disabled");
        }
        c
    };
    let style = move || {
        if !enabled() {
            "opacity: 0.5; pointer-events: none;".to_string()
        } else {
            String::new()
        }
    };

    view! {
        <li class=class on:click=on_click style=style data-testid=item.testid()>
            <span class="icon">{ icon }</span>
            <span>{ label }</span>
            {move || badge.map(|b| view! { <span class="badge">{ b.get() }</span> })}
        </li>
    }
}

/// Static-label variant for items the Yew side hardcodes (Builder, Spectra).
#[component]
fn NavItemViewStaticLabel(
    item: NavItem,
    icon: &'static str,
    label: &'static str,
    #[prop(default = None)] badge: Option<Signal<usize>>,
    has_file: Signal<bool>,
) -> impl IntoView {
    let shell = expect_context::<ShellState>();
    let is_active = move || shell.nav.get() == item;
    let enabled = move || has_file.get();
    let on_click = move |_| {
        if enabled() {
            shell.nav.set(item);
        }
    };
    let class = move || {
        let mut c = String::from("sidebar-nav-item");
        if is_active() {
            c.push_str(" active");
        }
        if !enabled() {
            c.push_str(" disabled");
        }
        c
    };
    let style = move || {
        if !enabled() {
            "opacity: 0.5; pointer-events: none;".to_string()
        } else {
            String::new()
        }
    };

    view! {
        <li class=class on:click=on_click style=style data-testid=item.testid()>
            <span class="icon">{ icon }</span>
            <span>{ label }</span>
            {move || badge.map(|b| view! { <span class="badge">{ b.get() }</span> })}
        </li>
    }
}

// --- Main content area (toolbar + body) ---

#[component]
fn MainArea() -> impl IntoView {
    let shell = expect_context::<ShellState>();
    let state = use_gldf();
    // (the L3D editor works on a .l3d of its own, without a product)
    let has_file = move || {
        shell.nav.get() == NavItem::L3dEditor
            || state.with(|s| {
                !s.embedded_files.is_empty()
                    || s.product.product_definitions.product_meta_data.is_some()
            })
    };

    view! {
        <div class="main-content" style="position: relative;">
            {move || if has_file() {
                view! { <Toolbar /><ContentBody /> }.into_any()
            } else {
                view! { <Welcome /> }.into_any()
            }}
            <footer class="app-footer">
                <p>{ "Copyright Holger Trahe - " }<a href="mailto:trahe@mac.com">{ "trahe@mac.com" }</a></p>
            </footer>
        </div>
    }
}

#[component]
fn Toolbar() -> impl IntoView {
    let shell = expect_context::<ShellState>();
    let state = use_gldf();
    let t = move |key: &str| ui_t(key, &shell.ui_language.get());

    // The title comes from `gldf.nav.<item>` — same logic as the Yew side.
    let title = move || {
        let item = shell.nav.get();
        let key = nav_item_label_key(item);
        match key {
            Some(k) => ui_t(k, &shell.ui_language.get()),
            None => static_nav_label(item).to_string(),
        }
    };

    let on_toggle_mode = move |_| {
        shell.mode.update(|m| {
            *m = match *m {
                AppMode::Viewer => AppMode::Editor,
                AppMode::Editor => AppMode::Viewer,
            };
        });
    };

    let on_export_xml = move |_| {
        if let Err(e) = exports::export_xml(state) {
            log::error!("Export XML: {}", e);
        }
    };
    let on_export_json = move |_| {
        if let Err(e) = exports::export_json(state) {
            log::error!("Export JSON: {}", e);
        }
    };
    // Toolbar "Export GLDF" no longer exports immediately. It opens
    // the export-options overlay, which has three opt-in checkboxes
    // (default unchecked = current behaviour preserved) and a single
    // confirm button. The actual download fires from the overlay's
    // own click handler.
    let on_export_gldf = move |_| {
        shell.show_export_options.set(true);
    };
    let on_export_ifc = move |_| {
        if let Err(e) = exports::export_ifc(state) {
            log::error!("Export IFC: {}", e);
        }
    };

    let on_lang_change = move |e: web_sys::Event| {
        let Some(target) = e.target() else { return };
        let select: HtmlSelectElement = match target.dyn_into() {
            Ok(s) => s,
            Err(_) => return,
        };
        let lang = select.value();
        // Drive both sources of truth:
        //   - shell.ui_language: feeds the sidebar + banner labels.
        //   - GldfState.ui_language: feeds pages that read from the reducer
        //     (Marketing housing colors, anything calling
        //     `state.with(|s| s.ui_language.clone())`).
        // Dispatching SetUiLanguage also writes to localStorage via the
        // reducer's `lang_store.store(..)` hook — without this, the next
        // page reload reverts to the stored value because the shell signal
        // was the only thing being updated.
        shell.ui_language.set(lang.clone());
        state.update(|s| s.apply(GldfAction::SetUiLanguage(lang)));
    };

    let on_clear = move |_| {
        state.update(|s| s.apply(GldfAction::Reset));
        shell.nav.set(NavItem::Overview);
        shell.mode.set(AppMode::Viewer);
    };

    let on_help = move |_| {
        shell.show_help.update(|v| *v = !*v);
    };

    let mode_label = move || {
        let lang = shell.ui_language.get();
        if shell.mode.get() == AppMode::Viewer {
            ui_t("gldf.toolbar.edit_mode", &lang)
        } else {
            ui_t("gldf.toolbar.view_mode", &lang)
        }
    };

    view! {
        <div class="content-header">
            <h1 class="content-title">{ title }</h1>
            <div class="toolbar-actions">
                <button class="btn btn-secondary" data-testid="toolbar-toggle-mode" on:click=on_toggle_mode>
                    { mode_label }
                </button>
                <button class="btn btn-success" data-testid="toolbar-export-gldf" on:click=on_export_gldf>
                    { move || t("gldf.toolbar.export_gldf") }
                </button>
                <button class="btn btn-success" on:click=on_export_json>
                    { move || t("gldf.toolbar.export_json") }
                </button>
                <button class="btn btn-success" on:click=on_export_xml>
                    { move || t("gldf.toolbar.export_xml") }
                </button>
                <button
                    class="btn btn-info"
                    on:click=on_export_ifc
                    title=move || t("gldf.toolbar.export_ifc_tooltip")
                >
                    { move || t("gldf.toolbar.export_ifc") }
                </button>
                <select
                    class="ui-language-toolbar-select"
                    title=move || t("gldf.toolbar.ui_lang_tooltip")
                    prop:value=move || shell.ui_language.get()
                    on:change=on_lang_change
                >
                    {SUPPORTED_UI_LANGUAGES.iter().map(|l| {
                        let code = (*l).to_string();
                        let label = ui_language_native_name(l).unwrap_or(l).to_string();
                        view! { <option value=code.clone()>{ format!("🖥 {}", label) }</option> }
                    }).collect::<Vec<_>>()}
                </select>
                <button class="btn btn-outline" data-testid="toolbar-clear" on:click=on_clear title=move || t("gldf.toolbar.clear_tooltip")>
                    { move || t("gldf.toolbar.clear") }
                </button>
                <button
                    class="btn btn-outline"
                    data-testid="toolbar-lisp"
                    on:click=move |_| { let s = shell.show_lisp; s.update(|v| *v = !*v); }
                    title="Lisp REPL (acadlisp + gldf-rs)"
                >{ "λ" }</button>
                <button class="btn btn-outline" on:click=on_help title=move || t("gldf.toolbar.help_tooltip")>
                    { move || t("gldf.toolbar.help") }
                </button>
            </div>
        </div>
    }
}

#[component]
fn ContentBody() -> impl IntoView {
    let shell = expect_context::<ShellState>();

    view! {
        <div class="content-body">
            {move || {
                let nav = shell.nav.get();
                let mode = shell.mode.get();
                let edit = mode == AppMode::Editor;
                match nav {
                    NavItem::Overview => view! { <OverviewPage /> }.into_any(),
                    NavItem::Linkage => {
                        // Plumb the bin's NavItem nav signal down as a
                        // LinkageTarget-typed callback so the page (in the
                        // lib crate) doesn't have to know about NavItem.
                        let nav_signal = shell.nav;
                        let jump: gldf_rs_wasm::components::NavJump = std::sync::Arc::new(move |target: LinkageTarget| {
                            let item = match target {
                                LinkageTarget::Files => NavItem::FileViewer,
                                LinkageTarget::Photometries => NavItem::Photometry,
                                LinkageTarget::Spectrums => NavItem::Spectra,
                                LinkageTarget::LightSources => NavItem::LightSources,
                                LinkageTarget::Emitters => NavItem::Emitters,
                                LinkageTarget::Variants => NavItem::Variants,
                            };
                            nav_signal.set(item);
                        });
                        view! { <LinkagePage jump=jump /> }.into_any()
                    }
                    NavItem::Header => {
                        if edit {
                            // Edit Mode shows both Header and Identity editors
                            // stacked — they cover the same XSD scope (document
                            // identity) on the Yew side's EditorTabs.
                            view! {
                                <HeaderEditorPage />
                                <IdentityEditorPage />
                            }.into_any()
                        } else {
                            view! { <HeaderDashboardPage /> }.into_any()
                        }
                    }
                    NavItem::Electrical => {
                        if edit { view! { <ElectricalEditorPage /> }.into_any() }
                        else { view! { <ElectricalReadPage /> }.into_any() }
                    }
                    NavItem::Mechanical => {
                        if edit { view! { <MechanicalEditorPage /> }.into_any() }
                        else { view! { <MechanicalReadPage /> }.into_any() }
                    }
                    NavItem::Applications => {
                        if edit { view! { <ApplicationsEditorPage /> }.into_any() }
                        else { view! { <ApplicationsReadPage /> }.into_any() }
                    }
                    NavItem::Labels => {
                        if edit { view! { <LabelsEditorPage /> }.into_any() }
                        else { view! { <LabelsReadPage /> }.into_any() }
                    }
                    NavItem::Hyperlinks => {
                        if edit { view! { <HyperlinksEditorPage /> }.into_any() }
                        else { view! { <HyperlinksReadPage /> }.into_any() }
                    }
                    NavItem::Pictures => {
                        if edit { view! { <PicturesEditorPage /> }.into_any() }
                        else { view! { <PicturesReadPage /> }.into_any() }
                    }
                    NavItem::Emergency => {
                        if edit { view! { <EmergencyEditorPage /> }.into_any() }
                        else { view! { <EmergencyReadPage /> }.into_any() }
                    }
                    NavItem::CustomProperties => view! { <CustomPropertiesPage /> }.into_any(),
                    NavItem::Photometry => {
                        if edit { view! { <PhotometryEditorPage /> }.into_any() }
                        else { view! { <PhotometryReadPage /> }.into_any() }
                    }
                    NavItem::Files => view! { <FilesListPage editable=edit /> }.into_any(),
                    NavItem::FileViewer => view! { <FileViewerPage /> }.into_any(),
                    NavItem::IfcViewer => view! { <IfcViewerPage /> }.into_any(),
                    NavItem::LightSources => view! { <LightSourcesPage editable=edit /> }.into_any(),
                    NavItem::Emitters => view! { <EmittersPage editable=edit /> }.into_any(),
                    NavItem::Variants => {
                        if edit { view! { <VariantEditorPage /> }.into_any() }
                        else { view! { <VariantsPage /> }.into_any() }
                    }
                    NavItem::Statistics => view! { <StatisticsPage /> }.into_any(),
                    NavItem::RawData => view! { <RawDataPage /> }.into_any(),
                    NavItem::Plugins => view! { <PluginsPage /> }.into_any(),
                    NavItem::Builder => view! { <BuilderWidget /> }.into_any(),
                    NavItem::Spectra => view! { <SpdViewer /> }.into_any(),
                    NavItem::Geometries => {
                        // a model's "Edit 3D model": the L3D editor on its file
                        let nav_signal = shell.nav;
                        let edit_model: gldf_rs_wasm::components::EditModel = Arc::new(move |file_id: String| {
                            *WANTED_MODEL.lock().unwrap_or_else(|e| e.into_inner()) = Some(file_id);
                            nav_signal.set(NavItem::L3dEditor);
                        });
                        view! { <GeometriesPage editable=edit edit_model=edit_model /> }.into_any()
                    }
                    NavItem::L3dEditor => view! { <SharedScreenPage route="l3d" /> }.into_any(),
                    NavItem::Variant3d => view! { <SharedScreenPage route="gldf-3d-panel" /> }.into_any(),
                    NavItem::Marketing => view! { <MarketingEditorPage /> }.into_any(),
                    NavItem::ControlGear => view! { <ControlGearPage editable=edit /> }.into_any(),
                    NavItem::Equipment => view! { <EquipmentPage editable=edit /> }.into_any(),
                    NavItem::Sensors => {
                        if edit { view! { <SensorsEditorPage /> }.into_any() }
                        else { view! { <SensorsReadPage /> }.into_any() }
                    }
                    // Safety-net for future NavItem additions; all current variants are wired above.
                    #[allow(unreachable_patterns)]
                    other => view! { <PlaceholderPage item=other /> }.into_any(),
                }
            }}
        </div>
    }
}

/// A shared screen (gldf-app's: the L3D editor, the 3D view) on the product
/// loaded here. The product goes into the shared app's document when the
/// page opens, and comes back after each thing done on the screen, so the
/// other pages, undo and the export see what was edited there.
thread_local! {
    /// The page shown, for what is loaded outside a component (a dropped
    /// `.l3d` opens the L3D editor).
    static NAV: std::cell::Cell<Option<RwSignal<NavItem>>> = const { std::cell::Cell::new(None) };
}

/// A `.l3d` was opened on its own (dropped on the page): the L3D editor's
/// page shows it, not the product's model.
static L3D_ALONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The model file "Edit 3D model" was pressed on (the L3D editor's page
/// takes it when it opens).
static WANTED_MODEL: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[component]
fn SharedScreenPage(route: &'static str) -> impl IntoView {
    use gldf_rs_app::screens::gldf::GldfDoc;
    use std::sync::Mutex;

    let state = use_gldf();
    let shell = expect_context::<ShellState>();
    let app = gldf_rs_wasm::shell::app();
    let doc = app.kept::<Mutex<GldfDoc>>("gldf");
    let has_file = state.with_untracked(|s| {
        !s.embedded_files.is_empty() || s.product.product_definitions.product_meta_data.is_some()
    });
    // the 3D model of the product: the one asked for on the Geometries
    // page, else its first model geometry's file
    let wanted = WANTED_MODEL
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    let alone = route == "l3d" && L3D_ALONE.swap(false, std::sync::atomic::Ordering::Relaxed);
    let l3d = state.with_untracked(|s| {
        let files: Vec<String> = s
            .product
            .general_definitions
            .geometries
            .as_ref()
            .map(|g| {
                g.model_geometry
                    .iter()
                    .filter_map(|m| m.geometry_file_reference.first().map(|r| r.file_id.clone()))
                    .collect()
            })
            .unwrap_or_default();
        wanted
            .filter(|w| route == "l3d" && files.contains(w))
            .or_else(|| files.first().cloned())
    });
    let rev = {
        let mut d = doc.lock().unwrap_or_else(|e| e.into_inner());
        d.state = state.get_untracked();
        d.open = has_file;
        d.rev += 1;
        d.rev
    };
    app.touch();

    let mut link = Vec::new();
    if alone {
        // (the .l3d dropped on the page is the app's L3D document already)
    } else if route == "l3d" {
        match &l3d {
            Some(file_id) => link.push(("gldf_file".to_string(), file_id.clone())),
            // (a model of another product is not this one's)
            None => gldf_rs_app::screens::l3d::forget_bound(&app),
        }
    } else {
        link.push(("view".to_string(), "scene".to_string()));
    }
    let seen = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(rev));
    let embed = gldf_rs_wasm::shell::Embed {
        language: shell.ui_language.into(),
        changed: std::sync::Arc::new(move || {
            let edited = {
                let d = doc.lock().unwrap_or_else(|e| e.into_inner());
                let before = seen.swap(d.rev, std::sync::atomic::Ordering::Relaxed);
                (before != d.rev).then(|| d.state.clone())
            };
            if let Some(edited) = edited {
                state.set(edited);
            }
        }),
        // (the product's own pages are this page's)
        navigate: std::sync::Arc::new(move |to: &str| {
            shell.nav.set(match to {
                "l3d" => NavItem::L3dEditor,
                "gldf" => NavItem::Geometries,
                _ => NavItem::Variant3d,
            });
            true
        }),
    };
    let note = (route == "l3d" && !alone && has_file && l3d.is_none()).then(|| {
        view! {
            <p class="privacy-note" style="margin: 0 0 12px;">
                { move || ui_t("gldf.nav.no_l3d", &shell.ui_language.get()) }
            </p>
        }
    });
    view! {
        <div class="shared-screen" data-testid=format!("shared-{route}")>
            { note }
            { gldf_rs_wasm::shell::embedded(route, link, embed) }
        </div>
    }
}

/// Render a "not ported yet" placeholder. Each placeholder names the page so
/// the user can see exactly what's still missing during the port.
#[component]
fn PlaceholderPage(item: NavItem) -> impl IntoView {
    let shell = expect_context::<ShellState>();
    let label = move || {
        let lang = shell.ui_language.get();
        match nav_item_label_key(item) {
            Some(k) => ui_t(k, &lang),
            None => static_nav_label(item).to_string(),
        }
    };
    let blurb = move || {
        let lang = shell.ui_language.get();
        match nav_item_label_key(item) {
            Some(_) => format!(
                "{} — {}",
                ui_t("gldf.port.not_ported_yet", &lang),
                ui_t("gldf.port.slice_pending", &lang)
            ),
            None => "Not ported yet — slice 1 work".to_string(),
        }
    };
    view! {
        <div style="padding: 24px;">
            <h2 style="margin-top: 0;">{ label }</h2>
            <p style="color: #888;">{ blurb }</p>
        </div>
    }
}

// --- Welcome (empty state) ---

#[component]
fn Welcome() -> impl IntoView {
    let shell = expect_context::<ShellState>();
    let state = use_gldf();
    let t = move |key: &str| ui_t(key, &shell.ui_language.get());

    // Wizard modal visibility. Flipped by the "Create new" button and
    // reset by the wizard's on_close (Finish or Cancel).
    let wizard_open = RwSignal::new(false);
    let on_wizard_close: Arc<dyn Fn() + Send + Sync> = {
        Arc::new(move || {
            wizard_open.set(false);
        })
    };

    let class = move || {
        let mut c = String::from("welcome-view");
        if shell.is_dragging.get() {
            c.push_str(" dragging");
        }
        c
    };

    let on_drop = move |e: web_sys::DragEvent| {
        e.prevent_default();
        shell.is_dragging.set(false);
        let Some(dt) = e.data_transfer() else { return };
        let Some(files) = dt.files() else { return };
        let Some(file) = files.get(0) else { return };
        load_browser_file(file, state);
    };
    let on_drag_over = move |e: web_sys::DragEvent| {
        e.prevent_default();
    };
    let on_drag_enter = move |e: web_sys::DragEvent| {
        e.prevent_default();
        shell.is_dragging.set(true);
    };
    let on_drag_leave = move |_: web_sys::DragEvent| {
        shell.is_dragging.set(false);
    };

    let on_file_input = move |e: web_sys::Event| {
        let Some(target) = e.target() else { return };
        let input: HtmlInputElement = match target.dyn_into() {
            Ok(i) => i,
            Err(_) => return,
        };
        let Some(files) = input.files() else { return };
        let Some(file) = files.get(0) else { return };
        load_browser_file(file, state);
        input.set_value("");
    };

    // Demo files live in `src/static/` and are copied into `dist/` by trunk
    // (see `index.html`'s `data-trunk rel="copy-file"` entries). Loading is a
    // plain `fetch(name).bytes()`.
    let load_demo = move |name: &'static str| {
        let st = state;
        spawn_local(async move {
            match fetch_bytes(name).await {
                Ok(bytes) => {
                    if let Err(e) = try_load(st, name, bytes) {
                        log::error!("demo load failed: {}", e);
                    }
                }
                Err(e) => log::error!("fetch demo failed: {}", e),
            }
        });
    };

    // Same handler as Toolbar's language picker: drive both
    // `shell.ui_language` (which feeds the welcome page's `t()` calls
    // for instant flip) AND the reducer's `SetUiLanguage` so the new
    // value gets persisted to localStorage via BrowserLangStore. Without
    // dispatching SetUiLanguage the choice would survive only until
    // refresh.
    let on_welcome_lang_change = move |e: web_sys::Event| {
        let Some(target) = e.target() else { return };
        let select: HtmlSelectElement = match target.dyn_into() {
            Ok(s) => s,
            Err(_) => return,
        };
        let lang = select.value();
        shell.ui_language.set(lang.clone());
        state.update(|s| s.apply(GldfAction::SetUiLanguage(lang)));
    };

    view! {
        <div
            class=class
            on:drop=on_drop
            on:dragover=on_drag_over
            on:dragenter=on_drag_enter
            on:dragleave=on_drag_leave
        >
            // Language picker pinned top-right, so a user landing on the
            // welcome page can pick their UI language BEFORE loading any
            // file. The toolbar picker is hidden until a file is loaded;
            // surfacing the same control here so the choice is reachable
            // pre-file. Reuses the same `.ui-language-toolbar-select`
            // class for consistency.
            <div style="position: absolute; top: 16px; right: 16px;">
                <select
                    class="ui-language-toolbar-select"
                    title=move || t("gldf.toolbar.ui_lang_tooltip")
                    prop:value=move || shell.ui_language.get()
                    on:change=on_welcome_lang_change
                    data-testid="welcome-ui-lang"
                >
                    {SUPPORTED_UI_LANGUAGES.iter().map(|l| {
                        let code = (*l).to_string();
                        let label = ui_language_native_name(l).unwrap_or(l).to_string();
                        view! { <option value=code.clone()>{ format!("🖥 {}", label) }</option> }
                    }).collect::<Vec<_>>()}
                </select>
            </div>
            <div class="welcome-icon">{ "💡" }</div>
            <h1 class="welcome-title">{ move || t("gldf.app.title") }</h1>
            <p class="welcome-subtitle">{ move || t("gldf.welcome.subtitle") }</p>

            <div class="welcome-divider"></div>

            <p class="welcome-instructions">{ move || t("gldf.welcome.drop_hint") }</p>
            <p class="welcome-or">{ move || t("gldf.welcome.or") }</p>

            <div class="welcome-buttons">
                <button
                    class="btn btn-primary"
                    data-testid="welcome-open-wizard"
                    on:click=move |_| wizard_open.set(true)
                >
                    { "+ Create new GLDF" }
                </button>
                <button
                    class="btn btn-primary"
                    data-testid="welcome-open-lisp"
                    title="Build a GLDF from a Lisp script + a file-drop — no forms"
                    on:click=move |_| shell.show_lisp.set(true)
                >
                    { "λ Script (Lisp)" }
                </button>
                <label for="file-upload" class="btn btn-primary">
                    { move || t("gldf.welcome.open_file") }
                </label>
                <button class="btn btn-secondary" on:click=move |_| load_demo("prolumia_demo.gldf")>
                    { move || t("gldf.welcome.load_prolumia_demo") }
                </button>
                <button class="btn btn-secondary" on:click=move |_| load_demo("slv_tria_2.gldf")>
                    { move || t("gldf.welcome.load_slv_tria_2") }
                </button>
                <button class="btn btn-secondary" on:click=move |_| load_demo("FLOODLIGHT_MAX_1200W_757_SYM_10_WAL_enriched.gldf")>
                    { move || t("gldf.welcome.load_floodlight_max") }
                </button>
                <button class="btn btn-secondary" on:click=move |_| load_demo("LEDVANCE_FLOODLIGHT_MAX.gldf")>
                    { move || t("gldf.welcome.load_floodlight_combined") }
                </button>
                <button class="btn btn-secondary" on:click=move |_| load_demo("biolux_hcl.gldf")>
                    { move || t("gldf.welcome.load_biolux") }
                </button>
            </div>

            <input
                id="file-upload"
                data-testid="welcome-file-input"
                type="file"
                accept=".gldf,.ldt,.ies,.ifc,.uld,.rolf,.xml,.tm33.xml"
                on:change=on_file_input
                style="display: none;"
            />

            <div style="margin-top: 32px; max-width: 400px;">
                <p class="privacy-note" style="text-align: center;">
                    { move || t("gldf.welcome.privacy_note") }
                </p>
                // Build stamp — bump when shipping cache-sensitive changes so
                // a hard-refresh is visible. Helps users tell whether they're
                // running a stale bundle from the browser's disk cache.
                <p style="text-align: center; font-size: 10px; color: var(--text-tertiary); margin-top: 8px;">
                    { format!("build {}", BUILD_STAMP) }
                </p>
            </div>
            <NewGldfWizard open=wizard_open on_close=on_wizard_close />
        </div>
    }
}

/// Manual build stamp shown on the welcome screen. Bump on each change you
/// want users to verify they're loading. Cheaper than a full build.rs +
/// git-rev pipeline for now; replace when the build stamp matters enough
/// to be automatic.
const BUILD_STAMP: &str = "2026-06-17 leo-lvk-graphical-picker";

// --- Export-options overlay ---

/// Three-checkbox modal that opens when the toolbar's "Export GLDF"
/// button is clicked. Defaults are all-off so pressing Enter / clicking
/// Export gives byte-for-byte the same output as the pre-overlay code
/// path. The three flags compose to one [`gldf_rs::editable::ExportOptions`]
/// passed to [`exports::export_gldf_with_options`].
///
/// Inline-spectrum and TM-33 merge are wired here but the lib-side
/// transforms are stubs (slice 2/3). Flipping them today just sets
/// the field; nothing happens on the lib side yet.
#[component]
fn ExportOptionsOverlay() -> impl IntoView {
    let shell = expect_context::<ShellState>();
    let state = expect_context::<GldfContext>();
    let t = move |key: &str| ui_t(key, &shell.ui_language.get());

    let close = move || shell.show_export_options.set(false);
    let on_cancel = move |_| close();

    // Inline-spectrum and TM-33 merge are mutually exclusive
    // semantically: TM-33 merge consumes the spectrum's external
    // SPD file entirely, so an inline-spectrum pass after it is a
    // no-op. Modelling them as XOR in the UI keeps the user from
    // ticking both and wondering why one silently wins. The DIALux
    // flag stays independent — it composes with either.
    Effect::new(move |_| {
        if shell.export_opt_inline_spec.get() && shell.export_opt_tm33.get_untracked() {
            shell.export_opt_tm33.set(false);
        }
    });
    Effect::new(move |_| {
        if shell.export_opt_tm33.get() && shell.export_opt_inline_spec.get_untracked() {
            shell.export_opt_inline_spec.set(false);
        }
    });

    let do_export = move || {
        let opts = gldf_rs::editable::ExportOptions {
            dialux_compat: shell.export_opt_dialux.get(),
            inline_spectrum: shell.export_opt_inline_spec.get(),
            merge_into_tm33: shell.export_opt_tm33.get(),
        };
        if let Err(e) = exports::export_gldf_with_options(state, opts) {
            log::error!("Export GLDF: {}", e);
        }
        close();
    };
    let on_export = move |_| do_export();
    let on_keydown = move |e: web_sys::KeyboardEvent| {
        if e.key() == "Enter" {
            do_export();
        } else if e.key() == "Escape" {
            close();
        }
    };

    // Mirror HelpOverlay's outer click-to-dismiss pattern; the inner
    // box stops propagation so checkbox/button clicks don't dismiss.
    view! {
        <div
            style="position: fixed; top: 0; left: 0; right: 0; bottom: 0; background: rgba(0,0,0,0.6); z-index: 1000; display: flex; align-items: center; justify-content: center;"
            on:click=move |_| close()
            on:keydown=on_keydown
            tabindex="-1"
        >
            <div
                style="background: var(--bg-card); color: var(--text-primary); padding: 24px; border-radius: 8px; width: 520px; max-width: calc(100vw - 48px); max-height: 80vh; overflow-y: auto; box-sizing: border-box; border: 1px solid var(--border-color);"
                on:click=move |e| e.stop_propagation()
                data-testid="export-options-modal"
            >
                <h2 style="margin: 0 0 8px; color: var(--text-primary);">{ move || t("gldf.export.title") }</h2>
                <p style="color: var(--text-secondary); margin: 0 0 16px;">
                    { move || t("gldf.export.subtitle") }
                </p>
                <div style="display: block; margin: 0 0 16px;">
                    <ExportOptionRow
                        testid="export-opt-dialux"
                        signal=shell.export_opt_dialux
                        label_key="gldf.export.dialux.label"
                        hint_key="gldf.export.dialux.hint"
                    />
                    <ExportOptionRow
                        testid="export-opt-inline-spec"
                        signal=shell.export_opt_inline_spec
                        label_key="gldf.export.inline_spec.label"
                        hint_key="gldf.export.inline_spec.hint"
                    />
                    <ExportOptionRow
                        testid="export-opt-tm33"
                        signal=shell.export_opt_tm33
                        label_key="gldf.export.tm33.label"
                        hint_key="gldf.export.tm33.hint"
                    />
                </div>
                <div style="display: flex; gap: 8px; justify-content: flex-end;">
                    <button class="btn btn-outline" on:click=on_cancel>
                        { move || t("gldf.export.cancel") }
                    </button>
                    <button
                        class="btn btn-success"
                        data-testid="export-options-confirm"
                        on:click=on_export
                        autofocus
                    >
                        { move || t("gldf.export.confirm") }
                    </button>
                </div>
            </div>
        </div>
    }
}

/// One row inside [`ExportOptionsOverlay`]. Outer `<label>` is a
/// block so the modal flows top-to-bottom; the checkbox + title sit
/// on one line via inline-flex, and the hint wraps freely below.
/// Avoids the earlier `flex` + `<br/>` combo that pushed text off
/// the side of the modal.
#[component]
fn ExportOptionRow(
    testid: &'static str,
    signal: RwSignal<bool>,
    label_key: &'static str,
    hint_key: &'static str,
) -> impl IntoView {
    let shell = expect_context::<ShellState>();
    let t = move |key: &str| ui_t(key, &shell.ui_language.get());
    let label_key = label_key.to_string();
    let hint_key = hint_key.to_string();
    let label_key_for_view = label_key.clone();
    let hint_key_for_view = hint_key.clone();
    // Each row is `display: block`. The checkbox+title sit on one
    // line via plain inline flow (NO inner flex — flex children
    // refuse to shrink below their intrinsic content width and the
    // strong overflows the modal on narrow titles, see screencap of
    // the earlier broken layout). The hint sits below as a normal
    // block, indented to align with the title.
    view! {
        <label style="display: block; padding: 10px 0; cursor: pointer; border-top: 1px solid var(--border-subtle);">
            <input
                type="checkbox"
                data-testid=testid
                style="margin: 0 8px 0 0; vertical-align: middle;"
                prop:checked=move || signal.get()
                on:change=move |e| signal.set(checkbox_value(&e))
            />
            <strong style="vertical-align: middle; color: var(--text-primary);">
                { move || t(&label_key_for_view) }
            </strong>
            <small style="display: block; color: var(--text-secondary); margin: 4px 0 0 26px; line-height: 1.4;">
                { move || t(&hint_key_for_view) }
            </small>
        </label>
    }
}

fn checkbox_value(e: &web_sys::Event) -> bool {
    use wasm_bindgen::JsCast;
    e.target()
        .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
        .map(|el| el.checked())
        .unwrap_or(false)
}

// --- Help overlay ---

#[component]
fn HelpOverlay() -> impl IntoView {
    let shell = expect_context::<ShellState>();
    let t = move |key: &str| ui_t(key, &shell.ui_language.get());

    let on_close = move |_| shell.show_help.set(false);

    view! {
        <div
            style="position: fixed; top: 0; left: 0; right: 0; bottom: 0; background: rgba(0,0,0,0.6); z-index: 1000; display: flex; align-items: center; justify-content: center;"
            on:click=on_close
        >
            <div
                style="background: white; padding: 24px; border-radius: 8px; max-width: 600px; max-height: 80vh; overflow: auto;"
                on:click=move |e| e.stop_propagation()
            >
                <h2 style="margin-top: 0;">{ move || t("gldf.help.title") }</h2>
                <p>{ move || t("gldf.help.body") }</p>
                <p style="color: #666; font-style: italic;">
                    { "Slice S — full per-page help comes in slice 3 alongside the help-overlay port." }
                </p>
                <button class="btn btn-outline" on:click=on_close>
                    { move || t("gldf.toolbar.help") }
                </button>
            </div>
        </div>
    }
}

// --- File loading plumbing ---

fn load_browser_file(file: web_sys::File, state: GldfContext) {
    let name = file.name();
    let gloo_file = gloo::file::File::from(file);
    spawn_local(async move {
        match gloo::file::futures::read_as_bytes(&gloo_file).await {
            Ok(bytes) => {
                if let Err(e) = try_load(state, &name, bytes) {
                    log::error!("load failed: {}", e);
                }
            }
            Err(e) => log::error!("read failed: {}", e),
        }
    });
}

async fn fetch_bytes(path: &str) -> Result<Vec<u8>, String> {
    // reqwest_wasm's URL parser rejects bare relative paths ("builder
    // error: relative URL without a base") — it doesn't auto-resolve
    // against `window.location` the way `window.fetch()` does. We
    // resolve manually so deployed builds at https://gldf.icu/ AND
    // file:// offline single-HTML bundles AND the local 8052 dev
    // server all work uniformly.
    let url = if path.starts_with("http://")
        || path.starts_with("https://")
        || path.starts_with("file://")
    {
        path.to_string()
    } else if let Some(base) = web_sys::window().and_then(|w| w.location().href().ok()) {
        // `window.location.href` is always absolute. URL-join via
        // `web_sys::Url::new_with_base` so we get RFC-3986 resolution
        // instead of brittle string concat.
        match web_sys::Url::new_with_base(path, &base) {
            Ok(u) => u.href(),
            Err(_) => path.to_string(),
        }
    } else {
        path.to_string()
    };
    let resp = reqwest_wasm::get(&url).await.map_err(|e| e.to_string())?;
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    Ok(bytes.to_vec())
}

fn try_load(state: GldfContext, filename: &str, bytes: Vec<u8>) -> anyhow::Result<()> {
    let lower = filename.to_lowercase();
    if lower.ends_with(".l3d") {
        // a 3D model on its own: the L3D editor, without a GLDF product
        let nav = NAV.with(|n| n.get());
        if nav.is_some_and(|n| n.get_untracked() == NavItem::L3dEditor) {
            // (dropped on the editor itself: its screen has taken it)
            return Ok(());
        }
        gldf_rs_app::screens::l3d::open_in_app(&gldf_rs_wasm::shell::app(), filename, &bytes)
            .map_err(|e| anyhow::anyhow!(e))?;
        L3D_ALONE.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(nav) = nav {
            nav.set(NavItem::L3dEditor);
        }
        Ok(())
    } else if lower.ends_with(".gldf") {
        let fb = GldfProduct::load_gldf_from_buf_all(bytes)?;
        let embedded_files: HashMap<String, Vec<u8>> = fb
            .files
            .into_iter()
            .filter_map(|f| {
                let content = f.content?;
                let key = f.file_id.or(f.path).or(f.name)?;
                Some((key, content))
            })
            .collect();
        state.update(|s| {
            s.apply(GldfAction::LoadWithFiles {
                product: fb.gldf,
                embedded_files,
            });
        });
        Ok(())
    } else if lower.ends_with(".ies") || lower.ends_with(".ldt") {
        let converted = gldf_rs::convert::ldt_to_gldf(&bytes, filename)
            .map_err(|e| anyhow::anyhow!("ldt_to_gldf: {}", e))?;
        let embedded_files: HashMap<String, Vec<u8>> = converted
            .files
            .into_iter()
            .filter_map(|f| {
                let content = f.content?;
                let key = f.file_id.or(f.path).or(f.name)?;
                Some((key, content))
            })
            .collect();
        state.update(|s| {
            s.apply(GldfAction::LoadWithFiles {
                product: converted.gldf,
                embedded_files,
            });
        });
        Ok(())
    } else if lower.ends_with(".tm33.xml") || (lower.ends_with(".xml") && is_tm33_xml(&bytes)) {
        let converted = gldf_rs::convert::tm33_to_gldf(&bytes, filename)
            .map_err(|e| anyhow::anyhow!("tm33_to_gldf: {}", e))?;
        let embedded_files: HashMap<String, Vec<u8>> = converted
            .files
            .into_iter()
            .filter_map(|f| {
                let content = f.content?;
                let key = f.file_id.or(f.path).or(f.name)?;
                Some((key, content))
            })
            .collect();
        state.update(|s| {
            s.apply(GldfAction::LoadWithFiles {
                product: converted.gldf,
                embedded_files,
            });
        });
        Ok(())
    } else {
        anyhow::bail!("Unsupported file: {}", filename);
    }
}

/// Sniff the first 2 KiB for TM-33-23 / ATLA-S001 root tags so a
/// generic `.xml` drop can still route to `tm33_to_gldf`.
fn is_tm33_xml(bytes: &[u8]) -> bool {
    let head = std::str::from_utf8(&bytes[..bytes.len().min(2048)]).unwrap_or("");
    head.contains("IESTM33-22") || head.contains("LuminaireOpticalData")
}

// --- NavItem ↔ label/section lookup ---

/// Maps NavItem → its i18n key, matching the Yew side's title match. Returns
/// `None` for items that hardcode their label (Builder, Spectra).
fn nav_item_label_key(item: NavItem) -> Option<&'static str> {
    Some(match item {
        NavItem::Overview => "gldf.nav.overview",
        NavItem::RawData => "gldf.nav.raw_data",
        NavItem::FileViewer => "gldf.nav.file_viewer",
        NavItem::IfcViewer => "gldf.nav.ifc_viewer",
        NavItem::Plugins => "gldf.nav.plugins",
        NavItem::Header => "gldf.nav.header",
        NavItem::Electrical => "gldf.nav.electrical",
        NavItem::Mechanical => "gldf.nav.mechanical",
        NavItem::Applications => "gldf.nav.applications",
        NavItem::Photometry => "gldf.nav.photometry",
        NavItem::Statistics => "gldf.nav.statistics",
        NavItem::Files => "gldf.nav.files",
        NavItem::LightSources => "gldf.nav.light_sources",
        NavItem::Emitters => "gldf.nav.emitters",
        NavItem::Variants => "gldf.nav.variants",
        NavItem::Sensors => "gldf.nav.sensors",
        NavItem::L3dEditor => "gldf.nav.l3d_editor",
        NavItem::Variant3d => "gldf.nav.variant_3d",
        NavItem::Builder
        | NavItem::Linkage
        | NavItem::Spectra
        | NavItem::Geometries
        | NavItem::Labels
        | NavItem::Hyperlinks
        | NavItem::Pictures
        | NavItem::Emergency
        | NavItem::CustomProperties
        | NavItem::Marketing
        | NavItem::ControlGear
        | NavItem::Equipment => return None,
    })
}

fn static_nav_label(item: NavItem) -> &'static str {
    match item {
        NavItem::Builder => "Builder",
        NavItem::Linkage => "Linkage map",
        NavItem::Spectra => "Spectra",
        NavItem::Geometries => "Geometries",
        NavItem::Labels => "Approval Marks",
        NavItem::Hyperlinks => "Hyperlinks",
        NavItem::Pictures => "Pictures",
        NavItem::Emergency => "Emergency",
        NavItem::CustomProperties => "Custom Properties",
        NavItem::Marketing => "Marketing",
        NavItem::ControlGear => "Control Gear",
        NavItem::Equipment => "Equipment",
        NavItem::Sensors => "Sensors",
        _ => "",
    }
}
