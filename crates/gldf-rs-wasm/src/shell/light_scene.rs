//! The Light scene (eulumdat-scene's path-traced luminaire viewer) as the
//! 3D view of the shared screens: a variant of the app's GLDF document, its
//! light from its photometry and its body from its .l3d, in a street, a
//! parking lot, before a facade or in an office, with the illuminance
//! calculated on the standards' grids.
//!
//! `eulumdat_rt::lightscene::SceneRenderer` draws it through WebGPU; without
//! WebGPU (or when asked) the same transport runs on the CPU
//! (`eulumdat_scene::cpu`) at preview size. The control panel is the shared
//! screen `gldf_rs_app::screens::light_scene`. (After eulumdat-wasm's
//! `shell/rt_scene.rs`, without what belongs to Candelabra's projects,
//! designers and sensor lists.)

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eulumdat_rt::lightscene::SceneRenderer;
use eulumdat_scene::cpu::CpuTracer;
use eulumdat_scene::scene::suggest_scene;
use eulumdat_scene::sync::{scene_id, Status, SyncSettings};
use eulumdat_scene::viewer::{ViewMode, Viewer};
use gldf_rs_app::screens::gldf::doc_of;
use gldf_rs_app::screens::gldf3d::{scene_luminaire, SceneLuminaire};
use gldf_rs_app::screens::light_scene::{intent, LightScenePanel};
use gldf_rs_app::ui::{fill, Effect as ShellEffect, Env};
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

use crate::screen::ScreenHandle;

/// The luminaire shown: the document's revision and the variant it is of.
pub type Shown = RwSignal<Option<(u64, usize, Arc<SceneLuminaire>)>>;

/// The scene shows variant `variant` of the app's GLDF document (made again
/// only when the document or the variant changed).
pub fn show(env: &Env, variant: usize, shown: Shown) {
    let doc = doc_of(env);
    let doc = doc.lock().unwrap_or_else(|e| e.into_inner());
    if !doc.open {
        shown.set(None);
        return;
    }
    if shown.with_untracked(|s| {
        s.as_ref()
            .is_some_and(|(rev, v, _)| (*rev, *v) == (doc.rev, variant))
    }) {
        return;
    }
    shown.set(scene_luminaire(&doc.state, variant).map(|l| (doc.rev, variant, Arc::new(l))));
}

/// The route of the 3D view (the panel over the scene).
pub const ROUTE: &str = "gldf-3d-panel";

/// `route` is the 3D view's (`gldf-3d` is its older name: links keep it).
pub fn is_viewer(route: &str) -> bool {
    route == ROUTE || route == "gldf-3d"
}

thread_local! {
    /// The scene of the page, for what scripts ask of it.
    static SCENE: RefCell<Option<SharedRef>> = const { RefCell::new(None) };
    /// Counts the plays: a newer one ends the one running.
    static PLAY: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn later(ms: i32, then: impl FnOnce() + 'static) {
    let then = Closure::once_into_js(then);
    let _ =
        window().set_timeout_with_callback_and_timeout_and_arguments_0(then.unchecked_ref(), ms);
}

/// The scene's camera at `eye`, looking at `target` (metres, Y up).
fn camera_to(eye: [f32; 3], target: [f32; 3], animate: bool) {
    use eulumdat_scene::glam::Vec3;
    let (eye, target) = (Vec3::from(eye), Vec3::from(target));
    let d = eye - target;
    let distance = d.length();
    if distance < 1e-4 {
        return;
    }
    let view = eulumdat_scene::scene::CameraView {
        target,
        yaw: d.x.atan2(d.z),
        pitch: (d.y / distance).clamp(-1.0, 1.0).asin(),
        distance,
    };
    SCENE.with(|s| {
        if let Some(shared) = s.borrow().as_ref() {
            if let Ok(mut s) = shared.try_borrow_mut() {
                s.viewer.camera.set_view(view, animate);
            }
        }
    });
}

/// Play what a script left for the 3D view, in its order: the camera is
/// set or glides, a pause waits, a variant is shown by `variant`. (Joints
/// and room colours are not the scene's: those commands are passed over.)
pub fn play(commands: Vec<gldf_rs_lisp::SceneCommand>, variant: impl Fn(usize) + 'static) {
    if commands.is_empty() {
        return;
    }
    let turn = PLAY.with(|p| {
        p.set(p.get() + 1);
        p.get()
    });
    // (after this event: the page may be on its way to the scene)
    later(50, move || step(commands, 0, turn, Rc::new(variant)));
}

fn step(
    commands: Vec<gldf_rs_lisp::SceneCommand>,
    at: usize,
    turn: u64,
    variant: Rc<dyn Fn(usize)>,
) {
    use gldf_rs_lisp::SceneCommand as C;
    if at >= commands.len() || PLAY.with(std::cell::Cell::get) != turn {
        return;
    }
    let wait = match &commands[at] {
        C::Sleep { duration_ms } => duration_ms.max(0.0) as i32,
        C::CameraSet { eye, target } => {
            camera_to(*eye, *target, false);
            0
        }
        C::CameraAnimate {
            eye,
            target,
            duration_ms,
        } => {
            camera_to(*eye, *target, true);
            duration_ms.max(0.0) as i32
        }
        C::LuminaireAnimate { duration_ms, .. } => duration_ms.max(0.0) as i32,
        C::SetActiveVariant { index } => {
            variant(*index);
            100
        }
        _ => 0,
    };
    later(wait, move || step(commands, at + 1, turn, variant));
}

/// GPU side of the view.
struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: SceneRenderer,
    /// Set by the device-lost callback; the frame loop then rebuilds the GPU.
    lost: Arc<AtomicBool>,
}

