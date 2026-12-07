//! SVG → pixels (resvg): how the app shows the diagrams the core draws, the
//! same pictures as the web and the PDF reports.

use std::sync::{Arc, OnceLock};

use resvg::{tiny_skia, usvg};

use crate::GldfAppError;

/// Premultiplied RGBA, rows top to bottom.
#[derive(Debug, Clone, uniffi::Record)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Families for a picture's text that names none (resvg's own default is
/// a serif, the web's is the page's sans-serif): the first the system has.
const PLAIN_FAMILIES: [&str; 8] = [
    "Helvetica Neue",
    "Segoe UI",
    "Arial",
    "Roboto",
    "HarmonyOS Sans",
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
];

/// The fonts (loaded once) and the family for text that names none: the
/// system's for now; the app will hand its bundled fonts in (iOS has no
/// readable system font folder).
fn fonts() -> (Arc<usvg::fontdb::Database>, String) {
    static DB: OnceLock<(Arc<usvg::fontdb::Database>, String)> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        // (fontdb knows neither Android's nor HarmonyOS's font folder)
        #[cfg(target_os = "android")]
        {
            db.load_fonts_dir("/system/fonts");
            db.load_fonts_dir("/product/fonts");
        }
        #[cfg(target_env = "ohos")]
        db.load_fonts_dir("/system/fonts");
        let has = |family: &str| {
            db.faces()
                .any(|face| face.families.iter().any(|f| f.0 == family))
        };
        let plain = PLAIN_FAMILIES
            .into_iter()
            .find(|f| has(f))
            .unwrap_or("sans-serif")
            .to_string();
        db.set_sans_serif_family(plain.clone());
        (Arc::new(db), plain)
    })
    .clone()
}

/// Counts the pictures fetched for SVGs since the start (a renderer that
/// drew one draws it again when this changes). This library fetches none:
/// always 0; the call is kept so the renderers are the same as Candelabra's.
#[uniffi::export]
pub fn remote_generation() -> u64 {
    0
}

/// Pictures asked for that have not come yet (none here).
#[uniffi::export]
pub fn remote_pending() -> u32 {
    0
}

/// The SVG drawn at `width` × `height` pixels (its view box stretched to
/// fit, aspect kept, centred).
#[uniffi::export]
pub fn render_svg(svg: String, width: u32, height: u32) -> Result<RgbaImage, GldfAppError> {
    render_svg_inked(&svg, width, height, "")
}

/// As [`render_svg`]; what the SVG draws in `currentColor` gets `ink`
/// (`"#9aa4b2"`; empty = black): pictures made for any theme take the text
/// colour of the one they are shown in.
pub fn render_svg_inked(
    svg: &str,
    width: u32,
    height: u32,
    ink: &str,
) -> Result<RgbaImage, GldfAppError> {
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(GldfAppError::InvalidInput {
            field: "size".into(),
            message: format!("{width} × {height}"),
        });
    }
    // only a colour goes into the style sheet
    let ink_ok =
        ink.starts_with('#') && ink.len() <= 9 && ink[1..].chars().all(|c| c.is_ascii_hexdigit());
    let (fontdb, font_family) = fonts();
    let opt = usvg::Options {
        fontdb,
        font_family,
        style_sheet: ink_ok.then(|| format!("svg {{ color: {ink}; }}")),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &opt).map_err(|e| GldfAppError::Parse {
        message: e.to_string(),
    })?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(GldfAppError::Internal {
        message: "no pixmap".into(),
    })?;
    let size = tree.size();
    let k = (width as f32 / size.width()).min(height as f32 / size.height());
    let (dx, dy) = (
        (width as f32 - size.width() * k) / 2.0,
        (height as f32 - size.height() * k) / 2.0,
    );
    resvg::render(
        &tree,
        tiny_skia::Transform::from_row(k, 0.0, 0.0, k, dx, dy),
        &mut pixmap.as_mut(),
    );
    Ok(RgbaImage {
        width,
        height,
        pixels: pixmap.take(),
    })
}

/// An SVG as a PNG file, `scale` times its own size (what a `save_file`
/// with `image/png` asks for when the resource is a picture drawn as SVG);
/// what the SVG draws in `currentColor` is dark ink.
pub fn svg_png(svg: &str, scale: f32) -> Result<Vec<u8>, GldfAppError> {
    let (fontdb, font_family) = fonts();
    let opt = usvg::Options {
        fontdb,
        font_family,
        style_sheet: Some("svg { color: #1f2328; }".into()),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &opt).map_err(|e| GldfAppError::Parse {
        message: e.to_string(),
    })?;
    let scale = scale.clamp(0.25, 8.0);
    let size = tree.size();
    let (width, height) = (
        (size.width() * scale).ceil() as u32,
        (size.height() * scale).ceil() as u32,
    );
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(GldfAppError::InvalidInput {
            field: "size".into(),
            message: format!("{width} × {height}"),
        });
    }
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(GldfAppError::Internal {
        message: "no pixmap".into(),
    })?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().map_err(|e| GldfAppError::Internal {
        message: e.to_string(),
    })
}
