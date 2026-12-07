//! Photometries: what a `<Photometry>` declares beside what its file says
//! (the values calculated from the embedded LDT / IES), its id, and the
//! diagrams of a photometry file: gldf.icu's ten views, wherever the editor
//! shows a light distribution.

use std::sync::Arc;

use eulumdat::diagram::{
    ButterflyDiagram, CartesianDiagram, ConeDiagram, FloodlightCartesianDiagram, HeatmapDiagram,
    IsocandelaDiagram, IsoluxDiagram, IsoluxParams, PolarDiagram, SvgTheme, YScale,
};
use eulumdat::{BugDiagram, Eulumdat, PhotometricSummary};
use gldf_rs_editor::GldfAction;

use super::pages::{id_field, size_text};
use super::{embedded, g, key_part, number_text, GldfEditor};
use crate::app::AppExt as _;
use crate::ui::{fill, key_of, parse_number, Effect, Env, Opt, Resource, Tone, Ui};

/// The light distributions read so far: file id → (the file's size, what
/// it held).
pub(super) type Read =
    Arc<std::sync::Mutex<std::collections::HashMap<String, (usize, Option<Arc<Eulumdat>>)>>>;

/// The diagrams of a light distribution (key, name).
pub(super) const DIAGRAMS: [(&str, &str); 10] = [
    ("polar", "Polar"),
    ("cartesian", "Cartesian"),
    ("heatmap", "Heatmap"),
    ("butterfly", "3D"),
    ("bug", "BUG"),
    ("lcs", "LCS"),
    ("cone", "Cone"),
    ("isocandela", "Isocandela"),
    ("isolux", "Isolux"),
    ("floodlight", "V-H"),
];

/// A declared number beside the calculated one: key, label, declared,
/// calculated, the action that declares it.
type NumberField = (
    &'static str,
    &'static str,
    Option<f64>,
    Option<f64>,
    fn(usize, Option<f64>) -> GldfAction,
);
/// The same for a text.
type TextField<'a> = (
    &'static str,
    &'static str,
    Option<&'a String>,
    Option<&'a String>,
    fn(usize, Option<String>) -> GldfAction,
);

/// The picture's size in its own units.
pub(super) const DIAGRAM_SIZE: (f64, f64) = (600.0, 500.0);

/// One diagram of a light distribution as SVG.
pub(super) fn diagram_svg(ldt: &Eulumdat, kind: &str, theme: &SvgTheme) -> String {
    let (w, h) = DIAGRAM_SIZE;
    let summary = PhotometricSummary::from_eulumdat(ldt);
    match kind {
        "cartesian" => {
            CartesianDiagram::from_eulumdat(ldt, w, h, 8).to_svg_with_summary(w, h, theme, &summary)
        }
        "heatmap" => {
            HeatmapDiagram::from_eulumdat(ldt, w, h).to_svg_with_summary(w, h, theme, &summary)
        }
        "butterfly" => ButterflyDiagram::from_eulumdat(ldt, w, h, 60.0).to_svg(w, h, theme),
        "bug" => BugDiagram::from_eulumdat(ldt).to_svg_with_details(w, h, theme),
        "lcs" => BugDiagram::from_eulumdat(ldt).to_lcs_svg(w, h, theme),
        "cone" => ConeDiagram::from_eulumdat(ldt, 8.0).to_svg(w, h, theme),
        "isocandela" => IsocandelaDiagram::from_eulumdat(ldt, w, h).to_svg(w, h, theme),
        "isolux" => {
            let params = IsoluxParams {
                mounting_height: 8.0,
                tilt_angle: 0.0,
                area_half_width: 20.0,
                area_half_depth: 20.0,
                grid_resolution: 50,
            };
            IsoluxDiagram::from_eulumdat(ldt, w, h, params).to_svg(w, h, theme)
        }
        "floodlight" => {
            FloodlightCartesianDiagram::from_eulumdat(ldt, w, h, YScale::Linear).to_svg(w, h, theme)
        }
        _ => PolarDiagram::from_eulumdat(ldt).to_svg_with_summary(w, h, theme, &summary),
    }
}