/// Everything the frame loop touches.
struct Shared {
    viewer: Viewer,
    gpu: Option<Gpu>,
    canvas: Option<web_sys::HtmlCanvasElement>,
    overlay: Option<web_sys::HtmlCanvasElement>,
    cpu_canvas: Option<web_sys::HtmlCanvasElement>,
    cpu: CpuTracer,
    /// Trace on the CPU (no WebGPU, or chosen in the panel).
    cpu_mode: bool,
    /// Pixels per frame the CPU tracer gets; adapts to the frame time.
    cpu_budget: usize,
    /// Counts the CPU tracer's frames (which of them show the picture).
    cpu_tick: u32,
    running: bool,
    active: bool,
    last_time: f64,
    /// `performance.now()` of the last frame that ran, for the watchdog.
    last_frame: f64,
    reinit_pending: bool,
    drag: Option<(f32, f32, bool)>,
    gpu_resets: u32,
    /// No GPU came back after a reset: the CPU traces.
    gpu_gone: bool,
    /// What the picture's size is asked larger by at the quality "High"
    /// (see `frame`).
    sharp: f32,
}

/// Traced pixels at most in CPU mode (preview size).
const CPU_MAX_PIXELS: f32 = 60_000.0;
const GPU_MAX_PIXELS: f32 = 1.7e6;
/// At the quality "High", standing still: a dense screen's own points.
const SHARP_MAX_PIXELS: f32 = 4.2e6;
/// The most picture points per CSS point the viewer draws by itself
/// (`eulumdat_scene::viewer`'s `MAX_PIXEL_RATIO`).
const VIEWER_PIXEL_RATIO: f32 = 1.25;

type SharedRef = Rc<RefCell<Shared>>;
type FrameCallback = Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum LoadState {
    Idle,
    Starting,
    Running,
}

/// localStorage key of the last Light scene's settings.
const LAST_SCENE_KEY: &str = "gldf_light_scene";

fn window() -> web_sys::Window {
    web_sys::window().expect("window")
}

fn last_settings() -> Option<SyncSettings> {
    let json = window()
        .local_storage()
        .ok()??
        .get_item(LAST_SCENE_KEY)
        .ok()??;
    serde_json::from_str(&json).ok()
}

fn keep_settings(s: &SyncSettings) {
    if let (Ok(Some(storage)), Ok(json)) = (window().local_storage(), serde_json::to_string(s)) {
        let _ = storage.set_item(LAST_SCENE_KEY, &json);
    }
}

