//! More of gldf.icu's pages: control gear, equipment, custom properties,
//! what refers to what (linkage), statistics and the raw model.

use std::collections::{BTreeMap, BTreeSet};

use gldf_rs::gldf::general_definitions::electrical::ControlGear;
use gldf_rs_editor::{GldfAction, LightEmitterKind};

use super::pages::{locale_field, number_field, size_text, text_field};
use super::{attributes, embedded, g, key_part, GldfEditor};
use crate::ui::{fill, key_of, Column, Effect, Env, Opt, Resource, Row, Tone, Ui};

/// How much of the raw model is shown (the saved file has all of it).
const RAW_SHOWN: usize = 400_000;

/// A control gear's editable values (the reducer takes them all at once).
#[derive(Clone)]
struct Gear {
    id: String,
    name: String,
    voltage: Option<f64>,
    standby: Option<f64>,
    dimmable: Option<bool>,
    colour: Option<bool>,
    clo_start: Option<f64>,
    clo_end: Option<f64>,
}

impl Gear {
    fn of(c: &ControlGear) -> Self {
        Self {
            id: c.id.clone(),
            name: c
                .name
                .locale
                .first()
                .map(|l| l.value.clone())
                .unwrap_or_default(),
            voltage: c.nominal_voltage.as_ref().and_then(|v| v.fixed_voltage),
            standby: c.standby_power,
            dimmable: c.dimmable,
            colour: c.color_controllable,
            clo_start: c.constant_light_output_start_power,
            clo_end: c.constant_light_output_end_power,
        }
    }

    fn update(self) -> GldfAction {
        GldfAction::UpdateControlGear {
            id: self.id,
            name: self.name,
            nominal_voltage_value: self.voltage,
            standby_power: self.standby,
            dimmable: self.dimmable,
            color_controllable: self.colour,
            constant_light_output_start_power: self.clo_start,
            constant_light_output_end_power: self.clo_end,
        }
    }
}

/// An equipment's editable values.
#[derive(Clone)]
struct Equip {
    id: String,
    source: Option<String>,
    kind: Option<LightEmitterKind>,
    gear: Option<String>,
    power: f64,
    eblf: Option<f64>,
    erlf: Option<i32>,
}

impl Equip {
    fn update(self) -> GldfAction {
        GldfAction::UpdateEquipment {
            id: self.id,
            light_source_id: self.source,
            light_source_kind: self.kind,
            control_gear_id: self.gear,
            rated_input_power: self.power,
            emergency_ballast_lumen_factor: self.eblf,
            emergency_rated_luminous_flux: self.erlf,
        }
    }
}

/// A reference: the kind of thing and its id.
type Ref = (&'static str, String);

/// Something the product holds: its kind, its id, the references it makes.
type Entity = (&'static str, String, Vec<Ref>);

/// What the product holds and what refers to what.
#[derive(Default)]
struct Links {
    entities: Vec<Entity>,
}

/// The kinds of things a GLDF names by id, with the attribute a reference
/// to one carries (gldf-rs's serde names, the same in XML and JSON).
const REFERENCES: [(&str, &str); 12] = [
    ("@fileId", "file"),
    ("@emitterId", "emitter"),
    ("@spectrumId", "spectrum"),
    ("@photometryId", "photometry"),
    ("@geometryId", "geometry"),
    ("@fixedLightSourceId", "source"),
    ("@changeableLightSourceId", "source"),
    ("@multiChannelLightSourceId", "source"),
    ("@sensorId", "sensor"),
    ("@equipmentId", "equipment"),
    ("@controlGearId", "gear"),
    ("@id", ""),
];

/// The references in a part of the model (walked through its serde form).
fn references_in(value: &serde_json::Value, out: &mut Vec<(&'static str, String)>) {
    match value {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                if let Some((_, kind)) = REFERENCES
                    .iter()
                    .find(|(a, kind)| a == k && !kind.is_empty())
                {
                    if let Some(id) = v.as_str().filter(|s| !s.is_empty()) {
                        if !out.iter().any(|(kk, ii)| kk == kind && ii == id) {
                            out.push((kind, id.to_string()));
                        }
                    }
                } else {
                    references_in(v, out);
                }
            }
        }
        serde_json::Value::Array(list) => list.iter().for_each(|v| references_in(v, out)),
        _ => {}
    }
}

fn refs_of<T: serde::Serialize>(part: &T) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if let Ok(v) = serde_json::to_value(part) {
        references_in(&v, &mut out);
    }
    out
}

