//! The GLDF editor: gldf.icu's editor (gldf-rs-editor's `GldfAction` →
//! `GldfState` reducer, the one its web, terminal and Python frontends
//! drive) as a shared screen. A product is started from the luminaire in
//! work, opened from a .gldf or begun empty; every edit is one reducer
//! action; the product is saved as a .gldf.
//!
//! The fields carry gldf.icu's own wording (gldf-rs-i18n, 7 languages;
//! Portuguese falls back to English there); only what Candelabra adds
//! (start from the luminaire, open in Candelabra) is in `ui.gldf`.
//!
//! One GLDF document per app ([`AppCtx::kept`](crate::app::AppCtx::kept)):
//! a tool opened in between finds it as it was left.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use gldf_rs::gldf::{DescriptiveAttributes, GldfProduct, Locale, LocaleFoo};
use gldf_rs::i18n::Translator;
use gldf_rs::EditableGldf;
use gldf_rs_editor::{GldfAction, GldfState};

use crate::app::AppExt as _;
use crate::ui::{fill, key_of, Cx, Effect, Env, LinkPairs, Opt, Resource, Screen, Tone, Ui};

mod attributes;
mod builder;
mod more;
mod pages;
mod panels;
mod photometry;
mod sources;
mod viewer;

/// The files the editor opens or takes into a product.
pub const FILES: [&str; 14] = [
    ".gldf", ".ldt", ".ies", ".xml", ".sensxml", ".l3d", ".spd", ".spdx", ".csv", ".png", ".jpg",
    ".jpeg", ".svg", ".pdf",
];

/// A shell that has gldf.icu's demo products among its own files (they are
/// fetched by name) says so.
pub const CAP_GLDF_DEMOS: &str = "gldf_demos";

/// gldf.icu's demo products: the file, what the button says.
pub const DEMOS: [(&str, &str); 5] = [
    ("prolumia_demo.gldf", "Prolumia demo"),
    ("slv_tria_2.gldf", "SLV Tria 2"),
    (
        "FLOODLIGHT_MAX_1200W_757_SYM_10_WAL_enriched.gldf",
        "Floodlight MAX 1200 W",
    ),
    ("LEDVANCE_FLOODLIGHT_MAX.gldf", "LEDVANCE Floodlight MAX"),
    ("biolux_hcl.gldf", "Biolux HCL"),
];

/// The app's GLDF document.
#[derive(Default)]
pub struct GldfDoc {
    /// gldf-rs-editor's state: the product, its embedded files.
    pub state: GldfState,
    /// The .gldf's file name.
    pub name: String,
    /// A product is open (opened, made or begun).
    pub open: bool,
    /// Counts the edits (what was saved is made anew).
    pub rev: u64,
}

/// What a file read for the editor is for.
#[derive(Clone, Debug, PartialEq)]
enum Purpose {
    /// A .gldf to open.
    Open,
    /// A file to take into the product.
    Add,
    /// A file for the builder.
    Builder(builder::Slot),
    /// An .ifc file to look at.
    Ifc,
}

/// The editor screen: a view of the app's [`GldfDoc`] and what is being
/// typed on its pages.
#[derive(Clone)]
pub struct GldfEditor {
    doc: Arc<Mutex<GldfDoc>>,
    /// The page shown (`Page` keys).
    pub page: String,
    /// The properties' scope: the product (`None`) or a variant.
    pub scope: Option<usize>,
    /// What the last action said.
    pub notice: Option<(Tone, String)>,
    reading: Vec<(String, String, Purpose)>,
    /// Drafts of the "add" rows.
    pub new_variant: String,
    pub new_source: String,
    /// What an export button made last (a serial, the bytes): the file a
    /// "save" effect hands over.
    pub made: (u64, Vec<u8>),
    /// The diagram a photometry file is shown as ([`photometry::DIAGRAMS`]).
    pub diagram: String,
    /// The format a variant's photometry is taken away in (a file ending).
    pub photometry_format: String,
    /// The height a sensor file's detection areas are cut at (the file, m;
    /// its own height while none is given), and idealised planning shapes.
    pub sensor_height: (String, f64),
    pub sensor_planning: bool,
    /// The height of the greenhouse map under a spectrum (m).
    pub grow_height: f64,
    /// The light distributions read from embedded files (file id → the
    /// file's size, what it held).
    ldts: photometry::Read,
    pub new_emitter: (String, String, String),
    /// The new emitter's kind (`fixed`, `changeable`, `multi`, `sensor`),
    /// name, sensor and multi-channel source.
    pub new_emitter_kind: String,
    pub new_emitter_name: String,
    pub new_emitter_sensor: String,
    pub new_emitter_multi: String,
    pub new_application: String,
    pub new_label: String,
    /// What the list of application areas is narrowed to.
    pub app_filter: String,
    /// The schema the product is checked against (rc-4 unless rc-3 is
    /// asked).
    pub rc3: bool,
    /// The last check: the document's revision and schema it was made for.
    pub report: Option<(u64, bool, gldf_rs_editor::ValidationReport)>,
    /// The product as IFC (STEP text, or why not), made for a revision.
    pub ifc_made: Option<(u64, Result<std::sync::Arc<String>, String>)>,
    /// An .ifc file opened to look at: its name, its text.
    pub ifc_file: Option<(String, std::sync::Arc<String>)>,
    /// A product the link names (`file=` one of the app's own, `url=` one
    /// from elsewhere), still to be asked of the shell.
    pub fetch: Option<String>,
    /// The light-emitting objects of each 3D model (geometry id → part
    /// names), read for the document's revision.
    pub leos: (u64, Vec<(String, Vec<gldf_rs::l3d_leo::LeoFootprint>)>),
    /// Drafts of a new cuboid (W, L, H) and cylinder (Ø, H), mm.
    pub cuboid: (String, String, String),
    pub cylinder: (String, String),
    /// The 3D model read last (the pictures of the Geometries and File
    /// Viewer pages), the view it is seen from and a drag under way.
    l3d: viewer::SharedL3d,
    pub l3d_view: crate::l3d_render::View,
    l3d_grab: Option<([f64; 2], crate::l3d_render::View)>,
    /// The file the File Viewer shows, the 3D model the Geometries page
    /// shows (ids; empty = the first).
    pub viewer_file: String,
    pub model_shown: String,
    /// The Raw Data page shows product.xml (else the JSON model).
    pub raw_xml: bool,
    /// gldf.icu's export options: DIALux-compatible spectra, spectra
    /// inlined into product.xml, photometry and spectrum merged into TM-33.
    pub export_dialux: bool,
    pub export_inline: bool,
    pub export_tm33: bool,
    /// gldf.icu's builder, while it is shown.
    pub builder: Option<builder::Builder>,
    /// The variant whose 3D model the Variants page shows.
    pub variant_3d: Option<usize>,
}

