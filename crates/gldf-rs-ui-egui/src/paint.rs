//! egui's output drawn with wgpu: into the window's surface (the app) or
//! into a picture off screen (pictures of screens, tests).

/// The GPU the app draws with.
pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// A device for `surface` (or any, off screen).
    pub fn new(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, String> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: surface,
            ..Default::default()
        }))
        .map_err(|e| format!("no GPU: {e}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("gldf-app"),
            ..Default::default()
        }))
        .map_err(|e| format!("no GPU device: {e}"))?;
        // wgpu's own handler panics; a GPU error must not take the app down
        device.on_uncaptured_error(std::sync::Arc::new(|e: wgpu::Error| {
            eprintln!("GPU error: {e}");
        }));
        Ok(Self {
            adapter,
            device,
            queue,
        })
    }
}

/// Draws egui's passes.
pub struct Painter {
    renderer: egui_wgpu::Renderer,
}

impl Painter {
    /// `format` is the target's (egui blends in gamma space: a format that
    /// is not sRGB-aware, `Rgba8Unorm` / `Bgra8Unorm`).
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        Self {
            renderer: egui_wgpu::Renderer::new(
                device,
                format,
                egui_wgpu::RendererOptions::default(),
            ),
        }
    }

    /// A texture of the app's own (the Light scene's picture) for egui to
    /// draw.
    pub fn register_texture(
        &mut self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
    ) -> egui::TextureId {
        self.renderer
            .register_native_texture(device, view, wgpu::FilterMode::Linear)
    }

    /// Another texture of the app's own under the same id (a new size).
    pub fn update_texture(
        &mut self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
        id: egui::TextureId,
    ) {
        self.renderer.update_egui_texture_from_wgpu_texture(
            device,
            view,
            wgpu::FilterMode::Linear,
            id,
        );
    }

    /// Draw one pass of egui into `view` (`size` in pixels).
    pub fn paint(
        &mut self,
        gpu: &Gpu,
        ctx: &egui::Context,
        mut output: egui::FullOutput,
        view: &wgpu::TextureView,
        size: [u32; 2],
    ) {
        let pixels_per_point = output.pixels_per_point;
        let jobs = ctx.tessellate(std::mem::take(&mut output.shapes), pixels_per_point);
        // new and changed textures first (taken: egui checks they were)
        let mut textures = std::mem::take(&mut output.textures_delta);
        for (id, deltas) in textures.set.drain() {
            for delta in &deltas {
                self.renderer
                    .update_texture(&gpu.device, &gpu.queue, id, delta);
            }
        }
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point,
        };
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("egui"),
            });
        let before =
            self.renderer
                .update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &screen);
        {
            let fill = egui::Rgba::from(ctx.global_style().visuals.panel_fill);
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // the target is not sRGB-aware: gamma-space values
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(egui::ecolor::gamma_from_linear(fill.r())),
                            g: f64::from(egui::ecolor::gamma_from_linear(fill.g())),
                            b: f64::from(egui::ecolor::gamma_from_linear(fill.b())),
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut pass = pass.forget_lifetime();
            self.renderer.render(&mut pass, &jobs, &screen);
        }
        gpu.queue
            .submit(before.into_iter().chain(Some(encoder.finish())));
        for id in textures.free.drain() {
            self.renderer.free_texture(&id);
        }
    }
}

/// egui drawn without a window: frame after frame into a texture, which
/// can be read back as a picture. One context for all frames, so textures
/// and what widgets remember live from one frame to the next (as in a
/// window). Needs a GPU (any, also a software one).
pub struct OffScreen {
    ctx: egui::Context,
    gpu: Gpu,
    painter: Painter,
    target: wgpu::Texture,
    view: wgpu::TextureView,
    size: egui::Vec2,
    pixels_per_point: f32,
    pixels: [u32; 2],
    frames: u64,
}

impl OffScreen {
    /// `size` in points; the picture has `size × pixels_per_point` pixels.
    pub fn new(size: egui::Vec2, pixels_per_point: f32, dark: bool) -> Result<Self, String> {
        let ctx = egui::Context::default();
        crate::setup(&ctx);
        ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        let gpu = Gpu::new(&wgpu::Instance::default(), None)?;
        let pixels = [
            (size.x * pixels_per_point).round().max(1.0) as u32,
            (size.y * pixels_per_point).round().max(1.0) as u32,
        ];
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: wgpu::Extent3d {
                width: pixels[0],
                height: pixels[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let painter = Painter::new(&gpu.device, format);
        Ok(Self {
            ctx,
            gpu,
            painter,
            target,
            view,
            size,
            pixels_per_point,
            pixels,
            frames: 0,
        })
    }

    pub fn ctx(&self) -> &egui::Context {
        &self.ctx
    }

    /// The GPU and the painter (the app's own drawing on them).
    pub fn gpu_painter(&mut self) -> (&Gpu, &mut Painter) {
        (&self.gpu, &mut self.painter)
    }

    /// One frame of `content` (a sixtieth of a second after the last).
    pub fn frame(&mut self, content: impl FnMut(&mut egui::Ui)) {
        self.frame_with(Vec::new(), content);
    }

    /// One frame with what the user did since the last (`events`).
    pub fn frame_with(&mut self, events: Vec<egui::Event>, mut content: impl FnMut(&mut egui::Ui)) {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            time: Some(self.frames as f64 / 60.0),
            events,
            ..Default::default()
        };
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(self.pixels_per_point);
        self.frames += 1;
        let output = self.ctx.run_ui(input, |ui| content(ui));
        self.painter
            .paint(&self.gpu, &self.ctx, output, &self.view, self.pixels);
    }

    /// The last frame as a picture.
    pub fn image(&self) -> Result<image::RgbaImage, String> {
        let [w, h] = self.pixels;
        let gpu = &self.gpu;
        // rows are padded to wgpu's alignment in the buffer
        let row = (w * 4).div_ceil(256) * 256;
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("picture readback"),
            size: u64::from(row) * u64::from(h),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        gpu.queue.submit(Some(encoder.finish()));
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        {
            let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
            for y in 0..h {
                let start = (y * row) as usize;
                pixels.extend_from_slice(&data[start..start + (w * 4) as usize]);
            }
        }
        buffer.unmap();
        image::RgbaImage::from_raw(w, h, pixels).ok_or_else(|| "no picture".to_string())
    }
}

/// `passes` frames of `content` at `size` points, the last one as a picture
/// (a layout needs a frame or two to settle).
pub fn picture(
    size: egui::Vec2,
    pixels_per_point: f32,
    dark: bool,
    passes: usize,
    mut content: impl FnMut(&mut egui::Ui),
) -> Result<image::RgbaImage, String> {
    let mut screen = OffScreen::new(size, pixels_per_point, dark)?;
    for _ in 0..passes.max(1) {
        screen.frame(&mut content);
    }
    screen.image()
}
