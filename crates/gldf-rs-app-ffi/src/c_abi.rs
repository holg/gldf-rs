//! A C surface of the screens (`gla_*`) for shells without uniffi (a
//! HarmonyOS app's NAPI module, any C or C++ host). The same calls as the
//! uniffi [`ScreenSession`], JSON text in and out (docs/ui-protocol.md).
//!
//! Strings and bytes handed out belong to the caller: give them back with
//! [`gla_string_free`] / [`gla_bytes_free`] / [`gla_resource_free`]. A
//! screen lives from [`gla_open_screen`] to [`gla_close`]. Calls may come
//! from any thread; the observer is called on a Rust thread.
//!
//! These are C entry points: null pointers are checked, everything else a
//! pointer promises (a live screen, NUL-terminated strings, `len` readable
//! bytes, a place to write a result) is the caller's contract, as in C.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::Arc;

use crate::screens::{ScreenSession, SessionObserver};

/// A screen (an `Arc<ScreenSession>` behind a pointer).
pub struct GlaScreen(Arc<ScreenSession>);

/// Bytes handed out (free with [`gla_bytes_free`]).
#[repr(C)]
pub struct GlaBytes {
    pub data: *mut u8,
    pub len: usize,
}

/// A resource (free with [`gla_resource_free`]): `mime`, its `text` or its
/// `bytes`; `width` × `height` for `image/x-rgba`.
#[repr(C)]
pub struct GlaResource {
    pub mime: *mut c_char,
    pub text: *mut c_char,
    pub bytes: GlaBytes,
    pub width: u32,
    pub height: u32,
}

/// A picture drawn by Rust: straight RGBA, `width` × `height` (free its
/// `pixels` with [`gla_bytes_free`]).
#[repr(C)]
pub struct GlaImage {
    pub pixels: GlaBytes,
    pub width: u32,
    pub height: u32,
}

const NO_BYTES: GlaBytes = GlaBytes {
    data: std::ptr::null_mut(),
    len: 0,
};

fn text_of(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: the caller hands a NUL-terminated string
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

fn string_out(s: String) -> *mut c_char {
    CString::new(s.replace('\0', " "))
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

fn bytes_out(v: Vec<u8>) -> GlaBytes {
    let boxed = v.into_boxed_slice();
    let len = boxed.len();
    let data = Box::into_raw(boxed) as *mut u8;
    GlaBytes { data, len }
}

fn bytes_in<'a>(data: *const u8, len: usize) -> &'a [u8] {
    if data.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: the caller hands `len` readable bytes
    unsafe { std::slice::from_raw_parts(data, len) }
}

fn screen<'a>(s: *const GlaScreen) -> Option<&'a GlaScreen> {
    // SAFETY: a pointer `gla_open_screen` gave, not yet closed
    unsafe { s.as_ref() }
}

/// A string handed out goes back.
#[no_mangle]
pub extern "C" fn gla_string_free(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: made by `CString::into_raw` here
        unsafe { drop(CString::from_raw(s)) }
    }
}

/// Bytes handed out go back.
#[no_mangle]
pub extern "C" fn gla_bytes_free(bytes: GlaBytes) {
    if !bytes.data.is_null() {
        // SAFETY: made by `bytes_out` here
        unsafe {
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                bytes.data, bytes.len,
            )))
        }
    }
}

/// The protocol the screens speak (docs/ui-protocol.md): a renderer checks
/// it is the one it was written for.
#[no_mangle]
pub extern "C" fn gla_protocol() -> u32 {
    crate::screens::screen_protocol()
}

/// A screen by route in the state of a link (`scene=office&mode=points`);
/// `env` as JSON (docs/ui-protocol.md). Null when the route is no screen.
#[no_mangle]
pub extern "C" fn gla_open_screen(
    route: *const c_char,
    env: *const c_char,
    link: *const c_char,
) -> *mut GlaScreen {
    match crate::screens::open_screen(text_of(route), text_of(env), text_of(link)) {
        Ok(session) => Box::into_raw(Box::new(GlaScreen(session))),
        Err(_) => std::ptr::null_mut(),
    }
}

/// The screen goes (its observer with it).
#[no_mangle]
pub extern "C" fn gla_close(s: *mut GlaScreen) {
    if !s.is_null() {
        // SAFETY: a pointer `gla_open_screen` gave, closed once
        let screen = unsafe { Box::from_raw(s) };
        screen.0.set_observer(None);
    }
}

/// The whole screen: `{"patch": …, "effects": […]}`.
#[no_mangle]
pub extern "C" fn gla_snapshot(s: *const GlaScreen) -> *mut c_char {
    screen(s).map_or(std::ptr::null_mut(), |s| string_out(s.0.snapshot()))
}

/// An event (JSON) → the reply; an empty string when the event was no
/// event.
#[no_mangle]
pub extern "C" fn gla_dispatch(s: *const GlaScreen, event: *const c_char) -> *mut c_char {
    screen(s).map_or(std::ptr::null_mut(), |s| {
        string_out(s.0.dispatch(text_of(event)).unwrap_or_default())
    })
}

/// What changed since the last reply (after the observer was called).
#[no_mangle]
pub extern "C" fn gla_take_changes(s: *const GlaScreen) -> *mut c_char {
    screen(s).map_or(std::ptr::null_mut(), |s| string_out(s.0.take_changes()))
}

