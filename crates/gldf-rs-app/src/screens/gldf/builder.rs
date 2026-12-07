//! gldf.icu's builder: a GLDF made in one go from a photometry, a light
//! source, a variant and, where wanted, a 3D model, a mounting, a driver,
//! a sensor and an emergency photometry, through gldf-rs-editor's own
//! `apply_wizard` (the same reducer as gldf.icu's and its TUI's).

use std::sync::Arc;

use gldf_rs_editor::{
    apply_wizard, EmitterDraft, GldfState, LightEmitterKind, WizardDraft, WizardLightSourceKind,
};

use super::{GldfEditor, Purpose};
use crate::app::AppExt as _;
use crate::ui::{fill, Cx, Effect, Env, Opt, Tone, Ui};

/// A file the builder takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Photometry,
    Geometry,
    Sensor,
    Emergency,
}

/// The mountings the builder offers (gldf-rs-editor's keys).
const MOUNTINGS: [&str; 8] = [
    "",
    "ceiling/recessed",
    "ceiling/surface",
    "ceiling/pendant",
    "wall",
    "ground/pole_top",
    "ground/free_standing",
    "working_plane",
];

/// What is being built.
#[derive(Clone, Debug, Default)]
pub struct Builder {
    pub author: String,
    pub manufacturer: String,
    pub language: String,
    pub photometry: Option<(String, Arc<Vec<u8>>)>,
    pub changeable: bool,
    /// A multi-channel light source (over `changeable`).
    pub multi: bool,
    /// The emitter: its name; none at all when skipped.
    pub emitter_name: String,
    pub no_emitter: bool,
    /// What the header names as the application that made the file.
    pub created_with: String,
    pub source_name: String,
    pub source_manufacturer: String,
    pub source_power: String,
    pub variant: String,
    pub geometry: Option<(String, Arc<Vec<u8>>)>,
    pub mounting: String,
    pub depth: String,
    pub pendant: String,
    pub height: String,
    pub pole: String,
    pub driver: bool,
    pub driver_name: String,
    pub dimmable: bool,
    pub standby: String,
    pub sensor: Option<(String, Arc<Vec<u8>>)>,
    pub emergency: Option<(String, Arc<Vec<u8>>)>,
}

impl Builder {
    /// Filled in from the luminaire in work, where there is one.
    pub fn of(env: &Env) -> Self {
        let mut b = Self {
            language: "en".into(),
            created_with: crate::created_with(),
            ..Self::default()
        };
        if let Some(l) = env.app.luminaire() {
            let name = l
                .name
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(&l.name)
                .to_string();
            let stem = name
                .rsplit_once('.')
                .map_or(name.as_str(), |(s, _)| s)
                .to_string();
            b.photometry = Some((format!("{stem}.ldt"), Arc::new(l.ldt.to_ldt().into_bytes())));
            b.manufacturer = l.ldt.identification.trim().to_string();
            b.variant = l.ldt.luminaire_name.trim().to_string();
            if let Some(lamp) = l.ldt.lamp_sets.first() {
                b.source_name = lamp.lamp_type.trim().to_string();
                if lamp.wattage_with_ballast > 0.0 {
                    b.source_power = format!("{}", lamp.wattage_with_ballast);
                }
            }
        }
        b
    }

    fn set(&mut self, slot: Slot, name: String, bytes: Vec<u8>) {
        let file = Some((name, Arc::new(bytes)));
        match slot {
            Slot::Photometry => self.photometry = file,
            Slot::Geometry => self.geometry = file,
            Slot::Sensor => self.sensor = file,
            Slot::Emergency => self.emergency = file,
        }
    }

