//! The `graphic` node in egui: a base picture (the screen's SVG as a
//! texture), what is drawn over it in the graphic's own world, handles to
//! drag and a camera.

use egui::{Color32, Pos2, Rect, Sense, Vec2};
use gldf_rs_ui::ui::node::*;
use gldf_rs_ui::ui::{EventKind, PointerPhase, UiEvent};

use super::{color_of, Walk};

/// How far in the camera goes (times the whole world).
const MAX_ZOOM: f64 = 24.0;
/// One press of a zoom button.
const ZOOM_STEP: f64 = 1.5;
/// The widest or highest a base picture is made (pixels).
const MAX_PICTURE: f32 = 4096.0;

/// A graphic's own state in this renderer.
#[derive(Default)]
pub(super) struct GraphicState {
    /// The part of the world that is shown (`None`: all of it).
    view: Option<[f64; 4]>,
    /// The handle being dragged: from the pointer to its centre (world),
    /// so it does not jump under the pointer.
    grip: Option<(String, [f64; 2])>,
    /// A drag on empty space that the screen takes is running.
    drawing: bool,
    /// The picture fills the window (⤢; Esc or ⤢ again leaves).
    full: bool,
}

/// What a graphic answers to: drags and clicks when it can be zoomed,
/// grabbed or drawn on, else only the pointer over it.
fn sense_of(node: &Node, p: &GraphicProps) -> Sense {
    let has_handles = p
        .overlay
        .iter()
        .any(|op| matches!(op, DrawOp::Handle { .. }));
    let has_camera = p.camera != Camera::None && node.enabled;
    if node.enabled && (has_camera || p.claims != Claims::None || has_handles) {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    }
}

/// `view` kept inside `world` (the world's shape, never larger).
fn held_in(world: [f64; 4], view: [f64; 4]) -> [f64; 4] {
    let w = view[2].min(world[2]);
    let h = w * world[3] / world[2];
    [
        view[0].clamp(world[0], world[0] + world[2] - w),
        view[1].clamp(world[1], world[1] + world[3] - h),
        w,
        h,
    ]
}

/// The camera as it stands for this world (all of it when the camera's
/// rectangle shows everything or is another world's).
fn current_view(world: [f64; 4], view: Option<[f64; 4]>) -> [f64; 4] {
    match view {
        Some(v) if v[2] > 0.0 && v[2] < world[2] * 0.999 => held_in(world, v),
        _ => world,
    }
}

/// The view `factor` times as wide (below 1: closer); the world point at
/// (`u`, `v`) of the picture (0–1) stays where it is. `None`: all of it.
fn zoomed(world: [f64; 4], view: [f64; 4], u: f64, v: f64, factor: f64) -> Option<[f64; 4]> {
    let w = (view[2] * factor).clamp(world[2] / MAX_ZOOM, world[2]);
    if w >= world[2] * 0.999 {
        return None;
    }
    let h = w * world[3] / world[2];
    let (px, py) = (view[0] + u * view[2], view[1] + v * view[3]);
    Some(held_in(world, [px - u * w, py - v * h, w, h]))
}

/// A small button drawn over the picture (it takes no room in the layout).
/// It is there to be pressed whether it is `shown` or not: it is drawn
/// while the pointer is on the picture or the picture is zoomed, so that
/// it hides nothing of a picture one only looks at.
fn tool(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    sign: &str,
    name: &str,
    enabled: bool,
    shown: bool,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    if !shown {
        return response.clicked();
    }
    let visuals = ui.style().interact(&response);
    let (fill, ink) = if enabled {
        (visuals.weak_bg_fill, visuals.text_color())
    } else {
        (
            ui.visuals().widgets.noninteractive.weak_bg_fill,
            ui.visuals().weak_text_color(),
        )
    };
    let painter = ui.painter();
    painter.rect(rect, 4.0, fill, visuals.bg_stroke, egui::StrokeKind::Inside);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        sign,
        egui::FontId::proportional(13.0),
        ink,
    );
    response.clicked()
}

/// The size a graphic is drawn in its place: the page's main picture (one
/// the plain wheel zooms) as large as the window lets it be, others as wide
/// as their place and at most as high as the screen asks.
fn place_size(ui: &egui::Ui, p: &GraphicProps) -> Vec2 {
    let world = p.world;
    let aspect = (world[2] / world[3]) as f32;
    let mut width = ui.available_width();
    if p.wheel {
        // (the bars above it and a margin stay in sight)
        let window = ui.ctx().content_rect().height();
        width = width.min(((window - 150.0).max(240.0)) * aspect);
    } else {
        width = width.min(900.0);
        if p.height > 0.0 {
            width = width.min(p.height * aspect);
        }
    }
    egui::vec2(width, width / aspect)
}

