//! The `graphic` node on the web: a base picture, what is drawn over it,
//! handles to grab, and a camera.
//!
//! The base is the screen's SVG as it is (inline: the browser draws it sharp
//! at any zoom). Over it lie an `<svg>` for what is sized in the graphic's
//! world (paths, world-sized circles, pictures) and a layer of positioned
//! elements for what keeps its size on the screen (handles, texts,
//! pixel-sized dots). Nothing in the overlay listens: pointer input arrives
//! at the screen's root, and which handle it meant is decided by distance (a
//! finger gets more room than a mouse). A pointer that went down on a
//! graphic is captured by its stage, so the overlay can be drawn anew under
//! it while it drags.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use gldf_rs_app::ui::node::*;
use gldf_rs_app::ui::{EventKind, PointerPhase, Resource};
use leptos::prelude::*;
use send_wrapper::SendWrapper;
use wasm_bindgen::JsCast;

use super::{lock, Cell, Renderer};

/// How far in the camera goes (times the whole world).
const MAX_ZOOM: f64 = 24.0;
/// A pointer that moved less than this (px) between down and up tapped.
const TAP_SLOP: f64 = 4.0;
/// One press of a zoom button.
const ZOOM_STEP: f64 = 1.5;

/// A graphic's own state in this renderer.
#[derive(Clone)]
pub(crate) struct GraphicCell {
    /// The part of the world that is shown (`None`: all of it).
    pub view: ArcRwSignal<Option<[f64; 4]>>,
    /// The handle the user holds and where they have it.
    pub held: ArcRwSignal<Option<(String, [f64; 2])>>,
    /// The pointer is over a handle.
    pub over: ArcRwSignal<bool>,
    /// Pictures of the overlay as data URLs, by resource and revision.
    images: Arc<Mutex<HashMap<(String, u64), String>>>,
}

