//! The egui renderer of the screen protocol (`gldf-rs-ui`): any shared
//! screen drawn with egui, and what a desktop app needs around it. (It is
//! Candelabra's desktop renderer, eulumdat-rs's `candelabra-desktop`: one
//! protocol, one renderer.)
//!
//! - [`screen`]: the renderer ([`screen::ScreenUi`], one for every screen).
//! - [`paint`]: egui drawn with wgpu, into the window or into a picture.
//! - [`window`]: a window and its event loop for an app made of egui.
//! - [`host`]: what the platform does for a screen (files saved, the
//!   clipboard, links, passing messages, small values kept between runs).
//! - [`setup`]: the fonts an egui context needs for the screens' texts.

pub mod host;
pub mod paint;
pub mod screen;
pub mod window;

/// Characters the app's texts use that egui's own fonts lack and that
/// belong to no script the system's fonts are looked up by: marks, arrows,
/// subscripts (the m of Eₘ).
const NEEDED: &str = "ₘₙ₀₁₂✓✕▲▼◌●○↺⤢→≤≥≈";

/// Fonts of the systems we run on that carry such characters; those that
/// cover the most of [`NEEDED`] are added (at most three).
const CANDIDATES: [&str; 15] = [
    "Apple Symbols",
    // macOS's own face (San Francisco): the one there with subscript letters
    "System Font",
    "Segoe UI Symbol",
    "Noto Sans Symbols2",
    "Noto Sans Symbols",
    "Noto Sans Math",
    "DejaVu Sans",
    "Arial Unicode MS",
    "STIX Two Math",
    "STIXGeneral",
    "Cambria Math",
    "Menlo",
    "Helvetica Neue",
    "Segoe UI",
    "Arial",
];

/// What an egui context needs before a screen is drawn in it: fonts for the
/// characters egui's own lack. The system's fonts are found by script when
/// they are first needed (Chinese, Cyrillic, emoji); for marks, arrows and
/// subscripts the system's fonts that carry them are added up front. What
/// nothing can draw shows as a box, never as an error.
pub fn setup(ctx: &egui::Context) {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily, MissingGlyphPolicy};
    ctx.set_missing_glyph_policy(MissingGlyphPolicy::Tofu);
    ctx.add_font_provider(std::sync::Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
    let mut fonts = fontdb::Database::new();
    fonts.load_system_fonts();
    // each candidate the system has: its bytes and which of the needed
    // characters it draws
    let mut found: Vec<(Vec<u8>, Vec<char>)> = CANDIDATES
        .iter()
        .filter_map(|family| {
            let query = fontdb::Query {
                families: &[fontdb::Family::Name(family)],
                ..Default::default()
            };
            let id = fonts.query(&query)?;
            fonts.with_face_data(id, |data, index| {
                let face = ttf_parser::Face::parse(data, index).ok()?;
                let has: Vec<char> = NEEDED
                    .chars()
                    .filter(|c| face.glyph_index(*c).is_some())
                    .collect();
                (!has.is_empty()).then(|| (data.to_vec(), has))
            })?
        })
        .collect();
    let mut missing: Vec<char> = NEEDED.chars().collect();
    for n in 0..3 {
        // the one that draws the most of what is still missing
        let covers = |has: &[char]| has.iter().filter(|c| missing.contains(c)).count();
        let Some(best) = (0..found.len()).max_by_key(|i| covers(&found[*i].1)) else {
            break;
        };
        if covers(&found[best].1) == 0 {
            break;
        }
        let (bytes, has) = found.swap_remove(best);
        missing.retain(|c| !has.contains(c));
        ctx.add_font(FontInsert::new(
            &format!("marks-{n}"),
            egui::FontData::from_owned(bytes),
            vec![
                InsertFontFamily {
                    family: egui::FontFamily::Proportional,
                    priority: FontPriority::Lowest,
                },
                InsertFontFamily {
                    family: egui::FontFamily::Monospace,
                    priority: FontPriority::Lowest,
                },
            ],
        ));
    }
}
