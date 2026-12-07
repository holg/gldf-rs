//! The Light scene in the desktop app: the same viewer
//! (`eulumdat_scene::viewer`) and path tracer (`eulumdat_rt::lightscene`)
//! as the web app, tracing into a texture on egui's own wgpu device, shown
//! beside the shared panel `light-scene-panel` and under the 3D view's
//! panel (`gldf-3d-panel`), which says the variant.
//!
//! The panel's settings go to the viewer after each of its events, the
//! viewer's status goes to the panel a few times a second. A pass is traced
//! once per frame (`trace`, after the window's frame was drawn: the next
//! frame shows it), and frames keep coming until the picture has all its
//! samples.
//!
//! (Candelabra's desktop app's, lit by a GLDF variant.)

use std::time::{Duration, Instant};

use eulumdat_rt::lightscene::SceneRenderer;
use eulumdat_scene::scene::{suggest_scene, SceneKind};
use eulumdat_scene::sync::{scene_id, SyncSettings};
use eulumdat_scene::viewer::{Quality, Settings, ViewMode, Viewer};
use gldf_rs_app::screens::gldf::doc_of;
use gldf_rs_app::screens::gldf3d::scene_luminaire;
use gldf_rs_app::screens::light_scene::{intent, LightScenePanel};
use gldf_rs_app::ui::{Effect, Env};

use crate::paint::{Gpu, Painter};
use crate::screen::ScreenUi;

/// The traced picture's texture: sRGB, so the tracer's linear output is
/// encoded on write and egui reads it back as it is meant.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// How often the panel hears of the viewer's status.
const STATUS_EVERY: Duration = Duration::from_millis(300);

/// Width of the panel beside the picture (points).
const PANEL_WIDTH: f32 = 340.0;

/// The most picture points per point the viewer draws by itself
/// (`eulumdat_scene::viewer`'s `MAX_PIXEL_RATIO`), and the most pixels of
/// a picture at the quality "High" standing still (see `trace`).
const VIEWER_PIXEL_RATIO: f32 = 1.25;
const SHARP_MAX_PIXELS: f32 = 4.2e6;

struct Target {
    view: wgpu::TextureView,
    size: [u32; 2],
    id: egui::TextureId,
}

/// The Light scene: the viewer, its tracer and texture, the shared panel.
pub struct LightSceneTool {
    viewer: Viewer,
    sync: SyncSettings,
    pub panel: ScreenUi,
    renderer: Option<SceneRenderer>,
    target: Option<Target>,
    ies_uploaded: Option<u64>,
    /// The picture's size in points and its pixels per point, as laid out.
    wanted: (f32, f32, f32),
    /// The document's revision and the variant the viewer shows.
    shown: Option<(u64, usize)>,
    /// A scene was chosen in the panel (till then it follows the luminaire).
    touched: bool,
    /// What the picture's size is asked larger by at "High" (see `trace`).
    sharp: f32,
    /// What the viewer usually draws at most (its own cap).
    usual_pixels: f32,
    status_sent: Option<Instant>,
    last: Option<Instant>,
}

impl LightSceneTool {
    pub fn new(env: &Env) -> Self {
        let mut viewer = Viewer::new(Settings::default());
        let mut sync = SyncSettings::for_scene(SceneKind::Office);
        // native shells start on High (the web on Balanced)
        sync.apply_quality("high");
        viewer.apply_sync(&sync);
        let usual_pixels = viewer.max_pixels;
        let panel = ScreenUi::with_model(
            env.clone(),
            LightScenePanel {
                s: sync.clone(),
                status: viewer.status(),
                gpu: true,
                ..Default::default()
            },
        );
        Self {
            viewer,
            sync,
            panel,
            renderer: None,
            target: None,
            ies_uploaded: None,
            wanted: (800.0, 600.0, 2.0),
            shown: None,
            touched: false,
            sharp: 1.0,
            usual_pixels,
            status_sent: None,
            last: None,
        }
    }

    /// The panel's language and look.
    pub fn set_env(&mut self, env: Env) {
        self.panel.set_env(env);
    }