impl GraphicCell {
    pub(crate) fn new() -> Self {
        Self {
            view: ArcRwSignal::new(None),
            held: ArcRwSignal::new(None),
            over: ArcRwSignal::new(false),
            images: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

/// What a pointer is doing on a graphic.
pub(crate) enum Gesture {
    /// It holds a handle. `grip`: from the pointer to the handle's centre
    /// (world), so the handle does not jump under the pointer.
    Handle {
        node: NodeId,
        stage: SendWrapper<web_sys::Element>,
        handle: String,
        pointer: i32,
        draggable: bool,
        grip: [f64; 2],
        start: (f64, f64),
        moved: bool,
    },
    /// It went down on empty space: a tap, a pan of the camera, or a drag
    /// the screen asked for (`drawing`).
    Empty {
        node: NodeId,
        stage: SendWrapper<web_sys::Element>,
        pointer: i32,
        start: (f64, f64),
        last: (f64, f64),
        /// The camera when the pointer went down.
        view: [f64; 4],
        moved: bool,
        drawing: bool,
    },
    /// Two fingers: the camera follows them.
    Pinch {
        node: NodeId,
        stage: SendWrapper<web_sys::Element>,
        a: (i32, f64, f64),
        b: (i32, f64, f64),
        /// The camera, the fingers' distance (px) and the world point
        /// between them when the second finger came.
        view: [f64; 4],
        spread: f64,
        centre: [f64; 2],
    },
}

fn interactive(p: &GraphicProps) -> bool {
    p.camera != Camera::None
        || p.claims != Claims::None
        || p.overlay
            .iter()
            .any(|op| matches!(op, DrawOp::Handle { .. }))
}

/// `view` kept inside `world` (the same shape as the world, never larger).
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
/// rectangle is from another world or shows everything).
fn current_view(world: [f64; 4], view: Option<[f64; 4]>) -> [f64; 4] {
    match view {
        Some(v) if v[2] > 0.0 && v[2] < world[2] * 0.999 => held_in(world, v),
        _ => world,
    }
}

/// The view `factor` times as wide (below 1: closer); the world point at
/// (`u`, `v`) of the stage (0–1) stays where it is. `None`: all the world.
fn zoomed(world: [f64; 4], view: [f64; 4], u: f64, v: f64, factor: f64) -> Option<[f64; 4]> {
    let w = (view[2] * factor).clamp(world[2] / MAX_ZOOM, world[2]);
    if w >= world[2] * 0.999 {
        return None;
    }
    let h = w * world[3] / world[2];
    let (px, py) = (view[0] + u * view[2], view[1] + v * view[3]);
    Some(held_in(world, [px - u * w, py - v * h, w, h]))
}

/// Where the stage is on the page and what it shows.
#[derive(Clone, Copy)]
struct Frame {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    view: [f64; 4],
}

impl Frame {
    fn of(stage: &web_sys::Element, view: [f64; 4]) -> Option<Self> {
        let rect = stage.get_bounding_client_rect();
        (rect.width() >= 1.0 && rect.height() >= 1.0 && view[2] > 0.0 && view[3] > 0.0).then(|| {
            Self {
                left: rect.left(),
                top: rect.top(),
                width: rect.width(),
                height: rect.height(),
                view,
            }
        })
    }

    /// Where on the stage (0–1) a page point is.
    fn part(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.left) / self.width, (y - self.top) / self.height)
    }

    fn world(&self, x: f64, y: f64) -> [f64; 2] {
        let (u, v) = self.part(x, y);
        [
            self.view[0] + u * self.view[2],
            self.view[1] + v * self.view[3],
        ]
    }

    fn px_per_unit(&self) -> f64 {
        self.width / self.view[2]
    }
}

/// The handle a pointer at `at` (world) means: the nearest within reach,
/// the one drawn last when two are as near. A finger gets more room.
fn handle_at(
    p: &GraphicProps,
    at: [f64; 2],
    px_per_unit: f64,
    touch: bool,
) -> Option<(String, [f64; 2], bool)> {
    let mut best: Option<(f64, &String, [f64; 2], bool)> = None;
    for op in &p.overlay {
        if let DrawOp::Handle {
            id,
            at: centre,
            r,
            draggable,
            ..
        } = op
        {
            let r = if *r > 0.0 { *r } else { 8.0 };
            let reach = if touch {
                (r + 6.0).max(22.0)
            } else {
                (r + 6.0).max(10.0)
            };
            let d = (centre[0] - at[0]).hypot(centre[1] - at[1]) * px_per_unit;
            if d <= reach && best.as_ref().is_none_or(|b| d <= b.0) {
                best = Some((d, id, *centre, *draggable));
            }
        }
    }
    best.map(|(_, id, centre, draggable)| (id.clone(), centre, draggable))
}

/// Shift, ctrl / ⌘, alt as the protocol's bits.
fn mods(ev: &web_sys::MouseEvent) -> u8 {
    u8::from(ev.shift_key())
        | (u8::from(ev.ctrl_key() || ev.meta_key()) << 1)
        | (u8::from(ev.alt_key()) << 2)
}

/// The stage `target` is on (not one of its buttons) and its node.
fn stage_of(target: &web_sys::Element) -> Option<(web_sys::Element, NodeId)> {
    let part = target.closest("[data-part]").ok().flatten()?;
    if part.get_attribute("data-part").as_deref() != Some("graphic") {
        return None;
    }
    let id = part
        .closest("[data-node]")
        .ok()
        .flatten()?
        .get_attribute("data-node")?;
    Some((part, id))
}

/// What a pointer event needs to know of its graphic, read without copying
/// the node.
struct Seen {
    world: [f64; 4],
    camera: Camera,
    claims: Claims,
    wheel: bool,
}

fn seen(cell: &Cell) -> Option<Seen> {
    cell.node.with_untracked(|n| match &n.kind {
        Kind::Graphic(p) if n.enabled && interactive(p) => Some(Seen {
            world: p.world,
            camera: p.camera,
            claims: p.claims,
            wheel: p.wheel,
        }),
        _ => None,
    })
}

fn tell_camera(r: &Renderer, id: &str, stage: &web_sys::Element, view: [f64; 4]) {
    if let Some(frame) = Frame::of(stage, view) {
        r.send(
            id,
            EventKind::Camera {
                world: view,
                px_per_unit: frame.px_per_unit(),
            },
        );
    }
}

/// A pointer, wheel or double-click event at the screen's root (or a
/// pointer let go anywhere on the page). True when a graphic took it.
pub(crate) fn on_pointer(r: &Renderer, ev: &web_sys::Event, target: &web_sys::Element) -> bool {
    match ev.type_().as_str() {
        "pointerdown" => ev
            .dyn_ref::<web_sys::PointerEvent>()
            .is_some_and(|ev| down(r, ev, target)),
        "pointermove" => ev
            .dyn_ref::<web_sys::PointerEvent>()
            .is_some_and(|ev| moved(r, ev, target)),
        "pointerup" => ev
            .dyn_ref::<web_sys::PointerEvent>()
            .is_some_and(|ev| release(r, ev, false)),
        "pointercancel" => ev
            .dyn_ref::<web_sys::PointerEvent>()
            .is_some_and(|ev| release(r, ev, true)),
        "wheel" => ev
            .dyn_ref::<web_sys::WheelEvent>()
            .is_some_and(|ev| wheel(r, ev, target)),
        "dblclick" => ev
            .dyn_ref::<web_sys::MouseEvent>()
            .is_some_and(|ev| double(r, ev, target)),
        _ => false,
    }
}

fn down(r: &Renderer, ev: &web_sys::PointerEvent, target: &web_sys::Element) -> bool {
    let Some((stage, id)) = stage_of(target) else {
        return false;
    };
    let Some(cell) = r.cell(&id) else {
        return false;
    };
    let Some(seen) = seen(&cell) else {
        return false;
    };
    let g = cell.graphic();
    let touch = ev.pointer_type() != "mouse";
    let client = (f64::from(ev.client_x()), f64::from(ev.client_y()));
    let view = current_view(seen.world, g.view.get_untracked());
    let Some(frame) = Frame::of(&stage, view) else {
        return false;
    };
    let mut gesture = lock(&r.gesture);
    match gesture.as_ref() {
        // a second finger on empty space: the camera follows both
        Some(Gesture::Empty {
            node,
            pointer,
            last,
            drawing: false,
            ..
        }) if *node == id
            && touch
            && seen.camera != Camera::None
            && *pointer != ev.pointer_id() =>
        {
            let a = (*pointer, last.0, last.1);
            let b = (ev.pointer_id(), client.0, client.1);
            let _ = stage.set_pointer_capture(ev.pointer_id());
            *gesture = Some(Gesture::Pinch {
                node: id,
                a,
                b,
                view,
                spread: (a.1 - b.1).hypot(a.2 - b.2).max(1.0),
                centre: frame.world((a.1 + b.1) / 2.0, (a.2 + b.2) / 2.0),
                stage: SendWrapper::new(stage),
            });
            return true;
        }
        // something is held already: another pointer does nothing
        Some(_) => return true,
        None => {}
    }
    if ev.button() != 0 {
        return false;
    }
    let at = frame.world(client.0, client.1);
    let hit = cell.node.with_untracked(|n| match &n.kind {
        Kind::Graphic(p) => handle_at(p, at, frame.px_per_unit(), touch),
        _ => None,
    });
    // moves and the release come here wherever the pointer goes
    let _ = stage.set_pointer_capture(ev.pointer_id());
    let send = match hit {
        Some((handle, centre, draggable)) => {
            if draggable {
                g.held.set(Some((handle.clone(), centre)));
            }
            *gesture = Some(Gesture::Handle {
                node: id.clone(),
                stage: SendWrapper::new(stage),
                handle: handle.clone(),
                pointer: ev.pointer_id(),
                draggable,
                grip: [centre[0] - at[0], centre[1] - at[1]],
                start: client,
                moved: false,
            });
            Some(EventKind::Handle {
                handle,
                phase: PointerPhase::Down,
                x: centre[0],
                y: centre[1],
            })
        }
        None => {
            let drawing = matches!(seen.claims, Claims::Drag | Claims::All);
            *gesture = Some(Gesture::Empty {
                node: id.clone(),
                stage: SendWrapper::new(stage),
                pointer: ev.pointer_id(),
                start: client,
                last: client,
                view,
                moved: false,
                drawing,
            });
            drawing.then(|| EventKind::Pointer {
                phase: PointerPhase::Down,
                x: at[0],
                y: at[1],
                px_per_unit: frame.px_per_unit(),
                button: 0,
                mods: mods(ev),
            })
        }
    };
    drop(gesture);
    if let Some(kind) = send {
        r.send(&id, kind);
    }
    true
}

fn moved(r: &Renderer, ev: &web_sys::PointerEvent, target: &web_sys::Element) -> bool {
    let client = (f64::from(ev.client_x()), f64::from(ev.client_y()));
    let pid = ev.pointer_id();
    let mut gesture = lock(&r.gesture);
    let far = |start: &(f64, f64)| (client.0 - start.0).hypot(client.1 - start.1) >= TAP_SLOP;
    let mut send: Option<(NodeId, EventKind)> = None;
    match gesture.as_mut() {
        Some(Gesture::Handle {
            node,
            stage,
            handle,
            pointer,
            draggable,
            grip,
            start,
            moved,
        }) if *pointer == pid => {
            if !*moved && !far(start) {
                return true;
            }
            *moved = true;
            if !*draggable {
                return true;
            }
            let Some(cell) = r.cell(node) else {
                return true;
            };
            let Some(seen) = seen(&cell) else {
                return true;
            };
            let g = cell.graphic();
            let view = current_view(seen.world, g.view.get_untracked());
            let Some(frame) = Frame::of(stage, view) else {
                return true;
            };
            let p = frame.world(client.0, client.1);
            let at = [p[0] + grip[0], p[1] + grip[1]];
            g.held.set(Some((handle.clone(), at)));
            send = Some((
                node.clone(),
                EventKind::Handle {
                    handle: handle.clone(),
                    phase: PointerPhase::Move,
                    x: at[0],
                    y: at[1],
                },
            ));
        }
        Some(Gesture::Empty {
            node,
            stage,
            pointer,
            start,
            last,
            view,
            moved,
            drawing,
        }) if *pointer == pid => {
            *last = client;
            if !*moved && !far(start) {
                return true;
            }
            *moved = true;
            let Some(cell) = r.cell(node) else {
                return true;
            };
            let Some(seen) = seen(&cell) else {
                return true;
            };
            let g = cell.graphic();
            if *drawing {
                let now = current_view(seen.world, g.view.get_untracked());
                if let Some(frame) = Frame::of(stage, now) {
                    let at = frame.world(client.0, client.1);
                    send = Some((
                        node.clone(),
                        EventKind::Pointer {
                            phase: PointerPhase::Move,
                            x: at[0],
                            y: at[1],
                            px_per_unit: frame.px_per_unit(),
                            button: 0,
                            mods: mods(ev),
                        },
                    ));
                }
            } else if seen.camera != Camera::None && view[2] < seen.world[2] * 0.999 {
                // the picture goes with the pointer
                if let Some(frame) = Frame::of(stage, *view) {
                    let dx = (client.0 - start.0) / frame.width * view[2];
                    let dy = (client.1 - start.1) / frame.height * view[3];
                    let next = held_in(seen.world, [view[0] - dx, view[1] - dy, view[2], view[3]]);
                    g.view.set(Some(next));
                }
            }
        }
        Some(Gesture::Pinch {
            node,
            stage,
            a,
            b,
            view,
            spread,
            centre,
        }) if a.0 == pid || b.0 == pid => {
            if a.0 == pid {
                (a.1, a.2) = client;
            } else {
                (b.1, b.2) = client;
            }
            let Some(cell) = r.cell(node) else {
                return true;
            };
            let Some(seen) = seen(&cell) else {
                return true;
            };
            if let Some(frame) = Frame::of(stage, *view) {
                let now = (a.1 - b.1).hypot(a.2 - b.2).max(1.0);
                let w = (view[2] * *spread / now).clamp(seen.world[2] / MAX_ZOOM, seen.world[2]);
                let h = w * seen.world[3] / seen.world[2];
                // the world point between the fingers stays between them
                let (u, v) = frame.part((a.1 + b.1) / 2.0, (a.2 + b.2) / 2.0);
                let next = held_in(seen.world, [centre[0] - u * w, centre[1] - v * h, w, h]);
                cell.graphic()
                    .view
                    .set((w < seen.world[2] * 0.999).then_some(next));
            }
        }
        // another pointer while something is held
        Some(_) => {}
        None => {
            drop(gesture);
            hover(r, ev, target);
            return false;
        }
    }
    drop(gesture);
    if let Some((node, kind)) = send {
        r.send(&node, kind);
    }
    true
}

/// The pointer moves over a graphic, holding nothing: the cursor says
/// whether a handle is under it.
fn hover(r: &Renderer, ev: &web_sys::PointerEvent, target: &web_sys::Element) {
    if ev.pointer_type() != "mouse" {
        return;
    }
    let Some((stage, id)) = stage_of(target) else {
        return;
    };
    let Some(cell) = r.cell(&id) else {
        return;
    };
    let g = cell.graphic();
    let over = cell.node.with_untracked(|n| match &n.kind {
        Kind::Graphic(p) if n.enabled => {
            let view = current_view(p.world, g.view.get_untracked());
            Frame::of(&stage, view).is_some_and(|frame| {
                let at = frame.world(f64::from(ev.client_x()), f64::from(ev.client_y()));
                handle_at(p, at, frame.px_per_unit(), false).is_some()
            })
        }
        _ => false,
    });
    if g.over.get_untracked() != over {
        g.over.set(over);
    }
}

/// A pointer was let go (or taken away by the system): what it held on a
/// graphic ends. True when it held something.
pub(crate) fn release(r: &Renderer, ev: &web_sys::PointerEvent, cancelled: bool) -> bool {
    let pid = ev.pointer_id();
    let client = (f64::from(ev.client_x()), f64::from(ev.client_y()));
    let done = {
        let mut gesture = lock(&r.gesture);
        let ours = match gesture.as_ref() {
            Some(Gesture::Handle { pointer, .. } | Gesture::Empty { pointer, .. }) => {
                *pointer == pid
            }
            Some(Gesture::Pinch { a, b, .. }) => a.0 == pid || b.0 == pid,
            None => false,
        };
        if !ours {
            return false;
        }
        gesture.take()
    };
    match done {
        Some(Gesture::Handle {
            node,
            stage,
            handle,
            draggable,
            grip,
            moved,
            ..
        }) => {
            let Some(cell) = r.cell(&node) else {
                return true;
            };
            let g = cell.graphic();
            let held = g.held.get_untracked();
            if held.is_some() {
                g.held.set(None);
            }
            let world = cell.node.with_untracked(|n| match &n.kind {
                Kind::Graphic(p) => p.world,
                _ => [0.0; 4],
            });
            let view = current_view(world, g.view.get_untracked());
            let Some(frame) = Frame::of(&stage, view) else {
                return true;
            };
            let p = frame.world(client.0, client.1);
            let (phase, at) = if cancelled {
                (PointerPhase::Cancel, held.map_or(p, |h| h.1))
            } else if moved && draggable {
                (PointerPhase::Up, [p[0] + grip[0], p[1] + grip[1]])
            } else {
                (PointerPhase::Tap, p)
            };
            r.send(
                &node,
                EventKind::Handle {
                    handle,
                    phase,
                    x: at[0],
                    y: at[1],
                },
            );
        }
        Some(Gesture::Empty {
            node,
            stage,
            moved,
            drawing,
            ..
        }) => {
            let Some(cell) = r.cell(&node) else {
                return true;
            };
            let Some(seen) = seen(&cell) else {
                return true;
            };
            let view = current_view(seen.world, cell.graphic().view.get_untracked());
            let Some(frame) = Frame::of(&stage, view) else {
                return true;
            };
            let at = frame.world(client.0, client.1);
            let pointer = |phase| EventKind::Pointer {
                phase,
                x: at[0],
                y: at[1],
                px_per_unit: frame.px_per_unit(),
                button: 0,
                mods: mods(ev),
            };
            if drawing {
                r.send(
                    &node,
                    pointer(if cancelled {
                        PointerPhase::Cancel
                    } else {
                        PointerPhase::Up
                    }),
                );
            } else if !moved && !cancelled && matches!(seen.claims, Claims::Tap | Claims::All) {
                r.send(&node, pointer(PointerPhase::Tap));
            } else if moved && seen.camera == Camera::PanZoom {
                tell_camera(r, &node, &stage, view);
            }
        }
        Some(Gesture::Pinch { node, stage, .. }) => {
            if let Some(cell) = r.cell(&node) {
                if let Some(seen) = seen(&cell) {
                    if seen.camera == Camera::PanZoom {
                        let view = current_view(seen.world, cell.graphic().view.get_untracked());
                        tell_camera(r, &node, &stage, view);
                    }
                }
            }
        }
        None => {}
    }
    true
}

fn wheel(r: &Renderer, ev: &web_sys::WheelEvent, target: &web_sys::Element) -> bool {
    let Some((stage, id)) = stage_of(target) else {
        return false;
    };
    let Some(cell) = r.cell(&id) else {
        return false;
    };
    let Some(seen) = seen(&cell) else {
        return false;
    };
    // a pinch on a trackpad arrives as ctrl + wheel
    let pinch = ev.ctrl_key() || ev.meta_key();
    if seen.camera == Camera::None || !(seen.wheel || pinch) {
        return false;
    }
    ev.prevent_default();
    let g = cell.graphic();
    let view = current_view(seen.world, g.view.get_untracked());
    let Some(frame) = Frame::of(&stage, view) else {
        return true;
    };
    let unit = match ev.delta_mode() {
        1 => 16.0,
        2 => 400.0,
        _ => 1.0,
    };
    let factor = (ev.delta_y() * unit * if pinch { 0.01 } else { 0.0015 }).exp();
    let (u, v) = frame.part(f64::from(ev.client_x()), f64::from(ev.client_y()));
    let next = zoomed(seen.world, view, u, v, factor);
    if g.view.get_untracked() != next {
        g.view.set(next);
        if seen.camera == Camera::PanZoom {
            tell_camera(r, &id, &stage, next.unwrap_or(seen.world));
        }
    }
    true
}

/// A double click on empty space, for a screen that takes taps (the two
/// clicks were told as taps before).
fn double(r: &Renderer, ev: &web_sys::MouseEvent, target: &web_sys::Element) -> bool {
    let Some((stage, id)) = stage_of(target) else {
        return false;
    };
    let Some(cell) = r.cell(&id) else {
        return false;
    };
    let Some(seen) = seen(&cell) else {
        return false;
    };
    if !matches!(seen.claims, Claims::Tap | Claims::All) {
        return false;
    }
    let view = current_view(seen.world, cell.graphic().view.get_untracked());
    let Some(frame) = Frame::of(&stage, view) else {
        return false;
    };
    let at = frame.world(f64::from(ev.client_x()), f64::from(ev.client_y()));
    r.send(
        &id,
        EventKind::Pointer {
            phase: PointerPhase::DoubleTap,
            x: at[0],
            y: at[1],
            px_per_unit: frame.px_per_unit(),
            button: 0,
            mods: mods(ev),
        },
    );
    true
}

/// A zoom button of a graphic (`in`, `out`, `reset`, `full`).
pub(crate) fn camera_button(r: &Renderer, id: &str, key: &str, button: &web_sys::Element) {
    // the picture on the whole screen (the browser's full screen: above the
    // page whatever holds it; Esc leaves it as well)
    if key == "full" {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        if doc.fullscreen_element().is_some() {
            doc.exit_fullscreen();
        } else if let Ok(Some(graphic)) = button.closest(".ui-graphic") {
            let _ = graphic.request_fullscreen();
        }
        return;
    }
    let Some(cell) = r.cell(id) else {
        return;
    };
    let Some(seen) = seen(&cell) else {
        return;
    };
    let g = cell.graphic();
    let view = current_view(seen.world, g.view.get_untracked());
    let next = match key {
        "in" => zoomed(seen.world, view, 0.5, 0.5, 1.0 / ZOOM_STEP),
        "out" => zoomed(seen.world, view, 0.5, 0.5, ZOOM_STEP),
        _ => None,
    };
    g.view.set(next);
    if seen.camera == Camera::PanZoom {
        if let Ok(Some(stage)) = button.closest("[data-part=\"graphic\"]") {
            tell_camera(r, id, &stage, next.unwrap_or(seen.world));
        }
    }
}

// ------------------------------------------------------------------ drawing

/// Text between tags or inside an attribute's quotes.
pub(crate) fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// A colour as the screen wrote it, safe inside a style or an attribute;
/// `none` when there is none.
fn paint(color: &str) -> String {
    let c: String = color
        .chars()
        .filter(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '#' | '(' | ')' | ',' | '.' | '%' | ' ' | '-')
        })
        .collect();
    if c.is_empty() {
        "none".into()
    } else {
        c
    }
}