impl Links {
    fn of(p: &gldf_rs::gldf::GldfProduct) -> Self {
        let gd = &p.general_definitions;
        let mut e: Vec<Entity> = Vec::new();
        for v in p
            .product_definitions
            .variants
            .as_ref()
            .map(|v| v.variant.as_slice())
            .unwrap_or_default()
        {
            e.push(("variant", v.id.clone(), refs_of(v)));
        }
        if let Some(list) = &gd.emitters {
            for x in &list.emitter {
                e.push(("emitter", x.id.clone(), refs_of(x)));
            }
        }
        if let Some(list) = &gd.photometries {
            for x in &list.photometry {
                e.push(("photometry", x.id.clone(), refs_of(x)));
            }
        }
        if let Some(list) = &gd.light_sources {
            for x in &list.fixed_light_source {
                e.push(("source", x.id.clone(), refs_of(x)));
            }
            for x in &list.changeable_light_source {
                e.push(("source", x.id.clone(), refs_of(x)));
            }
            // a multi-channel source's channels name spectra and photometries
            for x in &list.multi_channel_light_source {
                e.push(("source", x.id.clone(), refs_of(x)));
            }
        }
        if let Some(list) = &gd.control_gears {
            for x in &list.control_gear {
                e.push(("gear", x.id.clone(), refs_of(x)));
            }
        }
        if let Some(list) = &gd.equipments {
            for x in &list.equipment {
                e.push(("equipment", x.id.clone(), refs_of(x)));
            }
        }
        if let Some(list) = &gd.geometries {
            for x in &list.simple_geometry {
                e.push(("geometry", x.id.clone(), Vec::new()));
            }
            for x in &list.model_geometry {
                e.push(("geometry", x.id.clone(), refs_of(x)));
            }
        }
        if let Some(list) = &gd.spectrums {
            for x in &list.spectrum {
                e.push(("spectrum", x.id.clone(), refs_of(x)));
            }
        }
        if let Some(list) = &gd.sensors {
            for x in &list.sensor {
                e.push(("sensor", x.id.clone(), refs_of(x)));
            }
        }
        for f in &gd.files.file {
            e.push(("file", f.id.clone(), Vec::new()));
        }
        // what the product's own descriptions refer to (pictures, custom
        // properties' files …) counts as a use too
        let meta = refs_of(&p.product_definitions.product_meta_data);
        if !meta.is_empty() {
            e.push(("product", String::new(), meta));
        }
        Self { entities: e }
    }

    /// How often each (kind, id) is referred to.
    fn used(&self) -> BTreeMap<(&'static str, String), usize> {
        let mut used = BTreeMap::new();
        for (_, _, refs) in &self.entities {
            for (k, id) in refs {
                *used.entry((*k, id.clone())).or_insert(0) += 1;
            }
        }
        used
    }

    fn defined(&self) -> BTreeSet<(&'static str, String)> {
        self.entities
            .iter()
            .filter(|(k, id, _)| *k != "product" && !id.is_empty())
            .map(|(k, id, _)| (*k, id.clone()))
            .collect()
    }
}

