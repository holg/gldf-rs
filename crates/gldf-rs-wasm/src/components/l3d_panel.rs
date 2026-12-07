//! L3D 3D viewer: the model as a picture that turns.
//!
//! The picture is drawn in software (`gldf_rs_app::l3d_render`, over
//! eulumdat-scene's mesh of the `.l3d`: the same drawing as the shared
//! screens' File Viewer), onto a 2D canvas. Drag to turn, scroll to zoom.
//! No WebGL, no GPU.

use std::sync::Arc;

use gldf_rs_app::l3d_render::{self, Colours, Model, View};
use leptos::prelude::*;
use wasm_bindgen::JsCast;

#[component]
pub fn L3dPanel(
    /// Raw `.l3d` bytes.
    bytes: Vec<u8>,
    /// Logical CSS width.
    #[prop(default = 600)]
    width: u32,
    /// Logical CSS height.
    #[prop(default = 600)]
    height: u32,
) -> impl IntoView {
    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let model: Option<Arc<Model>> = l3d_render::model(&bytes).map(Arc::new);
    let has_model = model.is_some();
    let model = StoredValue::new(model);
    let view = RwSignal::new(View::default());
    let drag = StoredValue::new(None::<(f32, f32, View)>);

    // the picture, whenever the view changes
    Effect::new(move |_| {
        let seen = view.get();
        let Some(canvas) = canvas_ref.get() else {
            return;
        };
        let canvas: web_sys::HtmlCanvasElement = canvas.unchecked_into();
        let Some(model) = model.get_value() else {
            return;
        };
        let rgba = l3d_render::render(&model, seen, (width, height), Colours::default());
        let Some(ctx) = canvas
            .get_context("2d")
            .ok()
            .flatten()
            .and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok())
        else {
            return;
        };
        if let Ok(image) = web_sys::ImageData::new_with_u8_clamped_array_and_sh(
            wasm_bindgen::Clamped(&rgba),
            width,
            height,
        ) {
            #[cfg(web_sys_unstable_apis)]
            let _ = ctx.put_image_data(&image, 0, 0);
            #[cfg(not(web_sys_unstable_apis))]
            let _ = ctx.put_image_data(&image, 0.0, 0.0);
        }
    });

    let on_down = move |e: web_sys::PointerEvent| {
        drag.set_value(Some((
            e.client_x() as f32,
            e.client_y() as f32,
            view.get_untracked(),
        )));
        if let Some(target) = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        {
            let _ = target.set_pointer_capture(e.pointer_id());
        }
    };
    let on_move = move |e: web_sys::PointerEvent| {
        if let Some((x, y, start)) = drag.get_value() {
            view.set(start.dragged(e.client_x() as f32 - x, e.client_y() as f32 - y));
        }
    };
    let on_up = move |_: web_sys::PointerEvent| drag.set_value(None);
    let on_wheel = move |e: web_sys::WheelEvent| {
        e.prevent_default();
        let by = (-(e.delta_y() as f32) * 0.0015).clamp(-1.0, 1.0).exp();
        view.update(|v| v.zoom = (v.zoom * by).clamp(0.2, 8.0));
    };

    let canvas_style = format!(
        "width: {}px; height: {}px; max-width: 100%; cursor: grab; touch-action: none;",
        width, height
    );

    view! {
        <div class="l3d-viewer">
            <canvas
                node_ref=canvas_ref
                width=width.to_string()
                height=height.to_string()
                style=canvas_style
                on:pointerdown=on_down
                on:pointermove=on_move
                on:pointerup=on_up
                on:pointercancel=on_up
                on:wheel=on_wheel
            />
            <p style="font-size: 12px; color: var(--text-tertiary); margin-top: 8px;">
                {if has_model {
                    "Drag to rotate • Scroll to zoom"
                } else {
                    "This file holds no 3D model."
                }}
            </p>
        </div>
    }
}
