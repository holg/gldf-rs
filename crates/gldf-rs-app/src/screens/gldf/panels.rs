//! What a spectrum and a sensor file show, wherever the editor shows one
//! (the Spectra and Sensors pages, the File Viewer): gldf.icu's spectrum
//! panel (chart, colour values, TM-30, greenhouse map) and its detection
//! analysis of a sensor.

use eulumdat::atla::colorimetry;
use eulumdat::atla::greenhouse::{GreenhouseDiagram, GreenhouseTheme};
use eulumdat::atla::spectral::{SpectralDiagram, SpectralTheme};
use eulumdat::atla::tm30::{calculate_tm30, Tm30Theme};
use eulumdat::atla::types::{Emitter, LuminaireOpticalData, SpectralUnits};
use eulumdat::atla::SpectralDistribution;
use eulumdat::sensor::{Motion, Quality, SensorFile, SensorWarning};
use gldf_rs::gldf::general_definitions::photometries::Spectrum;
use gldf_rs::gldf::GldfProduct;

use super::{embedded, g, GldfEditor};
use crate::ui::{key_of, Column, Env, Resource, Row, Tone, Ui};

/// A spectrum from a file's bytes: `.spd` / `.spdx` / `.csv`, or the first
/// emitter's spectrum of a TM-33 / ATLA document.
pub(super) fn spectrum_of_file(name: &str, bytes: &[u8]) -> Result<SpectralDistribution, String> {
    let text = crate::app::text_of(bytes);
    let head: String = text.chars().take(400).collect();
    if head.contains("<IESTM33") || head.contains("<LuminaireOpticalData") {
        let doc = eulumdat::atla::parse(&text).map_err(|e| e.to_string())?;
        return doc
            .emitters
            .into_iter()
            .find_map(|e| e.spectral_distribution)
            .ok_or_else(|| "no spectrum in the file".to_string());
    }
    crate::app::spectrum_from_file(name, &text)
}

/// The spectrum a `<Spectrum>` gives as points of its own.
fn inline_spectrum(spectrum: &Spectrum) -> Option<SpectralDistribution> {
    let mut points: Vec<(f64, f64)> = spectrum
        .intensity
        .iter()
        .filter_map(|i| Some((i.wavelength? as f64, i.value?)))
        .collect();
    points.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    if points.len() < 2 {
        return None;
    }
    let wavelengths: Vec<f64> = points.iter().map(|p| p.0).collect();
    let step = wavelengths[1] - wavelengths[0];
    let even = wavelengths
        .windows(2)
        .all(|w| (w[1] - w[0] - step).abs() < 1e-6);
    Some(SpectralDistribution {
        start_wavelength: wavelengths.first().copied(),
        wavelength_interval: even.then_some(step),
        values: points.iter().map(|p| p.1).collect(),
        wavelengths,
        units: SpectralUnits::Relative,
    })
}

/// A drawing without the texts that start with one of `prefixes` (TM-30's
/// own headings name values the panel states beside the drawing).
fn without_texts(svg: &str, prefixes: &[&str]) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(start) = rest.find("<text") {
        out.push_str(&rest[..start]);
        let from = &rest[start..];
        let Some(end) = from.find("</text>").map(|i| i + "</text>".len()) else {
            out.push_str(from);
            return out;
        };
        let element = &from[..end];
        let inner = element
            .find('>')
            .and_then(|gt| element.get(gt + 1..element.len() - "</text>".len()))
            .unwrap_or("");
        if !prefixes.iter().any(|p| inner.trim_start().starts_with(p)) {
            out.push_str(element);
        }
        rest = &from[end..];
    }
    out.push_str(rest);
    out
}