    /// The scene shows variant `variant` of the app's GLDF document (made
    /// again only when the document or the variant changed). False when
    /// there is nothing to show (no product, a variant without light).
    pub fn follow(&mut self, env: &Env, variant: usize) -> bool {
        let doc = doc_of(env);
        let doc = doc.lock().unwrap_or_else(|e| e.into_inner());
        if !doc.open {
            self.shown = None;
            return false;
        }
        if self.shown == Some((doc.rev, variant)) {
            return true;
        }
        let Some(lum) = scene_luminaire(&doc.state, variant) else {
            self.shown = None;
            return false;
        };
        self.shown = Some((doc.rev, variant));
        // until a scene is chosen, the scene follows the luminaire (an
        // office light in the street looks wrong, and the other way round)
        if !self.touched {
            let kind = lum.scene.unwrap_or_else(|| suggest_scene(&lum.ldt));
            if self.sync.scene != scene_id(kind) {
                let sync = self.sync.switched_to(kind);
                self.viewer.apply_sync(&sync);
                self.sync = sync.clone();
                self.panel.update::<LightScenePanel>(|m| m.s = sync);
            }
        }
        self.viewer.load(&lum.name, lum.ldt.clone(), None);
        self.viewer.set_mesh(lum.mesh.clone());
        true
    }

    /// The panel's settings to the viewer (after its events), and what the
    /// panel asked of its host.
    fn follow_panel(&mut self) {
        let read = self
            .panel
            .model(|m: &LightScenePanel| (m.s.clone(), m.scene_touched));
        if let Some((s, touched)) = read {
            self.touched |= touched;
            if s != self.sync {
                self.viewer.apply_sync(&s);
                self.sync = s;
            }
        }
        for effect in self.panel.take_effects() {
            if let Effect::Intent { name, .. } = effect {
                if name == intent::RESTART_TRACER {
                    self.viewer.reset_token += 1;
                    self.viewer.probe_reset_token += 1;
                }
            }
        }
    }