/// Where the app keeps its GLDF document.
const KEPT: &str = "gldf";

/// An embedded file's bytes by its `<File id>`: gldf-rs keys a file by its
/// id when its place in the archive is the usual one for its content type,
/// else by that place (`geo/x.l3d`, `ldc/y.ldt` …); this finds it either
/// way.
pub fn embedded<'a>(state: &'a GldfState, file_id: &str) -> Option<&'a Vec<u8>> {
    if let Some(bytes) = state.embedded_files.get(file_id) {
        return Some(bytes);
    }
    let name = state
        .product
        .general_definitions
        .files
        .file
        .iter()
        .find(|f| f.id == file_id)?
        .file_name
        .clone();
    state.embedded_files.get(&name).or_else(|| {
        state
            .embedded_files
            .iter()
            .find(|(k, _)| k.rsplit('/').next() == Some(name.as_str()))
            .map(|(_, v)| v)
    })
}

/// A variant as a luminaire of the app: the photometry of its first
/// emitter (else the product's first photometry file that reads), its 3D
/// model (an L3D) as the body. `None` without any photometry.
pub fn variant_luminaire(state: &GldfState, variant: usize) -> Option<crate::app::Luminaire> {
    let p = &state.product;
    let gd = &p.general_definitions;
    let v = p
        .product_definitions
        .variants
        .as_ref()
        .and_then(|v| v.variant.get(variant));
    let geometry = v.and_then(|v| v.geometry.as_ref());
    let luminaire = emitter_photometry(state, geometry).or_else(|| {
        // any photometry file of the product that reads
        gd.files
            .file
            .iter()
            .filter(|f| f.content_type.starts_with("ldc/"))
            .find_map(|f| {
                let bytes = embedded(state, &f.id)?;
                crate::app::Luminaire::from_file(&f.file_name, bytes).ok()
            })
    })?;
    // its body: the variant's 3D model
    let body = geometry
        .and_then(|g| g.model_geometry_reference.as_ref())
        .and_then(|m| {
            gd.geometries
                .as_ref()?
                .model_geometry
                .iter()
                .find(|g| g.id == m.geometry_id)
        })
        .and_then(|g| {
            g.geometry_file_reference
                .iter()
                .find_map(|r| embedded(state, &r.file_id))
        });
    Some(match body {
        Some(l3d) => luminaire.with_body(l3d.clone()),
        None => luminaire,
    })
}

/// The photometry of the emitter a variant's geometry shows (else the
/// product's first emitter).
fn emitter_photometry(
    state: &GldfState,
    geometry: Option<&gldf_rs::gldf::Geometry>,
) -> Option<crate::app::Luminaire> {
    let gd = &state.product.general_definitions;
    let emitter_id = geometry
        .and_then(|g| {
            g.model_geometry_reference
                .as_ref()
                .and_then(|m| m.emitter_reference.first().map(|r| r.emitter_id.clone()))
                .or_else(|| {
                    g.simple_geometry_reference
                        .as_ref()
                        .map(|s| s.emitter_id.clone())
                })
                .or_else(|| g.emitter_reference.first().map(|r| r.emitter_id.clone()))
        })
        .or_else(|| gd.emitters.as_ref()?.emitter.first().map(|e| e.id.clone()))?;
    let emitter = gd
        .emitters
        .as_ref()?
        .emitter
        .iter()
        .find(|e| e.id == emitter_id)?;
    let photometry_id = emitter
        .fixed_light_emitter
        .first()
        .map(|f| f.photometry_reference.photometry_id.clone())
        .or_else(|| {
            emitter
                .changeable_light_emitter
                .first()
                .map(|c| c.photometry_reference.photometry_id.clone())
        })?;
    let file_id = gd
        .photometries
        .as_ref()?
        .photometry
        .iter()
        .find(|p| p.id == photometry_id)?
        .photometry_file_reference
        .as_ref()?
        .file_id
        .clone();
    let file = gd.files.file.iter().find(|f| f.id == file_id)?;
    let bytes = embedded(state, &file_id)?;
    crate::app::Luminaire::from_file(&file.file_name, bytes).ok()
}

/// A .gldf opened by the app: the GLDF editor's document, its first
/// variant the luminaire in work (with its body) when it has photometry.
pub fn open_in_app(
    app: &crate::app::AppCtx,
    name: &str,
    bytes: &[u8],
) -> Result<crate::app::Opened, String> {
    let editable = EditableGldf::from_buf(bytes.to_vec()).map_err(|e| format!("{name}: {e:#}"))?;
    let doc = app.kept::<Mutex<GldfDoc>>(KEPT);
    let luminaire = {
        let mut d = doc.lock().unwrap_or_else(|e| e.into_inner());
        d.state.apply(GldfAction::LoadWithFiles {
            product: editable.product,
            embedded_files: editable.embedded_files,
        });
        d.name = name.rsplit(['/', '\\']).next().unwrap_or(name).to_string();
        d.open = true;
        d.rev += 1;
        variant_luminaire(&d.state, 0)
    };
    // (a product without photometry is still a product to edit)
    match luminaire {
        Some(luminaire) => app.set_luminaire(luminaire),
        None => app.touch(),
    }
    Ok(crate::app::Opened::Luminaire)
}

/// The app's GLDF document (the editor's; the Lisp console's GLDF
/// functions edit it too).
pub fn doc_of(env: &Env) -> Arc<Mutex<GldfDoc>> {
    env.app.kept::<Mutex<GldfDoc>>(KEPT)
}