/// A number without needless digits.
fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" {
        "0".into()
    } else {
        s.to_string()
    }
}

/// What is sized in the world: the content of the overlay's `<svg>` (its
/// viewBox is the camera).
fn world_layer(p: &GraphicProps, r: &Renderer, g: &GraphicCell) -> String {
    let mut out = String::new();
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
                let tag = if *closed { "polygon" } else { "polyline" };
                let _ = write!(out, "<{tag} points=\"");
                for p in points {
                    let _ = write!(out, "{},{} ", num(p[0]), num(p[1]));
                }
                let fill = if *closed { paint(fill) } else { "none".into() };
                let _ = write!(out, "\" fill=\"{fill}\" stroke-linejoin=\"round\"");
                if !stroke.is_empty() {
                    let width = if *width > 0.0 { *width } else { 1.0 };
                    let _ = write!(
                        out,
                        " stroke=\"{}\" stroke-width=\"{}\"",
                        paint(stroke),
                        num(width)
                    );
                    if *width_in == Space::Px {
                        out.push_str(" vector-effect=\"non-scaling-stroke\"");
                    }
                    if !dash.is_empty() {
                        let dash: Vec<String> = dash.iter().map(|d| num(*d)).collect();
                        let _ = write!(out, " stroke-dasharray=\"{}\"", dash.join(" "));
                    }
                }
                out.push_str("/>");
            }
            DrawOp::Circle {
                at,
                r,
                r_in: Space::World,
                stroke,
                fill,
            } => {
                let _ = write!(
                    out,
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{}\"",
                    num(at[0]),
                    num(at[1]),
                    num(*r),
                    paint(fill)
                );
                if !stroke.is_empty() {
                    let _ = write!(
                        out,
                        " stroke=\"{}\" stroke-width=\"1\" vector-effect=\"non-scaling-stroke\"",
                        paint(stroke)
                    );
                }
                out.push_str("/>");
            }
            DrawOp::Image {
                rect,
                resource,
                url,
                opacity,
            } => {
                let href = match resource {
                    Some(res) => picture_url(r, g, res),
                    None => url.clone(),
                };
                if href.is_empty() {
                    continue;
                }
                let _ = write!(
                    out,
                    "<image href=\"{}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\"",
                    esc(&href),
                    num(rect[0]),
                    num(rect[1]),
                    num(rect[2]),
                    num(rect[3])
                );
                if *opacity > 0.0 && *opacity < 1.0 {
                    let _ = write!(out, " opacity=\"{}\"", num(*opacity));
                }
                out.push_str("/>");
            }
            DrawOp::Circle { .. } | DrawOp::Text { .. } | DrawOp::Handle { .. } => {}
        }
    }
    out
}