    /// The picture with the panel beside it, in what is left of `ui`.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        // the panel left, the picture right (each its own rectangle)
        let full = ui.available_rect_before_wrap();
        let split = (full.left() + PANEL_WIDTH).min(full.right() - 64.0);
        let side = egui::Rect::from_min_max(full.min, egui::pos2(split, full.bottom()));
        let rect = egui::Rect::from_min_max(egui::pos2(split + 8.0, full.top()), full.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(side), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("light_scene_panel")
                .auto_shrink([false, false])
                .show(ui, |ui| self.panel.show(ui));
        });
        self.follow_panel();
        let ppp = ui.ctx().pixels_per_point();
        self.wanted = (rect.width().max(64.0), rect.height().max(64.0), ppp);
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        match &self.target {
            Some(t) => {
                ui.painter().image(
                    t.id,
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
            None => {
                ui.painter()
                    .rect_filled(rect, 0.0, egui::Color32::from_gray(20));
            }
        }
        // drag turns the camera, a right drag (or shift) moves it, the
        // wheel and a pinch zoom
        if response.dragged() {
            let d = response.drag_delta();
            let pan = response.dragged_by(egui::PointerButton::Secondary)
                || ui.input(|i| i.modifiers.shift);
            if pan {
                self.viewer.pan(d.x, d.y, rect.height());
            } else {
                self.viewer.orbit(d.x, d.y);
            }
        }
        if response.hovered() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            if scroll != 0.0 {
                self.viewer.zoom(1.003_f32.powf(scroll));
            }
            if zoom != 1.0 {
                self.viewer.zoom(zoom);
            }
        }
        // the measurement points with their values
        if self.viewer.settings.mode == ViewMode::Points {
            let painter = ui.painter_at(rect);
            for p in self.viewer.overlay(rect.width(), rect.height()) {
                let at = rect.min + egui::vec2(p.x, p.y);
                let [r, g, b] = p.color;
                let fill = egui::Color32::from_rgba_unmultiplied(
                    (r * 255.0) as u8,
                    (g * 255.0) as u8,
                    (b * 255.0) as u8,
                    237,
                );
                let stroke = egui::Stroke::new(1.0, egui::Color32::from_black_alpha(180));
                match &p.text {
                    None => {
                        painter.circle(at, p.radius, fill, stroke);
                    }
                    Some(text) => {
                        let r = egui::Rect::from_center_size(at, egui::vec2(2.0 * p.radius, 15.0));
                        painter.rect(r, 7.5, fill, stroke, egui::StrokeKind::Middle);
                        painter.text(
                            at,
                            egui::Align2::CENTER_CENTER,
                            text,
                            egui::FontId::proportional(10.5),
                            if p.light_text {
                                egui::Color32::from_rgb(0xf5, 0xf7, 0xfa)
                            } else {
                                egui::Color32::from_rgb(0x0d, 0x0d, 0x10)
                            },
                        );
                    }
                }
            }
        }
        // how far the picture is
        let s = self.viewer.status();
        let line = format!("{} · {}/{}", s.name, s.samples, s.max_samples);
        ui.painter().text(
            rect.left_bottom() + egui::vec2(10.0, -10.0),
            egui::Align2::LEFT_BOTTOM,
            line,
            egui::FontId::proportional(12.0),
            egui::Color32::from_white_alpha(220),
        );
        // frames go on while the picture fills, or the camera glides
        if s.samples < s.max_samples || self.viewer.interacting() {
            ui.ctx().request_repaint();
        }
    }

    /// One pass of the tracer into the texture (on egui's device).
    pub fn trace(&mut self, gpu: &Gpu, painter: &mut Painter) {
        let (w, h, ppp) = self.wanted;
        let now = Instant::now();
        let dt = self
            .last
            .map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32());
        self.last = Some(now);
        // as the web: slow frames lower the traced resolution, the traced
        // size follows the quality in effect …
        self.viewer.note_frame_time(dt * 1000.0);
        // … but the viewer draws at most 1.25 picture points per point, and
        // fewer after slow frames (never more again): on a dense screen the
        // picture stays soft at every quality. At "High", while nothing
        // moves, the picture gathers anyway and its sharpness is what is
        // asked for: there it is drawn at the screen's own points.
        let sharp = ppp > VIEWER_PIXEL_RATIO && self.viewer.effective_quality() == Quality::High;
        if sharp {
            self.viewer.max_pixels = SHARP_MAX_PIXELS;
            let wanted = (w * ppp.min(2.0)).min((SHARP_MAX_PIXELS * w / h).sqrt());
            let ask = wanted / (w * VIEWER_PIXEL_RATIO) * self.sharp;
            self.viewer.resize(w * ask, h * ask, ppp);
            // (what the viewer took off after slow frames is asked for again)
            let got = self.viewer.size.x as f32;
            if got < wanted * 0.97 && self.sharp < 2.0 {
                self.sharp = (self.sharp * wanted / got.max(1.0)).min(2.0);
            }
        } else {
            self.viewer.max_pixels = self.usual_pixels;
            self.viewer.resize(w, h, ppp);
        }
        // the texture is as large as the viewer traces
        let pixels = [self.viewer.size.x.max(1), self.viewer.size.y.max(1)];
        let renderer = self
            .renderer
            .get_or_insert_with(|| SceneRenderer::new(&gpu.device, FORMAT));
        if self.target.as_ref().map(|t| t.size) != Some(pixels) {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("light scene"),
                size: wgpu::Extent3d {
                    width: pixels[0],
                    height: pixels[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let id = match &self.target {
                Some(t) => {
                    painter.update_texture(&gpu.device, &view, t.id);
                    t.id
                }
                None => painter.register_texture(&gpu.device, &view),
            };
            self.target = Some(Target {
                view,
                size: pixels,
                id,
            });
        }
        let Some(target) = &self.target else {
            return;
        };
        self.viewer.update(dt.min(0.1));
        let input = self.viewer.frame_input();
        let table = (self.ies_uploaded != Some(input.ies_version))
            .then(|| self.viewer.ies_table().cloned())
            .flatten();
        renderer.render(
            &gpu.device,
            &gpu.queue,
            &input,
            table.as_ref(),
            &target.view,
        );
        if table.is_some() {
            self.ies_uploaded = Some(input.ies_version);
        }
        if let Some(values) = renderer.take_probe_values(&gpu.device) {
            self.viewer.probe_values = values;
        }
        self.viewer.samples = renderer.samples();
        self.viewer.probe_samples = renderer.probe_samples();
        // the panel hears of the status a few times a second
        if self.status_sent.is_none_or(|t| t.elapsed() >= STATUS_EVERY) {
            self.status_sent = Some(Instant::now());
            let status = self.viewer.status();
            self.panel.update::<LightScenePanel>(|m| m.status = status);
        }
    }

    /// The traced picture has all its samples.
    pub fn converged(&self) -> bool {
        let s = self.viewer.status();
        s.samples >= s.max_samples
    }
}