    /// The draft gldf-rs-editor's builder takes.
    pub fn draft(&self) -> WizardDraft {
        let bytes = |f: &Option<(String, Arc<Vec<u8>>)>| f.as_ref().map(|(_, b)| b.to_vec());
        let name = |f: &Option<(String, Arc<Vec<u8>>)>| {
            f.as_ref().map_or(String::new(), |(n, _)| n.clone())
        };
        WizardDraft {
            header_author: self.author.clone(),
            header_manufacturer: self.manufacturer.clone(),
            header_created_with: if self.created_with.trim().is_empty() {
                crate::created_with()
            } else {
                self.created_with.trim().to_string()
            },
            header_default_language: self.language.clone(),
            photometry_bytes: bytes(&self.photometry),
            photometry_filename: name(&self.photometry),
            ls_kind: if self.multi {
                WizardLightSourceKind::MultiChannel
            } else if self.changeable {
                WizardLightSourceKind::Changeable
            } else {
                WizardLightSourceKind::Fixed
            },
            ls_name: self.source_name.clone(),
            ls_manufacturer: self.source_manufacturer.clone(),
            ls_rated_power: self.source_power.clone(),
            emitter_draft: (!self.no_emitter).then(|| EmitterDraft {
                child_name: self.emitter_name.trim().to_string(),
                kind: if self.multi {
                    LightEmitterKind::MultiChannel
                } else if self.changeable {
                    LightEmitterKind::Changeable
                } else {
                    LightEmitterKind::Fixed
                },
                ..EmitterDraft::default()
            }),
            variant_name: self.variant.clone(),
            geometry_bytes: bytes(&self.geometry),
            geometry_filename: name(&self.geometry),
            driver_enabled: self.driver,
            driver_name: self.driver_name.clone(),
            driver_dimmable: self.dimmable,
            driver_standby_power: self.standby.clone(),
            mounting_type: self.mounting.clone(),
            mounting_recessed_depth_mm: self.depth.clone(),
            mounting_pendant_length_mm: self.pendant.clone(),
            mounting_height_mm: self.height.clone(),
            mounting_pole_height_mm: self.pole.clone(),
            sensor_bytes: bytes(&self.sensor),
            sensor_filename: name(&self.sensor),
            emergency_bytes: bytes(&self.emergency),
            emergency_filename: name(&self.emergency),
        }
    }
}

impl GldfEditor {
    /// A file for one of the builder's slots: read, then taken.
    fn pick_for(&mut self, slot: Slot, name: &str, token: &str, cx: &mut Cx<'_, Self>) {
        self.reading
            .push((token.to_string(), name.to_string(), Purpose::Builder(slot)));
        cx.effect(Effect::ReadFile {
            token: token.to_string(),
        });
    }

    /// The bytes of a file picked for a slot.
    pub(super) fn builder_file(&mut self, slot: Slot, name: String, bytes: Vec<u8>) {
        if let Some(b) = self.builder.as_mut() {
            b.set(slot, name, bytes);
        }
    }