/// A resource as a data URL (kept: the overlay is drawn anew with every
/// patch while something is dragged).
fn picture_url(r: &Renderer, g: &GraphicCell, res: &gldf_rs_app::ui::ResRef) -> String {
    let key = (res.id.clone(), res.rev);
    if let Some(url) = lock(&g.images).get(&key) {
        return url.clone();
    }
    let url = match r.resource(&res.id) {
        Some(resource) => data_url(&resource),
        None => String::new(),
    };
    let mut images = lock(&g.images);
    images.retain(|k, _| k.0 != res.id);
    images.insert(key, url.clone());
    url
}

pub(super) fn data_url(resource: &Resource) -> String {
    let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    match resource {
        Resource::Text { mime, text } => format!("data:{mime};base64,{}", encode(text.as_bytes())),
        Resource::Bytes { mime, bytes } => format!("data:{mime};base64,{}", encode(bytes)),
        // plain pixels would have to be painted: not asked for yet
        Resource::Rgba { .. } => String::new(),
    }
}

/// What keeps its size on the screen: positioned elements over the stage.
fn screen_layer(p: &GraphicProps, view: [f64; 4], held: Option<&(String, [f64; 2])>) -> String {
    let mut out = String::new();
    let place = |at: [f64; 2]| {
        format!(
            "left:{}%;top:{}%",
            num((at[0] - view[0]) / view[2] * 100.0),
            num((at[1] - view[1]) / view[3] * 100.0)
        )
    };
    for op in &p.overlay {
        match op {
            DrawOp::Circle {
                at,
                r,
                r_in: Space::Px,
                stroke,
                fill,
            } => {
                let _ = write!(
                    out,
                    "<i class=\"ui-g-dot\" style=\"{};width:{d}px;height:{d}px;background:{}",
                    place(*at),
                    paint(fill),
                    d = num(*r * 2.0)
                );
                if !stroke.is_empty() {
                    let _ = write!(out, ";border:1px solid {}", paint(stroke));
                }
                out.push_str("\"></i>");
            }
            DrawOp::Text {
                at,
                text,
                size,
                align,
                color,
            } => {
                let side = match align {
                    Align::Start => "is-start",
                    Align::Center => "is-center",
                    Align::End => "is-end",
                };
                let _ = write!(
                    out,
                    "<span class=\"ui-g-text {side}\" style=\"{};font-size:{}px",
                    place(*at),
                    num(if *size > 0.0 { *size } else { 11.0 })
                );
                if !color.is_empty() {
                    let _ = write!(out, ";color:{}", paint(color));
                }
                let _ = write!(out, "\">{}</span>", esc(text));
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
                // the user's hand while they hold it, else the screen's place
                let mine = held.filter(|h| h.0 == *id);
                let at = mine.map_or(*at, |h| h.1);
                let mut class = String::from("ui-g-handle");
                if *active {
                    class.push_str(" is-active");
                }
                if mine.is_some() {
                    class.push_str(" is-held");
                }
                if !*draggable {
                    class.push_str(" is-fixed");
                }
                let _ = write!(
                    out,
                    "<i class=\"{class}\" data-handle=\"{}\" style=\"{};--r:{}px",
                    esc(id),
                    place(at),
                    num(if *r > 0.0 { *r } else { 8.0 })
                );
                if !color.is_empty() {
                    let _ = write!(out, ";--c:{}", paint(color));
                }
                let _ = write!(out, "\">{}</i>", esc(label));
            }
            DrawOp::Path { .. } | DrawOp::Circle { .. } | DrawOp::Image { .. } => {}
        }
    }
    out
}

