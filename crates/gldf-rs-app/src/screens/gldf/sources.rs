//! The light sources page: fixed, changeable and multi-channel sources, all
//! of their fields, their ids (references follow a rename), a multi-channel
//! source's channels, and a source's photometry as LDT / IES / TM-33 / IFC.
//!
//! A field that has no reducer action of its own is saved as the whole
//! source with that field changed (`Update…LightSource`), so what the page
//! does not show (energy labels, active power table, images) is kept.

use gldf_rs::gldf::general_definitions::electrical::Voltage;
use gldf_rs::gldf::general_definitions::lightsources::{
    ChangeableLightSource, ChannelPhotometryReference, ChannelSpectrumReference, FixedLightSource,
    LightSourceMaintenance, MultiChannelChannel, MultiChannelLightSource,
};
use gldf_rs::gldf::LocaleFoo;
use gldf_rs::validation::xsd_enums::CIE97_LAMP_TYPES;
use gldf_rs_editor::GldfAction;

use super::pages::{colour_fields, id_field, listed_field, locale_field};
use super::{g, key_part, number_text, text_in, with_text, GldfEditor};
use crate::ui::{key_of, parse_number, Effect, Env, Opt, Resource, Tone, Ui};

fn w(key: &str, lang: &str) -> String {
    g(&format!("gldf.light_sources.{key}"), lang)
}

/// What a number field holds: `Some(None)` = emptied, `None` = no number
/// (the change is not taken).
fn typed(text: &str) -> Option<Option<f64>> {
    let text = text.trim();
    if text.is_empty() {
        Some(None)
    } else {
        parse_number(text).map(Some)
    }
}

/// `texts` when one of them says something.
fn said(texts: LocaleFoo) -> Option<LocaleFoo> {
    texts
        .locale
        .iter()
        .any(|l| !l.value.trim().is_empty())
        .then_some(texts)
}

/// A text field that saves the whole source with one field changed.
macro_rules! text_of {
    ($ui:expr, $key:expr, $label:expr, $value:expr, $base:expr, $wrap:expr, |$s:ident, $v:ident| $set:expr) => {{
        let base = $base.clone();
        $ui.text($key, $label, $value).on_change(move |m, text, _| {
            let mut $s = base.clone();
            let text = text.trim();
            let $v: Option<String> = (!text.is_empty()).then(|| text.to_string());
            $set;
            m.apply($wrap($s));
        });
    }};
}

/// The same for an optional number.
macro_rules! number_of {
    ($ui:expr, $key:expr, $label:expr, $value:expr, $base:expr, $wrap:expr, |$s:ident, $v:ident| $set:expr) => {{
        let base = $base.clone();
        $ui.text($key, $label, &number_text($value))
            .on_change(move |m, text, _| {
                let Some($v) = typed(text) else { return };
                let mut $s = base.clone();
                $set;
                m.apply($wrap($s));
            });
    }};
}

/// The fields the three kinds of source share (the structs name them
/// alike).
macro_rules! shared_fields {
    ($ui:expr, $s:expr, $wrap:expr, $lang:expr, $text_lang:expr) => {{
        let lang: &str = $lang;
        let base = $s.clone();
        locale_field(
            $ui,
            "description",
            g("gldf.identity.description_field", lang),
            $s.description.as_ref(),
            $text_lang,
            true,
            move |texts| {
                let mut s = base.clone();
                s.description = said(texts);
                $wrap(s)
            },
        );
        text_of!(
            $ui,
            "manufacturer",
            g("gldf.header.manufacturer", lang),
            $s.manufacturer.as_deref().unwrap_or(""),
            $s,
            $wrap,
            |s, v| s.manufacturer = v
        );
        text_of!(
            $ui,
            "gtin",
            "GTIN".to_string(),
            $s.gtin.as_deref().unwrap_or(""),
            $s,
            $wrap,
            |s, v| s.gtin = v
        );
        number_of!(
            $ui,
            "voltage",
            w("f_voltage", lang),
            $s.rated_input_voltage
                .as_ref()
                .and_then(|v| v.fixed_voltage),
            $s,
            $wrap,
            |s, v| {
                let mut voltage = s.rated_input_voltage.take().unwrap_or_default();
                voltage.fixed_voltage = v;
                if v.is_some() {
                    voltage.voltage_range = None;
                }
                s.rated_input_voltage = (voltage != Voltage::default()).then_some(voltage);
            }
        );
        number_of!(
            $ui,
            "lifetime",
            w("f_lifetime", lang),
            $s.light_source_maintenance
                .as_ref()
                .and_then(|m| m.lifetime)
                .map(f64::from),
            $s,
            $wrap,
            |s, v| {
                let mut kept = s.light_source_maintenance.take().unwrap_or_default();
                kept.lifetime = v.map(|v| v.round() as i32);
                s.light_source_maintenance =
                    (kept != LightSourceMaintenance::default()).then_some(kept);
            }
        );
        {
            let base = $s.clone();
            listed_field(
                $ui,
                "lamp_type",
                w("f_lamp_type", lang),
                $s.light_source_maintenance
                    .as_ref()
                    .and_then(|m| m.cie97_lamp_type.as_ref()),
                CIE97_LAMP_TYPES,
                &g("gldf.common.none", lang),
                move |v| {
                    let mut s = base.clone();
                    let mut kept = s.light_source_maintenance.take().unwrap_or_default();
                    kept.cie97_lamp_type = v;
                    s.light_source_maintenance =
                        (kept != LightSourceMaintenance::default()).then_some(kept);
                    $wrap(s)
                },
            );
        }
        text_of!(
            $ui,
            "position",
            w("f_position", lang),
            $s.light_source_position_of_usage.as_deref().unwrap_or(""),
            $s,
            $wrap,
            |s, v| s.light_source_position_of_usage = v
        );
    }};
}