/// Another environment (language, appearance …) → the reply.
#[no_mangle]
pub extern "C" fn gla_set_env(s: *const GlaScreen, env: *const c_char) -> *mut c_char {
    screen(s).map_or(std::ptr::null_mut(), |s| {
        string_out(s.0.set_env(text_of(env)).unwrap_or_default())
    })
}

/// Bytes the screen asked for (`file:<token>`, a fetch's id; none = could
/// not) → the reply.
#[no_mangle]
pub extern "C" fn gla_give(
    s: *const GlaScreen,
    name: *const c_char,
    data: *const u8,
    len: usize,
) -> *mut c_char {
    screen(s).map_or(std::ptr::null_mut(), |s| {
        string_out(s.0.give(text_of(name), bytes_in(data, len).to_vec()))
    })
}

/// Whether the screen works beside the UI (a job runs).
#[no_mangle]
pub extern "C" fn gla_working(s: *const GlaScreen) -> bool {
    screen(s).is_some_and(|s| s.0.working())
}

/// The screen's link (its state as `key=value&…`).
#[no_mangle]
pub extern "C" fn gla_link(s: *const GlaScreen) -> *mut c_char {
    screen(s).map_or(std::ptr::null_mut(), |s| string_out(s.0.link()))
}

/// A resource by id into `out`; false when there is none.
#[no_mangle]
pub extern "C" fn gla_resource(
    s: *const GlaScreen,
    id: *const c_char,
    out: *mut GlaResource,
) -> bool {
    let (Some(s), false) = (screen(s), out.is_null()) else {
        return false;
    };
    let Some(r) = s.0.resource(text_of(id)) else {
        return false;
    };
    // SAFETY: the caller hands a place for one resource
    unsafe {
        out.write(GlaResource {
            mime: string_out(r.mime),
            text: string_out(r.text),
            bytes: bytes_out(r.bytes),
            width: r.width,
            height: r.height,
        })
    };
    true
}

/// A resource of [`gla_resource`] goes back.
#[no_mangle]
pub extern "C" fn gla_resource_free(r: *mut GlaResource) {
    // SAFETY: filled by `gla_resource`, freed once
    let Some(r) = (unsafe { r.as_mut() }) else {
        return;
    };
    gla_string_free(r.mime);
    gla_string_free(r.text);
    gla_bytes_free(std::mem::replace(&mut r.bytes, NO_BYTES));
    r.mime = std::ptr::null_mut();
    r.text = std::ptr::null_mut();
}

/// An SVG resource drawn at `width` × `height` with `ink` (`#rrggbb`, the
/// colour of text without one) into `out`; false when it could not be.
#[no_mangle]
pub extern "C" fn gla_rasterize(
    s: *const GlaScreen,
    id: *const c_char,
    width: u32,
    height: u32,
    ink: *const c_char,
    out: *mut GlaImage,
) -> bool {
    let (Some(s), false) = (screen(s), out.is_null()) else {
        return false;
    };
    let Ok(image) = s.0.rasterize(text_of(id), width, height, text_of(ink)) else {
        return false;
    };
    // SAFETY: the caller hands a place for one image
    unsafe {
        out.write(GlaImage {
            pixels: bytes_out(image.pixels),
            width: image.width,
            height: image.height,
        })
    };
    true
}

/// An SVG resource as a PNG `scale` times its size (saving a picture).
#[no_mangle]
pub extern "C" fn gla_picture_png(
    s: *const GlaScreen,
    id: *const c_char,
    scale: f32,
    out: *mut GlaBytes,
) -> bool {
    let (Some(s), false) = (screen(s), out.is_null()) else {
        return false;
    };
    let Ok(png) = s.0.picture_png(text_of(id), scale) else {
        return false;
    };
    // SAFETY: the caller hands a place for the bytes
    unsafe { out.write(bytes_out(png)) };
    true
}

/// Called (on a Rust thread) when the screen changed by itself: then take
/// the changes with [`gla_take_changes`].
struct CObserver {
    changed: extern "C" fn(*mut c_void),
    /// The caller's pointer, kept as a number (it is only handed back).
    user: usize,
}

impl SessionObserver for CObserver {
    fn changed(&self) {
        (self.changed)(self.user as *mut c_void);
    }
}

/// Who is told of changes the screen made by itself (null: nobody).
#[no_mangle]
pub extern "C" fn gla_set_observer(
    s: *const GlaScreen,
    changed: Option<extern "C" fn(*mut c_void)>,
    user: *mut c_void,
) {
    let Some(s) = screen(s) else {
        return;
    };
    s.0.set_observer(changed.map(|changed| {
        Arc::new(CObserver {
            changed,
            user: user as usize,
        }) as Arc<dyn SessionObserver>
    }));
}

/// The tools the app offers (JSON: tools, groups, the shell's own titles).
#[no_mangle]
pub extern "C" fn gla_screen_catalog(env: *const c_char, developer: bool) -> *mut c_char {
    string_out(crate::screens::screen_catalog(text_of(env), developer).unwrap_or_default())
}

/// A file for the app (a luminaire, a sensor, a spectrum, a project) →
/// what it was (JSON); an empty string when the app reads no such file.
#[no_mangle]
pub extern "C" fn gla_app_open_file(
    name: *const c_char,
    data: *const u8,
    len: usize,
) -> *mut c_char {
    string_out(
        crate::screens::app_open_file(text_of(name), bytes_in(data, len).to_vec())
            .unwrap_or_default(),
    )
}