/// The pages: key and gldf.icu's string for its title.
pub const PAGES: [(&str, &str); 28] = [
    ("overview", "gldf.nav.overview"),
    ("header", "gldf.nav.header"),
    ("identity", "gldf.identity.title"),
    ("variants", "gldf.nav.variants"),
    ("files", "gldf.nav.files"),
    ("viewer", "gldf.nav.file_viewer"),
    ("sources", "gldf.nav.light_sources"),
    ("emitters", "gldf.nav.emitters"),
    ("controlgear", "gldf.controlgear.title"),
    ("equipment", "gldf.equipment.title"),
    ("photometry", "gldf.nav.photometry"),
    ("electrical", "gldf.nav.electrical"),
    ("mechanical", "gldf.nav.mechanical"),
    ("applications", "gldf.nav.applications"),
    ("marketing", "gldf.marketing.title"),
    ("custom", "gldf.custom_properties.title"),
    ("geometry", "gldf.geometries.title"),
    ("pictures", "gldf.pictures.title"),
    ("mountings", "gldf.mountings.title"),
    ("emergency", "gldf.emergency.title"),
    ("sensors", "gldf.nav.sensors"),
    ("spectra", "gldf.spectra.title"),
    // (Candelabra's own title: gldf.icu has none)
    ("linkage", "linkage"),
    ("statistics", "gldf.nav.statistics"),
    ("raw", "gldf.nav.raw_data"),
    ("validation", "gldf.nav.validation"),
    ("export", "gldf.export.title"),
    ("ifc", "gldf.nav.ifc_viewer"),
];

/// gldf.icu's wording of `key` in the screen's language (gldf-rs-i18n has
/// no Portuguese: English there); the key's last part when it has none.
pub fn g(key: &str, lang: &str) -> String {
    static WORDS: OnceLock<gldf_rs_i18n::GldfStaticTranslator> = OnceLock::new();
    let words = WORDS.get_or_init(gldf_rs_i18n::GldfStaticTranslator::new);
    let lang = match lang {
        "de" | "en" | "es" | "fr" | "it" | "ru" | "zh" => lang,
        other if other.starts_with("zh") => "zh",
        _ => "en",
    };
    // (the L3D editor's words are its own crate's)
    if key.starts_with("l3d.") {
        return l3d_rs_app::words::word(key, lang);
    }
    words
        .t(key, lang)
        .unwrap_or_else(|| key.rsplit('.').next().unwrap_or(key).replace('_', " "))
}

/// The text of `texts` in `lang` (nothing when it has none in that
/// language).
pub(crate) fn text_in(texts: Option<&LocaleFoo>, lang: &str) -> String {
    texts
        .and_then(|f| f.locale.iter().find(|l| l.language == lang))
        .map(|l| l.value.clone())
        .unwrap_or_default()
}

/// What to show of `texts`: in `lang`, else in the first language it has.
pub(crate) fn shown_text(texts: Option<&LocaleFoo>, lang: &str) -> String {
    let own = text_in(texts, lang);
    if own.is_empty() {
        text_elsewhere(texts, lang)
    } else {
        own
    }
}

/// The text of `texts` in another language than `lang` (a field's hint
/// while it has none in `lang`).
pub(crate) fn text_elsewhere(texts: Option<&LocaleFoo>, lang: &str) -> String {
    texts
        .and_then(|f| {
            f.locale
                .iter()
                .find(|l| l.language != lang && !l.value.is_empty())
        })
        .map(|l| format!("{}: {}", l.language, l.value))
        .unwrap_or_default()
}

/// `texts` with its `lang` text set to `value` (the other languages kept).
pub(crate) fn with_text(texts: Option<&LocaleFoo>, lang: &str, value: &str) -> LocaleFoo {
    let mut out = texts.cloned().unwrap_or_default();
    match out.locale.iter_mut().find(|l| l.language == lang) {
        Some(l) => l.value = value.to_string(),
        None => out.locale.push(Locale {
            language: lang.to_string(),
            value: value.to_string(),
        }),
    }
    out
}

/// The descriptive attributes of the product (`None`) or a variant.
pub(crate) fn attributes(p: &GldfProduct, scope: Option<usize>) -> Option<&DescriptiveAttributes> {
    match scope {
        None => p
            .product_definitions
            .product_meta_data
            .as_ref()?
            .descriptive_attributes
            .as_ref(),
        Some(i) => p
            .product_definitions
            .variants
            .as_ref()?
            .variant
            .get(i)?
            .descriptive_attributes
            .as_ref(),
    }
}