/// The luminaire the greenhouse map is drawn for: the product's first
/// power and flux with this spectrum.
fn grow_light(product: &GldfProduct, spd: &SpectralDistribution) -> LuminaireOpticalData {
    let defs = &product.general_definitions;
    let watts = defs.light_sources.as_ref().and_then(|ls| {
        ls.fixed_light_source
            .first()
            .and_then(|s| s.rated_input_power)
    });
    let lumens = defs.emitters.as_ref().and_then(|emitters| {
        emitters
            .emitter
            .iter()
            .flat_map(|e| e.fixed_light_emitter.iter())
            .find_map(|f| f.rated_luminous_flux.map(f64::from))
    });
    let mut doc = LuminaireOpticalData::new();
    doc.emitters.push(Emitter {
        input_watts: watts,
        measured_lumens: lumens,
        spectral_distribution: Some(spd.clone()),
        quantity: 1,
        ..Default::default()
    });
    doc
}

fn motion_word(m: Motion, lang: &str) -> String {
    g(
        match m {
            Motion::Tangential => "gldf.sensors.motion_tangential",
            Motion::Radial => "gldf.sensors.motion_radial",
            Motion::Presence => "gldf.sensors.motion_presence",
        },
        lang,
    )
}

impl GldfEditor {
    /// The spectrum of a `<Spectrum>`: its file's, else its own points.
    pub(super) fn spectrum_of(&self, spectrum: &Spectrum) -> Option<SpectralDistribution> {
        if let Some(reference) = &spectrum.spectrum_file_reference {
            let doc = self.doc();
            let name = doc
                .state
                .product
                .general_definitions
                .files
                .file
                .iter()
                .find(|f| f.id == reference.file_id)
                .map(|f| f.file_name.clone())
                .unwrap_or_default();
            if let Some(bytes) = embedded(&doc.state, &reference.file_id) {
                if let Ok(spd) = spectrum_of_file(&name, bytes) {
                    return Some(spd);
                }
            }
        }
        inline_spectrum(spectrum)
    }

    /// A spectrum's chart, colour values, TM-30 drawings and greenhouse
    /// map. `key` tells one spectrum from another (its drawings are kept
    /// while it stays the same).
    pub(super) fn spectrum_panel(
        &self,
        ui: &mut Ui<'_, Self>,
        id: &str,
        key: u64,
        spd: &SpectralDistribution,
        env: &Env,
    ) {
        let lang = env.lang.as_str();
        if spd.wavelengths.len() < 2 || spd.wavelengths.len() != spd.values.len() {
            ui.notice(&format!("{id}_unusable"), g("gldf.spectra.unusable", lang))
                .tone(Tone::Warning);
            return;
        }
        let dark = env.dark;
        ui.group(id, |ui| {
            let chart = spd.clone();
            ui.svg(
                "chart",
                (720.0, 320.0),
                key_of(&(key, dark, "chart")),
                move |_, _| {
                    let theme = if dark {
                        SpectralTheme::dark()
                    } else {
                        SpectralTheme::light()
                    };
                    Resource::svg(
                        SpectralDiagram::from_spectral(&chart).to_svg(720.0, 320.0, &theme),
                    )
                },
            )
            .height(260.0);
            let colour = colorimetry::analyze(spd);
            let tm30 = calculate_tm30(spd);
            ui.grid(150.0, |ui| {
                ui.value("cct", "CCT", format!("{:.0} K", colour.cct_k));
                ui.value("duv", "Duv", format!("{:+.4}", colour.duv));
                ui.value(
                    "xy",
                    "x, y (CIE 1931)",
                    format!("{:.4}, {:.4}", colour.x_1931, colour.y_1931),
                );
                ui.value(
                    "peak",
                    "Peak λ",
                    format!("{:.1} nm", colour.peak_wavelength_nm),
                );
                ui.value(
                    "fwhm",
                    "FWHM",
                    format!("{:.1} nm", colour.half_peak_width_nm),
                );
                if let Some(r) = &tm30 {
                    ui.value("rf", "TM-30 Rf", format!("{:.1}", r.rf));
                    ui.value("rg", "TM-30 Rg", format!("{:.1}", r.rg));
                }
            })
            .id("values");
            match tm30 {
                Some(result) => {
                    let headings = ["Rf =", "Rg =", "CCT =", "Duv ="];
                    let theme = move || {
                        if dark {
                            Tm30Theme::dark()
                        } else {
                            Tm30Theme::light()
                        }
                    };
                    ui.row(|ui| {
                        let r = result.clone();
                        ui.svg(
                            "cvg",
                            (420.0, 420.0),
                            key_of(&(key, dark, "cvg")),
                            move |_, _| {
                                Resource::svg(without_texts(
                                    &r.to_svg(420.0, 420.0, &theme()),
                                    &headings,
                                ))
                            },
                        )
                        .height(320.0);
                        let r = result.clone();
                        ui.svg(
                            "rf_hue",
                            (540.0, 280.0),
                            key_of(&(key, dark, "hue")),
                            move |_, _| {
                                Resource::svg(without_texts(
                                    &r.rf_hue_svg(540.0, 280.0, &theme()),
                                    &headings,
                                ))
                            },
                        )
                        .height(260.0);
                    })
                    .wrap()
                    .id("tm30");
                }
                None => {
                    ui.hint(g("gldf.spectra.no_tm30", lang)).id("no_tm30");
                }
            }
            // the greenhouse map: PPFD under the luminaire at a height
            let height = self.grow_height.clamp(0.3, 6.0);
            ui.slider(
                "grow_height",
                g("gldf.spectra.grow_height", lang),
                height,
                0.3..=6.0,
            )
            .on_change(|m, v, _| m.grow_height = v);
            let light = grow_light(&self.doc().state.product, spd);
            let map = GreenhouseDiagram::from_atla_with_height(&light, height);
            ui.hint(format!(
                "PPF {:.0} µmol/s · {:.0} W · {:.2} µmol/J",
                map.ppf, map.watts, map.efficacy
            ))
            .id("ppf");
            ui.svg(
                "greenhouse",
                (720.0, 360.0),
                key_of(&(
                    key,
                    dark,
                    (height * 10.0).round() as i64,
                    map.watts.to_bits(),
                )),
                move |_, _| {
                    let theme = if dark {
                        GreenhouseTheme::dark()
                    } else {
                        GreenhouseTheme::light()
                    };
                    Resource::svg(map.to_svg(720.0, 360.0, &theme))
                },
            )
            .height(300.0);
        })
        .vertical();
    }