/// What a source says that the page does not edit.
macro_rules! shown_facts {
    ($ui:expr, $s:expr, $lang:expr) => {{
        let lang: &str = $lang;
        if let Some(v) = &$s.rated_input_voltage {
            if let Some(r) = &v.voltage_range {
                $ui.value(
                    "voltage_range",
                    w("voltage_range", lang),
                    format!(
                        "{}–{} V {:?}",
                        number_text(Some(r.min)),
                        number_text(Some(r.max)),
                        v.type_attr
                    ),
                );
            }
        }
        if let Some(p) = &$s.power_range {
            $ui.value(
                "power_range",
                w("power_range", lang),
                format!(
                    "{}–{} W ({} W)",
                    number_text(Some(p.lower)),
                    number_text(Some(p.upper)),
                    number_text(Some(p.default_light_source_power))
                ),
            );
        }
        if let Some(labels) = &$s.energy_labels {
            let text = labels
                .energy_label
                .iter()
                .map(|l| format!("{} {}", l.region, l.value))
                .collect::<Vec<_>>()
                .join(" · ");
            if !text.is_empty() {
                $ui.value("energy_labels", w("energy_labels", lang), text);
            }
        }
    }};
}

fn fixed(s: FixedLightSource) -> GldfAction {
    GldfAction::UpdateFixedLightSource {
        id: s.id.clone(),
        payload: Box::new(s),
    }
}

fn changeable(s: ChangeableLightSource) -> GldfAction {
    GldfAction::UpdateChangeableLightSource {
        id: s.id.clone(),
        payload: Box::new(s),
    }
}

fn multi(s: MultiChannelLightSource) -> GldfAction {
    GldfAction::UpdateMultiChannelLightSource {
        id: s.id.clone(),
        payload: Box::new(s),
    }
}