/// What a photometry file says of the values a `<Photometry>` declares
/// (ratios as fractions, as the schema wants them).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Calculated {
    pub lor: Option<f64>,
    pub efficacy: Option<f64>,
    pub dff: Option<f64>,
    pub dlor: Option<f64>,
    pub ulor: Option<f64>,
    pub cutoff: Option<f64>,
    pub luminance: Option<f64>,
    pub ugr_x: Option<f64>,
    pub ugr_y: Option<f64>,
    pub cie: Option<String>,
    pub code: Option<String>,
    pub bug: Option<String>,
}

impl Calculated {
    pub(super) fn of(ldt: &Eulumdat) -> Self {
        let d = eulumdat::GldfPhotometricData::from_eulumdat(ldt);
        let round = |v: f64, digits: i32| {
            let k = 10f64.powi(digits);
            (v * k).round() / k
        };
        let text = |s: String| (!s.trim().is_empty()).then_some(s);
        Self {
            lor: Some(round(d.light_output_ratio / 100.0, 4)),
            efficacy: Some(round(d.luminous_efficacy, 1)),
            dff: Some(round(d.downward_flux_fraction / 100.0, 4)),
            dlor: Some(round(d.downward_light_output_ratio / 100.0, 4)),
            ulor: Some(round(d.upward_light_output_ratio / 100.0, 4)),
            cutoff: Some(round(d.cut_off_angle, 1)),
            luminance: Some(d.luminaire_luminance.round()),
            ugr_x: d.ugr_4h_8h_705020.as_ref().map(|u| round(u.crosswise, 1)),
            ugr_y: d.ugr_4h_8h_705020.as_ref().map(|u| round(u.endwise, 1)),
            cie: text(d.cie_flux_code),
            code: text(d.photometric_code),
            bug: text(d.light_distribution_bug_rating),
        }
    }
}

impl GldfEditor {
    /// The light distribution an embedded file holds (read once per file;
    /// a file that is none gives `None`).
    pub(super) fn ldt_of(&self, file_id: &str) -> Option<Arc<Eulumdat>> {
        let (name, bytes) = {
            let doc = self.doc();
            let bytes = embedded(&doc.state, file_id)?.clone();
            let name = doc
                .state
                .product
                .general_definitions
                .files
                .file
                .iter()
                .find(|f| f.id == file_id)
                .map(|f| f.file_name.clone())
                .unwrap_or_default();
            (name, bytes)
        };
        let mut read = self.ldts.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((len, ldt)) = read.get(file_id) {
            if *len == bytes.len() {
                return ldt.clone();
            }
        }
        let ldt = crate::app::Luminaire::from_file(&name, &bytes)
            .ok()
            .map(|l| l.ldt.clone());
        read.insert(file_id.to_string(), (bytes.len(), ldt.clone()));
        ldt
    }

    /// A photometry file's diagram with the choice of its kind (one choice
    /// for the whole editor, so a look through several files keeps it).
    pub(super) fn diagram_panel(
        &self,
        ui: &mut Ui<'_, Self>,
        id: &str,
        file_id: &str,
        env: &Env,
        height: f32,
    ) -> bool {
        let Some(ldt) = self.ldt_of(file_id) else {
            return false;
        };
        let kind = if DIAGRAMS.iter().any(|(k, _)| *k == self.diagram) {
            self.diagram.clone()
        } else {
            "polar".to_string()
        };
        ui.group(id, |ui| {
            let options = DIAGRAMS.iter().map(|(k, n)| Opt::new(*k, *n)).collect();
            ui.choice(
                "kind",
                g("gldf.photometry.diagram", &env.lang),
                &kind,
                options,
            )
            .on_change(|m, key, _| m.diagram = key.to_string());
            let theme = super::super::svg_theme(env);
            let (points, lamps) = (ldt.intensities.len(), ldt.lamp_sets.len());
            let draw = (ldt.clone(), kind.clone());
            ui.svg(
                "svg",
                DIAGRAM_SIZE,
                key_of(&(file_id, points, lamps, &kind, env.dark, &env.lang)),
                move |_, _| Resource::svg(diagram_svg(&draw.0, &draw.1, &theme)),
            )
            .height(height);
        })
        .vertical();
        true
    }