async fn sleep_ms(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

fn has_webgpu() -> bool {
    js_sys::Reflect::get(&window().navigator(), &JsValue::from_str("gpu"))
        .map(|v| !v.is_undefined() && !v.is_null())
        .unwrap_or(false)
}

/// WebGPU gives an adapter here. (A browser can have `navigator.gpu` and no
/// adapter behind it — no GPU, a blocked driver; wgpu then fails inside
/// the browser's promise and its own future never ends.)
async fn adapter_at_hand() -> bool {
    let gpu = js_sys::Reflect::get(&window().navigator(), &JsValue::from_str("gpu"))
        .unwrap_or(JsValue::NULL);
    let Ok(request) = js_sys::Reflect::get(&gpu, &JsValue::from_str("requestAdapter"))
        .and_then(|f| f.dyn_into::<js_sys::Function>())
    else {
        return false;
    };
    let Ok(promise) = request
        .call0(&gpu)
        .and_then(|p| p.dyn_into::<js_sys::Promise>())
    else {
        return false;
    };
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .is_ok_and(|adapter| !adapter.is_null() && !adapter.is_undefined())
}

/// (CI lints this crate natively too: that build gets a stub.)
#[cfg(not(target_arch = "wasm32"))]
async fn init_gpu(_canvas: web_sys::HtmlCanvasElement) -> Result<Gpu, String> {
    Err("WebGPU canvas surfaces exist only in the browser".into())
}

#[cfg(target_arch = "wasm32")]
async fn init_gpu(canvas: web_sys::HtmlCanvasElement) -> Result<Gpu, String> {
    let instance = wgpu::Instance::default();
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        .map_err(|e| format!("surface: {e}"))?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            ..Default::default()
        })
        .await
        .map_err(|e| format!("no WebGPU adapter: {e}"))?;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("light scene"),
            ..Default::default()
        })
        .await
        .map_err(|e| format!("device: {e}"))?;
    let w = canvas.width().max(1);
    let h = canvas.height().max(1);
    let mut config = surface
        .get_default_config(&adapter, w, h)
        .ok_or("surface not supported")?;
    config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
    let srgb = config.format.add_srgb_suffix();
    config.view_formats = vec![srgb];
    surface.configure(&device, &config);
    // (wgpu's default handler panics on an uncaptured error, which would
    // end the frame loop while the page lives on)
    device.on_uncaptured_error(Arc::new(|e: wgpu::Error| {
        web_sys::console::error_1(&format!("light scene GPU error: {e}").into());
    }));
    let lost = Arc::new(AtomicBool::new(false));
    let lost2 = lost.clone();
    device.set_device_lost_callback(move |reason, msg| {
        web_sys::console::error_1(&format!("light scene device lost: {reason:?} {msg}").into());
        lost2.store(true, Ordering::Release);
    });
    let renderer = SceneRenderer::new(&device, srgb);
    Ok(Gpu {
        device,
        queue,
        surface,
        config,
        renderer,
        lost,
    })
}

/// Rebuild the GPU after a device loss, once.
fn reinit_gpu(shared: SharedRef) {
    let canvas = {
        let Ok(mut s) = shared.try_borrow_mut() else {
            return;
        };
        if s.reinit_pending {
            return;
        }
        s.reinit_pending = true;
        s.gpu = None;
        s.gpu_resets += 1;
        s.canvas.clone()
    };
    let Some(canvas) = canvas else {
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        // (a browser may refuse a new adapter right after a reset)
        let mut result = Err(String::new());
        for wait_ms in [300, 1500, 4000] {
            sleep_ms(wait_ms).await;
            if !adapter_at_hand().await {
                continue;
            }
            result = init_gpu(canvas.clone()).await;
            if result.is_ok() {
                break;
            }
        }
        let mut s = shared.borrow_mut();
        s.reinit_pending = false;
        match result {
            Ok(gpu) => {
                s.gpu = Some(gpu);
                s.viewer.reset_token += 1;
                s.viewer.probe_reset_token += 1;
            }
            Err(e) => {
                web_sys::console::error_1(&format!("light scene: {e}, using the CPU").into());
                s.cpu_mode = true;
                s.gpu_gone = true;
            }
        }
    });
}