    /// The product made from the builder: it replaces the open one.
    fn build(&mut self, cx: &Cx<'_, Self>) {
        let Some(b) = self.builder.as_ref() else {
            return;
        };
        let t = &cx.env.locale.ui.gldf;
        let mut state = GldfState::default();
        apply_wizard(&mut state, &b.draft());
        // The schema lets an Equipment refer to changeable light sources
        // only (KeyRef Equipment-LightSource); for a fixed source the
        // driver is bound to the emitter, which the builder does too.
        let fixed: Vec<String> = state
            .product
            .general_definitions
            .light_sources
            .as_ref()
            .map(|l| l.fixed_light_source.iter().map(|s| s.id.clone()).collect())
            .unwrap_or_default();
        let wrong: Vec<String> = state
            .product
            .general_definitions
            .equipments
            .as_ref()
            .map(|e| {
                e.equipment
                    .iter()
                    .filter(|q| {
                        q.light_source_reference
                            .as_ref()
                            .is_some_and(|r| fixed.contains(&r.changeable_light_source_id))
                    })
                    .map(|q| q.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        for id in wrong {
            state.apply(gldf_rs_editor::GldfAction::RemoveEquipment { id });
        }
        if state
            .product
            .general_definitions
            .equipments
            .as_ref()
            .is_some_and(|e| e.equipment.is_empty())
        {
            state.product.general_definitions.equipments = None;
        }
        let name = {
            let n = b.variant.trim();
            let n = if n.is_empty() { "product" } else { n };
            format!(
                "{}.gldf",
                n.chars()
                    .map(|c| if c.is_alphanumeric() || c == '-' {
                        c
                    } else {
                        '_'
                    })
                    .collect::<String>()
            )
        };
        let variants = state
            .product
            .product_definitions
            .variants
            .as_ref()
            .map_or(0, |v| v.variant.len());
        let files = state.product.general_definitions.files.file.len();
        {
            let mut doc = self.doc();
            doc.state = state;
            doc.name = name.clone();
            doc.open = true;
            doc.rev += 1;
        }
        self.builder = None;
        self.page = "overview".into();
        self.scope = None;
        self.notice = Some((
            Tone::Good,
            fill(
                &t.b_made,
                &[
                    ("{name}", name),
                    ("{variants}", variants.to_string()),
                    ("{files}", files.to_string()),
                ],
            ),
        ));
    }

    pub(super) fn builder_view(&self, ui: &mut Ui<'_, Self>, env: &Env, b: &Builder) {
        let t = &env.locale.ui.gldf;
        let lang = env.lang.as_str();
        ui.heading(&t.b_title).id("b_title");
        ui.hint(&t.b_about).id("b_about");
        if self.doc().open {
            ui.notice("b_replaces", &t.b_replaces).tone(Tone::Warning);
        }

        // the header
        ui.section("b_header", super::g("gldf.nav.header", lang), |ui| {
            ui.grid(220.0, |ui| {
                ui.text("author", super::g("gldf.overview.author", lang), &b.author)
                    .on_change(|m, v, _| edit(m, |b| b.author = v.trim().into()));
                ui.text(
                    "manufacturer",
                    super::g("gldf.overview.manufacturer", lang),
                    &b.manufacturer,
                )
                .on_change(|m, v, _| edit(m, |b| b.manufacturer = v.trim().into()));
                let languages = [
                    "en", "de", "fr", "es", "it", "nl", "pl", "cs", "pt", "ru", "zh", "ja", "ko",
                    "sv", "da", "fi", "nb",
                ];
                let options = languages.iter().map(|l| Opt::new(*l, *l)).collect();
                ui.choice("language", &t.language, &b.language, options)
                    .on_change(|m, v, _| edit(m, |b| b.language = v.into()));
                ui.text(
                    "created_with",
                    super::g("gldf.overview.created_with", lang),
                    &b.created_with,
                )
                .on_change(|m, v, _| edit(m, |b| b.created_with = v.trim().into()));
            })
            .id("b_header_fields");
        });

        // the photometry (required)
        ui.section(
            "b_photometry",
            super::g("gldf.nav.photometry", lang),
            |ui| {
                match &b.photometry {
                    Some((name, bytes)) => {
                        ui.label(format!("📈 {name} · {} kB", bytes.len().div_ceil(1000)))
                            .id("photometry_file");
                    }
                    None => {
                        // (a product may come without one: a sensor, a
                        // multi-channel source filled in afterwards)
                        ui.hint(super::g("gldf.wizard.no_photometry", lang))
                            .id("need");
                    }
                }
                if b.photometry.is_some() {
                    ui.button("photometry_remove", "✕")
                        .on_press(|m, _| edit(m, |b| b.photometry = None));
                }
                ui.file_pick("photometry_pick", &t.b_pick)
                    .accept(&[".ldt", ".ies", ".xml"])
                    .on_file(|m, file, cx| m.pick_for(Slot::Photometry, file.name, file.token, cx));
            },
        );

        // the light source
        ui.section("b_source", super::g("gldf.nav.light_sources", lang), |ui| {
            let kinds = vec![
                Opt::new("fixed", super::g("gldf.overview.fixed", lang)),
                Opt::new("changeable", super::g("gldf.overview.changeable", lang)),
                Opt::new("multi", super::g("gldf.emitters.kind_multi_channel", lang)),
            ];
            ui.choice(
                "kind",
                super::g("gldf.common.type", lang),
                if b.multi {
                    "multi"
                } else if b.changeable {
                    "changeable"
                } else {
                    "fixed"
                },
                kinds,
            )
            .segmented()
            .on_change(|m, v, _| {
                edit(m, |b| {
                    b.changeable = v == "changeable";
                    b.multi = v == "multi";
                })
            });
            ui.grid(220.0, |ui| {
                ui.text(
                    "source_name",
                    super::g("gldf.identity.product_name", lang),
                    &b.source_name,
                )
                .on_change(|m, v, _| edit(m, |b| b.source_name = v.trim().into()));
                ui.text(
                    "source_manufacturer",
                    super::g("gldf.overview.manufacturer", lang),
                    &b.source_manufacturer,
                )
                .on_change(|m, v, _| edit(m, |b| b.source_manufacturer = v.trim().into()));
                ui.text("source_power", &t.rated_power, &b.source_power)
                    .on_change(|m, v, _| edit(m, |b| b.source_power = v.trim().into()));
            })
            .id("b_source_fields");
        });

        // the emitter that binds photometry and light source (or none)
        ui.section("b_emitter", super::g("gldf.nav.emitters", lang), |ui| {
            ui.toggle(
                "no_emitter",
                super::g("gldf.wizard.skip_emitter", lang),
                b.no_emitter,
            )
            .on_change(|m, on, _| edit(m, |b| b.no_emitter = on));
            if !b.no_emitter {
                ui.text(
                    "emitter_name",
                    super::pages::name_word(lang),
                    &b.emitter_name,
                )
                .placeholder(super::g("gldf.common.optional", lang))
                .on_change(|m, v, _| edit(m, |b| b.emitter_name = v.trim().into()));
            }
        });

        // the variant and its 3D model
        ui.section("b_variant", super::g("gldf.nav.variants", lang), |ui| {
            ui.text("variant", &t.b_variant, &b.variant)
                .on_change(|m, v, _| edit(m, |b| b.variant = v.trim().into()));
            if let Some((name, _)) = &b.geometry {
                ui.row(|ui| {
                    ui.label(format!("🧊 {name}")).id("geometry_file");
                    ui.button("geometry_remove", "✕")
                        .on_press(|m, _| edit(m, |b| b.geometry = None));
                })
                .id("geometry_row");
            }
            ui.file_pick("geometry_pick", &t.b_geometry)
                .accept(&[".l3d"])
                .on_file(|m, file, cx| m.pick_for(Slot::Geometry, file.name, file.token, cx));
        });

        // the mounting
        ui.section("b_mounting", super::g("gldf.mountings.title", lang), |ui| {
            let names = [
                &t.b_mount_none,
                &t.b_mount_recessed,
                &t.b_mount_surface,
                &t.b_mount_pendant,
                &t.b_mount_wall,
                &t.b_mount_pole,
                &t.b_mount_free,
                &t.b_mount_plane,
            ];
            let options = MOUNTINGS
                .iter()
                .zip(names)
                .map(|(k, n)| Opt::new(*k, n.as_str()))
                .collect();
            ui.choice(
                "mounting",
                super::g("gldf.common.type", lang),
                &b.mounting,
                options,
            )
            .on_change(|m, v, _| edit(m, |b| b.mounting = v.into()));
            match b.mounting.as_str() {
                "ceiling/recessed" | "wall" => {
                    ui.text("depth", &t.b_depth, &b.depth)
                        .on_change(|m, v, _| edit(m, |b| b.depth = v.trim().into()));
                }
                _ => {}
            }
            if b.mounting == "ceiling/pendant" {
                ui.text("pendant", &t.b_pendant, &b.pendant)
                    .on_change(|m, v, _| edit(m, |b| b.pendant = v.trim().into()));
            }
            if b.mounting == "wall" {
                ui.text("height", &t.b_height, &b.height)
                    .on_change(|m, v, _| edit(m, |b| b.height = v.trim().into()));
            }
            if b.mounting == "ground/pole_top" {
                ui.text("pole", &t.b_pole, &b.pole)
                    .on_change(|m, v, _| edit(m, |b| b.pole = v.trim().into()));
            }
        });

        // a driver
        ui.section("b_driver", super::g("gldf.controlgear.title", lang), |ui| {
            ui.toggle("driver", &t.b_driver, b.driver)
                .on_change(|m, on, _| edit(m, |b| b.driver = on));
            if b.driver {
                ui.grid(220.0, |ui| {
                    ui.text(
                        "driver_name",
                        super::g("gldf.controlgear.edit.name", lang),
                        &b.driver_name,
                    )
                    .on_change(|m, v, _| edit(m, |b| b.driver_name = v.trim().into()));
                    ui.text(
                        "standby",
                        super::g("gldf.controlgear.edit.standby", lang),
                        &b.standby,
                    )
                    .on_change(|m, v, _| edit(m, |b| b.standby = v.trim().into()));
                    ui.toggle(
                        "dimmable",
                        super::g("gldf.controlgear.edit.dimmable", lang),
                        b.dimmable,
                    )
                    .on_change(|m, on, _| edit(m, |b| b.dimmable = on));
                })
                .id("b_driver_fields");
            }
        });

        // a sensor and an emergency photometry
        ui.section("b_more", &t.b_more, |ui| {
            for (slot, key, file, label, accept) in [
                (
                    Slot::Sensor,
                    "sensor",
                    &b.sensor,
                    &t.b_sensor,
                    &[".ldt", ".xml", ".sensxml", ".sensldt"][..],
                ),
                (
                    Slot::Emergency,
                    "emergency",
                    &b.emergency,
                    &t.b_emergency,
                    &[".ldt", ".ies"][..],
                ),
            ] {
                if let Some((name, _)) = file {
                    ui.row(|ui| {
                        ui.label(name).id(&format!("{key}_file"));
                        ui.button(&format!("{key}_remove"), "✕")
                            .on_press(move |m, _| {
                                edit(m, |b| match slot {
                                    Slot::Sensor => b.sensor = None,
                                    _ => b.emergency = None,
                                })
                            });
                    })
                    .id(&format!("{key}_row"));
                }
                ui.file_pick(&format!("{key}_pick"), label)
                    .accept(accept)
                    .on_file(move |m, f, cx| m.pick_for(slot, f.name, f.token, cx));
            }
        })
        .collapsible();

        // what will be made
        ui.section("b_review", super::g("gldf.wizard.review", lang), |ui| {
            let file = |f: &Option<(String, Arc<Vec<u8>>)>| {
                f.as_ref()
                    .map_or_else(|| "–".to_string(), |(n, _)| n.clone())
            };
            let or_dash = |s: &str| {
                if s.is_empty() {
                    "–".to_string()
                } else {
                    s.to_string()
                }
            };
            for (id, label, value) in [
                (
                    "r_manufacturer",
                    super::g("gldf.overview.manufacturer", lang),
                    or_dash(&b.manufacturer),
                ),
                (
                    "r_photometry",
                    super::g("gldf.nav.photometry", lang),
                    file(&b.photometry),
                ),
                (
                    "r_source",
                    super::g("gldf.nav.light_sources", lang),
                    format!(
                        "{} · {}",
                        if b.multi {
                            super::g("gldf.emitters.kind_multi_channel", lang)
                        } else if b.changeable {
                            super::g("gldf.overview.changeable", lang)
                        } else {
                            super::g("gldf.overview.fixed", lang)
                        },
                        or_dash(&b.source_name)
                    ),
                ),
                (
                    "r_emitter",
                    super::g("gldf.nav.emitters", lang),
                    if b.no_emitter {
                        "–".into()
                    } else {
                        or_dash(&b.emitter_name)
                    },
                ),
                (
                    "r_variant",
                    super::g("gldf.nav.variants", lang),
                    or_dash(&b.variant),
                ),
                ("r_geometry", t.model_3d.clone(), file(&b.geometry)),
                (
                    "r_mounting",
                    super::g("gldf.mountings.title", lang),
                    or_dash(&b.mounting),
                ),
                (
                    "r_driver",
                    super::g("gldf.controlgear.title", lang),
                    if b.driver {
                        or_dash(&b.driver_name)
                    } else {
                        "–".into()
                    },
                ),
                (
                    "r_sensor",
                    super::g("gldf.nav.sensors", lang),
                    file(&b.sensor),
                ),
                ("r_emergency", t.b_emergency.clone(), file(&b.emergency)),
            ] {
                ui.value(id, label, value);
            }
        })
        .collapsible();

        ui.row(|ui| {
            ui.button("make", &t.b_make)
                .primary()
                .on_press(|m, cx| m.build(cx));
            ui.button("cancel", super::g("gldf.common.cancel", lang))
                .on_press(|m, _| m.builder = None);
        })
        .id("b_actions");
    }
}

/// An edit of the builder's draft (nothing when it is closed).
fn edit(m: &mut GldfEditor, f: impl FnOnce(&mut Builder)) {
    if let Some(b) = m.builder.as_mut() {
        f(b);
    }
}