/// The node's view.
pub(crate) fn view(r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let g = cell.graphic();
    // the base picture: fetched again when its revision changes
    let base = Memo::new({
        let node = node.clone();
        move |_| {
            node.with(|n| match &n.kind {
                Kind::Graphic(p) => p.base.clone(),
                _ => None,
            })
        }
    });
    let picture = {
        let r = r.clone();
        move || match base.get().and_then(|b| r.resource(&b.id)) {
            Some(Resource::Text { mime, text }) if mime == "image/svg+xml" => text,
            Some(picture @ Resource::Bytes { .. }) => {
                format!(
                    "<img alt=\"\" draggable=\"false\" src=\"{}\">",
                    data_url(&picture)
                )
            }
            _ => String::new(),
        }
    };
    // the stage: its shape, whether it takes pointer input, its camera
    let shape = Memo::new({
        let node = node.clone();
        move |_| {
            node.with(|n| match &n.kind {
                Kind::Graphic(p) => (
                    p.world,
                    // the page's main picture (the wheel zooms it): as large
                    // as the window lets it be
                    if p.wheel { -1.0 } else { p.height },
                    p.cursor.clone(),
                    n.enabled && interactive(p),
                    n.enabled && p.camera != Camera::None,
                ),
                _ => Default::default(),
            })
        }
    });
    let class = move || {
        if shape.with(|s| s.3) {
            "ui-graphic-stage ui-interactive"
        } else {
            "ui-graphic-stage"
        }
    };
    let style = {
        let g = g.clone();
        move || {
            let (world, height, cursor, _, _) = shape.get();
            let [_, _, w, h] = world;
            let mut style = String::new();
            if w > 0.0 && h > 0.0 {
                let _ = write!(style, "aspect-ratio: {w} / {h}; --ui-ar: {};", w / h);
                if height < 0.0 {
                    // the window's height, less what stands above it (the
                    // page's bar, the screen's head and its tools)
                    let _ = write!(
                        style,
                        " max-height: max(240px, calc(100vh - 330px)); max-width: max({}px, calc((100vh - 330px) * {}));",
                        240.0 * w / h,
                        w / h
                    );
                } else if height > 0.0 {
                    // as high as asked for, and no wider than that makes it
                    let _ = write!(
                        style,
                        " max-height: {height}px; max-width: {}px;",
                        f64::from(height) * w / h
                    );
                }
            }
            let cursor = if g.held.with(Option::is_some) {
                "grabbing"
            } else if g.over.get() {
                "grab"
            } else {
                cursor.as_str()
            };
            if !cursor.is_empty() {
                let _ = write!(style, " cursor: {};", paint(cursor));
            }
            style
        }
    };
    let camera = {
        let g = g.clone();
        move || {
            let world = shape.with(|s| s.0);
            let view = current_view(world, g.view.get());
            if view == world {
                return String::new();
            }
            format!(
                "transform: scale({}) translate({}%, {}%);",
                num(world[2] / view[2]),
                num(-(view[0] - world[0]) / world[2] * 100.0),
                num(-(view[1] - world[1]) / world[3] * 100.0)
            )
        }
    };
    let view_box = {
        let g = g.clone();
        move || {
            let v = current_view(shape.with(|s| s.0), g.view.get());
            format!("{} {} {} {}", num(v[0]), num(v[1]), num(v[2]), num(v[3]))
        }
    };
    let in_world = {
        let (node, g, r) = (node.clone(), g.clone(), r.clone());
        move || {
            node.with(|n| match &n.kind {
                Kind::Graphic(p) => world_layer(p, &r, &g),
                _ => String::new(),
            })
        }
    };
    let on_screen = {
        let (node, g) = (node.clone(), g.clone());
        move || {
            let held = g.held.get();
            let view = g.view.get();
            node.with(|n| match &n.kind {
                Kind::Graphic(p) => screen_layer(p, current_view(p.world, view), held.as_ref()),
                _ => String::new(),
            })
        }
    };
    let tools = {
        let g = g.clone();
        move || {
            let (world, _, _, _, camera) = shape.get();
            let close = g.view.with(|v| current_view(world, *v) != world);
            camera.then(|| {
                view! {
                    <div class="ui-graphic-tools" class:is-close=close>
                        <button type="button" class="ui-btn" data-part="camera" data-key="in" aria-label="Zoom in">"+"</button>
                        <button type="button" class="ui-btn" data-part="camera" data-key="out" aria-label="Zoom out" disabled=!close>"−"</button>
                        <button type="button" class="ui-btn" data-part="camera" data-key="reset" aria-label="Show all" disabled=!close>"↺"</button>
                        <button type="button" class="ui-btn" data-part="camera" data-key="full" aria-label="Full screen">"⤢"</button>
                    </div>
                }
            })
        }
    };
    let alt = move || {
        node.with(|n| match &n.kind {
            Kind::Graphic(p) => p.alt.clone(),
            _ => String::new(),
        })
    };
    view! {
        <div class=class data-part="graphic" role="img" aria-label=alt style=style>
            <div class="ui-graphic-cam" style=camera>
                <div class="ui-graphic-base" inner_html=picture></div>
            </div>
            <svg class="ui-graphic-over" viewBox=view_box preserveAspectRatio="none" inner_html=in_world></svg>
            <div class="ui-graphic-marks" inner_html=on_screen></div>
            {tools}
        </div>
    }
    .into_any()
}