    pub(super) fn photometry_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        let doc = self.doc();
        let gd = &doc.state.product.general_definitions;
        let list = gd
            .photometries
            .as_ref()
            .map(|p| p.photometry.clone())
            .unwrap_or_default();
        let files: Vec<(String, String, String)> = gd
            .files
            .file
            .iter()
            .map(|f| (f.id.clone(), f.file_name.clone(), f.content_type.clone()))
            .collect();
        let sizes: Vec<Option<usize>> = files
            .iter()
            .map(|(id, ..)| embedded(&doc.state, id).map(Vec::len))
            .collect();
        drop(doc);
        if list.is_empty() {
            ui.hint(&t.none_yet).id("empty");
        }
        ui.list("list", |ui| {
            for (i, p) in list.iter().enumerate() {
                ui.item(&format!("p_{}", key_part(&p.id)), |ui| {
                    let file_id = p
                        .photometry_file_reference
                        .as_ref()
                        .map(|r| r.file_id.clone())
                        .unwrap_or_default();
                    let file_name = files
                        .iter()
                        .find(|(id, ..)| *id == file_id)
                        .map(|(_, n, _)| n.clone())
                        .unwrap_or_default();
                    id_field(ui, &p.id, lang, |old_id, new_id| {
                        GldfAction::RenamePhotometry { old_id, new_id }
                    });
                    ui.mono(&file_name).id("file");
                    let d = p.descriptive_photometry.clone().unwrap_or_default();
                    let calc = self
                        .ldt_of(&file_id)
                        .map(|ldt| Calculated::of(&ldt))
                        .unwrap_or_default();
                    let ugr = d.ugr4_h8_h705020_lq.clone().unwrap_or_default();
                    // (key, label, declared, calculated, the action)
                    let numbers: [NumberField; 9] = [
                        (
                            "lor",
                            "LOR (0–1)",
                            d.light_output_ratio,
                            calc.lor,
                            |index, value| GldfAction::SetPhotometryLightOutputRatio {
                                index,
                                value,
                            },
                        ),
                        (
                            "efficacy",
                            "lm/W",
                            d.luminous_efficacy,
                            calc.efficacy,
                            |index, value| GldfAction::SetPhotometryLuminousEfficacy {
                                index,
                                value,
                            },
                        ),
                        (
                            "dff",
                            "DFF (0–1)",
                            d.downward_flux_fraction,
                            calc.dff,
                            |index, value| GldfAction::SetPhotometryDownwardFluxFraction {
                                index,
                                value,
                            },
                        ),
                        (
                            "dlor",
                            "DLOR (0–1)",
                            d.downward_light_output_ratio,
                            calc.dlor,
                            |index, value| GldfAction::SetPhotometryDownwardLOR { index, value },
                        ),
                        (
                            "ulor",
                            "ULOR (0–1)",
                            d.upward_light_output_ratio,
                            calc.ulor,
                            |index, value| GldfAction::SetPhotometryUpwardLOR { index, value },
                        ),
                        (
                            "cutoff",
                            "Cut-off (°)",
                            d.cut_off_angle,
                            calc.cutoff,
                            |index, value| GldfAction::SetPhotometryCutOffAngle { index, value },
                        ),
                        (
                            "luminance",
                            "cd/m²",
                            d.luminaire_luminance.map(f64::from),
                            calc.luminance,
                            |index, value| GldfAction::SetPhotometryLuminaireLuminance {
                                index,
                                value: value.map(|v| v.round() as i32),
                            },
                        ),
                        (
                            "ugr_x",
                            "UGR 4H 8H (X)",
                            ugr.x,
                            calc.ugr_x,
                            |index, value| GldfAction::SetPhotometryUgrX { index, value },
                        ),
                        (
                            "ugr_y",
                            "UGR 4H 8H (Y)",
                            ugr.y,
                            calc.ugr_y,
                            |index, value| GldfAction::SetPhotometryUgrY { index, value },
                        ),
                    ];
                    let texts: [TextField<'_>; 3] = [
                        (
                            "cie",
                            "CIE flux code",
                            d.cie_flux_code.as_ref(),
                            calc.cie.as_ref(),
                            |index, value| GldfAction::SetPhotometryCieFluxCode { index, value },
                        ),
                        (
                            "code",
                            "Photometric code",
                            d.photometric_code.as_ref(),
                            calc.code.as_ref(),
                            |index, value| GldfAction::SetPhotometryPhotometricCode {
                                index,
                                value,
                            },
                        ),
                        (
                            "bug",
                            "BUG",
                            d.light_distribution_bug_rating.as_ref(),
                            calc.bug.as_ref(),
                            |index, value| GldfAction::SetPhotometryBugRating { index, value },
                        ),
                    ];
                    // what is not declared and the file can give
                    let mut missing: Vec<GldfAction> = Vec::new();
                    ui.grid(200.0, |ui| {
                        for (key, label, declared, calculated, make) in numbers {
                            if let (None, Some(_)) = (declared, calculated) {
                                missing.push(make(i, calculated));
                            }
                            ui.text(key, label, &number_text(declared))
                                .placeholder(number_text(calculated))
                                .on_change(move |m, text, _| {
                                    let text = text.trim();
                                    if text.is_empty() {
                                        m.apply(make(i, None));
                                    } else if let Some(v) = parse_number(text) {
                                        m.apply(make(i, Some(v)));
                                    }
                                });
                        }
                        for (key, label, declared, calculated, make) in texts {
                            if let (None, Some(c)) = (declared, calculated) {
                                missing.push(make(i, Some(c.clone())));
                            }
                            ui.text(key, label, declared.map_or("", |v| v.as_str()))
                                .placeholder(calculated.cloned().unwrap_or_default())
                                .on_change(move |m, text, _| {
                                    let text = text.trim();
                                    m.apply(make(i, (!text.is_empty()).then(|| text.to_string())));
                                });
                        }
                    })
                    .id("fields");
                    if calc != Calculated::default() {
                        ui.hint(g("gldf.photometry.calc_hint", lang))
                            .id("calc_hint");
                    }
                    let id = p.id.clone();
                    ui.row(|ui| {
                        if calc != Calculated::default() {
                            let fill_in = missing.clone();
                            ui.button("fill_calc", g("gldf.photometry.fill_calc", lang))
                                .enabled(!fill_in.is_empty())
                                .on_press(move |m, _| {
                                    for action in fill_in.clone() {
                                        m.apply(action);
                                    }
                                });
                        }
                        if !file_id.is_empty() {
                            let (fid, name) = (file_id.clone(), file_name.clone());
                            if crate::screens::has_route(env, "diagrams") {
                                ui.button("open_in_app", &t.open_in_app)
                                    .on_press(move |m, cx| {
                                        let bytes = embedded(&m.doc().state, &fid).cloned();
                                        if let Some(bytes) = bytes {
                                            match cx.env.app.open_file(&name, &bytes) {
                                                Ok(_) => cx.effect(Effect::Navigate {
                                                    route: "diagrams".into(),
                                                    link: Vec::new(),
                                                }),
                                                Err(e) => m.notice = Some((Tone::Error, e)),
                                            }
                                        }
                                    });
                            }
                        }
                        ui.button("remove", g("gldf.photometry.remove", lang))
                            .confirm(fill(
                                &g("gldf.photometry.remove_confirm", lang),
                                &[("{id}", id.clone())],
                            ))
                            .on_press(move |m, _| {
                                m.apply(GldfAction::RemovePhotometry { id: id.clone() })
                            });
                    })
                    .wrap()
                    .id("actions");
                    self.diagram_panel(ui, "diagram", &file_id, env, 340.0);
                })
                .vertical();
            }
        })
        .hook("gldf-photometries")
        .fact("photometries", list.len());

        // photometry files no <Photometry> names
        let used: Vec<String> = list
            .iter()
            .filter_map(|p| p.photometry_file_reference.as_ref())
            .map(|r| r.file_id.clone())
            .collect();
        let loose: Vec<String> = files
            .iter()
            .zip(&sizes)
            .filter(|((id, _, ct), _)| ct.starts_with("ldc/") && !used.contains(id))
            .map(|((id, name, _), size)| {
                format!(
                    "{id} · {name} · {}",
                    size.map_or_else(String::new, size_text)
                )
            })
            .collect();
        if !loose.is_empty() {
            ui.notice(
                "loose",
                format!("{}\n{}", g("gldf.photometry.loose", lang), loose.join("\n")),
            )
            .tone(Tone::Warning);
        }
    }
}