/// A number as a field shows it (no needless zeros).
pub(crate) fn number_text(v: Option<f64>) -> String {
    v.map(|v| {
        let s = format!("{v:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    })
    .unwrap_or_default()
}

/// A name usable in an id (`[A-Za-z0-9_-]`).
pub(crate) fn key_part(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

impl GldfEditor {
    /// An editor of its own document (tests, a second window).
    pub fn alone() -> Self {
        Self::on(Arc::new(Mutex::new(GldfDoc::default())))
    }

    /// The app's editor.
    pub fn of(env: &Env) -> Self {
        Self::on(doc_of(env))
    }

    fn on(doc: Arc<Mutex<GldfDoc>>) -> Self {
        Self {
            doc,
            page: "overview".into(),
            scope: None,
            notice: None,
            reading: Vec::new(),
            new_variant: String::new(),
            new_source: String::new(),
            made: (0, Vec::new()),
            diagram: "polar".into(),
            photometry_format: "ldt".into(),
            sensor_height: (String::new(), 0.0),
            sensor_planning: false,
            grow_height: 2.0,
            ldts: Default::default(),
            new_emitter: (String::new(), String::new(), "1000".into()),
            new_emitter_kind: "fixed".into(),
            new_emitter_name: String::new(),
            new_emitter_sensor: String::new(),
            new_emitter_multi: String::new(),
            new_application: String::new(),
            new_label: String::new(),
            app_filter: String::new(),
            rc3: false,
            report: None,
            ifc_made: None,
            ifc_file: None,
            fetch: None,
            leos: (u64::MAX, Vec::new()),
            cuboid: ("100".into(), "100".into(), "50".into()),
            cylinder: ("100".into(), "50".into()),
            l3d: Default::default(),
            l3d_view: Default::default(),
            l3d_grab: None,
            viewer_file: String::new(),
            model_shown: String::new(),
            raw_xml: false,
            export_dialux: false,
            export_inline: false,
            export_tm33: false,
            builder: None,
            variant_3d: None,
        }
    }

    /// The document (for reading; edits go through [`apply`]).
    ///
    /// [`apply`]: GldfEditor::apply
    pub fn doc(&self) -> MutexGuard<'_, GldfDoc> {
        self.doc.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One edit: the reducer's action; what went wrong is said.
    pub fn apply(&mut self, action: GldfAction) {
        let error = {
            let mut doc = self.doc();
            doc.state.apply(action);
            doc.rev += 1;
            doc.state.last_error.clone()
        };
        self.notice = error.map(|e| (Tone::Error, e));
    }

    /// Open a .gldf's bytes (`name`: its file name).
    pub fn open_bytes(&mut self, name: &str, bytes: Vec<u8>, cx: &Cx<'_, Self>) {
        let t = &cx.env.locale.ui.gldf;
        // a photometry alone (EULUMDAT, IES, TM-33) becomes a whole product
        let made = if name.to_lowercase().ends_with(".gldf") {
            EditableGldf::from_buf(bytes).map_err(|e| format!("{e:#}"))
        } else {
            let text = String::from_utf8_lossy(&bytes);
            let made = if text
                .trim_start_matches('\u{feff}')
                .trim_start()
                .starts_with('<')
            {
                gldf_rs::convert::tm33_to_gldf(&bytes, name)
            } else {
                gldf_rs::convert::ldt_to_gldf(&bytes, name)
            };
            made.map(|buf| {
                let mut editable = EditableGldf::from_product(buf.gldf);
                for f in buf.files {
                    if let (Some(id), Some(content)) = (f.file_id, f.content) {
                        editable.embedded_files.insert(id, content);
                    }
                }
                editable
            })
        };
        let name = &match name.rsplit_once('.') {
            Some((stem, ext)) if !ext.eq_ignore_ascii_case("gldf") => format!("{stem}.gldf"),
            _ => name.to_string(),
        };
        match made {
            Ok(editable) => {
                {
                    let mut doc = self.doc();
                    doc.state.apply(GldfAction::LoadWithFiles {
                        product: editable.product,
                        embedded_files: editable.embedded_files,
                    });
                    doc.name = name.to_string();
                    doc.open = true;
                    doc.rev += 1;
                }
                self.page = "overview".into();
                self.scope = None;
                self.notice = Some((Tone::Good, fill(&t.opened, &[("{name}", name.to_string())])));
            }
            Err(e) => {
                self.notice = Some((
                    Tone::Error,
                    fill(&t.failed, &[("{name}", name.to_string()), ("{error}", e)]),
                ));
            }
        }
    }

    /// A product made from the app's luminaire (its GLDF, as File › GLDF
    /// saves it), then edited here.
    pub fn new_from_luminaire(&mut self, cx: &Cx<'_, Self>) {
        let Some(l) = cx.env.app.luminaire() else {
            self.notice = Some((Tone::Error, cx.env.locale.ui.gldf.no_luminaire.clone()));
            return;
        };
        let base = l
            .name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&l.name)
            .rsplit_once('.')
            .map_or(l.name.as_str(), |(stem, _)| stem)
            .to_string();
        match crate::gldf_export::document_gldf(&base, &l.doc, &l.ldt) {
            Ok(bytes) => self.open_bytes(&crate::gldf_export::gldf_name(&l.name), bytes, cx),
            Err(e) => self.notice = Some((Tone::Error, e)),
        }
    }

    /// An empty product.
    pub fn new_empty(&mut self, cx: &Cx<'_, Self>) {
        {
            let mut doc = self.doc();
            doc.state.apply(GldfAction::Reset);
            doc.state
                .apply(GldfAction::SetCreatedWithApplication(crate::created_with()));
            // its ids, as the schema wants them (gldf-rs's own: random,
            // seeded by the clock every platform has)
            let product = &mut doc.state.product;
            product.header.unique_gldf_id = Some(gldf_rs::gldf::header::make_uuid_v4_public());
            product
                .product_definitions
                .product_meta_data
                .get_or_insert_with(Default::default)
                .unique_product_id = gldf_rs::gldf::header::make_uuid_v4_public();
            doc.state.is_modified = false;
            doc.name = "product.gldf".into();
            doc.open = true;
            doc.rev += 1;
        }
        self.page = "header".into();
        self.scope = None;
        self.notice = None;
        let _ = cx;
    }

    /// The light-emitting objects of the product's 3D models.
    fn read_leos(&mut self) {
        let doc = self.doc();
        if self.leos.0 == doc.rev {
            return;
        }
        let models = doc
            .state
            .product
            .general_definitions
            .geometries
            .as_ref()
            .map(|g| g.model_geometry.clone())
            .unwrap_or_default();
        let leos = models
            .iter()
            .map(|m| {
                let parts = m
                    .geometry_file_reference
                    .iter()
                    .find_map(|r| embedded(&doc.state, &r.file_id))
                    .and_then(|bytes| gldf_rs::l3d_leo::extract_leos(bytes).ok())
                    .unwrap_or_default();
                (m.id.clone(), parts)
            })
            .collect();
        let rev = doc.rev;
        drop(doc);
        self.leos = (rev, leos);
    }

    /// A file picked or dropped: read, then opened or taken in.
    fn picked(&mut self, name: &str, token: &str, cx: &mut Cx<'_, Self>) {
        let lower = name.to_lowercase();
        // while the builder is open, what is dropped goes into its slots
        if self.builder.is_some() {
            let slot = match lower.rsplit_once('.').map_or("", |(_, e)| e) {
                "l3d" => Some(builder::Slot::Geometry),
                "sensxml" | "sensldt" => Some(builder::Slot::Sensor),
                "ldt" | "ies" | "xml" => Some(builder::Slot::Photometry),
                _ => None,
            };
            if let Some(slot) = slot {
                self.reading
                    .push((token.to_string(), name.to_string(), Purpose::Builder(slot)));
                cx.effect(Effect::ReadFile {
                    token: token.to_string(),
                });
                return;
            }
        }
        // with no product open, a photometry opens as one
        let alone = !self.doc().open && [".ldt", ".ies", ".xml"].iter().any(|e| lower.ends_with(e));
        let purpose = if lower.ends_with(".gldf") || alone {
            Purpose::Open
        } else {
            Purpose::Add
        };
        self.reading
            .push((token.to_string(), name.to_string(), purpose));
        cx.effect(Effect::ReadFile {
            token: token.to_string(),
        });
    }

    /// A file into the product, by what it is: photometry, sensor, model,
    /// spectrum, picture, else a plain file.
    pub fn add_file(&mut self, name: &str, bytes: Vec<u8>) {
        let lower = name.to_lowercase();
        let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
        let filename = name.to_string();
        let text = || String::from_utf8_lossy(&bytes).into_owned();
        let sensor_ldt = || {
            eulumdat::Eulumdat::parse(&text())
                .map(|l| eulumdat::sensor::is_sensor_ldt(&l))
                .unwrap_or(false)
        };
        let action = match ext {
            "ldt" if sensor_ldt() => GldfAction::AddSensorFile { bytes, filename },
            "ldt" | "ies" => GldfAction::AddPhotometryFile { bytes, filename },
            "sensxml" => GldfAction::AddSensorFile { bytes, filename },
            "xml" if text().contains("<SensXML") => GldfAction::AddSensorFile { bytes, filename },
            "l3d" => GldfAction::ImportL3dFile { bytes, filename },
            "spd" | "spdx" | "csv" => GldfAction::ImportSpectrumFile { bytes, filename },
            "png" | "jpg" | "jpeg" => GldfAction::AddProductPictureFile {
                bytes,
                filename,
                image_type: "Product Picture".into(),
            },
            _ => GldfAction::AddFileWithBytes { bytes, filename },
        };
        self.apply(action);
    }

    /// The choice of the texts' language: the product's languages first,
    /// then more to add (ISO 639-1, as GLDF writes them).
    fn languages(&self) -> Vec<Opt> {
        const MORE: [&str; 18] = [
            "en", "de", "fr", "es", "it", "nl", "pl", "pt", "ru", "zh", "ja", "ko", "sv", "da",
            "fi", "nb", "cs", "tr",
        ];
        let doc = self.doc();
        let mut has = gldf_rs_editor::collect_languages(&doc.state.product);
        let active = doc.state.active_language.clone();
        if !active.is_empty() && !has.contains(&active) {
            has.push(active);
        }
        drop(doc);
        let mut options: Vec<Opt> = has.iter().map(|l| Opt::new(l, l)).collect();
        options.extend(
            MORE.iter()
                .filter(|l| !has.iter().any(|h| h == *l))
                .map(|l| Opt::new(*l, *l).group("+")),
        );
        options
    }

    fn toolbar(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let t = &env.locale.ui.gldf;
        let has_luminaire = env.app.luminaire().is_some();
        let (open, name, modified, rev, lang) = {
            let doc = self.doc();
            (
                doc.open,
                doc.name.clone(),
                doc.state.is_modified,
                doc.rev,
                doc.state.active_language.clone(),
            )
        };
        ui.row(|ui| {
            ui.button("new_from", &t.new_from)
                .enabled(has_luminaire)
                .on_press(|m, cx| m.new_from_luminaire(cx));
            ui.file_pick("open", &t.open)
                .accept(&[".gldf", ".ldt", ".ies", ".xml"])
                .on_file(|m, file, cx| {
                    m.reading
                        .push((file.token.to_string(), file.name.to_string(), Purpose::Open));
                    cx.effect(Effect::ReadFile {
                        token: file.token.to_string(),
                    });
                });
            ui.button("new_empty", &t.new_empty)
                .on_press(|m, cx| m.new_empty(cx));
            ui.button("builder", &t.builder)
                .help(&t.b_about)
                .on_press(|m, cx| m.builder = Some(builder::Builder::of(cx.env)));
            if open {
                ui.button("save", &t.save)
                    .primary()
                    .hook("gldf-save")
                    .on_press(|m, cx| {
                        // (what is saved is the product as it is now)
                        let name = {
                            let mut doc = m.doc();
                            doc.state.is_modified = false;
                            doc.name.clone()
                        };
                        cx.effect(Effect::SaveFile {
                            name,
                            mime: "application/zip".into(),
                            resource: "gldf".into(),
                        });
                    });
            }
            if open {
                // the product put away (asked first while it has changes)
                let close = ui.button("close", g("gldf.common.close", &env.lang));
                let close = if modified {
                    close.confirm(g("gldf.common.confirm_close", &env.lang))
                } else {
                    close
                };
                close.on_press(|m, _| {
                    {
                        let mut doc = m.doc();
                        doc.state.apply(GldfAction::Reset);
                        doc.open = false;
                        doc.name.clear();
                        doc.rev += 1;
                    }
                    m.page = "overview".into();
                    m.scope = None;
                    m.notice = None;
                });
            }
        })
        .wrap()
        .id("bar");
        if !open {
            return;
        }
        // the product saved, made when the shell fetches it
        ui.resource("gldf", key_of(&rev), |m, _| {
            match m.doc().state.save_to_buf() {
                Ok(bytes) => Resource::bytes("application/zip", bytes),
                Err(e) => Resource::text(format!("{e:#}")),
            }
        });
        let languages = self.languages();
        ui.row(|ui| {
            ui.value("file", "GLDF", &name)
                .detail(if modified {
                    t.modified.clone()
                } else {
                    String::new()
                })
                .fact("modified", modified);
            ui.choice("language", &t.language, &lang, languages)
                .on_change(|m, key, _| m.apply(GldfAction::SetActiveLanguage(key.to_string())));
        })
        .wrap()
        .id("status");
    }

    /// How many there are of what a page lists (its tab says so).
    fn counts(&self) -> Vec<(&'static str, usize)> {
        let doc = self.doc();
        let p = &doc.state.product;
        let gd = &p.general_definitions;
        let mut counts = vec![
            (
                "variants",
                p.product_definitions
                    .variants
                    .as_ref()
                    .map_or(0, |v| v.variant.len()),
            ),
            ("files", gd.files.file.len()),
            (
                "sources",
                gd.light_sources.as_ref().map_or(0, |l| {
                    l.fixed_light_source.len()
                        + l.changeable_light_source.len()
                        + l.multi_channel_light_source.len()
                }),
            ),
            (
                "emitters",
                gd.emitters.as_ref().map_or(0, |e| e.emitter.len()),
            ),
            (
                "controlgear",
                gd.control_gears
                    .as_ref()
                    .map_or(0, |c| c.control_gear.len()),
            ),
            (
                "equipment",
                gd.equipments.as_ref().map_or(0, |e| e.equipment.len()),
            ),
            (
                "photometry",
                gd.photometries.as_ref().map_or(0, |p| p.photometry.len()),
            ),
            (
                "geometry",
                gd.geometries
                    .as_ref()
                    .map_or(0, |g| g.simple_geometry.len() + g.model_geometry.len()),
            ),
            ("sensors", gd.sensors.as_ref().map_or(0, |s| s.sensor.len())),
            (
                "spectra",
                gd.spectrums.as_ref().map_or(0, |s| s.spectrum.len()),
            ),
        ];
        if let Some((rev, _, report)) = &self.report {
            if *rev == doc.rev {
                counts.push(("validation", report.total()));
            }
        }
        counts
    }

    fn overview(&self, ui: &mut Ui<'_, Self>, lang: &str) {
        let doc = self.doc();
        let p = &doc.state.product;
        let gd = &p.general_definitions;
        let meta = p.product_definitions.product_meta_data.as_ref();
        let text_lang = doc.state.active_language.clone();
        let count = |n: usize| n.to_string();
        let more = |n: usize| {
            fill(
                &g("gldf.overview.more_count", lang),
                &[("{n}", n.to_string())],
            )
        };
        // how the product stands with the schema and the checks
        if let Some((rev, _, report)) = &self.report {
            if *rev == doc.rev {
                let tone = if report.error_count() > 0 {
                    Tone::Error
                } else if report.is_clean() {
                    Tone::Good
                } else {
                    Tone::Warning
                };
                ui.row(|ui| {
                    ui.notice(
                        "validation",
                        format!("{}: {}", g("gldf.nav.validation", lang), report.headline()),
                    )
                    .tone(tone)
                    .fact("problems", report.total());
                    if !report.is_clean() {
                        ui.button("to_validation", g("gldf.nav.validation", lang))
                            .on_press(|m, _| m.page = "validation".into());
                    }
                })
                .wrap()
                .id("validation_row");
            }
        }
        let variants = p
            .product_definitions
            .variants
            .as_ref()
            .map(|v| v.variant.clone())
            .unwrap_or_default();
        let photometries = gd.photometries.as_ref().map_or(0, |p| p.photometry.len());
        let (fixed, changeable, multi) = gd.light_sources.as_ref().map_or((0, 0, 0), |l| {
            (
                l.fixed_light_source.len(),
                l.changeable_light_source.len(),
                l.multi_channel_light_source.len(),
            )
        });
        let emitters = gd.emitters.as_ref().map_or(0, |e| e.emitter.len());
        let sensors = gd.sensors.as_ref().map_or(0, |s| s.sensor.len());
        let geometries = gd
            .geometries
            .as_ref()
            .map_or(0, |g| g.simple_geometry.len() + g.model_geometry.len());
        let spectra = gd.spectrums.as_ref().map_or(0, |s| s.spectrum.len());
        let gears = gd
            .control_gears
            .as_ref()
            .map(|c| c.control_gear.clone())
            .unwrap_or_default();
        let equipment = gd.equipments.as_ref().map_or(0, |e| e.equipment.len());
        let name = shown_text(meta.and_then(|m| m.name.as_ref()), &text_lang);
        let fv = &p.header.format_version;
        let version = match fv.pre_release {
            Some(rc) => format!("{}.{} rc.{rc}", fv.major, fv.minor),
            None => format!("{}.{}", fv.major, fv.minor),
        };
        let manufacturer = if p.header.manufacturer.trim().is_empty() {
            g("gldf.overview.unknown_manufacturer", lang)
        } else {
            p.header.manufacturer.clone()
        };
        ui.grid(150.0, |ui| {
            ui.value("name", g("gldf.overview.product_name", lang), &name)
                .card();
            ui.value(
                "manufacturer",
                g("gldf.overview.manufacturer", lang),
                &manufacturer,
            )
            .card();
            for (id, key, n) in [
                ("variants", "gldf.overview.variants", variants.len()),
                ("files", "gldf.overview.files", gd.files.file.len()),
                ("photometries", "gldf.overview.photometries", photometries),
                (
                    "sources",
                    "gldf.overview.light_sources",
                    fixed + changeable + multi,
                ),
                ("emitters", "gldf.overview.emitters", emitters),
                ("sensors", "gldf.overview.sensors", sensors),
                ("geometries", "gldf.overview.geometry", geometries),
                ("spectra", "gldf.overview.spectra", spectra),
            ] {
                ui.value(id, g(key, lang), count(n)).card().fact("n", n);
            }
            if !gears.is_empty() {
                let dimmable = gears.iter().filter(|c| c.dimmable == Some(true)).count();
                let label = if dimmable == gears.len() {
                    g("gldf.overview.all_dimmable", lang)
                } else if dimmable > 0 {
                    fill(
                        &g("gldf.overview.n_dimmable", lang),
                        &[("{n}", dimmable.to_string())],
                    )
                } else {
                    g("gldf.overview.control_gear", lang)
                };
                ui.value("gears", label, count(gears.len())).card();
            }
            if equipment > 0 {
                ui.value(
                    "equipment",
                    g("gldf.overview.equipment", lang),
                    count(equipment),
                )
                .card();
            }
            ui.value("version", g("gldf.overview.format_version", lang), &version)
                .card();
            ui.value(
                "created_with",
                g("gldf.overview.created_with", lang),
                &p.header.created_with_application,
            )
            .card();
            if !p.header.author.trim().is_empty() {
                ui.value("author", g("gldf.overview.author", lang), &p.header.author)
                    .card();
            }
            if !p.header.creation_time_code.trim().is_empty() {
                ui.value(
                    "created",
                    g("gldf.overview.creation_date", lang),
                    p.header.creation_time_code.replace('T', " "),
                )
                .card();
            }
        })
        .id("numbers")
        .hook("gldf-overview");

        // the files, by what they are (three of each, then how many more)
        ui.section("files_card", g("gldf.overview.files", lang), |ui| {
            for (id, key, prefix) in [
                ("photometric", "gldf.overview.photometric", &["ldc/"][..]),
                ("images", "gldf.overview.images", &["image/"][..]),
                ("geometry", "gldf.overview.geometry", &["geo/"][..]),
            ] {
                let names: Vec<&str> = gd
                    .files
                    .file
                    .iter()
                    .filter(|f| prefix.iter().any(|p| f.content_type.starts_with(p)))
                    .map(|f| f.file_name.as_str())
                    .collect();
                if names.is_empty() {
                    continue;
                }
                let mut shown = names.iter().take(3).copied().collect::<Vec<_>>().join(", ");
                if names.len() > 3 {
                    shown = format!("{shown} {}", more(names.len() - 3));
                }
                ui.value(id, format!("{} ({})", g(key, lang), names.len()), shown);
            }
        });

        // the light sources: name, id, colour
        ui.section(
            "sources_card",
            g("gldf.overview.light_sources", lang),
            |ui| {
                let colour = |c: Option<
                    &gldf_rs::gldf::general_definitions::lightsources::ColorInformation,
                >| {
                    let mut chips = Vec::new();
                    if let Some(c) = c {
                        if let Some(k) = c.correlated_color_temperature {
                            chips.push(format!("{k} K"));
                        }
                        if let Some(r) = &c.color_temperature_adjusting_range {
                            chips.push(format!(
                                "{}–{} K",
                                r.lower.map_or("?".into(), |v| v.to_string()),
                                r.upper.map_or("?".into(), |v| v.to_string())
                            ));
                        }
                        if let Some(ra) = c.color_rendering_index {
                            chips.push(format!("Ra {ra}"));
                        }
                    }
                    chips
                };
                let mut rows: Vec<(String, String)> = Vec::new();
                if let Some(l) = &gd.light_sources {
                    for f in &l.fixed_light_source {
                        let mut chips = vec![g("gldf.overview.fixed", lang)];
                        chips.extend(colour(f.color_information.as_ref()));
                        let name = shown_text(Some(&f.name), &text_lang);
                        rows.push((format!("{name} ({})", f.id), chips.join(" · ")));
                    }
                    for c in &l.changeable_light_source {
                        let mut chips = vec![g("gldf.overview.changeable", lang)];
                        chips.extend(colour(c.color_information.as_ref()));
                        let name = shown_text(Some(&c.name), &text_lang);
                        rows.push((format!("{name} ({})", c.id), chips.join(" · ")));
                    }
                    for m in &l.multi_channel_light_source {
                        rows.push((m.id.clone(), g("gldf.emitters.kind_multi_channel", lang)));
                    }
                }
                if rows.is_empty() {
                    ui.hint(g("gldf.overview.no_light_sources", lang))
                        .id("none");
                }
                for (k, (title, chips)) in rows.iter().take(5).enumerate() {
                    ui.value(&format!("s{k}"), title, chips);
                }
                if rows.len() > 5 {
                    ui.hint(more(rows.len() - 5)).id("more");
                }
            },
        );

        // the variants: name, id, what they say of themselves, colours
        ui.section("variants_card", g("gldf.overview.variants", lang), |ui| {
            if variants.is_empty() {
                ui.hint(g("gldf.overview.no_variants", lang)).id("none");
            }
            for (k, v) in variants.iter().take(10).enumerate() {
                let name = shown_text(v.name.as_ref(), &text_lang);
                let title = if name.is_empty() {
                    v.id.clone()
                } else {
                    format!("{name} ({})", v.id)
                };
                let mut about = Vec::new();
                let description = shown_text(v.description.as_ref(), &text_lang);
                if !description.is_empty() {
                    about.push(description.chars().take(120).collect::<String>());
                }
                let rals: Vec<String> = v
                    .descriptive_attributes
                    .as_ref()
                    .and_then(|d| d.marketing.as_ref())
                    .and_then(|m| m.housing_colors.as_ref())
                    .map(|h| {
                        h.housing_color
                            .iter()
                            .filter_map(|c| c.ral.map(|r| format!("RAL {r}")))
                            .collect()
                    })
                    .unwrap_or_default();
                about.extend(rals);
                ui.value(&format!("v{k}"), title, about.join(" · "));
            }
            if variants.len() > 10 {
                ui.hint(more(variants.len() - 10)).id("more");
            }
        });
    }
}

impl Screen for GldfEditor {
    const ROUTE: &'static str = "gldf";

    fn open(env: &Env, link: &LinkPairs) -> Self {
        let mut editor = Self::of(env);
        // a product the link names: fetched once the screen is up
        editor.fetch = link
            .iter()
            .find(|(k, _)| k == "url" || k == "file")
            .map(|(_, v)| v.clone())
            .filter(|v| !v.trim().is_empty());
        if let Some((_, page)) = link.iter().find(|(k, _)| k == "page") {
            if PAGES.iter().any(|(k, _)| k == page) {
                editor.page = page.clone();
            }
        }
        editor
    }

    fn link(&self) -> LinkPairs {
        if self.page == "overview" {
            Vec::new()
        } else {
            vec![("page".into(), self.page.clone())]
        }
    }

    fn derive(&mut self, cx: &mut Cx<'_, Self>) {
        if let Some(url) = self.fetch.take() {
            let name = url
                .split(['?', '#'])
                .next()
                .unwrap_or(&url)
                .rsplit('/')
                .next()
                .unwrap_or("product.gldf")
                .to_string();
            cx.effect(Effect::Fetch {
                id: format!("open:{name}"),
                url,
            });
        }
        if self.page == "geometry" {
            self.read_leos();
        }
        if self.page == "ifc" {
            let doc = self.doc();
            let rev = doc.rev;
            if doc.open && self.ifc_made.as_ref().map(|(r, _)| *r) != Some(rev) {
                let made = doc
                    .state
                    .export_ifc()
                    .map(std::sync::Arc::new)
                    .map_err(|e| format!("{e:#}"));
                drop(doc);
                self.ifc_made = Some((rev, made));
            }
        }
        if !matches!(self.page.as_str(), "validation" | "overview") {
            return;
        }
        let doc = self.doc();
        if !doc.open {
            return;
        }
        let key = (doc.rev, self.rc3);
        if self.report.as_ref().map(|(r, s, _)| (*r, *s)) == Some(key) {
            return;
        }
        let schema = if self.rc3 {
            gldf_rs::GldfSchemaVersion::Rc3
        } else {
            gldf_rs::GldfSchemaVersion::Rc4
        };
        let report = gldf_rs_editor::validation_report(
            &doc.state.product,
            &doc.state.embedded_files,
            schema,
        );
        drop(doc);
        self.report = Some((key.0, key.1, report));
    }

    fn bytes(&mut self, name: &str, bytes: Vec<u8>, cx: &mut Cx<'_, Self>) {
        if let Some(file) = name.strip_prefix("open:") {
            if bytes.is_empty() {
                let t = &cx.env.locale.ui.gldf;
                self.notice = Some((
                    Tone::Error,
                    fill(
                        &t.failed,
                        &[("{name}", file.to_string()), ("{error}", "—".into())],
                    ),
                ));
            } else {
                self.open_bytes(file, bytes, cx);
            }
            return;
        }
        let Some(at) = self
            .reading
            .iter()
            .position(|(token, _, _)| name == format!("file:{token}"))
        else {
            return;
        };
        let (_, file, purpose) = self.reading.remove(at);
        if bytes.is_empty() {
            let t = &cx.env.locale.ui.gldf;
            self.notice = Some((
                Tone::Error,
                fill(&t.failed, &[("{name}", file), ("{error}", "—".into())]),
            ));
            return;
        }
        match purpose {
            Purpose::Builder(slot) => self.builder_file(slot, file, bytes),
            Purpose::Ifc => {
                self.ifc_file = Some((
                    file,
                    std::sync::Arc::new(String::from_utf8_lossy(&bytes).into_owned()),
                ));
            }
            Purpose::Open => self.open_bytes(&file, bytes, cx),
            Purpose::Add => {
                if !self.doc().open {
                    self.new_empty(cx);
                }
                self.add_file(&file, bytes);
                if self.notice.is_none() {
                    self.page = "files".into();
                }
            }
        }
    }

    fn view(&self, ui: &mut Ui<'_, Self>) {
        let env = ui.env();
        let t = &env.locale.ui.gldf;
        let lang = env.lang.clone();
        ui.screen()
            .title(&t.title)
            .accept(&FILES)
            .on_file(|m, file, cx| m.picked(file.name, file.token, cx));
        ui.hint(&t.intro).id("intro");
        self.toolbar(ui, env);
        if let Some((tone, text)) = &self.notice {
            ui.notice("notice", text).tone(*tone);
        }
        if let Some(b) = &self.builder {
            self.builder_view(ui, env, b);
            return;
        }
        if !self.doc().open {
            ui.hint(&t.nothing).id("nothing");
            // gldf.icu's demo products, where the shell has them
            if env.has(CAP_GLDF_DEMOS) {
                ui.row(|ui| {
                    for (k, (file, title)) in DEMOS.iter().enumerate() {
                        ui.button(&format!("demo{k}"), *title)
                            .on_press(move |_, cx| {
                                cx.effect(Effect::Fetch {
                                    id: format!("open:{file}"),
                                    url: file.to_string(),
                                })
                            });
                    }
                })
                .wrap()
                .id("demos");
            }
            return;
        }
        let counts = self.counts();
        let tabs: Vec<Opt> = PAGES
            .iter()
            .map(|(key, title)| {
                let title = if *key == "linkage" {
                    t.linkage.clone()
                } else {
                    g(title, &lang)
                };
                // how many there are of what the page lists
                match counts.iter().find(|(page, n)| page == key && *n > 0) {
                    Some((_, n)) => Opt::new(*key, format!("{title} ({n})")),
                    None => Opt::new(*key, title),
                }
            })
            .collect();
        ui.tabs("page", &self.page, tabs, |ui| match self.page.as_str() {
            "header" => self.header_page(ui, env),
            "identity" => self.identity_page(ui, env),
            "variants" => self.variants_page(ui, env),
            "files" => self.files_page(ui, env),
            "sources" => self.sources_page(ui, env),
            "emitters" => self.emitters_page(ui, env),
            "photometry" => self.photometry_page(ui, env),
            "electrical" => self.electrical_page(ui, env),
            "mechanical" => self.mechanical_page(ui, env),
            "applications" => self.applications_page(ui, env),
            "validation" => self.validation_page(ui, env),
            "marketing" => self.marketing_page(ui, env),
            "geometry" => self.geometry_page(ui, env),
            "pictures" => self.pictures_page(ui, env),
            "mountings" => self.mountings_page(ui, env),
            "emergency" => self.emergency_page(ui, env),
            "sensors" => self.sensors_page(ui, env),
            "spectra" => self.spectra_page(ui, env),
            "viewer" => self.viewer_page(ui, env),
            "controlgear" => self.controlgear_page(ui, env),
            "equipment" => self.equipment_page(ui, env),
            "custom" => self.custom_page(ui, env),
            "linkage" => self.linkage_page(ui, env),
            "statistics" => self.statistics_page(ui, env),
            "raw" => self.raw_page(ui, env),
            "export" => self.export_page(ui, env),
            "ifc" => self.ifc_page(ui, env),
            _ => self.overview(ui, &lang),
        })
        .on_change(|m, key, _| m.page = key.to_string());
    }
}

#[cfg(test)]
mod tests;