impl Walk<'_> {
    pub(super) fn graphic(&mut self, ui: &mut egui::Ui, node: &Node, p: &GraphicProps) {
        let world = p.world;
        if world[2] <= 0.0 || world[3] <= 0.0 {
            return;
        }
        let size = place_size(ui, p);
        if !self.graphics.get(&node.id).is_some_and(|s| s.full) {
            let (rect, response) = ui.allocate_exact_size(size, sense_of(node, p));
            self.draw_graphic(ui, node, p, rect, response);
            return;
        }
        // the picture fills the window: its place stays (the page does not
        // jump), it is drawn over everything, its shape kept
        ui.allocate_exact_size(size, Sense::hover());
        let window = ui.ctx().content_rect();
        let ctx = ui.ctx().clone();
        egui::Area::new(ui.scope_id().with(("full window", node.id.as_str())))
            .order(egui::Order::Foreground)
            .fixed_pos(window.min)
            .show(&ctx, |ui| {
                ui.painter()
                    .rect_filled(window, 0.0, ui.visuals().panel_fill);
                let room = window.shrink(16.0);
                let aspect = (world[2] / world[3]) as f32;
                let size = if room.width() / room.height() > aspect {
                    egui::vec2(room.height() * aspect, room.height())
                } else {
                    egui::vec2(room.width(), room.width() / aspect)
                };
                let rect = Rect::from_center_size(room.center(), size);
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    let (rect, response) = ui.allocate_exact_size(size, sense_of(node, p));
                    self.draw_graphic(ui, node, p, rect, response);
                });
            });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            if let Some(state) = self.graphics.get_mut(&node.id) {
                state.full = false;
            }
            ui.ctx().request_repaint();
        }
    }

    /// The graphic drawn in `rect` (its place, or the whole window).
    fn draw_graphic(
        &mut self,
        ui: &mut egui::Ui,
        node: &Node,
        p: &GraphicProps,
        rect: Rect,
        response: egui::Response,
    ) {
        let world = p.world;
        let has_handles = p
            .overlay
            .iter()
            .any(|op| matches!(op, DrawOp::Handle { .. }));
        let has_camera = p.camera != Camera::None && node.enabled;
        let interactive = node.enabled && (has_camera || p.claims != Claims::None || has_handles);
        if !p.alt.is_empty() {
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &p.alt));
        }
        // the pointer the screen asks for over its picture (a tool is on)
        if node.enabled && response.hovered() {
            let icon = match p.cursor.as_str() {
                "crosshair" => Some(egui::CursorIcon::Crosshair),
                "grab" => Some(egui::CursorIcon::Grab),
                "move" => Some(egui::CursorIcon::Move),
                "pointer" => Some(egui::CursorIcon::PointingHand),
                _ => None,
            };
            if let Some(icon) = icon {
                ui.ctx().set_cursor_icon(icon);
            }
        }
        let mut state = self.graphics.remove(&node.id).unwrap_or_default();
        let mut view = current_view(world, state.view);
        let mut camera_moved = false;

        // the camera: a pinch or ctrl + wheel (the plain wheel too when the
        // screen says the picture is its page's main thing)
        if has_camera {
            if let Some(pos) = response.hover_pos() {
                let (zoom, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta.y));
                let mut factor = 1.0 / f64::from(zoom);
                if p.wheel && zoom == 1.0 && scroll != 0.0 {
                    factor = (-f64::from(scroll) * 0.0015).exp();
                    // the page does not scroll with it
                    ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
                }
                if (factor - 1.0).abs() > 1e-6 {
                    let u = f64::from((pos.x - rect.left()) / rect.width());
                    let v = f64::from((pos.y - rect.top()) / rect.height());
                    state.view = zoomed(world, view, u, v, factor);
                    view = current_view(world, state.view);
                    camera_moved = true;
                }
            }
        }
        // a drag on empty space moves the zoomed picture (unless the screen
        // takes drags itself)
        let drawing = matches!(p.claims, Claims::Drag | Claims::All);
        if has_camera && !drawing && response.dragged() && view[2] < world[2] * 0.999 {
            let delta = response.drag_delta();
            let per_point = view[2] / f64::from(rect.width());
            let moved = [
                view[0] - f64::from(delta.x) * per_point,
                view[1] - f64::from(delta.y) * per_point,
                view[2],
                view[3],
            ];
            state.view = Some(held_in(world, moved));
            view = current_view(world, state.view);
        }
        if has_camera && !drawing && response.drag_stopped() {
            camera_moved = true;
        }

        let scale = f64::from(rect.width()) / view[2];
        let to_screen = |at: [f64; 2]| {
            egui::pos2(
                rect.left() + ((at[0] - view[0]) * scale) as f32,
                rect.top() + ((at[1] - view[1]) * scale) as f32,
            )
        };
        let to_world = |pos: Pos2| {
            [
                view[0] + f64::from(pos.x - rect.left()) / scale,
                view[1] + f64::from(pos.y - rect.top()) / scale,
            ]
        };

        // the base: made at the pixels it is shown in (finer when the
        // camera is close), the camera's part of it drawn
        if let Some(base) = &p.base {
            let zoom = (world[2] / view[2]) as f32;
            let ppp = ui.ctx().pixels_per_point();
            let longest = rect.width().max(rect.height()) * ppp;
            let fine: f32 = if zoom > 2.5 {
                4.0
            } else if zoom > 1.25 {
                2.0
            } else {
                1.0
            };
            let fine = fine.min((MAX_PICTURE / longest).max(1.0));
            let pixels = [
                (rect.width() * ppp * fine).round() as u32,
                (rect.height() * ppp * fine).round() as u32,
            ];
            let dark = ui.visuals().dark_mode;
            if let Some(texture) = self
                .pictures
                .get(ui.ctx(), self.session, base, pixels, dark)
            {
                let part = |x: f64, y: f64| {
                    egui::pos2(
                        ((x - world[0]) / world[2]) as f32,
                        ((y - world[1]) / world[3]) as f32,
                    )
                };
                let uv = Rect::from_min_max(
                    part(view[0], view[1]),
                    part(view[0] + view[2], view[1] + view[3]),
                );
                ui.painter_at(rect)
                    .image(texture.id(), rect, uv, Color32::WHITE);
            }
        }

        // what is drawn over the base, and the handles to grab
        let painter = ui.painter_at(rect);
        let text_color = ui.visuals().text_color();
        for op in &p.overlay {
            match op {
                DrawOp::Path {
                    points,
                    closed,
                    stroke,
                    fill,
                    width,
                    width_in,
                    dash,
                } => {
                    let mut screen: Vec<Pos2> = points.iter().map(|p| to_screen(*p)).collect();
                    if screen.len() < 2 {
                        continue;
                    }
                    let k = if *width_in == Space::Px { 1.0 } else { scale };
                    if *closed && !fill.is_empty() {
                        painter.add(filled(screen.clone(), color_of(fill, text_color)));
                    }
                    if stroke.is_empty() {
                        continue;
                    }
                    let line = egui::Stroke::new(
                        ((if *width > 0.0 { *width } else { 1.0 }) * k).max(0.5) as f32,
                        color_of(stroke, text_color),
                    );
                    if *closed {
                        screen.push(screen[0]);
                    }
                    match dash[..] {
                        [on, off, ..] if on > 0.0 && off > 0.0 => {
                            painter.extend(egui::Shape::dashed_line(
                                &screen,
                                line,
                                (on * k) as f32,
                                (off * k) as f32,
                            ));
                        }
                        _ => {
                            painter.add(egui::Shape::line(screen, line));
                        }
                    }
                }
                DrawOp::Circle {
                    at,
                    r,
                    r_in,
                    stroke,
                    fill,
                } => {
                    let radius = if *r_in == Space::Px {
                        *r as f32
                    } else {
                        (*r * scale) as f32
                    };
                    if !fill.is_empty() {
                        painter.circle_filled(to_screen(*at), radius, color_of(fill, text_color));
                    }
                    if !stroke.is_empty() {
                        painter.circle_stroke(
                            to_screen(*at),
                            radius,
                            egui::Stroke::new(1.0, color_of(stroke, text_color)),
                        );
                    }
                }
                DrawOp::Text {
                    at,
                    text,
                    size,
                    align,
                    color,
                } => {
                    let anchor = match align {
                        Align::Start => egui::Align2::LEFT_BOTTOM,
                        Align::Center => egui::Align2::CENTER_BOTTOM,
                        Align::End => egui::Align2::RIGHT_BOTTOM,
                    };
                    let font =
                        egui::FontId::proportional(if *size > 0.0 { *size as f32 } else { 11.0 });
                    painter.text(
                        to_screen(*at),
                        anchor,
                        text,
                        font,
                        color_of(color, text_color),
                    );
                }
                // a picture over the base: one of the screen's resources (a
                // picture named by a URL would have to be fetched: nothing
                // comes from the net here)
                DrawOp::Image {
                    rect: place,
                    resource,
                    opacity,
                    ..
                } => {
                    let Some(resource) = resource else {
                        continue;
                    };
                    let at = Rect::from_two_pos(
                        to_screen([place[0], place[1]]),
                        to_screen([place[0] + place[2], place[1] + place[3]]),
                    );
                    if !at.intersects(rect) {
                        continue;
                    }
                    let ppp = ui.ctx().pixels_per_point();
                    let pixels = [
                        ((at.width() * ppp).round().clamp(1.0, MAX_PICTURE)) as u32,
                        ((at.height() * ppp).round().clamp(1.0, MAX_PICTURE)) as u32,
                    ];
                    let dark = ui.visuals().dark_mode;
                    if let Some(texture) =
                        self.pictures
                            .get(ui.ctx(), self.session, resource, pixels, dark)
                    {
                        let seen = if *opacity > 0.0 && *opacity < 1.0 {
                            *opacity as f32
                        } else {
                            1.0
                        };
                        painter.image(
                            texture.id(),
                            at,
                            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE.gamma_multiply(seen),
                        );
                    }
                }
                DrawOp::Handle {
                    id,
                    at,
                    r,
                    label,
                    color,
                    draggable,
                    active,
                } => {
                    let radius = if *r > 0.0 { *r as f32 } else { 8.0 };
                    // a pointer needs more room than is drawn
                    let hit = Rect::from_center_size(
                        to_screen(*at),
                        Vec2::splat((radius * 2.0 + 12.0).max(20.0)),
                    );
                    let sense = if !node.enabled {
                        Sense::hover()
                    } else if *draggable {
                        Sense::click_and_drag()
                    } else {
                        Sense::click()
                    };
                    let handle =
                        ui.interact(hit, ui.scope_id().with(("handle", id.as_str())), sense);
                    let name = if label.is_empty() { id } else { label };
                    handle.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, node.enabled, name)
                    });
                    // where the user has it: the pointer and the grip
                    let grip = state
                        .grip
                        .as_ref()
                        .filter(|g| g.0 == *id)
                        .map_or([0.0, 0.0], |g| g.1);
                    let pointer = handle.interact_pointer_pos().map(to_world);
                    let held = pointer.map(|p| [p[0] + grip[0], p[1] + grip[1]]);
                    let mut event = None;
                    if handle.drag_started() {
                        // from where the press began (a drag is known as one
                        // only after the pointer has moved a little)
                        let pressed = ui
                            .input(|i| i.pointer.press_origin())
                            .map(to_world)
                            .or(pointer)
                            .unwrap_or(*at);
                        state.grip = Some((id.clone(), [at[0] - pressed[0], at[1] - pressed[1]]));
                        event = Some((PointerPhase::Down, *at));
                    } else if handle.drag_stopped() {
                        state.grip = None;
                        event = Some((PointerPhase::Up, held.unwrap_or(*at)));
                    } else if handle.dragged() {
                        if handle.drag_delta() != Vec2::ZERO {
                            event = held.map(|at| (PointerPhase::Move, at));
                        }
                    } else if handle.clicked() {
                        event = Some((PointerPhase::Tap, pointer.unwrap_or(*at)));
                    }
                    if let Some((phase, [x, y])) = event {
                        self.events.push(UiEvent::new(
                            &node.id,
                            EventKind::Handle {
                                handle: id.clone(),
                                phase,
                                x,
                                y,
                            },
                        ));
                    }
                    // drawn where the user has it while they do
                    let center = match held.filter(|_| handle.dragged() && state.grip.is_some()) {
                        Some(at) => to_screen(at),
                        None => to_screen(*at),
                    };
                    let fill = if color.is_empty() {
                        ui.visuals().selection.bg_fill
                    } else {
                        color_of(color, ui.visuals().selection.bg_fill)
                    };
                    painter.circle_filled(center, radius, fill);
                    painter.circle_stroke(
                        center,
                        radius,
                        egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(15, 23, 42, 205)),
                    );
                    if *active || handle.hovered() || handle.dragged() {
                        painter.circle_stroke(
                            center,
                            radius + 3.0,
                            egui::Stroke::new(1.5, Color32::from_rgb(245, 158, 11)),
                        );
                    }
                    if !label.is_empty() {
                        painter.text(
                            center,
                            egui::Align2::CENTER_CENTER,
                            label,
                            egui::FontId::proportional(radius * 1.1),
                            Color32::WHITE,
                        );
                    }
                }
            }
        }

        // empty space: the screen's own drag, a tap, a double tap
        if interactive {
            let at = response.interact_pointer_pos().map(to_world);
            let pointer = |phase, [x, y]: [f64; 2]| {
                UiEvent::new(
                    &node.id,
                    EventKind::Pointer {
                        phase,
                        x,
                        y,
                        px_per_unit: scale,
                        button: 0,
                        mods: 0,
                    },
                )
            };
            if drawing {
                if response.drag_started() {
                    state.drawing = true;
                    // from where the press began (a drag is known as one
                    // only after the pointer has moved a little)
                    let pressed = ui.input(|i| i.pointer.press_origin()).map(to_world).or(at);
                    self.events
                        .extend(pressed.map(|at| pointer(PointerPhase::Down, at)));
                    self.events
                        .extend(at.map(|at| pointer(PointerPhase::Move, at)));
                } else if response.drag_stopped() && state.drawing {
                    state.drawing = false;
                    self.events
                        .extend(at.map(|at| pointer(PointerPhase::Up, at)));
                } else if response.dragged() && response.drag_delta() != Vec2::ZERO {
                    self.events
                        .extend(at.map(|at| pointer(PointerPhase::Move, at)));
                }
            }
            if matches!(p.claims, Claims::Tap | Claims::All) && response.clicked() {
                self.events
                    .extend(at.map(|at| pointer(PointerPhase::Tap, at)));
                if response.double_clicked() {
                    self.events
                        .extend(at.map(|at| pointer(PointerPhase::DoubleTap, at)));
                }
            }
        }

        // the zoom buttons, over the picture's corner (drawn while the
        // pointer is on the picture, or while it is zoomed)
        if has_camera {
            let close = view[2] < world[2] * 0.999;
            // (always shown in the full window: the way back out)
            let shown = close || state.full || ui.rect_contains_pointer(rect);
            let full = if state.full {
                "Leave full window"
            } else {
                "Full window"
            };
            let tools = [
                ("in", "+", "Zoom in", true),
                ("out", "−", "Zoom out", close),
                ("reset", "↺", "Show all", close),
                ("full", "⤢", full, true),
            ];
            let n = tools.len();
            for (i, (key, sign, name, enabled)) in tools.into_iter().enumerate() {
                let corner =
                    egui::pos2(rect.right() - 6.0 - (n - i) as f32 * 24.0, rect.top() + 6.0);
                let button = Rect::from_min_size(corner, egui::vec2(22.0, 20.0));
                let id = ui.scope_id().with(("camera", key));
                if tool(ui, button, id, sign, name, enabled, shown) {
                    match key {
                        "full" => state.full = !state.full,
                        "in" => state.view = zoomed(world, view, 0.5, 0.5, 1.0 / ZOOM_STEP),
                        "out" => state.view = zoomed(world, view, 0.5, 0.5, ZOOM_STEP),
                        _ => state.view = None,
                    }
                    camera_moved = true;
                }
            }
        }
        // the screen is told where the camera stands when it asked to be
        if camera_moved && p.camera == Camera::PanZoom {
            let view = current_view(world, state.view);
            self.events.push(UiEvent::new(
                &node.id,
                EventKind::Camera {
                    world: view,
                    px_per_unit: f64::from(rect.width()) / view[2],
                },
            ));
        }
        if camera_moved {
            ui.ctx().request_repaint();
        }
        self.graphics.insert(node.id.clone(), state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_stays_in_its_world() {
        let world = [-2.0, -1.0, 20.0, 16.0];
        assert_eq!(current_view(world, None), world);
        assert_eq!(current_view(world, Some([0.0, 0.0, 40.0, 32.0])), world);
        // twice as close about a point: the point stays where it is
        let (u, v) = (0.25, 0.75);
        let close = zoomed(world, world, u, v, 0.5).expect("closer");
        assert!((close[2] - 10.0).abs() < 1e-9 && (close[3] - 8.0).abs() < 1e-9);
        let before = [world[0] + u * world[2], world[1] + v * world[3]];
        let after = [close[0] + u * close[2], close[1] + v * close[3]];
        assert!((before[0] - after[0]).abs() < 1e-9 && (before[1] - after[1]).abs() < 1e-9);
        // out again: all of it; never closer than the limit, never outside
        assert_eq!(zoomed(world, close, 0.5, 0.5, 2.0), None);
        let nearest = zoomed(world, close, 0.5, 0.5, 1e-6).expect("as close as it goes");
        assert!((nearest[2] - world[2] / MAX_ZOOM).abs() < 1e-9);
        let far = held_in(world, [100.0, 100.0, 10.0, 8.0]);
        assert!((far[0] + far[2] - 18.0).abs() < 1e-9 && (far[1] + far[3] - 15.0).abs() < 1e-9);
    }
}