/// One frame: size, update, render, overlay.
fn frame(shared: &SharedRef, now: f64) {
    let Ok(mut s) = shared.try_borrow_mut() else {
        return;
    };
    s.last_frame = now;
    if s.gpu
        .as_ref()
        .is_some_and(|g| g.lost.load(Ordering::Acquire))
    {
        drop(s);
        reinit_gpu(shared.clone());
        return;
    }
    let Some(canvas) = s.canvas.clone() else {
        return;
    };
    let dt = if s.last_time > 0.0 {
        ((now - s.last_time) / 1000.0) as f32
    } else {
        1.0 / 60.0
    };
    s.last_time = now;
    s.viewer.note_frame_time(dt * 1000.0);

    let css_w = canvas.client_width() as f32;
    let css_h = canvas.client_height() as f32;
    if css_w < 2.0 || css_h < 2.0 {
        return;
    }
    let dpr = window().device_pixel_ratio() as f32;
    // The viewer draws at most 1.25 picture points per CSS point, and
    // fewer after slow frames (never more again): on a dense screen the
    // picture stays soft at every quality. At "High", while nothing moves,
    // the picture gathers anyway and its sharpness is what is asked for:
    // there it is drawn at the screen's own points.
    let sharp = !s.cpu_mode
        && dpr > VIEWER_PIXEL_RATIO
        && s.viewer.effective_quality() == eulumdat_scene::viewer::Quality::High;
    s.viewer.max_pixels = if s.cpu_mode {
        CPU_MAX_PIXELS
    } else if sharp {
        SHARP_MAX_PIXELS
    } else {
        GPU_MAX_PIXELS
    };
    let resized = if sharp {
        let wanted = {
            let full = css_w * dpr.min(2.0);
            let capped = (SHARP_MAX_PIXELS * css_w / css_h).sqrt();
            full.min(capped)
        };
        let ask = wanted / (css_w * VIEWER_PIXEL_RATIO) * s.sharp;
        let resized = s.viewer.resize(css_w * ask, css_h * ask, dpr);
        // (what the viewer took off after slow frames is asked for again)
        let got = s.viewer.size.x as f32;
        if got < wanted * 0.97 && s.sharp < 2.0 {
            s.sharp = (s.sharp * wanted / got.max(1.0)).min(2.0);
        }
        resized
    } else {
        s.viewer.resize(css_w, css_h, dpr)
    };
    let size = s.viewer.size;
    s.viewer.update(dt.min(0.1));

    let input = s.viewer.frame_input();
    if s.cpu_mode {
        cpu_frame(&mut s, &input, dt);
        if let Some(overlay) = s.overlay.clone() {
            draw_overlay(&overlay, &s.viewer, css_w, css_h, dpr);
        }
        return;
    }
    let Shared { viewer, gpu, .. } = &mut *s;
    let Some(gpu) = gpu.as_mut() else {
        return;
    };
    if resized || canvas.width() != size.x || canvas.height() != size.y {
        canvas.set_width(size.x);
        canvas.set_height(size.y);
        gpu.config.width = size.x;
        gpu.config.height = size.y;
        gpu.surface.configure(&gpu.device, &gpu.config);
    }
    let texture = match gpu.surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
        wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
            gpu.surface.configure(&gpu.device, &gpu.config);
            return;
        }
        _ => return,
    };
    let view = texture.texture.create_view(&wgpu::TextureViewDescriptor {
        format: Some(gpu.config.view_formats[0]),
        ..Default::default()
    });
    let table = viewer.ies_table();
    gpu.renderer
        .render(&gpu.device, &gpu.queue, &input, table, &view);
    gpu.queue.present(texture);
    if let Some(values) = gpu.renderer.take_probe_values(&gpu.device) {
        viewer.probe_values = values;
    }
    viewer.samples = gpu.renderer.samples();
    viewer.probe_samples = gpu.renderer.probe_samples();
    if let Some(overlay) = s.overlay.clone() {
        draw_overlay(&overlay, &s.viewer, css_w, css_h, dpr);
    }
}

/// One CPU frame: a time-budgeted slice of pixels, a probe pass now and
/// then, and the presented picture onto the 2D preview canvas.
fn cpu_frame(s: &mut Shared, input: &eulumdat_scene::viewer::FrameInput, _dt: f32) {
    let Shared {
        viewer,
        cpu,
        cpu_budget,
        cpu_canvas,
        cpu_tick,
        ..
    } = s;
    let Some(table) = viewer.ies_table() else {
        return;
    };
    // Making the picture of what was traced (its smoothing above all) costs
    // more than a frame's tracing: once the picture stands, three frames
    // in four only trace, and the fourth only shows. While it is young
    // (the camera moves, a setting changed) every frame does both.
    *cpu_tick = cpu_tick.wrapping_add(1);
    let young = cpu.samples() < 8;
    let shows = young || *cpu_tick % 4 == 0;
    if young || !shows {
        // about 30 ms of tracing per frame, by its own clock
        let clock = || window().performance().map_or(0.0, |p| p.now());
        let begun = clock();
        cpu.trace_pass(input, table, *cpu_budget);
        if input.probe && cpu.frame_count() % 3 == 0 {
            cpu.probe_pass(input, table, 4);
            viewer.probe_values = cpu.probe_values().to_vec();
        }
        let took = clock() - begun;
        let aim = if young { 12.0 } else { 30.0 };
        if took > aim * 1.3 {
            *cpu_budget = (*cpu_budget * 3 / 4).max(2_000);
        } else if took < aim * 0.7 {
            *cpu_budget = (*cpu_budget * 5 / 4).min(400_000);
        }
    }
    viewer.samples = cpu.samples();
    viewer.probe_samples = cpu.probe_samples();
    let Some(canvas) = cpu_canvas.as_ref() else {
        return;
    };
    // (checks read how far the picture is, and how much a frame traces)
    let _ = canvas.set_attribute("data-samples", &format!("{:?}", viewer.samples));
    let _ = canvas.set_attribute("data-budget", &cpu_budget.to_string());
    if !shows {
        return;
    }
    let size = cpu.size();
    if size.x == 0 || size.y == 0 {
        return;
    }
    if canvas.width() != size.x || canvas.height() != size.y {
        canvas.set_width(size.x);
        canvas.set_height(size.y);
    }
    let Some(ctx) = context_2d(canvas) else {
        return;
    };
    let rgba = cpu.present(&input.params);
    if let Ok(image) = web_sys::ImageData::new_with_u8_clamped_array_and_sh(
        wasm_bindgen::Clamped(&rgba),
        size.x,
        size.y,
    ) {
        #[cfg(web_sys_unstable_apis)]
        let _ = ctx.put_image_data(&image, 0, 0);
        #[cfg(not(web_sys_unstable_apis))]
        let _ = ctx.put_image_data(&image, 0.0, 0.0);
    }
}