/// A file name from a source's name.
fn file_base(name: &LocaleFoo, id: &str, lang: &str) -> String {
    let text = text_in(Some(name), lang);
    let text = if text.is_empty() {
        name.locale
            .iter()
            .map(|l| l.value.clone())
            .find(|v| !v.is_empty())
            .unwrap_or_else(|| id.to_string())
    } else {
        text
    };
    text.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

impl GldfEditor {
    /// A source's photometry, with the source's own values laid over, as
    /// LDT, IES, TM-33 or an IFC fragment (gldf.icu's export menu). What
    /// cannot be made is said on the page; nothing is saved then.
    fn source_exports(&self, ui: &mut Ui<'_, Self>, source: &str, base: &str, lang: &str) {
        use gldf_rs::export::lightsource::{
            export_ies, export_ifc_fragment, export_ldt, export_tm33_xml,
        };
        let formats: [(&str, &str, &str, &str); 4] = [
            ("ldt", "LDT", "ldt", "text/plain"),
            ("ies", "IES", "ies", "text/plain"),
            ("tm33", "TM-33", "xml", "application/xml"),
            ("ifc", "IFC", "ifc", "application/x-step"),
        ];
        let made = ui.resource("made", key_of(&self.made.0), |m, _| {
            Resource::bytes("application/octet-stream", m.made.1.clone())
        });
        ui.row(|ui| {
            for (key, label, ending, mime) in formats {
                let id = source.to_string();
                let file_name = format!("{base}.{ending}");
                let resource = made.id.clone();
                let failed = w("export_failed", lang);
                ui.button(&format!("export_{key}"), format!("⬇ {label}"))
                    .on_press(move |m, cx| {
                        let text = {
                            let doc = m.doc();
                            let (p, files) = (&doc.state.product, &doc.state.embedded_files);
                            match key {
                                "ldt" => export_ldt(p, files, &id),
                                "ies" => export_ies(p, files, &id),
                                "tm33" => export_tm33_xml(p, files, &id),
                                _ => export_ifc_fragment(p, files, &id),
                            }
                        };
                        match text {
                            Ok(text) => {
                                m.made = (m.made.0 + 1, text.into_bytes());
                                m.notice = None;
                                cx.effect(Effect::SaveFile {
                                    name: file_name.clone(),
                                    mime: mime.into(),
                                    resource: resource.clone(),
                                });
                            }
                            Err(e) => {
                                m.notice = Some((
                                    Tone::Warning,
                                    fill_failed(&failed, &id, &format!("{e:#}")),
                                ));
                            }
                        }
                    });
            }
        })
        .wrap()
        .id("exports");
    }

    fn remove_source(ui: &mut Ui<'_, Self>, id: &str, lang: &str) {
        let id = id.to_string();
        ui.button("remove", g("gldf.common.remove", lang))
            .confirm(g("gldf.common.confirm_remove", lang))
            .on_press(move |m, _| m.apply(GldfAction::RemoveLightSource { id: id.clone() }));
    }

    pub(super) fn sources_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        let doc = self.doc();
        let text_lang = doc.state.active_language.clone();
        let defs = &doc.state.product.general_definitions;
        let sources = defs.light_sources.clone().unwrap_or_default();
        let photometries: Vec<String> = defs
            .photometries
            .as_ref()
            .map(|p| p.photometry.iter().map(|p| p.id.clone()).collect())
            .unwrap_or_default();
        let spectra: Vec<String> = defs
            .spectrums
            .as_ref()
            .map(|s| s.spectrum.iter().map(|s| s.id.clone()).collect())
            .unwrap_or_default();
        // where a source's light goes: the photometry files of the emitters
        // that use it (source id → emitter, file)
        let mut shines: Vec<(String, String, String)> = Vec::new();
        for e in defs.emitters.iter().flat_map(|e| e.emitter.iter()) {
            for f in &e.fixed_light_emitter {
                let Some(source) = f.light_source_reference.fixed_light_source_id.clone() else {
                    continue;
                };
                let file = defs
                    .photometries
                    .iter()
                    .flat_map(|p| p.photometry.iter())
                    .find(|p| p.id == f.photometry_reference.photometry_id)
                    .and_then(|p| p.photometry_file_reference.as_ref())
                    .map(|r| r.file_id.clone());
                if let Some(file) = file {
                    if !shines.iter().any(|(s, _, f)| *s == source && *f == file) {
                        shines.push((source, e.id.clone(), file));
                    }
                }
            }
        }
        let spectrum_list = defs
            .spectrums
            .as_ref()
            .map(|s| s.spectrum.clone())
            .unwrap_or_default();
        drop(doc);
        let none = g("gldf.common.none", lang);
        let name_label = g("gldf.identity.product_name", lang);

        ui.hint(g("gldf.light_sources.description", lang))
            .id("about");
        if sources.fixed_light_source.is_empty()
            && sources.changeable_light_source.is_empty()
            && sources.multi_channel_light_source.is_empty()
        {
            ui.hint(g("gldf.light_sources.empty", lang)).id("empty");
        }

        // ── fixed ───────────────────────────────────────────────────────
        ui.list("fixed", |ui| {
            for (i, s) in sources.fixed_light_source.iter().enumerate() {
                ui.item(&format!("s_{}", key_part(&s.id)), |ui| {
                    id_field(ui, &s.id, lang, |old_id, new_id| {
                        GldfAction::RenameFixedLightSource { old_id, new_id }
                    });
                    let colour = s.color_information.clone().unwrap_or_default();
                    ui.grid(200.0, |ui| {
                        locale_field(
                            ui,
                            "name",
                            name_label.clone(),
                            Some(&s.name),
                            &text_lang,
                            false,
                            move |texts| GldfAction::SetFixedLightSourceName(i, texts),
                        );
                        number_of!(
                            ui,
                            "power",
                            w("f_power", lang),
                            s.rated_input_power,
                            s,
                            fixed,
                            |s, v| s.rated_input_power = v
                        );
                        shared_fields!(ui, s, fixed, lang, &text_lang);
                        colour_fields(ui, &s.id, &colour, env);
                        let base = s.clone();
                        ui.toggle("zhaga", "Zhaga", s.zhaga_standard.unwrap_or(false))
                            .on_change(move |m, on, _| {
                                let mut s = base.clone();
                                s.zhaga_standard = Some(on);
                                m.apply(fixed(s));
                            });
                    })
                    .id("fields");
                    shown_facts!(ui, s, lang);
                    self.source_exports(ui, &s.id, &file_base(&s.name, &s.id, lang), lang);
                    Self::remove_source(ui, &s.id, lang);
                    for (n, (_, emitter, file)) in
                        shines.iter().filter(|(id, ..)| *id == s.id).enumerate()
                    {
                        ui.hint(format!("{emitter} → {file}"))
                            .id(&format!("shine{n}_of"));
                        self.diagram_panel(ui, &format!("shine{n}"), file, env, 300.0);
                    }
                    let spectrum = s
                        .spectrum_reference
                        .as_ref()
                        .and_then(|r| spectrum_list.iter().find(|x| x.id == r.spectrum_id));
                    if let Some(spectrum) = spectrum {
                        if let Some(spd) = self.spectrum_of(spectrum) {
                            self.spectrum_panel(
                                ui,
                                "spectrum",
                                key_of(&(&spectrum.id, spd.values.len())),
                                &spd,
                                env,
                            );
                        }
                    }
                })
                .vertical();
            }
        })
        .hook("gldf-sources")
        .fact("fixed", sources.fixed_light_source.len())
        .fact("changeable", sources.changeable_light_source.len())
        .fact("multi", sources.multi_channel_light_source.len());

        // ── changeable ──────────────────────────────────────────────────
        if !sources.changeable_light_source.is_empty() {
            ui.heading(g("gldf.light_sources.changeable_title", lang))
                .id("changeable_title");
            ui.list("changeable", |ui| {
                for (i, s) in sources.changeable_light_source.iter().enumerate() {
                    ui.item(&format!("c_{}", key_part(&s.id)), |ui| {
                        id_field(ui, &s.id, lang, |old_id, new_id| {
                            GldfAction::RenameChangeableLightSource { old_id, new_id }
                        });
                        let colour = s.color_information.clone().unwrap_or_default();
                        ui.grid(200.0, |ui| {
                            locale_field(
                                ui,
                                "name",
                                name_label.clone(),
                                Some(&s.name),
                                &text_lang,
                                false,
                                move |texts| GldfAction::SetChangeableLightSourceName(i, texts),
                            );
                            number_of!(
                                ui,
                                "power",
                                w("f_power", lang),
                                s.rated_input_power,
                                s,
                                changeable,
                                |s, v| s.rated_input_power = v
                            );
                            shared_fields!(ui, s, changeable, lang, &text_lang);
                            number_of!(
                                ui,
                                "flux",
                                w("f_flux", lang),
                                s.rated_luminous_flux.map(f64::from),
                                s,
                                changeable,
                                |s, v| s.rated_luminous_flux = v.map(|v| v.round() as i32)
                            );
                            text_of!(
                                ui,
                                "socket",
                                w("f_socket", lang),
                                s.socket.as_deref().unwrap_or(""),
                                s,
                                changeable,
                                |s, v| s.socket = v
                            );
                            text_of!(
                                ui,
                                "ilcos",
                                "ILCOS".to_string(),
                                s.ilcos.as_deref().unwrap_or(""),
                                s,
                                changeable,
                                |s, v| s.ilcos = v
                            );
                            text_of!(
                                ui,
                                "zvei",
                                "ZVEI".to_string(),
                                s.zvei.as_deref().unwrap_or(""),
                                s,
                                changeable,
                                |s, v| s.zvei = v
                            );
                            let mut options = vec![Opt::new("", none.clone())];
                            options.extend(photometries.iter().map(|p| Opt::new(p, p)));
                            let now = s
                                .photometry_reference
                                .as_ref()
                                .map_or("", |r| r.photometry_id.as_str());
                            let id = s.id.clone();
                            ui.choice("photometry", w("f_photometry", lang), now, options)
                                .on_change(move |m, key, _| {
                                    m.apply(GldfAction::SetChangeableLightSourcePhotometry {
                                        light_source_id: id.clone(),
                                        photometry_id: (!key.is_empty()).then(|| key.to_string()),
                                    })
                                });
                            colour_fields(ui, &s.id, &colour, env);
                        })
                        .id("fields");
                        shown_facts!(ui, s, lang);
                        self.source_exports(ui, &s.id, &file_base(&s.name, &s.id, lang), lang);
                        Self::remove_source(ui, &s.id, lang);
                    })
                    .vertical();
                }
            });
        }

        // ── multi-channel ───────────────────────────────────────────────
        if !sources.multi_channel_light_source.is_empty() {
            ui.heading(g("gldf.light_sources.multi_channel_title", lang))
                .id("multi_title");
            ui.list("multi", |ui| {
                for s in &sources.multi_channel_light_source {
                    ui.item(&format!("m_{}", key_part(&s.id)), |ui| {
                        id_field(ui, &s.id, lang, |old_id, new_id| {
                            GldfAction::RenameMultiChannelLightSource { old_id, new_id }
                        });
                        ui.grid(200.0, |ui| {
                            let base = s.clone();
                            locale_field(
                                ui,
                                "name",
                                name_label.clone(),
                                Some(&s.name),
                                &text_lang,
                                false,
                                move |texts| {
                                    let mut s = base.clone();
                                    s.name = texts;
                                    multi(s)
                                },
                            );
                            number_of!(
                                ui,
                                "power",
                                w("f_power", lang),
                                Some(s.rated_input_power),
                                s,
                                multi,
                                |s, v| s.rated_input_power = v.unwrap_or(0.0)
                            );
                            shared_fields!(ui, s, multi, lang, &text_lang);
                        })
                        .id("fields");
                        shown_facts!(ui, s, lang);
                        self.channels(ui, s, &photometries, &spectra, &text_lang, lang);
                        self.source_exports(ui, &s.id, &file_base(&s.name, &s.id, lang), lang);
                        Self::remove_source(ui, &s.id, lang);
                    })
                    .vertical();
                }
            });
        }

        // ── add ─────────────────────────────────────────────────────────
        ui.row(|ui| {
            ui.text("new_name", &t.new_source, &self.new_source)
                .on_change(|m, text, _| m.new_source = text.to_string());
            let named = !self.new_source.trim().is_empty();
            ui.button("add", g("gldf.light_sources.add_fixed", lang))
                .enabled(named)
                .on_press(|m, _| {
                    let (id, name) = m.new_source_named();
                    m.apply(GldfAction::AddFixedLightSource {
                        payload: Box::new(FixedLightSource {
                            id,
                            name,
                            ..Default::default()
                        }),
                    });
                });
            ui.button(
                "add_changeable",
                g("gldf.light_sources.add_changeable", lang),
            )
            .enabled(named)
            .on_press(|m, _| {
                let (id, name) = m.new_source_named();
                m.apply(GldfAction::AddChangeableLightSource {
                    payload: Box::new(ChangeableLightSource {
                        id,
                        name,
                        ..Default::default()
                    }),
                });
            });
            ui.button("add_multi", g("gldf.light_sources.add_multi_channel", lang))
                .enabled(named)
                .on_press(|m, _| {
                    let (id, name) = m.new_source_named();
                    m.apply(GldfAction::AddMultiChannelLightSource {
                        payload: Box::new(MultiChannelLightSource {
                            id,
                            name,
                            ..Default::default()
                        }),
                    });
                });
        })
        .wrap()
        .id("add_row");
    }

    /// The id and name of the source being added (the draft is used up).
    fn new_source_named(&mut self) -> (String, LocaleFoo) {
        let (id, lang) = {
            let doc = self.doc();
            (
                doc.state.product.generate_unique_id("lightSource"),
                doc.state.active_language.clone(),
            )
        };
        let name = with_text(None, &lang, self.new_source.trim());
        self.new_source.clear();
        (id, name)
    }

    /// A multi-channel source's channels: each has a name, a spectrum, a
    /// photometry and a flux of its own.
    fn channels(
        &self,
        ui: &mut Ui<'_, Self>,
        source: &MultiChannelLightSource,
        photometries: &[String],
        spectra: &[String],
        text_lang: &str,
        lang: &str,
    ) {
        ui.heading(w("channels", lang)).id("channels_title");
        ui.list("channels", |ui| {
            for (k, channel) in source.channels.channel.iter().enumerate() {
                ui.item(&format!("ch{k}"), |ui| {
                    let change = {
                        let (ls_id, base) = (source.id.clone(), channel.clone());
                        move |set: &dyn Fn(&mut MultiChannelChannel)| {
                            let mut channel = base.clone();
                            set(&mut channel);
                            GldfAction::UpdateMultiChannelChannel {
                                ls_id: ls_id.clone(),
                                index: k,
                                channel: Box::new(channel),
                            }
                        }
                    };
                    ui.grid(200.0, |ui| {
                        let make = change.clone();
                        locale_field(
                            ui,
                            "name",
                            w("channel_name", lang),
                            Some(&channel.display_name),
                            text_lang,
                            false,
                            move |texts| make(&|c| c.display_name = texts.clone()),
                        );
                        let make = change.clone();
                        ui.choice(
                            "spectrum",
                            w("f_spectrum", lang),
                            &channel.spectrum_reference.spectrum_id,
                            listed(spectra, &channel.spectrum_reference.spectrum_id),
                        )
                        .on_change(move |m, key, _| {
                            m.apply(make(&|c| {
                                c.spectrum_reference.spectrum_id = key.to_string()
                            }))
                        });
                        let make = change.clone();
                        ui.choice(
                            "photometry",
                            w("f_photometry", lang),
                            &channel.photometry_reference.photometry_id,
                            listed(photometries, &channel.photometry_reference.photometry_id),
                        )
                        .on_change(move |m, key, _| {
                            m.apply(make(&|c| {
                                c.photometry_reference.photometry_id = key.to_string()
                            }))
                        });
                        let make = change.clone();
                        ui.text(
                            "flux",
                            w("f_flux", lang),
                            &channel.rated_luminous_flux.to_string(),
                        )
                        .on_change(move |m, text, _| {
                            if let Some(v) = parse_number(text) {
                                m.apply(make(&|c| c.rated_luminous_flux = v.round() as i32));
                            }
                        });
                    })
                    .id("fields");
                    let ls_id = source.id.clone();
                    ui.button("remove", g("gldf.common.remove", lang))
                        .confirm(g("gldf.common.confirm_remove", lang))
                        .on_press(move |m, _| {
                            m.apply(GldfAction::RemoveMultiChannelChannel {
                                ls_id: ls_id.clone(),
                                index: k,
                            })
                        });
                })
                .vertical();
            }
        })
        .fact("channels", source.channels.channel.len());
        // the schema asks a spectrum and a photometry of every channel
        let ready = !photometries.is_empty() && !spectra.is_empty();
        if !ready {
            ui.hint(w("channel_needs", lang)).id("channel_needs");
        }
        let (ls_id, n) = (source.id.clone(), source.channels.channel.len());
        let (spectrum, photometry) = (
            spectra.first().cloned().unwrap_or_default(),
            photometries.first().cloned().unwrap_or_default(),
        );
        let text_lang = text_lang.to_string();
        let word = w("channel_name", lang);
        ui.button("add_channel", w("add_channel", lang))
            .enabled(ready)
            .on_press(move |m, _| {
                m.apply(GldfAction::AddMultiChannelChannel {
                    ls_id: ls_id.clone(),
                    channel: Box::new(MultiChannelChannel {
                        display_name: with_text(None, &text_lang, &format!("{word} {}", n + 1)),
                        spectrum_reference: ChannelSpectrumReference {
                            spectrum_id: spectrum.clone(),
                        },
                        photometry_reference: ChannelPhotometryReference {
                            photometry_id: photometry.clone(),
                        },
                        rated_luminous_flux: 0,
                        color_information: None,
                    }),
                })
            });
    }
}

/// The ids to choose from; one the file names that is not among them is
/// offered too (marked).
fn listed(ids: &[String], now: &str) -> Vec<Opt> {
    let mut options: Vec<Opt> = ids.iter().map(|id| Opt::new(id, id)).collect();
    if !ids.iter().any(|id| id == now) {
        options.insert(0, Opt::new(now, format!("{now} ⚠")));
    }
    options
}

fn fill_failed(pattern: &str, id: &str, why: &str) -> String {
    pattern.replace("{id}", id).replace("{why}", why)
}