    /// A sensor file's detection areas at a height: what it is, what is odd
    /// about it, the plan and the areas of each kind of motion.
    pub(super) fn sensor_panel(&self, ui: &mut Ui<'_, Self>, id: &str, file_id: &str, env: &Env) {
        let lang = env.lang.as_str();
        let (bytes, content_type) = {
            let doc = self.doc();
            let ct = doc
                .state
                .product
                .general_definitions
                .files
                .file
                .iter()
                .find(|f| f.id == file_id)
                .map(|f| f.content_type.clone())
                .unwrap_or_default();
            (embedded(&doc.state, file_id).cloned(), ct)
        };
        let Some(bytes) = bytes else {
            ui.hint(g("gldf.sensors.detection_no_bytes", lang))
                .id(&format!("{id}_none"));
            return;
        };
        let file = match SensorFile::from_bytes(&bytes, &content_type) {
            Ok(file) => file,
            Err(e) => {
                ui.notice(
                    &format!("{id}_error"),
                    g("gldf.sensors.detection_error", lang).replace("{err}", &e.to_string()),
                )
                .tone(Tone::Error);
                return;
            }
        };
        let height = match &self.sensor_height {
            (f, h) if f == file_id && *h > 0.0 => *h,
            _ => file.default_height(),
        };
        let planning = self.sensor_planning && file.is_sensxml();
        ui.group(id, |ui| {
            let mut head = vec![file.kind_label().to_string()];
            if !file.name().is_empty() {
                head.push(file.name());
            }
            if let Some(m) = file.measurement_type() {
                head.push(g("gldf.sensors.detection_measurement", lang).replace("{m}", &m));
            }
            ui.heading(g("gldf.sensors.detection_title", lang))
                .id("title");
            ui.hint(head.join(" · ")).id("what");
            for (n, warning) in file.warnings().into_iter().enumerate() {
                let text = match warning {
                    SensorWarning::ImplausibleRange { max } => {
                        g("gldf.sensors.detection_implausible", lang)
                            .replace("{max}", &format!("{max:.0}"))
                    }
                    SensorWarning::NoSensorParameters => {
                        g("gldf.sensors.detection_no_params", lang)
                    }
                    SensorWarning::Reader(text) => text,
                };
                ui.notice(&format!("warning{n}"), text).tone(Tone::Warning);
            }
            ui.row(|ui| {
                let label = if file.is_sensxml() {
                    g("gldf.sensors.detection_height_xml", lang)
                } else {
                    g("gldf.sensors.detection_height_ldt", lang)
                };
                let fid = file_id.to_string();
                ui.number(
                    "height",
                    format!("{label} (m)"),
                    (height * 100.0).round() / 100.0,
                )
                .on_change(move |m, v, _| {
                    if v > 0.0 {
                        m.sensor_height = (fid.clone(), v);
                    }
                });
                if file.is_sensxml() {
                    ui.toggle(
                        "planning",
                        g("gldf.sensors.detection_planning", lang),
                        planning,
                    )
                    .on_change(|m, on, _| m.sensor_planning = on);
                }
            })
            .wrap()
            .id("controls");
            let measured = file.measured_heights();
            if !measured.is_empty() {
                let list: Vec<String> = measured.iter().map(|h| format!("{h:.1}")).collect();
                ui.hint(format!(
                    "{} {} m",
                    g("gldf.sensors.detection_measured_heights", lang),
                    list.join(" / ")
                ))
                .id("measured");
            }
            let theme = super::super::svg_theme(env);
            let words = lang.to_string();
            let svg = file
                .plan_svg_with_labels(height, planning, 420.0, &theme, &|m| motion_word(m, &words));
            ui.svg(
                "plan",
                (420.0, 420.0),
                key_of(&(
                    file_id,
                    bytes.len(),
                    (height * 100.0).round() as i64,
                    planning,
                    env.dark,
                    lang,
                )),
                move |_, _| Resource::svg(svg.clone()),
            )
            .height(380.0);
            let rows: Vec<Row> = file
                .areas(height, planning)
                .into_iter()
                .enumerate()
                .map(|(n, a)| {
                    let motion = motion_word(a.motion, lang);
                    if a.detected() {
                        let quality = a.quality.map_or_else(String::new, |q| {
                            g(
                                match q {
                                    Quality::Measured => "gldf.sensors.detection_q_measured",
                                    Quality::Interpolated => {
                                        "gldf.sensors.detection_q_interpolated"
                                    }
                                    Quality::Extrapolated => {
                                        "gldf.sensors.detection_q_extrapolated"
                                    }
                                },
                                lang,
                            )
                        });
                        Row::new(
                            format!("a{n}"),
                            vec![
                                motion,
                                format!("{:.2} m", a.max_range()),
                                format!("{:.1} m²", a.area_m2()),
                                format!("{:.2} m", a.footprint.equivalent_diameter()),
                                quality,
                            ],
                        )
                    } else {
                        let mut why = g("gldf.sensors.detection_not_detected", lang);
                        if let Some(d) = a.depth_limit {
                            why = format!(
                                "{why} · {}",
                                g("gldf.sensors.detection_volume_ends", lang)
                                    .replace("{d}", &format!("{d:.2}"))
                            );
                        }
                        Row::new(
                            format!("a{n}"),
                            vec![motion, why, String::new(), String::new(), String::new()],
                        )
                        .tone(Tone::Warning)
                    }
                })
                .collect();
            ui.table(
                "areas",
                vec![
                    Column::new("motion", g("gldf.sensors.detection_motion", lang)),
                    Column::new("range", g("gldf.sensors.detection_max_range", lang)),
                    Column::new("area", g("gldf.sensors.detection_area", lang)),
                    Column::new("diameter", g("gldf.sensors.detection_diameter", lang)),
                    Column::new("quality", g("gldf.sensors.detection_quality", lang)),
                ],
                rows,
            );
            ui.hint(g("gldf.sensors.detection_note", lang)).id("note");
        })
        .vertical();
    }
}