fn context_2d(canvas: &web_sys::HtmlCanvasElement) -> Option<web_sys::CanvasRenderingContext2d> {
    canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok())
}

/// The measurement points (the view "Points") over the picture.
fn draw_overlay(
    canvas: &web_sys::HtmlCanvasElement,
    viewer: &Viewer,
    css_w: f32,
    css_h: f32,
    dpr: f32,
) {
    let w = (css_w * dpr) as u32;
    let h = (css_h * dpr) as u32;
    if canvas.width() != w || canvas.height() != h {
        canvas.set_width(w);
        canvas.set_height(h);
    }
    let Some(ctx) = context_2d(canvas) else {
        return;
    };
    ctx.set_transform(dpr as f64, 0.0, 0.0, dpr as f64, 0.0, 0.0)
        .ok();
    ctx.clear_rect(0.0, 0.0, css_w as f64, css_h as f64);
    if viewer.settings.mode != ViewMode::Points {
        return;
    }
    ctx.set_font("600 10.5px ui-sans-serif, system-ui, sans-serif");
    ctx.set_text_align("center");
    ctx.set_text_baseline("middle");
    ctx.set_line_width(1.0);
    for p in viewer.overlay(css_w, css_h) {
        let [r, g, b] = p.color;
        let colour = format!(
            "rgba({},{},{},0.93)",
            (r * 255.0) as u8,
            (g * 255.0) as u8,
            (b * 255.0) as u8
        );
        ctx.set_fill_style_str(&colour);
        ctx.set_stroke_style_str("rgba(0,0,0,0.7)");
        ctx.begin_path();
        match &p.text {
            None => {
                ctx.arc(
                    p.x as f64,
                    p.y as f64,
                    p.radius as f64,
                    0.0,
                    std::f64::consts::TAU,
                )
                .ok();
                ctx.fill();
                ctx.stroke();
            }
            Some(text) => {
                let (half_w, half_h) = (p.radius as f64, 7.5);
                ctx.rect(
                    p.x as f64 - half_w,
                    p.y as f64 - half_h,
                    2.0 * half_w,
                    2.0 * half_h,
                );
                ctx.fill();
                ctx.stroke();
                ctx.set_fill_style_str(if p.light_text { "#f5f7fa" } else { "#0d0d10" });
                ctx.fill_text(text, p.x as f64, p.y as f64 + 0.5).ok();
            }
        }
    }
}

fn run_loop(shared: SharedRef) {
    {
        let mut s = shared.borrow_mut();
        if s.running || !s.active {
            return;
        }
        s.running = true;
        s.last_time = 0.0;
    }
    let cb: FrameCallback = Rc::new(RefCell::new(None));
    let cb2 = cb.clone();
    let shared2 = shared.clone();
    *cb.borrow_mut() = Some(Closure::new(move |now: f64| {
        let active = shared2.borrow().active;
        if !active {
            shared2.borrow_mut().running = false;
            return;
        }
        frame(&shared2, now);
        if let Some(c) = cb2.borrow().as_ref() {
            let _ = window().request_animation_frame(c.as_ref().unchecked_ref());
        }
    }));
    let guard = cb.borrow();
    if let Some(c) = guard.as_ref() {
        let _ = window().request_animation_frame(c.as_ref().unchecked_ref());
    }
}

