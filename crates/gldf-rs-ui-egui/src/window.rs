//! A window and its event loop for an app made of egui: winit for the
//! window, wgpu for the picture, no eframe.

use std::sync::Arc;

use crate::paint::{Gpu, Painter};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

/// What the window shows.
pub trait WindowApp {
    /// The whole window, each frame.
    fn ui(&mut self, ui: &mut egui::Ui);
    /// After a frame was drawn: what the app draws with the GPU itself (a
    /// path tracer's next pass).
    fn after_frame(&mut self, gpu: &Gpu, painter: &mut Painter) {
        let _ = (gpu, painter);
    }
    /// The appearance to start in, unless the options name one.
    fn theme(&self) -> egui::ThemePreference {
        egui::ThemePreference::System
    }
    /// How many nodes its screen has (said after a timed run).
    fn node_count(&self) -> usize {
        0
    }
}

/// How the window starts.
pub struct WindowOptions {
    pub title: String,
    /// Its size in points.
    pub size: (f32, f32),
    /// Dark or light, else the app's own choice ([`WindowApp::theme`]).
    pub dark: Option<bool>,
    /// Close the window after this long (s) and say what was drawn.
    pub seconds: Option<f64>,
}

impl WindowOptions {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            size: (1100.0, 800.0),
            dark: None,
            seconds: None,
        }
    }
}

/// Days since 1970-01-01 as `YYYY-MM-DD` (UTC).
pub fn date_of(days: i64) -> String {
    // civil-from-days (H. Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Today as `YYYY-MM-DD` (UTC), for a screen's environment.
pub fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    date_of(secs.div_euclid(86_400))
}

/// The window, its surface and what draws into it.
struct Running {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    painter: Painter,
    ctx: egui::Context,
    input: egui_winit::State,
    /// When egui wants its next frame.
    next_frame: Option<std::time::Instant>,
    started: std::time::Instant,
    frames: u64,
}

struct Shell<'a, A: WindowApp> {
    options: WindowOptions,
    app: &'a mut A,
    running: Option<Running>,
}

impl<A: WindowApp> Shell<'_, A> {
    fn start(&mut self, event_loop: &ActiveEventLoop) -> Result<Running, String> {
        let attributes = Window::default_attributes()
            .with_title(&self.options.title)
            .with_inner_size(winit::dpi::LogicalSize::new(
                f64::from(self.options.size.0),
                f64::from(self.options.size.1),
            ));
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|e| e.to_string())?,
        );
        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let gpu = Gpu::new(&instance, Some(&surface))?;
        let size = window.inner_size();
        let caps = surface.get_capabilities(&gpu.adapter);
        // egui blends in gamma space: a format that is not sRGB-aware
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&gpu.device, &config);
        let ctx = egui::Context::default();
        crate::setup(&ctx);
        match self.options.dark {
            Some(dark) => ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            }),
            // the appearance kept
            None => ctx.set_theme(self.app.theme()),
        }
        let input = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(gpu.device.limits().max_texture_dimension_2d as usize),
        );
        let painter = Painter::new(&gpu.device, format);
        Ok(Running {
            window,
            surface,
            config,
            gpu,
            painter,
            ctx,
            input,
            next_frame: None,
            started: std::time::Instant::now(),
            frames: 0,
        })
    }

    fn frame(&mut self) {
        let Some(r) = &mut self.running else {
            return;
        };
        let texture = match r.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                r.surface.configure(&r.gpu.device, &r.config);
                r.window.request_redraw();
                return;
            }
            _ => return,
        };
        let view = texture.texture.create_view(&Default::default());
        let raw = r.input.take_egui_input(&r.window);
        let app = &mut *self.app;
        let mut output = r.ctx.run_ui(raw, |ui| app.ui(ui));
        r.input
            .handle_platform_output(&r.window, std::mem::take(&mut output.platform_output));
        // when egui wants to draw again (an animation, a timer)
        let delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.repaint_delay);
        r.next_frame = delay.and_then(|d| std::time::Instant::now().checked_add(d));
        r.painter.paint(
            &r.gpu,
            &r.ctx,
            output,
            &view,
            [r.config.width, r.config.height],
        );
        r.gpu.queue.present(texture);
        // (what the app draws with the GPU itself: the next frame shows it)
        self.app.after_frame(&r.gpu, &mut r.painter);
        r.frames += 1;
    }
}

impl<A: WindowApp> ApplicationHandler for Shell<'_, A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        match self.start(event_loop) {
            Ok(running) => {
                running.window.request_redraw();
                self.running = Some(running);
            }
            Err(error) => {
                eprintln!("{} cannot start: {error}", self.options.title);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let _ = id;
        let Some(r) = &mut self.running else {
            return;
        };
        let response = r.input.on_window_event(&r.window, &event);
        // (a redraw is no reason for the next one: egui says when it wants it)
        if response.repaint && !matches!(event, WindowEvent::RedrawRequested) {
            r.window.request_redraw();
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                r.config.width = size.width.max(1);
                r.config.height = size.height.max(1);
                r.surface.configure(&r.gpu.device, &r.config);
                r.window.request_redraw();
            }
            WindowEvent::RedrawRequested => self.frame(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(r) = &mut self.running else {
            return;
        };
        // a timed run (a check that the window draws)
        let mut until = None;
        if let Some(seconds) = self.options.seconds {
            let end = r.started + std::time::Duration::from_secs_f64(seconds);
            if end <= std::time::Instant::now() {
                let size = r.window.inner_size();
                println!(
                    "{} frames in {:.1} s, {}x{} px, {} nodes",
                    r.frames,
                    r.started.elapsed().as_secs_f64(),
                    size.width,
                    size.height,
                    self.app.node_count()
                );
                event_loop.exit();
                return;
            }
            until = Some(end);
        }
        let wake = |at: std::time::Instant| until.map_or(at, |end: std::time::Instant| end.min(at));
        match r.next_frame {
            Some(at) if at <= std::time::Instant::now() => {
                r.next_frame = None;
                r.window.request_redraw();
            }
            Some(at) => event_loop.set_control_flow(ControlFlow::WaitUntil(wake(at))),
            None => match until {
                Some(end) => event_loop.set_control_flow(ControlFlow::WaitUntil(end)),
                None => event_loop.set_control_flow(ControlFlow::Wait),
            },
        }
    }
}

/// Show `app` in a window until it is closed.
pub fn run_window<A: WindowApp>(options: WindowOptions, app: &mut A) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    let mut shell = Shell {
        options,
        app,
        running: None,
    };
    event_loop.run_app(&mut shell).map_err(|e| e.to_string())
}