impl GldfEditor {
    pub(super) fn controlgear_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let gears: Vec<ControlGear> = {
            let doc = self.doc();
            doc.state
                .product
                .general_definitions
                .control_gears
                .as_ref()
                .map(|c| c.control_gear.clone())
                .unwrap_or_default()
        };
        ui.hint(g("gldf.controlgear.description", lang)).id("about");
        if gears.is_empty() {
            ui.hint(g("gldf.controlgear.empty", lang)).id("empty");
        }
        ui.list("list", |ui| {
            for gear in &gears {
                let base = Gear::of(gear);
                ui.item(&format!("g_{}", key_part(&gear.id)), |ui| {
                    ui.grid(200.0, |ui| {
                        let old = base.id.clone();
                        ui.text("id", g("gldf.common.id", lang), &base.id)
                            .on_change(move |m, text, _| {
                                let new = text.trim();
                                if !new.is_empty() && new != old {
                                    m.apply(GldfAction::RenameControlGear {
                                        old_id: old.clone(),
                                        new_id: new.to_string(),
                                    });
                                }
                            });
                        let b = base.clone();
                        ui.text("name", g("gldf.controlgear.edit.name", lang), &base.name)
                            .on_change(move |m, text, _| {
                                let mut u = b.clone();
                                u.name = text.trim().to_string();
                                m.apply(u.update());
                            });
                        type SetNumber = fn(&mut Gear, Option<f64>);
                        let numbers: [(&str, &str, Option<f64>, SetNumber); 4] = [
                            (
                                "voltage",
                                "gldf.controlgear.edit.voltage",
                                base.voltage,
                                |g, v| g.voltage = v,
                            ),
                            (
                                "standby",
                                "gldf.controlgear.edit.standby",
                                base.standby,
                                |g, v| g.standby = v,
                            ),
                            (
                                "clo_start",
                                "gldf.controlgear.edit.clo_start",
                                base.clo_start,
                                |g, v| g.clo_start = v,
                            ),
                            (
                                "clo_end",
                                "gldf.controlgear.edit.clo_end",
                                base.clo_end,
                                |g, v| g.clo_end = v,
                            ),
                        ];
                        for (key, label, value, set) in numbers {
                            let b = base.clone();
                            number_field(ui, key, g(label, lang), value, move |v| {
                                let mut u = b.clone();
                                set(&mut u, v);
                                u.update()
                            });
                        }
                        type SetFlag = fn(&mut Gear, bool);
                        let flags: [(&str, &str, Option<bool>, SetFlag); 2] = [
                            (
                                "dimmable",
                                "gldf.controlgear.edit.dimmable",
                                base.dimmable,
                                |g, v| g.dimmable = Some(v),
                            ),
                            (
                                "colour",
                                "gldf.controlgear.edit.color_controllable",
                                base.colour,
                                |g, v| g.colour = Some(v),
                            ),
                        ];
                        for (key, label, value, set) in flags {
                            let b = base.clone();
                            ui.toggle(key, g(label, lang), value.unwrap_or(false))
                                .on_change(move |m, v, _| {
                                    let mut u = b.clone();
                                    set(&mut u, v);
                                    m.apply(u.update());
                                });
                        }
                    })
                    .id("fields");
                    let id = base.id.clone();
                    ui.button("remove", g("gldf.common.remove", lang))
                        .confirm(g("gldf.common.confirm_remove", lang))
                        .on_press(move |m, _| {
                            m.apply(GldfAction::RemoveControlGear { id: id.clone() })
                        });
                })
                .vertical()
                .fact("dimmable", base.dimmable.unwrap_or(false));
            }
        })
        .hook("gldf-controlgear")
        .fact("gears", gears.len());
        if !gears.is_empty() {
            ui.hint(g("gldf.controlgear.edit.other_note", lang))
                .id("note");
        }
        ui.button("add", g("gldf.controlgear.add", lang))
            .on_press(|m, _| m.apply(GldfAction::AddControlGear { prefix: None }));
    }

    pub(super) fn equipment_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        let (items, fixed, changeable, gears) = {
            let doc = self.doc();
            let gd = &doc.state.product.general_definitions;
            let sources = gd.light_sources.clone().unwrap_or_default();
            (
                gd.equipments
                    .as_ref()
                    .map(|e| e.equipment.clone())
                    .unwrap_or_default(),
                sources
                    .fixed_light_source
                    .iter()
                    .map(|s| s.id.clone())
                    .collect::<Vec<_>>(),
                sources
                    .changeable_light_source
                    .iter()
                    .map(|s| s.id.clone())
                    .collect::<Vec<_>>(),
                gd.control_gears
                    .as_ref()
                    .map(|c| {
                        c.control_gear
                            .iter()
                            .map(|c| c.id.clone())
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default(),
            )
        };
        let none = g("gldf.common.none", lang);
        // (the schema lets an Equipment refer to changeable sources only:
        // KeyRef Equipment-LightSource)
        let mut source_opts = vec![Opt::new("", &none)];
        source_opts.extend(changeable.iter().map(|s| Opt::new(s, s)));
        let mut gear_opts = vec![Opt::new("", &none)];
        gear_opts.extend(gears.iter().map(|c| Opt::new(c, c)));
        ui.hint(g("gldf.equipment.description", lang)).id("about");
        if changeable.is_empty() {
            ui.hint(&t.equipment_changeable).id("changeable_only");
        }
        if items.is_empty() {
            ui.hint(g("gldf.equipment.empty", lang)).id("empty");
        }
        ui.list("list", |ui| {
            for e in &items {
                let source = e
                    .light_source_reference
                    .as_ref()
                    .map(|r| r.changeable_light_source_id.clone())
                    .filter(|s| !s.is_empty());
                let kind_of = {
                    let fixed = fixed.clone();
                    let changeable = changeable.clone();
                    move |id: &str| {
                        if fixed.iter().any(|s| s == id) {
                            Some(LightEmitterKind::Fixed)
                        } else if changeable.iter().any(|s| s == id) {
                            Some(LightEmitterKind::Changeable)
                        } else {
                            None
                        }
                    }
                };
                let base = Equip {
                    id: e.id.clone(),
                    kind: source.as_deref().and_then(&kind_of),
                    source: source.clone(),
                    gear: e
                        .control_gear_reference
                        .as_ref()
                        .map(|r| r.control_gear_id.clone())
                        .filter(|s| !s.is_empty()),
                    power: e.rated_input_power,
                    eblf: e.emergency_ballast_lumen_factor,
                    erlf: e.emergency_rated_luminous_flux,
                };
                ui.item(&format!("e_{}", key_part(&e.id)), |ui| {
                    ui.grid(200.0, |ui| {
                        let old = base.id.clone();
                        ui.text("id", g("gldf.common.id", lang), &base.id)
                            .on_change(move |m, text, _| {
                                let new = text.trim();
                                if !new.is_empty() && new != old {
                                    m.apply(GldfAction::RenameEquipment {
                                        old_id: old.clone(),
                                        new_id: new.to_string(),
                                    });
                                }
                            });
                        let b = base.clone();
                        let kind = kind_of.clone();
                        ui.choice(
                            "source",
                            g("gldf.equipment.edit.ls_id", lang),
                            base.source.as_deref().unwrap_or(""),
                            source_opts.clone(),
                        )
                        .on_change(move |m, key, _| {
                            let mut u = b.clone();
                            u.source = (!key.is_empty()).then(|| key.to_string());
                            u.kind = u.source.as_deref().and_then(&kind);
                            m.apply(u.update());
                        });
                        let b = base.clone();
                        ui.choice(
                            "gear",
                            g("gldf.equipment.edit.cg_id", lang),
                            base.gear.as_deref().unwrap_or(""),
                            gear_opts.clone(),
                        )
                        .on_change(move |m, key, _| {
                            let mut u = b.clone();
                            u.gear = (!key.is_empty()).then(|| key.to_string());
                            m.apply(u.update());
                        });
                        let b = base.clone();
                        number_field(
                            ui,
                            "power",
                            t.rated_power.clone(),
                            Some(base.power),
                            move |v| {
                                let mut u = b.clone();
                                u.power = v.unwrap_or(b.power);
                                u.update()
                            },
                        );
                        let b = base.clone();
                        number_field(ui, "eblf", t.ballast_factor.clone(), base.eblf, move |v| {
                            let mut u = b.clone();
                            u.eblf = v;
                            u.update()
                        });
                        let b = base.clone();
                        number_field(
                            ui,
                            "erlf",
                            t.emergency_flux.clone(),
                            base.erlf.map(f64::from),
                            move |v| {
                                let mut u = b.clone();
                                u.erlf = v.map(|v| v.round() as i32);
                                u.update()
                            },
                        );
                    })
                    .id("fields");
                    let id = base.id.clone();
                    ui.button("remove", g("gldf.common.remove", lang))
                        .confirm(g("gldf.common.confirm_remove", lang))
                        .on_press(move |m, _| {
                            m.apply(GldfAction::RemoveEquipment { id: id.clone() })
                        });
                })
                .vertical();
            }
        })
        .hook("gldf-equipment")
        .fact("equipment", items.len());
        ui.button("add", g("gldf.equipment.add", lang))
            .on_press(|m, _| m.apply(GldfAction::AddEquipment { prefix: None }));
    }

    pub(super) fn custom_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        let scope = self.scope_choice(ui, env);
        let (props, text_lang) = {
            let doc = self.doc();
            (
                attributes(&doc.state.product, Self::scope_index(&scope))
                    .and_then(|a| a.custom_properties.clone())
                    .map(|c| c.property)
                    .unwrap_or_default(),
                doc.state.active_language.clone(),
            )
        };
        ui.hint(fill(
            &g("gldf.custom_properties.description", lang),
            &[("{n}", props.len().to_string())],
        ))
        .id("about");
        if props.is_empty() {
            ui.hint(g("gldf.custom_properties.empty", lang)).id("empty");
        }
        ui.list("list", |ui| {
            for (i, p) in props.iter().enumerate() {
                ui.item(&format!("p{i}"), |ui| {
                    ui.grid(200.0, |ui| {
                        let s = scope;
                        text_field(ui, "id", g("gldf.common.id", lang), &p.id, move |v| {
                            GldfAction::UpdateCustomPropertyId {
                                scope: s,
                                index: i,
                                value: v,
                            }
                        });
                        let s = scope;
                        locale_field(
                            ui,
                            "name",
                            g("gldf.identity.product_name", lang),
                            Some(&p.name),
                            &text_lang,
                            false,
                            move |texts| GldfAction::UpdateCustomPropertyName {
                                scope: s,
                                index: i,
                                value: texts,
                            },
                        );
                        let s = scope;
                        text_field(
                            ui,
                            "source",
                            t.property_source.clone(),
                            &p.property_source,
                            move |v| GldfAction::UpdateCustomPropertySource {
                                scope: s,
                                index: i,
                                value: v,
                            },
                        );
                        let s = scope;
                        text_field(
                            ui,
                            "value",
                            g("gldf.common.value", lang),
                            &p.value,
                            move |v| GldfAction::UpdateCustomPropertyValue {
                                scope: s,
                                index: i,
                                value: v,
                            },
                        );
                    })
                    .id("fields");
                    if let Some(f) = &p.file_reference {
                        ui.hint(format!(
                            "{} → {}",
                            g("gldf.common.file_name", lang),
                            f.file_id
                        ))
                        .id("file");
                    }
                    let s = scope;
                    ui.button("remove", g("gldf.common.remove", lang))
                        .confirm(g("gldf.common.confirm_remove", lang))
                        .on_press(move |m, _| {
                            m.apply(GldfAction::RemoveCustomProperty { scope: s, index: i })
                        });
                })
                .vertical();
            }
        })
        .hook("gldf-custom")
        .fact("properties", props.len());
        let s = scope;
        ui.button("add", g("gldf.custom_properties.add", lang))
            .on_press(move |m, _| m.apply(GldfAction::AddCustomProperty(s)));
    }

    pub(super) fn linkage_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        let links = Links::of(&self.doc().state.product);
        let used = links.used();
        let defined = links.defined();
        let label = |kind: &str| match kind {
            "variant" => g("gldf.overview.variants", lang),
            "emitter" => g("gldf.overview.emitters", lang),
            "photometry" => g("gldf.overview.photometries", lang),
            "source" => g("gldf.overview.light_sources", lang),
            "gear" => g("gldf.overview.control_gear", lang),
            "equipment" => g("gldf.overview.equipment", lang),
            "geometry" => g("gldf.overview.geometry", lang),
            "spectrum" => g("gldf.overview.spectra", lang),
            "sensor" => g("gldf.overview.sensors", lang),
            "file" => g("gldf.overview.files", lang),
            _ => g("gldf.overview.title", lang),
        };
        ui.hint(&t.linkage_about).id("about");
        // what a row is beside its id, and what the structure lacks
        let (details, remarks) = {
            let doc = self.doc();
            let p = &doc.state.product;
            let gd = &p.general_definitions;
            let mut details: BTreeMap<(&'static str, String), String> = BTreeMap::new();
            let mut remarks: Vec<String> = Vec::new();
            for f in &gd.files.file {
                let size = embedded(&doc.state, &f.id)
                    .map(|b| super::pages::size_text(b.len()))
                    .unwrap_or_default();
                details.insert(
                    ("file", f.id.clone()),
                    format!("{} · {} {size}", f.file_name, f.content_type),
                );
            }
            let variants = p
                .product_definitions
                .variants
                .as_ref()
                .map(|v| v.variant.as_slice())
                .unwrap_or_default();
            if variants.is_empty() {
                remarks.push(g("gldf.linkage.no_variants", lang));
            }
            for v in variants {
                let number = super::text_in(v.product_number.as_ref(), &doc.state.active_language);
                let name = super::text_in(v.name.as_ref(), &doc.state.active_language);
                details.insert(
                    ("variant", v.id.clone()),
                    [number, name]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · "),
                );
                if !refs_of(v).iter().any(|(k, _)| *k == "emitter") {
                    remarks.push(fill(
                        &g("gldf.linkage.variant_no_emitter", lang),
                        &[("{id}", v.id.clone())],
                    ));
                }
            }
            let emitters = gd
                .emitters
                .as_ref()
                .map(|e| e.emitter.as_slice())
                .unwrap_or_default();
            if emitters.is_empty() {
                remarks.push(g("gldf.linkage.no_emitters", lang));
            }
            for e in emitters {
                details.insert(
                    ("emitter", e.id.clone()),
                    format!(
                        "{} Fixed · {} Changeable · {} MultiChannel · {} Sensor",
                        e.fixed_light_emitter.len(),
                        e.changeable_light_emitter.len(),
                        e.multi_channel_light_emitter.len(),
                        e.sensor_emitter.len()
                    ),
                );
                for f in &e.fixed_light_emitter {
                    let r = &f.light_source_reference;
                    if r.fixed_light_source_id.is_none() && r.changeable_light_source_id.is_none() {
                        remarks.push(fill(
                            &g("gldf.linkage.emitter_no_source", lang),
                            &[("{id}", e.id.clone())],
                        ));
                    }
                }
            }
            for x in gd.photometries.iter().flat_map(|p| p.photometry.iter()) {
                if x.photometry_file_reference.is_none() {
                    remarks.push(fill(
                        &g("gldf.linkage.photometry_no_file", lang),
                        &[("{id}", x.id.clone())],
                    ));
                }
            }
            match &gd.light_sources {
                Some(ls)
                    if !(ls.fixed_light_source.is_empty()
                        && ls.changeable_light_source.is_empty()
                        && ls.multi_channel_light_source.is_empty()) =>
                {
                    let bare = ls
                        .fixed_light_source
                        .iter()
                        .filter(|x| x.spectrum_reference.is_none())
                        .map(|x| x.id.clone())
                        .chain(
                            ls.changeable_light_source
                                .iter()
                                .filter(|x| x.spectrum_reference.is_none())
                                .map(|x| x.id.clone()),
                        );
                    for id in bare {
                        remarks.push(fill(
                            &g("gldf.linkage.source_no_spectrum", lang),
                            &[("{id}", id)],
                        ));
                    }
                }
                _ => remarks.push(g("gldf.linkage.no_sources", lang)),
            }
            (details, remarks)
        };
        if !remarks.is_empty() {
            ui.notice("structure", remarks.join("\n"))
                .tone(Tone::Warning);
        }
        let mut unused = 0;
        let mut missing = 0;
        let mut rows = Vec::new();
        for (kind, id, refs) in &links.entities {
            if *kind == "product" {
                continue;
            }
            let n = used.get(&(*kind, id.clone())).copied().unwrap_or(0);
            let gone: Vec<String> = refs
                .iter()
                .filter(|r| !defined.contains(r))
                .map(|(_, id)| id.clone())
                .collect();
            let lonely = n == 0 && *kind != "variant";
            unused += usize::from(lonely);
            missing += gone.len();
            let uses = refs
                .iter()
                .filter(|r| defined.contains(*r))
                .map(|(_, id)| id.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let tone = if !gone.is_empty() {
                Some(Tone::Error)
            } else if lonely {
                Some(Tone::Warning)
            } else {
                None
            };
            let mut note = if lonely {
                t.unused.clone()
            } else {
                n.to_string()
            };
            if !gone.is_empty() {
                note = format!(
                    "{note} · {}",
                    fill(&t.missing_ref, &[("{ids}", gone.join(", "))])
                );
            }
            let row = Row::new(
                format!("{kind}:{id}"),
                vec![
                    label(kind),
                    id.clone(),
                    details
                        .get(&(*kind, id.clone()))
                        .cloned()
                        .unwrap_or_default(),
                    uses,
                    note,
                ],
            );
            rows.push(match tone {
                Some(tone) => row.tone(tone),
                None => row,
            });
        }
        if unused == 0 && missing == 0 && !rows.is_empty() {
            ui.notice("ok", &t.all_linked).tone(Tone::Good);
        }
        let columns = vec![
            Column::new("kind", g("gldf.common.type", lang)),
            Column::new("id", g("gldf.common.id", lang)),
            Column::new("what", g("gldf.linkage.what", lang)),
            Column::new("uses", &t.uses),
            Column::new("used_by", &t.used_by),
        ];
        ui.hint(g("gldf.linkage.jump", lang)).id("jump");
        ui.table("links", columns, rows)
            // a row leads to the page of what it names
            .on_select(|m, keys, _| {
                let Some((kind, id)) = keys.first().and_then(|k| k.split_once(':')) else {
                    return;
                };
                m.page = match kind {
                    "variant" => "variants",
                    "emitter" => "emitters",
                    "photometry" => "photometry",
                    "source" => "sources",
                    "gear" => "controlgear",
                    "equipment" => "equipment",
                    "geometry" => "geometry",
                    "spectrum" => "spectra",
                    "sensor" => "sensors",
                    "file" => {
                        m.viewer_file = id.to_string();
                        "viewer"
                    }
                    _ => return,
                }
                .to_string();
            })
            .hook("gldf-linkage")
            .fact("remarks", remarks.len())
            .fact("unused", unused)
            .fact("missing", missing);
    }

    pub(super) fn statistics_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        let doc = self.doc();
        let p = &doc.state.product;
        let gd = &p.general_definitions;
        let embedded_bytes: usize = gd
            .files
            .file
            .iter()
            .filter_map(|f| embedded(&doc.state, &f.id).map(Vec::len))
            .sum();
        let embedded_files = gd
            .files
            .file
            .iter()
            .filter(|f| embedded(&doc.state, &f.id).is_some())
            .count();
        let (fixed, changeable, multi) = gd.light_sources.as_ref().map_or((0, 0, 0), |s| {
            (
                s.fixed_light_source.len(),
                s.changeable_light_source.len(),
                s.multi_channel_light_source.len(),
            )
        });
        let sources = fixed + changeable + multi;
        let geometries = gd
            .geometries
            .as_ref()
            .map_or(0, |g| g.simple_geometry.len() + g.model_geometry.len());
        let language_list = gldf_rs_editor::collect_languages(p);
        let languages = language_list.len();
        let rows: Vec<(&str, String, String)> = vec![
            (
                "variants",
                g("gldf.statistics.variants", lang),
                p.product_definitions
                    .variants
                    .as_ref()
                    .map_or(0, |v| v.variant.len())
                    .to_string(),
            ),
            (
                "emitters",
                g("gldf.statistics.emitters", lang),
                gd.emitters
                    .as_ref()
                    .map_or(0, |e| e.emitter.len())
                    .to_string(),
            ),
            (
                "photometries",
                g("gldf.statistics.photometries", lang),
                gd.photometries
                    .as_ref()
                    .map_or(0, |p| p.photometry.len())
                    .to_string(),
            ),
            (
                "sources",
                g("gldf.overview.light_sources", lang),
                sources.to_string(),
            ),
            (
                "sources_fixed",
                g("gldf.light_sources.fixed_title", lang),
                fixed.to_string(),
            ),
            (
                "sources_changeable",
                g("gldf.light_sources.changeable_title", lang),
                changeable.to_string(),
            ),
            (
                "sources_multi",
                g("gldf.light_sources.multi_channel_title", lang),
                multi.to_string(),
            ),
            (
                "gears",
                g("gldf.overview.control_gear", lang),
                gd.control_gears
                    .as_ref()
                    .map_or(0, |c| c.control_gear.len())
                    .to_string(),
            ),
            (
                "equipment",
                g("gldf.overview.equipment", lang),
                gd.equipments
                    .as_ref()
                    .map_or(0, |e| e.equipment.len())
                    .to_string(),
            ),
            (
                "geometries",
                g("gldf.statistics.geometries", lang),
                geometries.to_string(),
            ),
            (
                "spectra",
                g("gldf.statistics.spectra", lang),
                gd.spectrums
                    .as_ref()
                    .map_or(0, |s| s.spectrum.len())
                    .to_string(),
            ),
            (
                "sensors",
                g("gldf.overview.sensors", lang),
                gd.sensors
                    .as_ref()
                    .map_or(0, |s| s.sensor.len())
                    .to_string(),
            ),
            (
                "files_total",
                g("gldf.statistics.files_total", lang),
                gd.files.file.len().to_string(),
            ),
            (
                "files_embedded",
                g("gldf.statistics.files_embedded", lang),
                embedded_files.to_string(),
            ),
            (
                "files_size",
                g("gldf.statistics.files_size", lang),
                super::pages::size_text(embedded_bytes),
            ),
            ("languages", t.languages.clone(), languages.to_string()),
        ];
        drop(doc);
        if !language_list.is_empty() {
            ui.value(
                "language_list",
                t.languages.clone(),
                language_list.join(", "),
            );
        }
        ui.grid(150.0, |ui| {
            for (id, label, value) in rows {
                ui.value(id, label, value.clone()).card().fact("n", value);
            }
        })
        .hook("gldf-statistics")
        .fact("languages", language_list.join(","))
        .id("cards");
    }

    pub(super) fn raw_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        ui.hint(g("gldf.raw_data.subtitle", lang)).id("about");
        let xml = self.raw_xml;
        ui.choice(
            "format",
            g("gldf.common.type", lang),
            if xml { "xml" } else { "json" },
            vec![
                Opt::new("json", "JSON"),
                Opt::new("xml", "XML (product.xml)"),
            ],
        )
        .segmented()
        .on_change(|m, key, _| m.raw_xml = key == "xml");
        let (text, rev) = {
            let doc = self.doc();
            let text = if xml {
                doc.state.product.to_xml()
            } else {
                doc.state.product.to_pretty_json()
            };
            (text.unwrap_or_else(|e| e.to_string()), doc.rev)
        };
        let total = text.chars().count();
        let shown: String = if total > RAW_SHOWN {
            let mut s: String = text.chars().take(RAW_SHOWN).collect();
            s.push_str("\n…");
            s
        } else {
            text.clone()
        };
        if total > RAW_SHOWN {
            ui.hint(fill(
                &t.raw_cut,
                &[
                    ("{n}", RAW_SHOWN.to_string()),
                    ("{total}", total.to_string()),
                ],
            ))
            .id("cut");
        }
        let (name, mime, label) = if xml {
            (
                "product.xml",
                "application/xml",
                g("gldf.toolbar.export_xml", lang),
            )
        } else {
            (
                "product.json",
                "application/json",
                g("gldf.toolbar.export_json", lang),
            )
        };
        let file = ui.resource("raw_file", key_of(&(rev, xml)), move |_, _| {
            Resource::bytes(mime, text.as_bytes().to_vec())
        });
        ui.button("save_raw", label).on_press(move |_, cx| {
            cx.effect(Effect::SaveFile {
                name: name.into(),
                mime: mime.into(),
                resource: file.id.clone(),
            })
        });
        ui.mono(shown)
            .id("text")
            .hook("gldf-raw")
            .fact("chars", total);
    }

    pub(super) fn export_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        ui.hint(g("gldf.export.subtitle", lang)).id("about");
        let (dialux, inline, tm33) = (self.export_dialux, self.export_inline, self.export_tm33);
        ui.toggle("dialux", g("gldf.export.dialux.label", lang), dialux)
            .help(g("gldf.export.dialux.hint", lang))
            .on_change(|m, on, _| m.export_dialux = on);
        ui.hint(g("gldf.export.dialux.hint", lang))
            .id("dialux_hint");
        ui.toggle("inline", g("gldf.export.inline_spec.label", lang), inline)
            .on_change(|m, on, _| {
                m.export_inline = on;
                m.export_tm33 &= !on;
            });
        ui.hint(g("gldf.export.inline_spec.hint", lang))
            .id("inline_hint");
        ui.toggle("tm33", g("gldf.export.tm33.label", lang), tm33)
            .on_change(|m, on, _| {
                m.export_tm33 = on;
                m.export_inline &= !on;
            });
        ui.hint(g("gldf.export.tm33.hint", lang)).id("tm33_hint");
        let (rev, name) = {
            let doc = self.doc();
            (doc.rev, doc.name.clone())
        };
        let base = name
            .trim_end_matches(".gldf")
            .trim_end_matches(".GLDF")
            .to_string();
        let base = if base.is_empty() {
            "product".to_string()
        } else {
            base
        };
        // the product with the options (made when it is asked for)
        let options = gldf_rs::editable::ExportOptions {
            dialux_compat: dialux,
            inline_spectrum: inline,
            merge_into_tm33: tm33,
        };
        let file = ui.resource(
            "export_gldf",
            key_of(&(rev, dialux, inline, tm33)),
            move |m, _| {
                let bytes = m
                    .doc()
                    .state
                    .save_to_buf_with_options(&options)
                    .unwrap_or_default();
                Resource::bytes("application/zip", bytes)
            },
        );
        let gldf_name = format!("{base}.gldf");
        ui.button("save", g("gldf.toolbar.export_gldf", lang))
            .primary()
            .on_press(move |_, cx| {
                cx.effect(Effect::SaveFile {
                    name: gldf_name.clone(),
                    mime: "application/zip".into(),
                    resource: file.id.clone(),
                })
            });

        // what DIALux would refuse or flag
        let hints = {
            let doc = self.doc();
            gldf_rs::dialux_compat::dialux_compat_check(
                &doc.state.product,
                &doc.state.embedded_files,
            )
        };
        ui.section("dialux_check", &t.dialux, |ui| {
            if hints.is_empty() {
                ui.notice("ok", &t.dialux_ok).tone(Tone::Good);
            }
            let rows: Vec<Row> = hints
                .iter()
                .enumerate()
                .map(|(i, h)| match h {
                    gldf_rs::dialux_compat::DialuxCompatHint::SpectrumHasComments {
                        spectrum_id,
                        file_name,
                        ..
                    } => Row::new(
                        format!("h{i}"),
                        vec![
                            spectrum_id.clone(),
                            fill(&t.dialux_comments, &[("{file}", file_name.clone())]),
                        ],
                    )
                    .tone(Tone::Error),
                    gldf_rs::dialux_compat::DialuxCompatHint::SpectrumOutOfRange {
                        spectrum_id,
                        wavelengths_nm,
                        ..
                    } => Row::new(
                        format!("h{i}"),
                        vec![
                            spectrum_id.clone(),
                            fill(
                                &t.dialux_range,
                                &[(
                                    "{nm}",
                                    wavelengths_nm
                                        .iter()
                                        .take(8)
                                        .map(|w| w.to_string())
                                        .collect::<Vec<_>>()
                                        .join(", "),
                                )],
                            ),
                        ],
                    )
                    .tone(Tone::Warning),
                })
                .collect();
            if !rows.is_empty() {
                let columns = vec![
                    Column::new("spectrum", g("gldf.spectra.title", lang)),
                    Column::new("finding", g("gldf.common.value", lang)),
                ];
                ui.table("hints", columns, rows);
            }
        })
        .hook("gldf-dialux")
        .fact("hints", hints.len());

        // the product as an IFC model (a BIM tool's luminaire)
        let ifc = ui.resource("export_ifc", rev, |m, _| {
            let text = m
                .doc()
                .state
                .export_ifc()
                .unwrap_or_else(|e| format!("error: {e}"));
            Resource::bytes("application/x-step", text.into_bytes())
        });
        let ifc_name = format!("{base}.ifc");
        ui.button("ifc", g("gldf.toolbar.export_ifc", lang))
            .help(g("gldf.toolbar.export_ifc_tooltip", lang))
            .on_press(move |_, cx| {
                cx.effect(Effect::SaveFile {
                    name: ifc_name.clone(),
                    mime: "application/x-step".into(),
                    resource: ifc.id.clone(),
                })
            });
    }

    /// The product as a BIM tool gets it: written as IFC and read back
    /// (what survives the trip), the STEP text itself; or an .ifc file
    /// opened to look at.
    pub(super) fn ifc_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        ui.hint(g("gldf.ifc.about", lang)).id("about");
        ui.row(|ui| {
            ui.file_pick("open_ifc", g("gldf.ifc.open", lang))
                .accept(&[".ifc"])
                .on_file(|m, file, cx| {
                    m.reading.push((
                        file.token.to_string(),
                        file.name.to_string(),
                        super::Purpose::Ifc,
                    ));
                    cx.effect(Effect::ReadFile {
                        token: file.token.to_string(),
                    });
                });
            if self.ifc_file.is_some() {
                ui.button("own", g("gldf.ifc.own", lang))
                    .on_press(|m, _| m.ifc_file = None);
            }
        })
        .wrap()
        .id("bar");
        let (name, text) = match (&self.ifc_file, &self.ifc_made) {
            (Some((name, text)), _) => (name.clone(), text.clone()),
            (None, Some((_, Ok(text)))) => {
                let name = self.doc().name.clone();
                let stem = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
                (format!("{stem}.ifc"), text.clone())
            }
            (None, Some((_, Err(why)))) => {
                ui.notice("failed", why).tone(Tone::Error);
                return;
            }
            (None, None) => {
                ui.hint(g("gldf.ifc.no_data", lang)).id("none");
                return;
            }
        };
        let entities = text.lines().filter(|l| l.starts_with('#')).count();
        ui.row(|ui| {
            ui.value("file", "IFC", &name)
                .detail(format!("{} · {entities} #", size_text(text.len())));
            let file = ui.resource("ifc_file", key_of(&(&name, text.len())), {
                let text = text.clone();
                move |_, _| Resource::bytes("application/x-step", text.as_bytes().to_vec())
            });
            let save_as = name.clone();
            ui.button("save", g("gldf.common.save", lang))
                .on_press(move |_, cx| {
                    cx.effect(Effect::SaveFile {
                        name: save_as.clone(),
                        mime: "application/x-step".into(),
                        resource: file.id.clone(),
                    })
                });
        })
        .wrap()
        .id("file_row");
        // what a reader makes of it
        match gldf_rs::ifc::import_ifc(&text) {
            Ok(l) => {
                ui.section("read", g("gldf.ifc.read_back", lang), |ui| {
                    let or_dash = |s: Option<&String>| s.cloned().unwrap_or_else(|| "–".into());
                    ui.grid(170.0, |ui| {
                        ui.value("name", super::pages::name_word(lang), &l.name)
                            .card();
                        ui.value(
                            "manufacturer",
                            g("gldf.overview.manufacturer", lang),
                            or_dash(l.manufacturer.as_ref()),
                        )
                        .card();
                        ui.value(
                            "variants",
                            g("gldf.overview.variants", lang),
                            l.variants.len().to_string(),
                        )
                        .card();
                        ui.value(
                            "files",
                            g("gldf.overview.files", lang),
                            l.embedded_files.len().to_string(),
                        )
                        .card();
                        let a = &l.descriptive_attributes;
                        for (id, label, value) in [
                            ("ip", "IP", a.ip_code.clone()),
                            (
                                "class",
                                g("gldf.electrical.safety_class", lang).as_str(),
                                a.electrical_safety_class.clone(),
                            ),
                            ("ik", "IK", a.ik_rating.clone()),
                            (
                                "weight",
                                "kg",
                                a.weight.map(|w| super::number_text(Some(w))),
                            ),
                        ] {
                            if let Some(v) = value {
                                ui.value(id, label, v).card();
                            }
                        }
                    })
                    .id("facts");
                    // the tree: variant › light sources, photometry, geometry
                    let mut rows = Vec::new();
                    for (i, v) in l.variants.iter().enumerate() {
                        let mut about = Vec::new();
                        if let Some(p) = &v.photometry {
                            about.push(format!(
                                "📈 {} · {:.0} lm · {} × {}",
                                p.name, p.luminous_flux, p.num_c_planes, p.num_gamma_angles
                            ));
                        }
                        if let Some(geo) = &v.geometry {
                            about.push(format!("🧊 {} △", geo.triangles.len()));
                        }
                        if let Some(w) = v.properties.total_wattage.or(v.properties.power) {
                            about.push(format!("{} W", super::number_text(Some(w))));
                        }
                        rows.push(Row::new(
                            format!("v{i}"),
                            vec![
                                v.name.clone(),
                                v.gldf_variant_id.clone().unwrap_or_default(),
                                about.join(" · "),
                            ],
                        ));
                        for (k, s) in v.light_sources.iter().enumerate() {
                            let mut about = Vec::new();
                            if let Some(lm) = s.luminous_flux {
                                about.push(format!("{lm:.0} lm"));
                            }
                            if let Some(k) = s.color_temperature {
                                about.push(format!("{k:.0} K"));
                            }
                            if let Some(f) = &s.photometry_filename {
                                about.push(f.clone());
                            }
                            rows.push(Row::new(
                                format!("v{i}s{k}"),
                                vec![format!("  ↳ {}", s.name), String::new(), about.join(" · ")],
                            ));
                        }
                    }
                    ui.table(
                        "tree",
                        vec![
                            Column::new("name", super::pages::name_word(lang)),
                            Column::new("id", g("gldf.common.id", lang)),
                            Column::new("what", g("gldf.common.value", lang)),
                        ],
                        rows,
                    );
                })
                .fact("variants", l.variants.len());
            }
            Err(e) => {
                ui.notice("unread", format!("{e:#}")).tone(Tone::Warning);
            }
        }
        // the STEP text (its beginning)
        const SHOWN: usize = 30_000;
        ui.section("step", "STEP", |ui| {
            let mut end = text.len().min(SHOWN);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            ui.mono(&text[..end]).id("text");
            if text.len() > end {
                ui.hint(format!("… + {}", size_text(text.len() - end)))
                    .id("more");
            }
        })
        .collapsible()
        .fact("bytes", text.len());
    }
}