/// The Light scene: its panel and its picture. `seen` pauses the tracer
/// while another screen is shown; `shown` is the variant's luminaire; `env`
/// the page's language and appearance.
pub fn view(
    seen: Signal<bool>,
    shown: Shown,
    env: impl Fn() -> Env + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let shared: SharedRef = Rc::new(RefCell::new(Shared {
        viewer: Viewer::new(eulumdat_scene::viewer::Settings {
            overlay: false,
            ..Default::default()
        }),
        gpu: None,
        canvas: None,
        overlay: None,
        cpu_canvas: None,
        cpu: CpuTracer::new(),
        cpu_mode: false,
        cpu_budget: 20_000,
        cpu_tick: 0,
        running: false,
        active: false,
        last_time: 0.0,
        last_frame: 0.0,
        reinit_pending: false,
        drag: None,
        gpu_resets: 0,
        gpu_gone: false,
        sharp: 1.0,
    }));
    SCENE.with(|s| *s.borrow_mut() = Some(shared.clone()));
    let shared_sv = StoredValue::new_local(shared);
    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let overlay_ref = NodeRef::<leptos::html::Canvas>::new();
    let cpu_ref = NodeRef::<leptos::html::Canvas>::new();
    let webgpu = RwSignal::new(true);
    let load_state = RwSignal::new(LoadState::Idle);
    let status = RwSignal::new(Status::default());
    let gone = RwSignal::new(false);
    // the last scene of this browser comes back; else Balanced
    let touched = StoredValue::new(false);
    let settings = RwSignal::new(match last_settings() {
        Some(s) => {
            touched.set_value(true);
            s
        }
        None => {
            let mut s = SyncSettings::default();
            s.apply_quality("balanced");
            s
        }
    });
    let scene_name = RwSignal::new(String::new());

    // the variant's luminaire, whenever it changes
    Effect::new(move |_| {
        let Some((_, _, lum)) = shown.get() else {
            return;
        };
        // until a scene is chosen, the scene follows the luminaire (an
        // office light in the street looks wrong, and the other way round)
        if !touched.get_value() {
            let kind = lum.scene.unwrap_or_else(|| suggest_scene(&lum.ldt));
            if settings.with_untracked(|s| s.scene != scene_id(kind)) {
                settings.update(|s| *s = s.switched_to(kind));
            }
        }
        shared_sv.with_value(|sh| {
            if let Ok(mut s) = sh.try_borrow_mut() {
                s.viewer.load(&lum.name, lum.ldt.clone(), None);
                s.viewer.set_mesh(lum.mesh.clone());
            }
        });
    });

    // the panel's settings → the viewer; the compute choice stays here
    Effect::new(move |_| {
        let mut s = settings.get();
        s.overlay = false;
        s.active = true;
        let cpu = s.compute == "cpu" || !webgpu.get();
        shared_sv.with_value(|sh| {
            let Ok(mut sh) = sh.try_borrow_mut() else {
                return;
            };
            sh.viewer.apply_sync(&s);
            if sh.cpu_mode != cpu {
                sh.cpu_mode = cpu;
                // a fresh start on the other tracer
                sh.viewer.reset_token += 1;
                sh.viewer.probe_reset_token += 1;
            }
        });
    });

    // seen: the frame loop runs; the first time the GPU is started
    Effect::new(move |_| {
        let on = seen.get() && shown.with(Option::is_some);
        shared_sv.with_value(|sh| {
            sh.borrow_mut().active = on;
            if on {
                run_loop(sh.clone());
            }
        });
        if !on || load_state.get_untracked() != LoadState::Idle {
            return;
        }
        let (Some(canvas), Some(overlay), Some(cpu_canvas)) = (
            canvas_ref.get_untracked(),
            overlay_ref.get_untracked(),
            cpu_ref.get_untracked(),
        ) else {
            return;
        };
        let canvas: web_sys::HtmlCanvasElement = canvas.unchecked_into();
        let sh = shared_sv.get_value();
        {
            let mut s = sh.borrow_mut();
            s.canvas = Some(canvas.clone());
            s.overlay = Some(overlay.unchecked_into());
            s.cpu_canvas = Some(cpu_canvas.unchecked_into());
        }
        if !has_webgpu() {
            // no WebGPU: the CPU tracer carries the view
            webgpu.set(false);
            sh.borrow_mut().cpu_mode = true;
            load_state.set(LoadState::Running);
            run_loop(sh);
            return;
        }
        load_state.set(LoadState::Starting);
        wasm_bindgen_futures::spawn_local(async move {
            let started = if adapter_at_hand().await {
                init_gpu(canvas).await
            } else {
                Err("no WebGPU adapter".to_string())
            };
            match started {
                Ok(gpu) => sh.borrow_mut().gpu = Some(gpu),
                Err(e) => {
                    web_sys::console::warn_1(&format!("light scene: {e}, using the CPU").into());
                    webgpu.set(false);
                    sh.borrow_mut().cpu_mode = true;
                }
            }
            load_state.set(LoadState::Running);
            run_loop(sh);
        });
    });

    // the viewer's status for the panel, a few times a second; the frame
    // loop is started again when it died
    let seen_resets = StoredValue::new(0u32);
    Effect::new(move |_| {
        if load_state.get() != LoadState::Running {
            return;
        }
        let handle = set_interval_with_handle(
            move || {
                if !seen.get_untracked() {
                    return;
                }
                let now = window().performance().map(|p| p.now()).unwrap_or(0.0);
                shared_sv.with_value(|sh| {
                    let (st, stalled, resets, is_gone) = {
                        let Ok(s) = sh.try_borrow() else {
                            return;
                        };
                        (
                            s.viewer.status(),
                            s.active && s.last_frame > 0.0 && now - s.last_frame > 1500.0,
                            s.gpu_resets,
                            s.gpu_gone,
                        )
                    };
                    // after a GPU reset: down to Quick, so it does not
                    // happen again
                    if resets > seen_resets.get_value() {
                        seen_resets.set_value(resets);
                        settings.update(|s| s.apply_quality("quick"));
                    }
                    if is_gone && webgpu.get_untracked() {
                        webgpu.set(false);
                        gone.set(true);
                    }
                    status.set(st);
                    if stalled {
                        if let Ok(mut s) = sh.try_borrow_mut() {
                            s.running = false;
                            s.last_frame = now;
                        }
                        run_loop(sh.clone());
                    }
                });
            },
            std::time::Duration::from_millis(350),
        );
        if let Ok(h) = handle {
            on_cleanup(move || h.clear());
        }
    });

    // the camera on the picture
    let on_down = move |ev: web_sys::PointerEvent| {
        ev.prevent_default();
        let pan = ev.button() == 2 || ev.button() == 1 || ev.shift_key();
        shared_sv.with_value(|sh| {
            if let Ok(mut s) = sh.try_borrow_mut() {
                s.drag = Some((ev.client_x() as f32, ev.client_y() as f32, pan));
            }
        });
        if let Some(target) = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        {
            let _ = target.set_pointer_capture(ev.pointer_id());
        }
    };
    let on_move = move |ev: web_sys::PointerEvent| {
        shared_sv.with_value(|sh| {
            let Ok(mut s) = sh.try_borrow_mut() else {
                return;
            };
            let Some((lx, ly, pan)) = s.drag else {
                return;
            };
            let (x, y) = (ev.client_x() as f32, ev.client_y() as f32);
            s.drag = Some((x, y, pan));
            let css_h = s
                .canvas
                .as_ref()
                .map(|c| c.client_height() as f32)
                .unwrap_or(600.0);
            if pan {
                s.viewer.pan(x - lx, y - ly, css_h);
            } else {
                s.viewer.orbit(x - lx, y - ly);
            }
        });
    };
    let on_up = move |_ev: web_sys::PointerEvent| {
        shared_sv.with_value(|sh| {
            if let Ok(mut s) = sh.try_borrow_mut() {
                s.drag = None;
            }
        });
    };
    let on_wheel = move |ev: web_sys::WheelEvent| {
        ev.prevent_default();
        let dy = ev.delta_y() as f32 * if ev.delta_mode() == 1 { 40.0 } else { 1.0 };
        shared_sv.with_value(|sh| {
            if let Ok(mut s) = sh.try_borrow_mut() {
                s.viewer.zoom((-dy * 0.0015).clamp(-1.0, 1.0).exp());
            }
        });
    };

    // ---- the control panel: the shared screen
    let panel = ScreenHandle::new(
        untrack(env),
        LightScenePanel {
            s: settings.get_untracked(),
            gpu: webgpu.get_untracked(),
            ..Default::default()
        },
    );
    Effect::new({
        let panel = panel.clone();
        move |first: Option<()>| {
            let env = env();
            if first.is_some() {
                panel.set_env(env);
            }
        }
    });
    Effect::new({
        let panel = panel.clone();
        move |_| {
            let s = settings.get();
            panel.update(move |m| {
                if m.s != s {
                    m.s = s;
                }
            });
        }
    });
    Effect::new({
        let panel = panel.clone();
        move |_| {
            let (st, gpu) = (status.get(), webgpu.get());
            panel.update(move |m| {
                m.status = st;
                m.gpu = gpu;
            });
        }
    });
    panel.on_change(move |m: &LightScenePanel| {
        if m.scene_touched {
            touched.set_value(true);
        }
        if settings.with_untracked(|s| *s != m.s) {
            settings.set(m.s.clone());
            keep_settings(&m.s);
        }
        if scene_name.with_untracked(|n| *n != m.scene_name) {
            scene_name.set(m.scene_name.clone());
        }
    });
    panel.on_effect({
        let panel = panel.clone();
        move |effect| {
            let ShellEffect::Intent { name, .. } = effect else {
                return;
            };
            match name.as_str() {
                // (no projects here: the scene is kept in this browser)
                intent::SAVE_SCENE => {
                    keep_settings(&settings.get_untracked());
                    panel.update(|m| m.scene_saved = true);
                }
                intent::RESTART_TRACER => shared_sv.with_value(|sh| {
                    let lost = {
                        let Ok(mut s) = sh.try_borrow_mut() else {
                            return;
                        };
                        s.viewer.reset_token += 1;
                        s.viewer.probe_reset_token += 1;
                        s.running = false;
                        s.gpu.is_none()
                            || s.gpu
                                .as_ref()
                                .is_some_and(|g| g.lost.load(Ordering::Acquire))
                    };
                    if lost && webgpu.get_untracked() {
                        reinit_gpu(sh.clone());
                    }
                    run_loop(sh.clone());
                }),
                _ => {}
            }
        }
    });

    let t = move || env().locale.ui.light_scene.clone();
    view! {
        <div class="shell-scene" style:display=move || if seen.get() { "flex" } else { "none" }>
            <div class="shell-scene-panel">{panel.view()}</div>
            <div class="shell-scene-picture">
                <canvas
                    node_ref=canvas_ref
                    on:pointerdown=on_down
                    on:pointermove=on_move
                    on:pointerup=on_up
                    on:pointercancel=on_up
                    on:wheel=on_wheel
                    on:contextmenu=move |ev: web_sys::MouseEvent| ev.prevent_default()
                />
                <canvas
                    node_ref=cpu_ref
                    class="shell-scene-over"
                    style:display=move || {
                        if settings.with(|s| s.compute == "cpu") || !webgpu.get() {
                            "block"
                        } else {
                            "none"
                        }
                    }
                />
                <canvas node_ref=overlay_ref class="shell-scene-over" />
                {move || match (shown.with(Option::is_some), load_state.get()) {
                    (false, _) => view! {
                        <div class="shell-scene-cover">
                            {move || {
                                let env = env();
                                let open = doc_of(&env)
                                    .lock()
                                    .map(|d| d.open)
                                    .unwrap_or_default();
                                gldf_rs_app::screens::gldf::g(
                                    if open {
                                        "gldf.viewer.no_photometry"
                                    } else {
                                        "gldf.overview.no_file"
                                    },
                                    &env.lang,
                                )
                            }}
                        </div>
                    }
                    .into_any(),
                    (true, LoadState::Idle | LoadState::Starting) => view! {
                        <div class="shell-scene-cover">{move || t().starting}</div>
                    }
                    .into_any(),
                    (true, LoadState::Running) => view! {
                        <div class="shell-scene-progress">
                            <div style:width=move || {
                                let s = status.get();
                                let p = if s.max_samples > 0 {
                                    s.samples as f32 / s.max_samples as f32
                                } else {
                                    0.0
                                };
                                format!("{:.1}%", p.min(1.0) * 100.0)
                            }></div>
                        </div>
                        <div class="shell-scene-note shell-scene-left">
                            {move || {
                                let (s, tt) = (status.get(), t());
                                if settings.with(|x| x.mode == "points")
                                    && s.probe_max_samples > 0
                                    && s.probe_samples < s.probe_max_samples
                                {
                                    fill(&tt.measuring_points, &[("{n}", s.point_count.to_string())])
                                } else if s.max_samples > 0 && s.samples < s.max_samples {
                                    fill(
                                        &tt.refining,
                                        &[(
                                            "{pct}",
                                            format!(
                                                "{:.0}",
                                                100.0 * s.samples as f32 / s.max_samples as f32
                                            ),
                                        )],
                                    )
                                } else {
                                    tt.complete
                                }
                            }}
                        </div>
                        <div class="shell-scene-note shell-scene-middle">
                            {move || {
                                let tt = t();
                                match settings.with(|s| s.mode.clone()).as_str() {
                                    "isolux" => fill(
                                        &tt.hint_isolux,
                                        &[("{step}", format!("{:.0}", status.get().iso_step))],
                                    ),
                                    "points" => tt.hint_points,
                                    _ => tt.hint_render,
                                }
                            }}
                        </div>
                        {move || {
                            (!webgpu.get())
                                .then(|| {
                                    view! {
                                        <div class="shell-scene-note shell-scene-right">
                                            {move || {
                                                if gone.get() {
                                                    t().gpu_gone_note.to_string()
                                                } else if !window().is_secure_context() {
                                                    // (the usual reason: the page was opened
                                                    // by the machine's address in the network)
                                                    let at = window().location();
                                                    crate::i18n::ui::t(
                                                        "gldf.scene.insecure",
                                                        &env().lang,
                                                    )
                                                    .replace("{host}", &at.host().unwrap_or_default())
                                                    .replace("{port}", &at.port().unwrap_or_default())
                                                } else {
                                                    t().no_webgpu.to_string()
                                                }
                                            }}
                                        </div>
                                    }
                                })
                        }}
                    }
                    .into_any(),
                }}
            </div>
        </div>
    }
}