/// A closed outline filled: egui fills convex polygons only (an L-shaped
/// room came out with a triangle over its neighbour), so other outlines are
/// cut into triangles first.
fn filled(points: Vec<Pos2>, color: egui::Color32) -> egui::Shape {
    if is_convex(&points) {
        return egui::Shape::convex_polygon(points, color, egui::Stroke::NONE);
    }
    let mut mesh = egui::Mesh::default();
    for p in &points {
        mesh.colored_vertex(*p, color);
    }
    for [a, b, c] in triangles(&points) {
        mesh.add_triangle(a as u32, b as u32, c as u32);
    }
    egui::Shape::mesh(mesh)
}

fn cross(a: Pos2, b: Pos2, c: Pos2) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn is_convex(p: &[Pos2]) -> bool {
    let n = p.len();
    let mut sign = 0.0f32;
    for i in 0..n {
        let turn = cross(p[i], p[(i + 1) % n], p[(i + 2) % n]);
        if turn.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = turn.signum();
        } else if turn.signum() != sign {
            return false;
        }
    }
    true
}

/// A simple polygon cut into triangles (ear clipping).
fn triangles(p: &[Pos2]) -> Vec<[usize; 3]> {
    let n = p.len();
    if n < 3 {
        return Vec::new();
    }
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    let turning = area.signum();
    let inside = |q: Pos2, a: Pos2, b: Pos2, c: Pos2| {
        let (d1, d2, d3) = (cross(a, b, q), cross(b, c, q), cross(c, a, q));
        let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
        let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
        !(has_neg && has_pos)
    };
    let mut left: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    while left.len() > 3 {
        let m = left.len();
        let mut cut = false;
        for i in 0..m {
            let (ia, ib, ic) = (left[(i + m - 1) % m], left[i], left[(i + 1) % m]);
            let (a, b, c) = (p[ia], p[ib], p[ic]);
            let turn = cross(a, b, c);
            // a point on a straight edge: dropped, no triangle
            if turn.abs() < 1e-6 {
                left.remove(i);
                cut = true;
                break;
            }
            if turn.signum() != turning {
                continue;
            }
            let blocked = left.iter().any(|&j| {
                j != ia
                    && j != ib
                    && j != ic
                    && p[j] != a
                    && p[j] != b
                    && p[j] != c
                    && inside(p[j], a, b, c)
            });
            if blocked {
                continue;
            }
            out.push([ia, ib, ic]);
            left.remove(i);
            cut = true;
            break;
        }
        if !cut {
            break;
        }
    }
    if left.len() == 3 {
        out.push([left[0], left[1], left[2]]);
    }
    out
}

#[cfg(test)]
mod fill_tests {
    use super::*;

    #[test]
    fn an_l_shaped_outline_is_cut_into_its_own_triangles() {
        // an L: 6 corners, its notch at the top right
        let l = [
            (0.0, 0.0),
            (4.0, 0.0),
            (4.0, 2.0),
            (6.0, 2.0),
            (6.0, 6.0),
            (0.0, 6.0),
        ]
        .map(|(x, y)| Pos2::new(x, y));
        assert!(!is_convex(&l));
        let t = triangles(&l);
        assert_eq!(t.len(), 4);
        let area: f32 = t
            .iter()
            .map(|[a, b, c]| cross(l[*a], l[*b], l[*c]).abs() / 2.0)
            .sum();
        assert!((area - 32.0).abs() < 1e-4, "{area}");
        // a rectangle is convex: one polygon
        assert!(is_convex(
            &l[..0]
                .iter()
                .copied()
                .chain([
                    Pos2::ZERO,
                    Pos2::new(1.0, 0.0),
                    Pos2::new(1.0, 1.0),
                    Pos2::new(0.0, 1.0)
                ])
                .collect::<Vec<_>>()
        ));
    }
}
