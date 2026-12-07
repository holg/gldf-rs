//! The editor's pages: each field is one reducer action. Texts in several
//! languages are edited in the language chosen above the pages; optional
//! numbers are text fields (empty = not given).

use gldf_rs::ral::{by_name, by_number, RAL_CLASSIC};
use gldf_rs_editor::{GldfAction, Scope};

use super::{attributes, g, key_part, number_text, text_elsewhere, text_in, with_text, GldfEditor};
use crate::app::AppExt as _;
use crate::ui::{fill, parse_number, Effect, Env, Opt, Resource, Tone, Ui};

/// A file's size for people: "12.3 kB".
pub(super) fn size_text(n: usize) -> String {
    match n {
        n if n < 1_000 => format!("{n} B"),
        n if n < 1_000_000 => format!("{:.1} kB", n as f64 / 1e3),
        n => format!("{:.1} MB", n as f64 / 1e6),
    }
}

/// A text field whose change is one action (`make` gets the new text).
pub(super) fn text_field(
    ui: &mut Ui<'_, GldfEditor>,
    id: &str,
    label: String,
    value: &str,
    make: impl Fn(String) -> GldfAction + Send + 'static,
) {
    ui.text(id, label, value)
        .on_change(move |m, text, _| m.apply(make(text.trim().to_string())));
}

/// An optional text: empty = not given.
pub(super) fn option_field(
    ui: &mut Ui<'_, GldfEditor>,
    id: &str,
    label: String,
    value: Option<&String>,
    make: impl Fn(Option<String>) -> GldfAction + Send + 'static,
) {
    ui.text(id, label, value.map_or("", |v| v.as_str()))
        .on_change(move |m, text, _| {
            let text = text.trim();
            m.apply(make((!text.is_empty()).then(|| text.to_string())));
        });
}

/// An optional number (a point or a comma; empty = not given; what is no
/// number is not taken).
pub(super) fn number_field(
    ui: &mut Ui<'_, GldfEditor>,
    id: &str,
    label: String,
    value: Option<f64>,
    make: impl Fn(Option<f64>) -> GldfAction + Send + 'static,
) {
    ui.text(id, label, &number_text(value))
        .on_change(move |m, text, _| {
            let text = text.trim();
            if text.is_empty() {
                m.apply(make(None));
            } else if let Some(v) = parse_number(text) {
                m.apply(make(Some(v)));
            }
        });
}

/// One of the schema's values (or none): a choice, so what is saved is
/// valid; a value the file had that is not in the list is offered too.
pub(super) fn listed_field(
    ui: &mut Ui<'_, GldfEditor>,
    id: &str,
    label: String,
    value: Option<&String>,
    values: &[&str],
    none: &str,
    make: impl Fn(Option<String>) -> GldfAction + Send + 'static,
) {
    let mut options = vec![Opt::new("", none)];
    options.extend(values.iter().map(|v| Opt::new(*v, *v)));
    if let Some(v) = value.filter(|v| !v.is_empty() && !values.contains(&v.as_str())) {
        options.push(Opt::new(v, format!("{v} ⚠")));
    }
    ui.choice(id, label, value.map_or("", |v| v.as_str()), options)
        .on_change(move |m, key, _| m.apply(make((!key.is_empty()).then(|| key.to_string()))));
}

/// A text in the chosen language: what other languages say is the hint.
pub(super) fn locale_field(
    ui: &mut Ui<'_, GldfEditor>,
    id: &str,
    label: String,
    texts: Option<&gldf_rs::gldf::LocaleFoo>,
    lang: &str,
    area: bool,
    make: impl Fn(gldf_rs::gldf::LocaleFoo) -> GldfAction + Send + 'static,
) {
    let value = text_in(texts, lang);
    let other = text_elsewhere(texts, lang);
    let base = texts.cloned();
    let lang = lang.to_string();
    let apply = move |m: &mut GldfEditor, text: &str| {
        let text = text.trim();
        if text == text_in(base.as_ref(), &lang) {
            return;
        }
        m.apply(make(with_text(base.as_ref(), &lang, text)));
    };
    if area {
        ui.text_area(id, label, &value)
            .rows(3)
            .placeholder(other)
            .on_change(move |m, text, _| apply(m, text));
    } else {
        ui.text(id, label, &value)
            .placeholder(other)
            .on_change(move |m, text, _| apply(m, text));
    }
}

/// A date and time as `xs:dateTime` wants it: with seconds (what a
/// date-time field or a hand gives is often `2026-01-31T12:00`).
pub(super) fn with_seconds(raw: &str) -> String {
    let s = raw.trim();
    let Some((date, time)) = s.split_once('T') else {
        return s.to_string();
    };
    let zone_at = time.find(['Z', '+', '-']).unwrap_or(time.len());
    let (clock, zone) = time.split_at(zone_at);
    if clock.matches(':').count() >= 2 || clock.is_empty() {
        return s.to_string();
    }
    format!("{date}T{clock}:00{zone}")
}

/// "Name" as a field's label (the shared word carries a colon).
pub(super) fn name_word(lang: &str) -> String {
    g("gldf.common.name", lang)
        .trim_end_matches([':', '：', ' '])
        .to_string()
}

/// An id that can be renamed: what refers to it follows (the reducer's
/// `Rename…` actions). An empty or unchanged text changes nothing.
pub(super) fn id_field(
    ui: &mut Ui<'_, GldfEditor>,
    id: &str,
    lang: &str,
    make: impl Fn(String, String) -> GldfAction + Send + 'static,
) {
    let old = id.to_string();
    ui.text("id", g("gldf.common.id", lang), id)
        .on_change(move |m, text, _| {
            let new = text.trim();
            if !new.is_empty() && new != old {
                m.apply(make(old.clone(), new.to_string()));
            }
        });
}

impl GldfEditor {
    pub(super) fn header_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let h = self.doc().state.product.header.clone();
        ui.hint(g("gldf.header.description", lang)).id("about");
        ui.grid(220.0, |ui| {
            text_field(
                ui,
                "author",
                g("gldf.header.author", lang),
                &h.author,
                GldfAction::SetAuthor,
            );
            text_field(
                ui,
                "manufacturer",
                g("gldf.header.manufacturer", lang),
                &h.manufacturer,
                GldfAction::SetManufacturer,
            );
            text_field(
                ui,
                "created_with",
                g("gldf.header.created_with", lang),
                &h.created_with_application,
                GldfAction::SetCreatedWithApplication,
            );
            // xs:dateTime wants seconds (DIALux refuses a file without)
            ui.text(
                "created_at",
                g("gldf.header.created_at", lang),
                &h.creation_time_code,
            )
            .placeholder("2026-01-31T12:00:00Z")
            .on_change(|m, text, _| m.apply(GldfAction::SetCreationTimeCode(with_seconds(text))));
            text_field(
                ui,
                "format_version",
                g("gldf.header.format_version", lang),
                &h.format_version.to_version_string(),
                GldfAction::SetFormatVersion,
            );
            option_field(
                ui,
                "default_language",
                env.locale.ui.gldf.language.clone(),
                h.default_language.as_ref(),
                GldfAction::SetDefaultLanguage,
            );
            ui.value(
                "unique_id",
                g("gldf.header.unique_id", lang),
                h.unique_gldf_id.clone().unwrap_or_default(),
            );
        })
        .id("fields")
        .hook("gldf-header");
        let schema = self.doc().state.product.xsnonamespaceschemalocation.clone();
        if !schema.is_empty() {
            ui.row(|ui| {
                ui.value("schema", g("gldf.header.schema", lang), schema.clone());
                ui.button("schema_open", g("gldf.hyperlinks.open", lang))
                    .enabled(schema.starts_with("http"))
                    .on_press(move |_, cx| {
                        cx.effect(Effect::OpenUrl {
                            url: schema.clone(),
                        })
                    });
            })
            .wrap()
            .id("schema_row");
        }
    }

    pub(super) fn identity_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let doc = self.doc();
        let text_lang = doc.state.active_language.clone();
        let meta = doc
            .state
            .product
            .product_definitions
            .product_meta_data
            .clone();
        drop(doc);
        let meta = meta.as_ref();
        ui.hint(g("gldf.identity.description", lang)).id("about");
        if let Some(id) = meta
            .map(|m| m.unique_product_id.clone())
            .filter(|id| !id.is_empty())
        {
            ui.value("unique_id", g("gldf.identity.unique_product_id", lang), id);
        }
        locale_field(
            ui,
            "name",
            g("gldf.identity.product_name", lang),
            meta.and_then(|m| m.name.as_ref()),
            &text_lang,
            false,
            GldfAction::SetProductMetaName,
        );
        locale_field(
            ui,
            "number",
            g("gldf.identity.product_number", lang),
            meta.and_then(|m| m.product_number.as_ref()),
            &text_lang,
            false,
            GldfAction::SetProductMetaProductNumber,
        );
        locale_field(
            ui,
            "description",
            g("gldf.identity.description_field", lang),
            meta.and_then(|m| m.description.as_ref()),
            &text_lang,
            true,
            GldfAction::SetProductMetaDescription,
        );
        locale_field(
            ui,
            "tender_text",
            g("gldf.identity.tender_text", lang),
            meta.and_then(|m| m.tender_text.as_ref()),
            &text_lang,
            true,
            GldfAction::SetProductMetaTenderText,
        );
    }

    pub(super) fn variants_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        self.variant_model(ui, env);
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        let doc = self.doc();
        let text_lang = doc.state.active_language.clone();
        let variants = doc
            .state
            .product
            .product_definitions
            .variants
            .as_ref()
            .map(|v| v.variant.clone())
            .unwrap_or_default();
        let emitters: Vec<String> = doc
            .state
            .product
            .general_definitions
            .emitters
            .as_ref()
            .map(|e| e.emitter.iter().map(|e| e.id.clone()).collect())
            .unwrap_or_default();
        // the files a variant's plan symbol can be
        let symbols: Vec<(String, String)> = doc
            .state
            .product
            .general_definitions
            .files
            .file
            .iter()
            .filter(|f| f.content_type.starts_with("symbol/"))
            .map(|f| (f.id.clone(), f.file_name.clone()))
            .collect();
        // what each variant lights with: its emitters' photometries with
        // the variant's own flux and power, and where each sits in the model
        let product = doc.state.product.clone();
        drop(doc);
        ui.hint(g("gldf.variants.description", lang)).id("about");
        if variants.is_empty() {
            ui.hint(g("gldf.variants.empty", lang)).id("empty");
        }
        let n = variants.len();
        ui.list("list", |ui| {
            for (i, v) in variants.iter().enumerate() {
                ui.item(&format!("v_{}", key_part(&v.id)), |ui| {
                    let name = text_in(v.name.as_ref(), &text_lang);
                    let shown = if name.is_empty() { v.id.clone() } else { name };
                    let order = v.sort_order.map_or(String::new(), |n| format!(" · #{n}"));
                    ui.heading(format!("{} · {shown}{order}", i + 1))
                        .id("title");
                    ui.grid(220.0, |ui| {
                        locale_field(
                            ui,
                            "name",
                            g("gldf.identity.product_name", lang),
                            v.name.as_ref(),
                            &text_lang,
                            false,
                            move |texts| GldfAction::SetVariantName(i, texts),
                        );
                        locale_field(
                            ui,
                            "number",
                            g("gldf.identity.product_number", lang),
                            v.product_number.as_ref(),
                            &text_lang,
                            false,
                            move |texts| GldfAction::SetVariantProductNumber(i, texts),
                        );
                        option_field(ui, "gtin", "GTIN".into(), v.gtin.as_ref(), move |gtin| {
                            GldfAction::SetVariantGTIN { index: i, gtin }
                        });
                        number_field(
                            ui,
                            "sort_order",
                            g("gldf.variants.sort_order", lang),
                            v.sort_order.map(f64::from),
                            move |n| GldfAction::SetVariantSortOrder {
                                index: i,
                                sort_order: n.map(|n| n.round() as i32),
                            },
                        );
                        {
                            // the symbol a plan draws for the variant
                            let now = v.symbol.as_ref().map_or("", |s| s.file_id.as_str());
                            let mut options = vec![Opt::new("", g("gldf.common.none", lang))];
                            options.extend(
                                symbols
                                    .iter()
                                    .map(|(id, name)| Opt::new(id, format!("{name} ({id})"))),
                            );
                            if !now.is_empty() && !symbols.iter().any(|(id, _)| id == now) {
                                options.push(Opt::new(now, format!("{now} ⚠")));
                            }
                            ui.choice("symbol", g("gldf.variants.symbol", lang), now, options)
                                .help(g("gldf.variants.symbol_help", lang))
                                .on_change(move |m, key, _| {
                                    m.apply(GldfAction::SetVariantSymbol {
                                        index: i,
                                        file_id: (!key.is_empty()).then(|| key.to_string()),
                                    })
                                });
                        }
                        // the product series (the first by its name; its id
                        // made from the name; all of them below)
                        let serie = v
                            .product_series
                            .as_ref()
                            .and_then(|p| p.product_serie.first())
                            .cloned();
                        let shown = serie.as_ref().map_or(String::new(), |p| {
                            let name = text_in(p.name.as_ref(), &text_lang);
                            if name.is_empty() {
                                p.id.clone()
                            } else {
                                name
                            }
                        });
                        let lang_now = text_lang.clone();
                        ui.text("series", &t.series, &shown)
                            .on_change(move |m, text, _| {
                                let text = text.trim();
                                let payload = if text.is_empty() {
                                    Vec::new()
                                } else {
                                    let id = serie.as_ref().map_or_else(
                                        || {
                                            text.chars()
                                                .map(|c| {
                                                    if c.is_alphanumeric() {
                                                        c.to_ascii_lowercase()
                                                    } else {
                                                        '-'
                                                    }
                                                })
                                                .collect::<String>()
                                        },
                                        |p| p.id.clone(),
                                    );
                                    vec![gldf_rs::gldf::general_definitions::ProductSerie {
                                        id,
                                        name: Some(with_text(
                                            serie.as_ref().and_then(|p| p.name.as_ref()),
                                            &lang_now,
                                            text,
                                        )),
                                        ..serie.clone().unwrap_or_default()
                                    }]
                                };
                                m.apply(GldfAction::SetVariantProductSeries { index: i, payload });
                            });
                    })
                    .id("fields");
                    // every series the variant belongs to: its id and name
                    let all_series = v
                        .product_series
                        .as_ref()
                        .map(|p| p.product_serie.clone())
                        .unwrap_or_default();
                    if all_series.len() > 1 || all_series.iter().any(|p| p.name.is_none()) {
                        ui.list("series_list", |ui| {
                            for (k, serie) in all_series.iter().enumerate() {
                                ui.item(&format!("ps{k}"), |ui| {
                                    let change = {
                                        let base = all_series.clone();
                                        move |set: &dyn Fn(
                                            &mut Vec<
                                                gldf_rs::gldf::general_definitions::ProductSerie,
                                            >,
                                        )| {
                                            let mut payload = base.clone();
                                            set(&mut payload);
                                            GldfAction::SetVariantProductSeries {
                                                index: i,
                                                payload,
                                            }
                                        }
                                    };
                                    ui.row(|ui| {
                                        let make = change.clone();
                                        ui.text("id", g("gldf.common.id", lang), &serie.id)
                                            .on_change(move |m, text, _| {
                                                let text = text.trim().to_string();
                                                if !text.is_empty() {
                                                    m.apply(make(&|list| {
                                                        list[k].id = text.clone()
                                                    }));
                                                }
                                            });
                                        let make = change.clone();
                                        let l = text_lang.clone();
                                        ui.text(
                                            "name",
                                            name_word(lang),
                                            &text_in(serie.name.as_ref(), &text_lang),
                                        )
                                        .placeholder(text_elsewhere(
                                            serie.name.as_ref(),
                                            &text_lang,
                                        ))
                                        .on_change(
                                            move |m, text, _| {
                                                let text = text.trim().to_string();
                                                m.apply(make(&|list| {
                                                    list[k].name = Some(with_text(
                                                        list[k].name.as_ref(),
                                                        &l,
                                                        &text,
                                                    ))
                                                }));
                                            },
                                        );
                                        let make = change.clone();
                                        ui.button("remove", "✕").on_press(move |m, _| {
                                            m.apply(make(&|list| {
                                                list.remove(k);
                                            }))
                                        });
                                    })
                                    .wrap()
                                    .id("line");
                                });
                            }
                        });
                    }
                    if !all_series.is_empty() {
                        let base = all_series.clone();
                        ui.button("add_series", g("gldf.variants.add_series", lang))
                            .on_press(move |m, _| {
                                let mut payload = base.clone();
                                let mut n = payload.len() + 1;
                                while payload.iter().any(|p| p.id == format!("series-{n}")) {
                                    n += 1;
                                }
                                payload.push(gldf_rs::gldf::general_definitions::ProductSerie {
                                    id: format!("series-{n}"),
                                    ..Default::default()
                                });
                                m.apply(GldfAction::SetVariantProductSeries { index: i, payload });
                            });
                    }
                    locale_field(
                        ui,
                        "description",
                        g("gldf.identity.description_field", lang),
                        v.description.as_ref(),
                        &text_lang,
                        true,
                        move |texts| GldfAction::SetVariantDescription(i, texts),
                    );
                    locale_field(
                        ui,
                        "tender_text",
                        g("gldf.identity.tender_text", lang),
                        v.tender_text.as_ref(),
                        &text_lang,
                        true,
                        move |texts| GldfAction::SetVariantTenderText(i, texts),
                    );
                    // the emitters it shows; a 3D model binds its own
                    let model = v
                        .geometry
                        .as_ref()
                        .and_then(|g| g.model_geometry_reference.as_ref())
                        .map(|m| m.geometry_id.clone());
                    match model {
                        Some(id) => {
                            ui.hint(fill(&t.model, &[("{id}", id)])).id("model");
                        }
                        None if !emitters.is_empty() => {
                            let bound: Vec<String> = v
                                .geometry
                                .as_ref()
                                .map(|g| {
                                    let mut ids: Vec<String> = g
                                        .emitter_reference
                                        .iter()
                                        .map(|e| e.emitter_id.clone())
                                        .collect();
                                    if let Some(s) = &g.simple_geometry_reference {
                                        ids.push(s.emitter_id.clone());
                                    }
                                    ids
                                })
                                .unwrap_or_default();
                            let options: Vec<Opt> =
                                emitters.iter().map(|e| Opt::new(e, e)).collect();
                            ui.choice_multi(
                                "emitters",
                                g("gldf.nav.emitters", lang),
                                bound,
                                options,
                            )
                            .on_change_multi(move |m, keys, _| {
                                m.apply(GldfAction::SetVariantGeometryEmitterRefs {
                                    variant_idx: i,
                                    emitter_ids: keys.to_vec(),
                                })
                            });
                        }
                        None => {}
                    }
                    self.variant_light(ui, &product, v, env);
                    let id = v.id.clone();
                    ui.row(|ui| {
                        ui.button("up", g("gldf.variants.move_up", lang))
                            .enabled(i > 0)
                            .on_press(move |m, _| {
                                m.apply(GldfAction::MoveVariant {
                                    index: i,
                                    delta: -1,
                                })
                            });
                        ui.button("down", g("gldf.variants.move_down", lang))
                            .enabled(i + 1 < n)
                            .on_press(move |m, _| {
                                m.apply(GldfAction::MoveVariant { index: i, delta: 1 })
                            });
                        // the variant in the 3D view
                        {
                            ui.button("in_3d", g("gldf.bevy.title", lang)).on_press(
                                move |_, cx| {
                                    cx.effect(Effect::Navigate {
                                        route: crate::screens::catalog::GLDF_3D.into(),
                                        link: vec![("variant".into(), i.to_string())],
                                    })
                                },
                            );
                        }
                        // the variant in the Light scene: its photometry, its 3D body
                        let no_photometry = g("gldf.bevy.no_l3d", lang);
                        if crate::screens::has_route(env, "light-scene") {
                            ui.button("in_scene", &t.in_light_scene)
                                .on_press(move |m, cx| {
                                    let luminaire = super::variant_luminaire(&m.doc().state, i);
                                    match luminaire {
                                        Some(l) => {
                                            cx.env.app.set_luminaire(l);
                                            cx.effect(Effect::Navigate {
                                                route: "light-scene".into(),
                                                link: Vec::new(),
                                            });
                                        }
                                        None => {
                                            m.notice = Some((Tone::Warning, no_photometry.clone()))
                                        }
                                    }
                                });
                        }
                        ui.button("duplicate", g("gldf.variants.duplicate", lang))
                            .on_press(move |m, _| {
                                m.apply(GldfAction::DuplicateVariant { src_idx: i })
                            });
                        ui.button("remove", g("gldf.variants.delete", lang))
                            .confirm(g("gldf.common.confirm_remove", lang))
                            .on_press(move |m, _| {
                                m.apply(GldfAction::RemoveVariant { id: id.clone() });
                                m.scope = None;
                            });
                    })
                    .wrap()
                    .id("actions");
                })
                .vertical()
                .fact("id", &v.id);
            }
        })
        .hook("gldf-variants")
        .fact("variants", n);
        ui.row(|ui| {
            ui.text("new_name", &t.new_variant, &self.new_variant)
                .on_change(|m, text, _| m.new_variant = text.to_string());
            ui.button("add", g("gldf.variants.add", lang))
                .enabled(!self.new_variant.trim().is_empty())
                .on_press(|m, _| {
                    let name = m.new_variant.trim().to_string();
                    m.apply(GldfAction::AddVariantSimple { name });
                    m.new_variant.clear();
                });
        })
        .wrap()
        .id("add_row");
    }

    /// What a variant lights with: each emitter's photometry (where it sits
    /// in the 3D model, its flux, colour and emergency use) and the file to
    /// take away, with the variant's own flux and power written in, as LDT,
    /// IES or TM-33 / ATLA; and how the variant is mounted.
    fn variant_light(
        &self,
        ui: &mut Ui<'_, Self>,
        product: &gldf_rs::gldf::GldfProduct,
        v: &gldf_rs::gldf::Variant,
        env: &Env,
    ) {
        use gldf_rs::PhotometryExportFormat as Format;
        let lang = env.lang.as_str();
        let found = gldf_rs::resolve_variant_photometries(
            &product.product_definitions,
            v,
            &product.general_definitions,
        );
        let shown = gldf_rs::get_variant_emitter_data(product, &v.id);
        if let Some(mountings) = &v.mountings {
            // the ways it is mounted, by the schema's own names
            let mut ways = Vec::new();
            if let Ok(serde_json::Value::Object(top)) = serde_json::to_value(mountings) {
                for (place, how) in top {
                    match how {
                        serde_json::Value::Object(kinds) => {
                            for kind in kinds.keys() {
                                ways.push(format!("{place}: {kind}"));
                            }
                        }
                        serde_json::Value::Null => {}
                        _ => ways.push(place),
                    }
                }
            }
            if !ways.is_empty() {
                ui.value(
                    "mountings",
                    g("gldf.mountings.title", lang),
                    ways.join(" · "),
                );
            }
        }
        if found.is_empty() {
            return;
        }
        ui.heading(fill(
            &g("gldf.variants.light_emitters", lang),
            &[("{n}", found.len().to_string())],
        ))
        .id("light_title");
        let formats = [Format::Ldt, Format::Ies, Format::AtlaXml, Format::AtlaJson];
        let format = formats
            .into_iter()
            .find(|f| f.extension() == self.photometry_format)
            .unwrap_or(Format::Ldt);
        ui.choice(
            "format",
            g("gldf.variants.download_as", lang),
            format.extension(),
            formats
                .iter()
                .map(|f| Opt::new(f.extension(), f.label()))
                .collect(),
        )
        .on_change(|m, key, _| m.photometry_format = key.to_string());
        let made = ui.resource("made", crate::ui::key_of(&self.made.0), |m, _| {
            Resource::bytes("application/octet-stream", m.made.1.clone())
        });
        ui.list("light", |ui| {
            for (k, r) in found.iter().enumerate() {
                ui.item(&format!("p{k}"), |ui| {
                    ui.row(|ui| {
                        let more = shown
                            .emitters
                            .iter()
                            .find(|e| {
                                !e.leo_name.is_empty() && e.leo_name == r.emitter_external_name
                            })
                            .or_else(|| shown.emitters.get(k));
                        let mut what = Vec::new();
                        if !r.emitter_external_name.is_empty() {
                            what.push(r.emitter_external_name.clone());
                        }
                        what.push(r.photometry_id.clone());
                        if let Some(lm) = r.lumens {
                            what.push(format!("{lm} lm"));
                        }
                        if let Some(w) = r.watts {
                            what.push(format!("{} W", super::number_text(Some(w))));
                        }
                        if let Some(cct) = more.and_then(|e| e.color_temperature) {
                            what.push(format!("{cct} K"));
                        }
                        if let Some(e) = r.emergency_behaviour.as_ref().filter(|e| *e != "None") {
                            what.push(format!("⚠ {e}"));
                        }
                        ui.label(what.join(" · ")).id("what");
                        let (photometry, lumens, watts) =
                            (r.photometry_id.clone(), r.lumens, r.watts);
                        let resource = made.id.clone();
                        let failed = g("gldf.viewer.no_photometry", lang);
                        ui.button("download", format!("⬇ {}", format.label()))
                            .on_press(move |m, cx| {
                                let file = {
                                    let doc = m.doc();
                                    let gd = &doc.state.product.general_definitions;
                                    gd.photometries
                                        .iter()
                                        .flat_map(|p| p.photometry.iter())
                                        .find(|p| p.id == photometry)
                                        .and_then(|p| p.photometry_file_reference.as_ref())
                                        .and_then(|reference| {
                                            let name = gd
                                                .files
                                                .file
                                                .iter()
                                                .find(|f| f.id == reference.file_id)?
                                                .file_name
                                                .clone();
                                            let bytes =
                                                super::embedded(&doc.state, &reference.file_id)?;
                                            Some((name, bytes.clone()))
                                        })
                                };
                                let made = file.and_then(|(name, raw)| {
                                    let bytes = gldf_rs::patch_photometry_for_variant(
                                        &raw, lumens, watts, format,
                                    )
                                    .or_else(|| {
                                        gldf_rs::photometry::convert_raw_photometry(&raw, format)
                                    })?;
                                    let stem =
                                        name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
                                    Some((format!("{stem}.{}", format.extension()), bytes))
                                });
                                match made {
                                    Some((name, bytes)) => {
                                        m.made = (m.made.0 + 1, bytes);
                                        cx.effect(Effect::SaveFile {
                                            name,
                                            mime: format.mime().into(),
                                            resource: resource.clone(),
                                        });
                                    }
                                    None => m.notice = Some((Tone::Warning, failed.clone())),
                                }
                            });
                    })
                    .wrap()
                    .id("line");
                });
            }
        })
        .fact("n", found.len());
    }

    pub(super) fn files_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        let doc = self.doc();
        let files = doc.state.product.general_definitions.files.file.clone();
        let sizes: Vec<Option<usize>> = files
            .iter()
            .map(|f| super::embedded(&doc.state, &f.id).map(Vec::len))
            .collect();
        let rev = doc.rev;
        drop(doc);
        ui.row(|ui| {
            ui.file_pick("add", &t.add_files)
                .accept(&super::FILES[1..])
                .multiple()
                .on_file(|m, file, cx| m.picked(file.name, file.token, cx));
        })
        .id("add_row");
        ui.hint(&t.files_hint).id("hint");
        if files.is_empty() {
            ui.hint(&t.none_yet).id("empty");
        }
        ui.list("list", |ui| {
            for (f, size) in files.iter().zip(&sizes) {
                let key = key_part(&f.id);
                ui.item(&format!("f_{key}"), |ui| {
                    id_field(ui, &f.id, lang, |old_id, new_id| GldfAction::RenameFile {
                        old_id,
                        new_id,
                    });
                    let size_text = size.map_or_else(String::new, size_text);
                    ui.mono(format!(
                        "{} · {} · {} {size_text}",
                        f.file_name, f.content_type, f.type_attr
                    ))
                    .id("about");
                    // the entry itself: name, content type (the schema's
                    // list; another value is kept and marked), kind of name
                    ui.grid(200.0, |ui| {
                        use gldf_rs::validation::xsd_enums::{CONTENT_TYPES, FILE_TYPES};
                        let change = {
                            let base = f.clone();
                            move |set: &dyn Fn(&mut gldf_rs::gldf::File)| {
                                let mut f = base.clone();
                                set(&mut f);
                                GldfAction::UpdateFile {
                                    id: f.id,
                                    content_type: f.content_type,
                                    type_attr: f.type_attr,
                                    file_name: f.file_name,
                                }
                            }
                        };
                        let make = change.clone();
                        ui.text("name", g("gldf.common.file_name", lang), &f.file_name)
                            .on_change(move |m, text, _| {
                                let text = text.trim();
                                if !text.is_empty() {
                                    m.apply(make(&|f| f.file_name = text.to_string()));
                                }
                            });
                        let listed = |values: &[&str], now: &str| {
                            let mut options: Vec<Opt> =
                                values.iter().map(|v| Opt::new(*v, *v)).collect();
                            if !values.contains(&now) {
                                options.insert(0, Opt::new(now, format!("{now} ⚠")));
                            }
                            options
                        };
                        let make = change.clone();
                        ui.choice(
                            "content_type",
                            g("gldf.files.col_content_type", lang),
                            &f.content_type,
                            listed(CONTENT_TYPES, &f.content_type),
                        )
                        .on_change(move |m, key, _| {
                            m.apply(make(&|f| f.content_type = key.to_string()))
                        });
                        let make = change.clone();
                        ui.choice(
                            "type",
                            g("gldf.common.type", lang),
                            &f.type_attr,
                            listed(FILE_TYPES, &f.type_attr),
                        )
                        .on_change(move |m, key, _| {
                            m.apply(make(&|f| f.type_attr = key.to_string()))
                        });
                    })
                    .id("fields");
                    let id = f.id.clone();
                    let photometry = f.content_type.starts_with("ldc/");
                    let sensor = f.content_type.starts_with("sensor/");
                    ui.row(|ui| {
                        if size.is_some() {
                            let resource = format!("file_{key}");
                            ui.resource(&resource, crate::ui::key_of(&(rev, &id)), {
                                let id = id.clone();
                                move |m: &GldfEditor, _| {
                                    let bytes = super::embedded(&m.doc().state, &id).cloned();
                                    Resource::bytes(
                                        "application/octet-stream",
                                        bytes.unwrap_or_default(),
                                    )
                                }
                            });
                            let name = f.file_name.clone();
                            ui.button("save", g("gldf.common.save", lang)).on_press(
                                move |_, cx| {
                                    cx.effect(Effect::SaveFile {
                                        name: name.clone(),
                                        mime: "application/octet-stream".into(),
                                        resource: resource.clone(),
                                    });
                                },
                            );
                            if photometry || sensor {
                                let (id, name) = (id.clone(), f.file_name.clone());
                                if crate::screens::has_route(env, "diagrams") {
                                    ui.button("open_in_app", &t.open_in_app).on_press(
                                        move |m, cx| {
                                            let bytes =
                                                super::embedded(&m.doc().state, &id).cloned();
                                            if let Some(bytes) = bytes {
                                                match cx.env.app.open_file(&name, &bytes) {
                                                    Ok(opened) => {
                                                        let route = match opened {
                                                            crate::app::Opened::Sensor => "sensors",
                                                            _ => "diagrams",
                                                        };
                                                        cx.effect(Effect::Navigate {
                                                            route: route.into(),
                                                            link: Vec::new(),
                                                        });
                                                    }
                                                    Err(e) => m.notice = Some((Tone::Error, e)),
                                                }
                                            }
                                        },
                                    );
                                }
                            }
                        }
                        ui.button("remove", g("gldf.common.remove", lang))
                            .confirm(fill(
                                &g("gldf.files.remove_confirm", lang),
                                &[("{id}", id.clone())],
                            ))
                            .on_press(move |m, _| m.apply(GldfAction::RemoveFile(id.clone())));
                    })
                    .wrap()
                    .id("actions");
                })
                .vertical()
                .fact("type", &f.content_type);
            }
        })
        .hook("gldf-files")
        .fact("files", files.len());
    }

    pub(super) fn emitters_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        let doc = self.doc();
        let gd = &doc.state.product.general_definitions;
        let emitters = gd
            .emitters
            .as_ref()
            .map(|e| e.emitter.clone())
            .unwrap_or_default();
        let photometries: Vec<String> = gd
            .photometries
            .as_ref()
            .map(|p| p.photometry.iter().map(|p| p.id.clone()).collect())
            .unwrap_or_default();
        let sources: Vec<String> = gd
            .light_sources
            .as_ref()
            .map(|l| l.fixed_light_source.iter().map(|s| s.id.clone()).collect())
            .unwrap_or_default();
        let gears: Vec<String> = gd
            .control_gears
            .as_ref()
            .map(|c| c.control_gear.iter().map(|c| c.id.clone()).collect())
            .unwrap_or_default();
        let sensors: Vec<String> = gd
            .sensors
            .as_ref()
            .map(|s| s.sensor.iter().map(|s| s.id.clone()).collect())
            .unwrap_or_default();
        let multis: Vec<String> = gd
            .light_sources
            .as_ref()
            .map(|l| {
                l.multi_channel_light_source
                    .iter()
                    .map(|s| s.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        // what a child's references come to: a photometry's file (name,
        // size), a fixed source's spectrum
        let photometry_files: Vec<(String, String)> = gd
            .photometries
            .iter()
            .flat_map(|p| p.photometry.iter())
            .filter_map(|p| {
                let file_id = &p.photometry_file_reference.as_ref()?.file_id;
                let file = gd.files.file.iter().find(|f| f.id == *file_id)?;
                let size = super::embedded(&doc.state, file_id)
                    .map(|b| size_text(b.len()))
                    .unwrap_or_default();
                Some((p.id.clone(), format!("{} {size}", file.file_name)))
            })
            .collect();
        let source_spectra: Vec<(String, String)> = gd
            .light_sources
            .iter()
            .flat_map(|l| l.fixed_light_source.iter())
            .filter_map(|s| {
                Some((
                    s.id.clone(),
                    s.spectrum_reference.as_ref()?.spectrum_id.clone(),
                ))
            })
            .collect();
        drop(doc);
        let photometry_opts: Vec<Opt> = photometries.iter().map(|p| Opt::new(p, p)).collect();
        let none = g("gldf.common.none", lang);
        let source_opts: Vec<Opt> = std::iter::once(Opt::new("", &none))
            .chain(sources.iter().map(|s| Opt::new(s, s)))
            .collect();
        ui.hint(g("gldf.emitters.description", lang)).id("about");
        if emitters.is_empty() {
            ui.hint(g("gldf.emitters.empty", lang)).id("empty");
        }
        ui.list("list", |ui| {
            for e in &emitters {
                ui.item(&format!("e_{}", key_part(&e.id)), |ui| {
                    let old = e.id.clone();
                    ui.text("id", g("gldf.common.id", lang), &e.id)
                        .on_change(move |m, text, _| {
                            let new = text.trim();
                            if !new.is_empty() && new != old {
                                m.apply(GldfAction::RenameEmitter {
                                    old_id: old.clone(),
                                    new_id: new.to_string(),
                                });
                            }
                        });
                    let total = e.fixed_light_emitter.len()
                        + e.changeable_light_emitter.len()
                        + e.multi_channel_light_emitter.len()
                        + e.sensor_emitter.len();
                    for (k, f) in e.fixed_light_emitter.iter().enumerate() {
                        let eid = e.id.clone();
                        ui.group(&format!("fixed{k}"), |ui| {
                            ui.grid(200.0, |ui| {
                                let id = eid.clone();
                                ui.choice(
                                    "photometry",
                                    &t.photometry,
                                    &f.photometry_reference.photometry_id,
                                    photometry_opts.clone(),
                                )
                                .on_change(move |m, key, _| {
                                    m.apply(GldfAction::SetFixedLightEmitterPhotometry {
                                        emitter_id: id.clone(),
                                        index: k,
                                        photometry_id: key.to_string(),
                                    })
                                });
                                let id = eid.clone();
                                ui.choice(
                                    "light_source",
                                    &t.light_source,
                                    f.light_source_reference
                                        .fixed_light_source_id
                                        .as_deref()
                                        .unwrap_or(""),
                                    source_opts.clone(),
                                )
                                .on_change(move |m, key, _| {
                                    m.apply(GldfAction::SetFixedLightEmitterLightSource {
                                        emitter_id: id.clone(),
                                        index: k,
                                        light_source_id: (!key.is_empty()).then(|| key.to_string()),
                                    })
                                });
                                let id = eid.clone();
                                number_field(
                                    ui,
                                    "flux",
                                    g("gldf.emitters.flux_label", lang),
                                    f.rated_luminous_flux.map(f64::from),
                                    move |v| GldfAction::SetFixedLightEmitterFlux {
                                        emitter_id: id.clone(),
                                        index: k,
                                        rated_luminous_flux: v.map_or(0, |v| v.round() as i32),
                                    },
                                );
                                use gldf_rs::validation::xsd_enums::EMERGENCY_BEHAVIOURS;
                                let id = eid.clone();
                                listed_field(
                                    ui,
                                    "emergency",
                                    g("gldf.emitters.emergency_label", lang),
                                    f.emergency_behaviour.as_ref(),
                                    EMERGENCY_BEHAVIOURS,
                                    &g("gldf.common.none", lang),
                                    move |behaviour| {
                                        GldfAction::SetFixedLightEmitterEmergencyBehaviour {
                                            emitter_id: id.clone(),
                                            index: k,
                                            behaviour,
                                        }
                                    },
                                );
                                if !gears.is_empty() {
                                    let mut opts = vec![Opt::new("", g("gldf.common.none", lang))];
                                    opts.extend(gears.iter().map(|c| Opt::new(c, c)));
                                    let id = eid.clone();
                                    ui.choice(
                                        "gear",
                                        g("gldf.overview.control_gear", lang),
                                        f.control_gear_reference
                                            .as_ref()
                                            .map_or("", |r| r.control_gear_id.as_str()),
                                        opts,
                                    )
                                    .on_change(
                                        move |m, key, _| {
                                            m.apply(GldfAction::SetEmitterControlGearReference {
                                                emitter_id: id.clone(),
                                                kind: gldf_rs_editor::LightEmitterKind::Fixed,
                                                light_emitter_index: k,
                                                control_gear_id: (!key.is_empty())
                                                    .then(|| key.to_string()),
                                            })
                                        },
                                    );
                                }
                            })
                            .id("fields");
                            // the file behind the photometry, the spectrum
                            // that comes with the light source
                            let mut behind = Vec::new();
                            if let Some((_, file)) = photometry_files
                                .iter()
                                .find(|(p, _)| *p == f.photometry_reference.photometry_id)
                            {
                                behind.push(file.trim().to_string());
                            }
                            if let Some((_, spectrum)) = source_spectra.iter().find(|(id, _)| {
                                Some(id) == f.light_source_reference.fixed_light_source_id.as_ref()
                            }) {
                                behind.push(fill(
                                    &g("gldf.emitters.spectrum_via_lamp", lang),
                                    &[("{id}", spectrum.clone())],
                                ));
                            }
                            if !behind.is_empty() {
                                ui.hint(behind.join(" · ")).id("behind");
                            }
                            if total >= 1 {
                                let id = eid.clone();
                                ui.button("remove_child", "✕").on_press(move |m, _| {
                                    m.apply(GldfAction::RemoveLightEmitter {
                                        emitter_id: id.clone(),
                                        kind: gldf_rs_editor::LightEmitterKind::Fixed,
                                        index: k,
                                    })
                                });
                            }
                        });
                    }
                    for (k, c) in e.changeable_light_emitter.iter().enumerate() {
                        let eid = e.id.clone();
                        ui.row(|ui| {
                            ui.label(g("gldf.emitters.kind_changeable", lang))
                                .id(&format!("changeable{k}_kind"));
                            let id = eid.clone();
                            ui.choice(
                                &format!("changeable{k}_photometry"),
                                &t.photometry,
                                &c.photometry_reference.photometry_id,
                                photometry_opts.clone(),
                            )
                            .on_change(move |m, key, _| {
                                m.apply(GldfAction::SetChangeableLightEmitterPhotometry {
                                    emitter_id: id.clone(),
                                    index: k,
                                    photometry_id: key.to_string(),
                                })
                            });
                            let id = eid.clone();
                            ui.button(&format!("changeable{k}_remove"), "✕").on_press(
                                move |m, _| {
                                    m.apply(GldfAction::RemoveLightEmitter {
                                        emitter_id: id.clone(),
                                        kind: gldf_rs_editor::LightEmitterKind::Changeable,
                                        index: k,
                                    })
                                },
                            );
                        })
                        .wrap()
                        .id(&format!("changeable{k}"));
                    }
                    for (k, s) in e.sensor_emitter.iter().enumerate() {
                        let eid = e.id.clone();
                        ui.row(|ui| {
                            ui.label(format!(
                                "{} · {}",
                                g("gldf.emitters.kind_sensor", lang),
                                s.sensor_reference.sensor_id
                            ))
                            .id(&format!("sensor{k}"));
                            ui.button(&format!("sensor{k}_remove"), "✕")
                                .on_press(move |m, _| {
                                    m.apply(GldfAction::RemoveLightEmitter {
                                        emitter_id: eid.clone(),
                                        kind: gldf_rs_editor::LightEmitterKind::Sensor,
                                        index: k,
                                    })
                                });
                        })
                        .id(&format!("sensor{k}_row"));
                    }
                    for (k, mc) in e.multi_channel_light_emitter.iter().enumerate() {
                        let eid = e.id.clone();
                        ui.row(|ui| {
                            ui.label(format!(
                                "{} · {}",
                                g("gldf.emitters.kind_multi_channel", lang),
                                mc.light_source_reference.multi_channel_light_source_id
                            ))
                            .id(&format!("multi{k}"));
                            if let Some(behaviour) = &mc.emergency_behaviour {
                                ui.label(behaviour).id(&format!("multi{k}_emergency"));
                            }
                            if !gears.is_empty() {
                                let mut opts = vec![Opt::new("", g("gldf.common.none", lang))];
                                opts.extend(gears.iter().map(|c| Opt::new(c, c)));
                                let id = eid.clone();
                                ui.choice(
                                    &format!("multi{k}_gear"),
                                    g("gldf.overview.control_gear", lang),
                                    mc.control_gear_reference
                                        .as_ref()
                                        .map_or("", |r| r.control_gear_id.as_str()),
                                    opts,
                                )
                                .on_change(move |m, key, _| {
                                    m.apply(GldfAction::SetEmitterControlGearReference {
                                        emitter_id: id.clone(),
                                        kind: gldf_rs_editor::LightEmitterKind::MultiChannel,
                                        light_emitter_index: k,
                                        control_gear_id: (!key.is_empty()).then(|| key.to_string()),
                                    })
                                });
                            }
                            let id = eid.clone();
                            ui.button(&format!("multi{k}_remove"), "✕")
                                .on_press(move |m, _| {
                                    m.apply(GldfAction::RemoveLightEmitter {
                                        emitter_id: id.clone(),
                                        kind: gldf_rs_editor::LightEmitterKind::MultiChannel,
                                        index: k,
                                    })
                                });
                        })
                        .wrap()
                        .id(&format!("multi{k}_row"));
                    }
                    // another light emitter in this emitter: of what the
                    // form below has chosen (else the first there is)
                    let pick = |chosen: &String, all: &[String]| {
                        if all.contains(chosen) {
                            chosen.clone()
                        } else {
                            all.first().cloned().unwrap_or_default()
                        }
                    };
                    let first_photometry = pick(&self.new_emitter.0, &photometries);
                    let first_source = pick(&self.new_emitter.1, &sources);
                    let first_sensor = pick(&self.new_emitter_sensor, &sensors);
                    let first_multi = pick(&self.new_emitter_multi, &multis);
                    ui.row(|ui| {
                        let (id, p, s) =
                            (e.id.clone(), first_photometry.clone(), first_source.clone());
                        ui.button(
                            "add_fixed",
                            format!("+ {}", g("gldf.emitters.kind_fixed", lang)),
                        )
                        .enabled(!p.is_empty() && !s.is_empty())
                        .on_press(move |m, _| {
                            m.apply(GldfAction::AddFixedLightEmitter {
                                emitter_id: id.clone(),
                                photometry_id: p.clone(),
                                light_source_id: s.clone(),
                            })
                        });
                        let (id, p) = (e.id.clone(), first_photometry.clone());
                        ui.button(
                            "add_changeable",
                            format!("+ {}", g("gldf.emitters.kind_changeable", lang)),
                        )
                        .enabled(!p.is_empty())
                        .on_press(move |m, _| {
                            m.apply(GldfAction::AddChangeableLightEmitter {
                                emitter_id: id.clone(),
                                photometry_id: p.clone(),
                            })
                        });
                        let (id, s) = (e.id.clone(), first_multi.clone());
                        ui.button(
                            "add_multi",
                            format!("+ {}", g("gldf.emitters.kind_multi_channel", lang)),
                        )
                        .enabled(!s.is_empty())
                        .on_press(move |m, _| {
                            m.apply(GldfAction::AddMultiChannelLightEmitter {
                                emitter_id: id.clone(),
                                multi_channel_light_source_id: s.clone(),
                            })
                        });
                        let (id, s) = (e.id.clone(), first_sensor.clone());
                        ui.button(
                            "add_sensor",
                            format!("+ {}", g("gldf.emitters.kind_sensor", lang)),
                        )
                        .enabled(!s.is_empty())
                        .on_press(move |m, _| {
                            m.apply(GldfAction::AddSensorEmitter {
                                emitter_id: id.clone(),
                                sensor_id: s.clone(),
                            })
                        });
                    })
                    .wrap()
                    .id("add_child");
                    let id = e.id.clone();
                    ui.button("remove", g("gldf.common.remove", lang))
                        .confirm(g("gldf.common.confirm_remove", lang))
                        .on_press(move |m, _| {
                            m.apply(GldfAction::RemoveEmitter { id: id.clone() })
                        });
                })
                .vertical()
                .fact("fixed", e.fixed_light_emitter.len());
            }
        })
        .hook("gldf-emitters")
        .fact("emitters", emitters.len());
        // a new emitter: a name, its kind, what that kind refers to
        let pick = |chosen: &String, all: &[String]| {
            if all.contains(chosen) {
                chosen.clone()
            } else {
                all.first().cloned().unwrap_or_default()
            }
        };
        let kind = match self.new_emitter_kind.as_str() {
            k @ ("changeable" | "multi" | "sensor") => k,
            _ => "fixed",
        };
        let (p, s) = (
            pick(&self.new_emitter.0, &photometries),
            pick(&self.new_emitter.1, &sources),
        );
        let (sensor, multi) = (
            pick(&self.new_emitter_sensor, &sensors),
            pick(&self.new_emitter_multi, &multis),
        );
        ui.heading(&t.new_emitter).id("new_title");
        let ids = |list: &[String]| list.iter().map(|s| Opt::new(s, s)).collect::<Vec<Opt>>();
        ui.grid(200.0, |ui| {
            ui.text("new_name", name_word(lang), &self.new_emitter_name)
                .placeholder(g("gldf.common.optional", lang))
                .on_change(|m, text, _| m.new_emitter_name = text.trim().to_string());
            ui.choice(
                "new_kind",
                g("gldf.common.type", lang),
                kind,
                vec![
                    Opt::new("fixed", g("gldf.emitters.kind_fixed", lang)),
                    Opt::new("changeable", g("gldf.emitters.kind_changeable", lang)),
                    Opt::new("multi", g("gldf.emitters.kind_multi_channel", lang)),
                    Opt::new("sensor", g("gldf.emitters.kind_sensor", lang)),
                ],
            )
            .on_change(|m, key, _| m.new_emitter_kind = key.to_string());
            if matches!(kind, "fixed" | "changeable") {
                ui.choice("new_photometry", &t.photometry, &p, photometry_opts.clone())
                    .on_change(|m, key, _| m.new_emitter.0 = key.to_string());
            }
            match kind {
                "fixed" => {
                    ui.choice("new_source", &t.light_source, &s, ids(&sources))
                        .on_change(|m, key, _| m.new_emitter.1 = key.to_string());
                    ui.text(
                        "new_flux",
                        g("gldf.emitters.flux_label", lang),
                        &self.new_emitter.2,
                    )
                    .on_change(|m, text, _| m.new_emitter.2 = text.trim().to_string());
                }
                "multi" => {
                    ui.choice("new_multi", &t.light_source, &multi, ids(&multis))
                        .on_change(|m, key, _| m.new_emitter_multi = key.to_string());
                }
                "sensor" => {
                    ui.choice(
                        "new_sensor",
                        g("gldf.emitters.kind_sensor", lang),
                        &sensor,
                        ids(&sensors),
                    )
                    .on_change(|m, key, _| m.new_emitter_sensor = key.to_string());
                }
                _ => {}
            }
        })
        .id("new_fields");
        // what the kind needs has to be there first
        let ready = match kind {
            "fixed" => !p.is_empty() && !s.is_empty(),
            "changeable" => !p.is_empty(),
            "multi" => !multi.is_empty(),
            _ => !sensor.is_empty(),
        };
        if !ready {
            ui.notice("new_needs", g("gldf.emitters.catalog_empty", lang))
                .tone(Tone::Warning);
        }
        let kind = kind.to_string();
        ui.button("add", g("gldf.emitters.add", lang))
            .enabled(ready)
            .on_press(move |m, _| {
                let child_name =
                    Some(std::mem::take(&mut m.new_emitter_name)).filter(|n| !n.is_empty());
                if kind == "fixed" {
                    let flux = parse_number(&m.new_emitter.2).unwrap_or(0.0).round() as i32;
                    let emitter_id = m.doc().state.product.generate_unique_id("emitter");
                    m.apply(GldfAction::AddFixedEmitter {
                        emitter_id,
                        child_name,
                        photometry_id: p.clone(),
                        light_source_id: s.clone(),
                        rated_luminous_flux: flux,
                    });
                    return;
                }
                use gldf_rs_editor::LightEmitterKind as K;
                let (kind, photometry_id, multi_id, sensor_id) = match kind.as_str() {
                    "changeable" => (K::Changeable, p.clone(), String::new(), String::new()),
                    "multi" => (K::MultiChannel, String::new(), multi.clone(), String::new()),
                    _ => (K::Sensor, String::new(), String::new(), sensor.clone()),
                };
                m.apply(GldfAction::AddEmitterWithChild {
                    child_name,
                    kind,
                    photometry_id,
                    fixed_light_source_id: String::new(),
                    multi_channel_light_source_id: multi_id,
                    sensor_id,
                });
            });
    }

    /// The scope of the properties' pages: the product or one variant.
    pub(super) fn scope_choice(&self, ui: &mut Ui<'_, Self>, env: &Env) -> Scope {
        let lang = env.lang.as_str();
        let doc = self.doc();
        let text_lang = doc.state.active_language.clone();
        let variants: Vec<(String, String)> = doc
            .state
            .product
            .product_definitions
            .variants
            .as_ref()
            .map(|v| {
                v.variant
                    .iter()
                    .map(|v| {
                        let name = text_in(v.name.as_ref(), &text_lang);
                        (
                            v.id.clone(),
                            if name.is_empty() { v.id.clone() } else { name },
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        drop(doc);
        let mut options = vec![Opt::new("product", g("gldf.scope.product", lang))];
        for (i, (id, name)) in variants.iter().enumerate() {
            options.push(Opt::new(
                format!("v{i}"),
                fill(
                    &g("gldf.scope.variant", lang),
                    &[("{id}", format!("{name} ({id})"))],
                ),
            ));
        }
        let scope = self.scope.filter(|i| *i < variants.len());
        let value = scope.map_or("product".to_string(), |i| format!("v{i}"));
        ui.choice("scope", &env.locale.ui.gldf.scope, &value, options)
            .on_change(|m, key, _| {
                m.scope = key.strip_prefix('v').and_then(|i| i.parse().ok());
            });
        match scope {
            Some(i) => Scope::Variant(i),
            None => Scope::Product,
        }
    }

    pub(super) fn scope_index(scope: &Scope) -> Option<usize> {
        match scope {
            Scope::Variant(i) => Some(*i),
            _ => None,
        }
    }

    pub(super) fn validation_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        ui.choice(
            "schema",
            g("gldf.validation.schema", lang),
            if self.rc3 { "rc3" } else { "rc4" },
            vec![Opt::new("rc4", "rc-4"), Opt::new("rc3", "rc-3")],
        )
        .segmented()
        .on_change(|m, key, _| m.rc3 = key == "rc3");
        let Some((_, _, report)) = &self.report else {
            return;
        };
        if let Some(e) = &report.xsd_error {
            ui.notice("xsd_error", e).tone(Tone::Warning);
        }
        if report.is_clean() {
            ui.notice("clean", g("gldf.validation.clean", lang))
                .tone(Tone::Good)
                .fact("errors", 0)
                .hook("gldf-validation");
            return;
        }
        ui.grid(150.0, |ui| {
            for (id, key, n, tone) in [
                (
                    "errors",
                    "gldf.validation.errors",
                    report.errors.len(),
                    Tone::Error,
                ),
                ("xsd", "gldf.validation.xsd", report.xsd.len(), Tone::Error),
                (
                    "warnings",
                    "gldf.validation.warnings",
                    report.warnings.len(),
                    Tone::Warning,
                ),
                (
                    "notes",
                    "gldf.validation.notes",
                    report.info.len(),
                    Tone::Normal,
                ),
            ] {
                ui.value(id, g(key, lang), n.to_string())
                    .card()
                    .tone(if n > 0 { tone } else { Tone::Normal })
                    .fact("n", n);
            }
        })
        .id("counts")
        .hook("gldf-validation");
        let columns = || {
            vec![
                crate::ui::Column::new("where", "XPath"),
                crate::ui::Column::new("what", g("gldf.common.value", lang)),
            ]
        };
        for (id, key, rows, tone) in [
            (
                "error_rows",
                "gldf.validation.errors",
                &report.errors,
                Tone::Error,
            ),
            ("xsd_rows", "gldf.validation.xsd", &report.xsd, Tone::Error),
            (
                "warning_rows",
                "gldf.validation.warnings",
                &report.warnings,
                Tone::Warning,
            ),
            (
                "note_rows",
                "gldf.validation.notes",
                &report.info,
                Tone::Normal,
            ),
        ] {
            if rows.is_empty() {
                continue;
            }
            ui.heading(g(key, lang)).id(&format!("{id}_title"));
            let rows = rows
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    crate::ui::Row::new(
                        format!("r{i}"),
                        vec![r.location.clone(), r.message.clone()],
                    )
                    .tone(tone)
                })
                .collect();
            ui.table(id, columns(), rows);
        }
    }

    pub(super) fn marketing_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let scope = self.scope_choice(ui, env);
        let (marketing, text_lang) = {
            let doc = self.doc();
            (
                attributes(&doc.state.product, Self::scope_index(&scope))
                    .and_then(|a| a.marketing.clone())
                    .unwrap_or_default(),
                doc.state.active_language.clone(),
            )
        };
        ui.hint(g("gldf.marketing.description", lang)).id("about");
        let remove = g("gldf.common.remove", lang);

        // housing colours: a RAL number and a name in the texts' language
        let colours = marketing
            .housing_colors
            .map(|h| h.housing_color)
            .unwrap_or_default();
        ui.section(
            "colours",
            g("gldf.marketing.housing_colors.title", lang),
            |ui| {
                for (i, c) in colours.iter().enumerate() {
                    ui.item(&format!("c{i}"), |ui| {
                        let (name, ral) = (text_in(Some(&c.locale), &text_lang), c.ral);
                        // the RAL Classic colours, each with its swatch; a
                        // number the table does not know is offered too
                        let mut options = vec![Opt::new("", g("gldf.common.none", lang))];
                        options.extend(RAL_CLASSIC.iter().map(|e| {
                            let mut o = Opt::new(
                                e.number.to_string(),
                                format!("RAL {} · {}", e.number, e.fallback_name(&text_lang)),
                            );
                            o.color = e.hex();
                            o
                        }));
                        if let Some(n) = ral.filter(|n| by_number(*n).is_none()) {
                            options.push(Opt::new(n.to_string(), format!("RAL {n} ⚠")));
                        }
                        let l = text_lang.clone();
                        let name_now = name.clone();
                        ui.choice(
                            "ral",
                            "RAL",
                            &ral.map(|r| r.to_string()).unwrap_or_default(),
                            options,
                        )
                        .on_change(move |m, key, _| {
                            let new = key.parse::<i32>().ok();
                            // the colour's name follows while it is the
                            // table's own (or none was given)
                            let own = ral
                                .and_then(by_number)
                                .is_some_and(|e| e.name_de == name_now || e.name_en == name_now);
                            let value = match new.and_then(by_number) {
                                Some(e) if name_now.is_empty() || own => {
                                    e.fallback_name(&l).to_string()
                                }
                                _ => name_now.clone(),
                            };
                            m.apply(GldfAction::UpdateHousingColor {
                                scope,
                                index: i,
                                ral: new,
                                language: l.clone(),
                                value,
                            })
                        });
                        let l = text_lang.clone();
                        ui.text("name", name_word(lang), &name)
                            .placeholder(match text_elsewhere(Some(&c.locale), &text_lang) {
                                other if other.is_empty() => {
                                    g("gldf.marketing.housing_colors.name_placeholder", lang)
                                }
                                other => other,
                            })
                            .on_change(move |m, text, _| {
                                let text = text.trim();
                                // a RAL colour's name gives its number
                                let ral = by_name(text).map(|e| e.number).or(ral);
                                m.apply(GldfAction::UpdateHousingColor {
                                    scope,
                                    index: i,
                                    ral,
                                    language: l.clone(),
                                    value: text.to_string(),
                                })
                            });
                        ui.button("remove", &remove).on_press(move |m, _| {
                            m.apply(GldfAction::RemoveHousingColor { scope, index: i })
                        });
                    });
                }
                if let Scope::Variant(variant_idx) = scope {
                    // the 3D model's housing material, written anew from
                    // the colour (a model added after the colour was set)
                    ui.button(
                        "sync_mtl",
                        g("gldf.marketing.housing_colors.sync_mtl", lang),
                    )
                    .enabled(colours.iter().any(|c| c.ral.is_some()))
                    .on_press(move |m, _| {
                        m.apply(GldfAction::EnsureL3dMtlForVariant { variant_idx })
                    });
                }
                ui.button("add", g("gldf.marketing.housing_colors.add", lang))
                    .on_press(move |m, _| m.apply(GldfAction::AddHousingColor(scope)));
            },
        )
        .fact("n", colours.len());

        // markets: a region in the texts' language
        let markets = marketing.markets.map(|m| m.region).unwrap_or_default();
        ui.section("markets", g("gldf.marketing.markets.title", lang), |ui| {
            for (i, r) in markets.iter().enumerate() {
                ui.item(&format!("m{i}"), |ui| {
                    let l = text_lang.clone();
                    let other = text_elsewhere(Some(r), &text_lang);
                    ui.text(
                        "region",
                        g("gldf.common.region", lang),
                        &text_in(Some(r), &text_lang),
                    )
                    .placeholder(if other.is_empty() {
                        g("gldf.marketing.markets.region_placeholder", lang)
                    } else {
                        other
                    })
                    .on_change(move |m, text, _| {
                        m.apply(GldfAction::UpdateMarketRegion {
                            scope,
                            index: i,
                            language: l.clone(),
                            value: text.trim().to_string(),
                        })
                    });
                    ui.button("remove", &remove).on_press(move |m, _| {
                        m.apply(GldfAction::RemoveMarketRegion { scope, index: i })
                    });
                });
            }
            ui.button("add", g("gldf.marketing.markets.add", lang))
                .on_press(move |m, _| m.apply(GldfAction::AddMarketRegion(scope)));
        })
        .fact("n", markets.len());

        // hyperlinks: an address and its text
        let links = marketing
            .hyperlinks
            .map(|h| h.hyperlink)
            .unwrap_or_default();
        ui.section("links", g("gldf.hyperlinks.title", lang), |ui| {
            for (i, h) in links.iter().enumerate() {
                ui.item(&format!("h{i}"), |ui| {
                    // one field changed, the link's other attributes kept
                    let change = {
                        let base = h.clone();
                        move |set: &dyn Fn(&mut gldf_rs::gldf::Hyperlink)| {
                            let mut h = base.clone();
                            set(&mut h);
                            GldfAction::UpdateHyperlink {
                                scope,
                                index: i,
                                href: h.href,
                                language: h.language,
                                region: h.region,
                                country_code: h.country_code,
                                value: h.value,
                            }
                        }
                    };
                    let given = |text: &str| {
                        let text = text.trim();
                        (!text.is_empty()).then(|| text.to_string())
                    };
                    ui.grid(160.0, |ui| {
                        let make = change.clone();
                        ui.text("href", "URL", &h.href)
                            .on_change(move |m, text, _| {
                                m.apply(make(&|h| h.href = text.trim().to_string()))
                            });
                        let make = change.clone();
                        ui.text("text", g("gldf.common.value", lang), &h.value)
                            .on_change(move |m, text, _| {
                                m.apply(make(&|h| h.value = text.trim().to_string()))
                            });
                        let make = change.clone();
                        ui.text(
                            "language",
                            g("gldf.hyperlinks.language", lang),
                            h.language.as_deref().unwrap_or(""),
                        )
                        .placeholder("en")
                        .on_change(move |m, text, _| m.apply(make(&|h| h.language = given(text))));
                        let make = change.clone();
                        ui.text(
                            "region",
                            g("gldf.hyperlinks.region", lang),
                            h.region.as_deref().unwrap_or(""),
                        )
                        .placeholder("Europe")
                        .on_change(move |m, text, _| m.apply(make(&|h| h.region = given(text))));
                        let make = change.clone();
                        ui.text(
                            "country",
                            g("gldf.hyperlinks.country", lang),
                            h.country_code.as_deref().unwrap_or(""),
                        )
                        .placeholder("DE")
                        .on_change(move |m, text, _| {
                            m.apply(make(&|h| h.country_code = given(text)))
                        });
                    })
                    .id("fields");
                    ui.row(|ui| {
                        let url = h.href.clone();
                        ui.button("open", g("gldf.hyperlinks.open", lang))
                            .enabled(url.starts_with("http://") || url.starts_with("https://"))
                            .on_press(move |_, cx| cx.effect(Effect::OpenUrl { url: url.clone() }));
                        ui.button("remove", &remove).on_press(move |m, _| {
                            m.apply(GldfAction::RemoveHyperlink { scope, index: i })
                        });
                    })
                    .id("actions");
                })
                .vertical();
            }
            ui.button("add", g("gldf.common.add", lang))
                .on_press(move |m, _| m.apply(GldfAction::AddHyperlink(scope)));
        })
        .fact("n", links.len());

        // approval marks and design awards: free texts
        let marks = marketing
            .approval_marks
            .map(|a| a.approval_mark)
            .unwrap_or_default();
        let awards = marketing
            .design_awards
            .map(|a| a.design_award)
            .unwrap_or_default();
        for (part, title, add, items) in [
            (
                "marks",
                g("gldf.approval_marks.title", lang),
                g("gldf.approval_marks.add", lang),
                &marks,
            ),
            (
                "awards",
                g("gldf.marketing.design_awards.title", lang),
                g("gldf.marketing.design_awards.add", lang),
                &awards,
            ),
        ] {
            ui.section(part, title, |ui| {
                for (i, item) in items.iter().enumerate() {
                    ui.item(&format!("i{i}"), |ui| {
                        ui.text("value", g("gldf.common.value", lang), item)
                            .on_change(move |m, text, _| {
                                let value = text.trim().to_string();
                                m.apply(if part == "marks" {
                                    GldfAction::UpdateApprovalMark {
                                        scope,
                                        index: i,
                                        value,
                                    }
                                } else {
                                    GldfAction::UpdateDesignAward {
                                        scope,
                                        index: i,
                                        value,
                                    }
                                })
                            });
                        ui.button("remove", &remove).on_press(move |m, _| {
                            m.apply(if part == "marks" {
                                GldfAction::RemoveApprovalMark { scope, index: i }
                            } else {
                                GldfAction::RemoveDesignAward { scope, index: i }
                            })
                        });
                    });
                }
                ui.button("add", add).on_press(move |m, _| {
                    m.apply(if part == "marks" {
                        GldfAction::AddApprovalMark(scope)
                    } else {
                        GldfAction::AddDesignAward(scope)
                    })
                });
            })
            .fact("n", items.len());
        }
    }

    pub(super) fn geometry_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let doc = self.doc();
        let p = &doc.state.product;
        let text_lang = doc.state.active_language.clone();
        let simple = p
            .general_definitions
            .geometries
            .as_ref()
            .map(|g| g.simple_geometry.clone())
            .unwrap_or_default();
        let variants = p
            .product_definitions
            .variants
            .as_ref()
            .map(|v| v.variant.clone())
            .unwrap_or_default();
        let emitters: Vec<String> = p
            .general_definitions
            .emitters
            .as_ref()
            .map(|e| e.emitter.iter().map(|e| e.id.clone()).collect())
            .unwrap_or_default();
        drop(doc);
        let plans = self.leos.1.clone();
        let models: Vec<(String, Vec<String>)> = plans
            .iter()
            .map(|(id, leos)| {
                (
                    id.clone(),
                    leos.iter().map(|l| l.part_name.clone()).collect(),
                )
            })
            .collect();
        let (first_photometry, first_source, emitter_names) = {
            let doc = self.doc();
            let gd = &doc.state.product.general_definitions;
            let names: Vec<(String, String)> = gd
                .emitters
                .iter()
                .flat_map(|e| e.emitter.iter())
                .map(|e| {
                    let name = e
                        .fixed_light_emitter
                        .iter()
                        .map(|f| f.name.as_ref())
                        .chain(e.changeable_light_emitter.iter().map(|c| c.name.as_ref()))
                        .map(|n| text_in(n, &text_lang))
                        .find(|n| !n.is_empty());
                    let shown = match name {
                        Some(n) => format!("{n} ({})", e.id),
                        None => e.id.clone(),
                    };
                    (e.id.clone(), shown)
                })
                .collect();
            (
                gd.photometries
                    .as_ref()
                    .and_then(|p| p.photometry.first())
                    .map(|p| p.id.clone()),
                gd.light_sources
                    .as_ref()
                    .and_then(|l| l.fixed_light_source.first())
                    .map(|s| s.id.clone()),
                names,
            )
        };
        ui.hint(g("gldf.geometries.description", lang)).id("about");
        if !variants.is_empty() && variants.iter().any(|v| v.geometry.is_none()) {
            let without: Vec<String> = variants
                .iter()
                .filter(|v| v.geometry.is_none())
                .map(|v| v.id.clone())
                .collect();
            ui.notice(
                "no_geometry",
                fill(
                    &g("gldf.geometries.variants_without", lang),
                    &[("{ids}", without.join(", "))],
                ),
            )
            .tone(Tone::Warning);
        }

        // the simple shapes
        ui.section("simple", g("gldf.geometries.title", lang), |ui| {
            if simple.is_empty() && models.is_empty() {
                ui.hint(g("gldf.geometries.empty", lang)).id("empty");
            }
            for s in &simple {
                ui.item(&format!("s_{}", key_part(&s.id)), |ui| {
                    let shape = if let Some(c) = s.cuboid.first() {
                        format!(
                            "▭ {} × {} × {} mm",
                            c.width.first().copied().unwrap_or(0),
                            c.length.first().copied().unwrap_or(0),
                            c.height.first().copied().unwrap_or(0)
                        )
                    } else if let Some(c) = s.cylinder.first() {
                        format!(
                            "◯ Ø {} × {} mm",
                            c.diameter.first().copied().unwrap_or(0),
                            c.height.first().cloned().unwrap_or_default()
                        )
                    } else {
                        String::new()
                    };
                    ui.label(format!("{} · {shape}", s.id)).id("about");
                    let id = s.id.clone();
                    ui.button("remove", g("gldf.common.remove", lang))
                        .on_press(move |m, _| {
                            m.apply(GldfAction::RemoveSimpleGeometry { id: id.clone() })
                        });
                });
            }
            let mm = |t: &str| parse_number(t).map(|v| v.round() as i32).filter(|v| *v > 0);
            ui.row(|ui| {
                let (w, l, h) = &self.cuboid;
                ui.text("cuboid_w", "W (mm)", w)
                    .on_change(|m, t, _| m.cuboid.0 = t.trim().into());
                ui.text("cuboid_l", "L (mm)", l)
                    .on_change(|m, t, _| m.cuboid.1 = t.trim().into());
                ui.text("cuboid_h", "H (mm)", h)
                    .on_change(|m, t, _| m.cuboid.2 = t.trim().into());
                ui.button("add_cuboid", "+ ▭")
                    .enabled(mm(w).is_some() && mm(l).is_some() && mm(h).is_some())
                    .on_press(move |m, _| {
                        let (w, l, h) = m.cuboid.clone();
                        if let (Some(w), Some(l), Some(h)) = (mm(&w), mm(&l), mm(&h)) {
                            m.apply(GldfAction::AddSimpleGeometryCuboid {
                                width_mm: w,
                                length_mm: l,
                                height_mm: h,
                            });
                        }
                    });
            })
            .wrap()
            .id("cuboid_row");
            ui.row(|ui| {
                let (d, h) = &self.cylinder;
                ui.text("cylinder_d", "Ø (mm)", d)
                    .on_change(|m, t, _| m.cylinder.0 = t.trim().into());
                ui.text("cylinder_h", "H (mm)", h)
                    .on_change(|m, t, _| m.cylinder.1 = t.trim().into());
                ui.button("add_cylinder", "+ ◯")
                    .enabled(mm(d).is_some() && mm(h).is_some())
                    .on_press(move |m, _| {
                        let (d, h) = m.cylinder.clone();
                        if let (Some(d), Some(h)) = (mm(&d), mm(&h)) {
                            m.apply(GldfAction::AddSimpleGeometryCylinder {
                                plane: None,
                                diameter_mm: d,
                                height_mm: h,
                            });
                        }
                    });
            })
            .wrap()
            .id("cylinder_row");
        })
        .fact("simple", simple.len())
        .fact("models", models.len());

        // the 3D models: a picture that turns when dragged
        let model_files: Vec<(String, String)> = {
            let doc = self.doc();
            doc.state
                .product
                .general_definitions
                .geometries
                .as_ref()
                .map(|g| {
                    g.model_geometry
                        .iter()
                        .filter_map(|m| {
                            m.geometry_file_reference
                                .first()
                                .map(|r| (m.id.clone(), r.file_id.clone()))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        if let Some(first) = model_files.first() {
            let t = &env.locale.ui.gldf;
            let shown = model_files
                .iter()
                .find(|(id, _)| *id == self.model_shown)
                .unwrap_or(first)
                .clone();
            ui.section("models", &t.model_3d, |ui| {
                if model_files.len() > 1 {
                    let opts = model_files
                        .iter()
                        .map(|(id, _)| Opt::new(id, format!("🧊 {id}")))
                        .collect();
                    ui.choice("model", &t.model_3d, &shown.0, opts)
                        .on_change(|m, key, _| m.model_shown = key.to_string());
                }
                self.l3d_picture(ui, "picture", &shown.1, env);
                // its parts, joints and emitters: the L3D editor
                let file_id = shown.1.clone();
                ui.button("edit_l3d", g("gldf.nav.edit_3d_model", lang))
                    .help(g("l3d.about", lang))
                    .hook("gldf-edit-l3d")
                    .on_press(move |_, cx| {
                        cx.effect(Effect::Navigate {
                            route: "l3d".into(),
                            link: vec![("gldf_file".into(), file_id.clone())],
                        })
                    });
            });
        }

        // each variant: which geometry, its light-emitting objects' emitters
        if variants.is_empty() {
            return;
        }
        let mut options = vec![Opt::new("", g("gldf.common.none", lang))];
        options.extend(
            simple
                .iter()
                .map(|s| Opt::new(format!("s:{}", s.id), format!("▭ {}", s.id))),
        );
        options.extend(
            models
                .iter()
                .map(|(id, _)| Opt::new(format!("m:{id}"), format!("🧊 {id}"))),
        );
        let shown_as = |id: &String| {
            emitter_names
                .iter()
                .find(|(e, _)| e == id)
                .map_or_else(|| id.clone(), |(_, n)| n.clone())
        };
        let emitter_opts: Vec<Opt> = emitters.iter().map(|e| Opt::new(e, shown_as(e))).collect();
        let first_emitter = emitters.first().cloned().unwrap_or_default();
        ui.section("variants", g("gldf.nav.variants", lang), |ui| {
            for (i, v) in variants.iter().enumerate() {
                let geometry = v.geometry.clone().unwrap_or_default();
                let chosen = match (
                    &geometry.simple_geometry_reference,
                    &geometry.model_geometry_reference,
                ) {
                    (Some(s), _) => format!("s:{}", s.geometry_id),
                    (_, Some(m)) => format!("m:{}", m.geometry_id),
                    _ => String::new(),
                };
                let name = text_in(v.name.as_ref(), &text_lang);
                let title = if name.is_empty() { v.id.clone() } else { name };
                ui.item(&format!("v_{}", key_part(&v.id)), |ui| {
                    let known = models.clone();
                    let first = first_emitter.clone();
                    ui.choice("geometry", &title, &chosen, options.clone())
                        .on_change(move |m, key, _| {
                            let action = if let Some(id) = key.strip_prefix("s:") {
                                GldfAction::SetVariantGeometrySimple {
                                    variant_idx: i,
                                    geometry_id: id.to_string(),
                                    emitter_id: first.clone(),
                                }
                            } else if let Some(id) = key.strip_prefix("m:") {
                                let parts = known
                                    .iter()
                                    .find(|(g, _)| g == id)
                                    .map(|(_, p)| p.clone())
                                    .unwrap_or_default();
                                GldfAction::SetVariantGeometryModel {
                                    variant_idx: i,
                                    geometry_id: id.to_string(),
                                    bindings: parts
                                        .into_iter()
                                        .map(|part| gldf_rs_editor::ModelEmitterBinding {
                                            emitter_id: first.clone(),
                                            external_name: part,
                                            target_model_type: Some("l3d".into()),
                                        })
                                        .collect(),
                                }
                            } else {
                                GldfAction::ClearVariantGeometry { variant_idx: i }
                            };
                            m.apply(action);
                        });
                    // a simple shape: the emitter it carries
                    if let Some(s) = &geometry.simple_geometry_reference {
                        let geometry_id = s.geometry_id.clone();
                        ui.choice(
                            "emitter",
                            g("gldf.nav.emitters", lang),
                            &s.emitter_id,
                            emitter_opts.clone(),
                        )
                        .on_change(move |m, key, _| {
                            m.apply(GldfAction::SetVariantGeometrySimple {
                                variant_idx: i,
                                geometry_id: geometry_id.clone(),
                                emitter_id: key.to_string(),
                            })
                        });
                    }
                    // a 3D model: an emitter for each light-emitting object
                    if let Some(model) = &geometry.model_geometry_reference {
                        use gldf_rs_editor::ModelEmitterBinding as Binding;
                        let bound: Vec<Binding> = model
                            .emitter_reference
                            .iter()
                            .map(|r| Binding {
                                emitter_id: r.emitter_id.clone(),
                                external_name: r.emitter_object_external_name.clone(),
                                target_model_type: r.target_model_type.clone(),
                            })
                            .collect();
                        let plan = plans
                            .iter()
                            .find(|(g, _)| *g == model.geometry_id)
                            .map(|(_, p)| p.clone())
                            .unwrap_or_default();
                        if plan.is_empty() {
                            ui.notice("no_leos", g("gldf.geometries.no_leos", lang))
                                .tone(Tone::Warning);
                        } else {
                            let svg = leo_plan(&plan, &bound);
                            ui.svg(
                                "plan",
                                (480.0, 260.0),
                                crate::ui::key_of(&svg),
                                move |_, _| Resource::svg(svg.clone()),
                            )
                            .height(220.0);
                        }
                        // one object's emitter set, taken away, or made anew
                        let rebind = {
                            let (geometry_id, bound) = (model.geometry_id.clone(), bound.clone());
                            move |part: &str, emitter: Option<String>| {
                                let mut bindings = bound.clone();
                                bindings.retain(|b| b.external_name != part);
                                if let Some(emitter_id) = emitter {
                                    bindings.push(Binding {
                                        emitter_id,
                                        external_name: part.to_string(),
                                        target_model_type: Some("l3d".into()),
                                    });
                                }
                                GldfAction::SetVariantGeometryModel {
                                    variant_idx: i,
                                    geometry_id: geometry_id.clone(),
                                    bindings,
                                }
                            }
                        };
                        let mut with_none = vec![Opt::new("", g("gldf.common.none", lang))];
                        with_none.extend(emitter_opts.clone());
                        for (k, leo) in plan.iter().enumerate() {
                            let part = leo.part_name.clone();
                            let now = bound
                                .iter()
                                .find(|b| b.external_name == part)
                                .map(|b| b.emitter_id.clone())
                                .unwrap_or_default();
                            ui.row(|ui| {
                                let (make, p) = (rebind.clone(), part.clone());
                                ui.choice(&format!("leo{k}"), &part, &now, with_none.clone())
                                    .on_change(move |m, key, _| {
                                        m.apply(make(
                                            &p,
                                            (!key.is_empty()).then(|| key.to_string()),
                                        ))
                                    });
                                // an emitter of its own for the object
                                if let (Some(photometry), Some(source)) =
                                    (first_photometry.clone(), first_source.clone())
                                {
                                    let (make, p) = (rebind.clone(), part.clone());
                                    ui.button(
                                        &format!("leo{k}_new"),
                                        g("gldf.geometries.new_emitter", lang),
                                    )
                                    .on_press(move |m, _| {
                                        let emitter_id =
                                            m.doc().state.product.generate_unique_id("emitter");
                                        m.apply(GldfAction::AddFixedEmitter {
                                            emitter_id: emitter_id.clone(),
                                            child_name: Some(p.clone()),
                                            photometry_id: photometry.clone(),
                                            light_source_id: source.clone(),
                                            rated_luminous_flux: 0,
                                        });
                                        m.apply(make(&p, Some(emitter_id)));
                                    });
                                }
                            })
                            .wrap()
                            .id(&format!("leo{k}_row"));
                        }
                        // what is bound to an object the model does not have
                        for (k, b) in bound
                            .iter()
                            .filter(|b| !plan.iter().any(|l| l.part_name == b.external_name))
                            .enumerate()
                        {
                            let (make, p) = (rebind.clone(), b.external_name.clone());
                            ui.row(|ui| {
                                ui.label(format!(
                                    "⚠ {} → {} ({})",
                                    b.external_name,
                                    shown_as(&b.emitter_id),
                                    b.target_model_type.as_deref().unwrap_or("–")
                                ))
                                .id(&format!("stray{k}"));
                                ui.button(&format!("stray{k}_remove"), "✕")
                                    .on_press(move |m, _| m.apply(make(&p, None)));
                            })
                            .id(&format!("stray{k}_row"));
                        }
                    }
                })
                .vertical()
                .fact("geometry", &chosen);
            }
        });
    }

    pub(super) fn pictures_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        const TYPES: [&str; 4] = [
            "Product Picture",
            "Application Picture",
            "Technical Sketch",
            "Other",
        ];
        let lang = env.lang.as_str();
        let scope = self.scope_choice(ui, env);
        let (pictures, files) = {
            let doc = self.doc();
            let p = &doc.state.product;
            let pictures = match Self::scope_index(&scope) {
                None => p
                    .product_definitions
                    .product_meta_data
                    .as_ref()
                    .and_then(|m| m.pictures.clone()),
                Some(i) => p
                    .product_definitions
                    .variants
                    .as_ref()
                    .and_then(|v| v.variant.get(i))
                    .and_then(|v| v.pictures.clone()),
            }
            .map(|p| p.image)
            .unwrap_or_default();
            let files: Vec<(String, String)> = p
                .general_definitions
                .files
                .file
                .iter()
                .filter(|f| f.content_type.starts_with("image/"))
                .map(|f| (f.id.clone(), f.file_name.clone()))
                .collect();
            (pictures, files)
        };
        ui.hint(g("gldf.pictures.description", lang)).id("about");
        if pictures.is_empty() {
            ui.hint(g("gldf.pictures.empty", lang)).id("empty");
        }
        let file_opts: Vec<Opt> = files
            .iter()
            .map(|(id, name)| Opt::new(id, format!("{name} ({id})")))
            .collect();
        let type_opts: Vec<Opt> = TYPES.iter().map(|t| Opt::new(*t, *t)).collect();
        ui.list("list", |ui| {
            for (i, pic) in pictures.iter().enumerate() {
                ui.item(&format!("p{i}"), |ui| {
                    // the picture itself, small
                    let shown = {
                        let doc = self.doc();
                        super::embedded(&doc.state, &pic.file_id)
                            .map(|b| (b.clone(), doc.rev))
                            .zip(files.iter().find(|(id, _)| *id == pic.file_id).cloned())
                    };
                    if let Some(((bytes, _), (_, name))) = shown {
                        let lower = name.to_lowercase();
                        let mime = if lower.ends_with(".png") {
                            "image/png"
                        } else if lower.ends_with(".svg") {
                            "image/svg+xml"
                        } else {
                            "image/jpeg"
                        };
                        let key = crate::ui::key_of(&(&pic.file_id, bytes.len()));
                        if mime == "image/svg+xml" {
                            ui.svg("thumb", (240.0, 160.0), key, move |_, _| {
                                Resource::svg(String::from_utf8_lossy(&bytes).into_owned())
                            })
                            .height(120.0)
                            .alt(&name);
                        } else {
                            let picture = ui.resource("thumb", key, move |_, _| {
                                Resource::bytes(mime, bytes.clone())
                            });
                            ui.graphic("thumb", [0.0, 0.0, 240.0, 160.0])
                                .image(picture)
                                .height(120.0)
                                .alt(&name);
                        }
                    }
                    let kind = pic.image_type.clone();
                    ui.choice(
                        "file",
                        g("gldf.common.file_name", lang),
                        &pic.file_id,
                        file_opts.clone(),
                    )
                    .on_change(move |m, key, _| {
                        m.apply(GldfAction::UpdateProductMetaPicture {
                            scope,
                            index: i,
                            file_id: key.to_string(),
                            image_type: kind.clone(),
                        })
                    });
                    let file = pic.file_id.clone();
                    ui.choice(
                        "type",
                        g("gldf.common.type", lang),
                        &pic.image_type,
                        type_opts.clone(),
                    )
                    .on_change(move |m, key, _| {
                        m.apply(GldfAction::UpdateProductMetaPicture {
                            scope,
                            index: i,
                            file_id: file.clone(),
                            image_type: key.to_string(),
                        })
                    });
                    ui.button("remove", g("gldf.common.remove", lang))
                        .on_press(move |m, _| {
                            m.apply(GldfAction::RemoveProductMetaPicture { scope, index: i })
                        });
                })
                .wrap();
            }
        })
        .fact("pictures", pictures.len())
        .hook("gldf-pictures");
        match files.first() {
            Some((first, _)) => {
                let first = first.clone();
                ui.button("add", g("gldf.common.add", lang))
                    .on_press(move |m, _| {
                        m.apply(GldfAction::AddProductMetaPicture {
                            scope,
                            file_id: first.clone(),
                            image_type: TYPES[0].into(),
                        })
                    });
            }
            None => {
                ui.hint(&env.locale.ui.gldf.files_hint).id("no_images");
            }
        }
    }

    pub(super) fn mountings_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        use gldf_rs::gldf::{
            FreeStanding, Mountings, Pendant, PoleIntegrated, PoleTop, Recessed, SurfaceMounted,
            Wall, WorkingPlane,
        };
        let lang = env.lang.as_str();
        let scope = self.scope_choice(ui, env);
        let Some(i) = Self::scope_index(&scope) else {
            ui.hint(g("gldf.mountings.description", lang)).id("about");
            return;
        };
        let m = {
            let doc = self.doc();
            doc.state
                .product
                .product_definitions
                .variants
                .as_ref()
                .and_then(|v| v.variant.get(i))
                .and_then(|v| v.mountings.clone())
                .unwrap_or_default()
        };
        ui.hint(g("gldf.mountings.description", lang)).id("about");
        // every change replaces the variant's mountings (none left: none)
        fn set(m: &mut GldfEditor, i: usize, mountings: Mountings) {
            let empty = mountings.ceiling.is_none()
                && mountings.wall.is_none()
                && mountings.working_plane.is_none()
                && mountings.ground.is_none();
            m.apply(GldfAction::SetVariantMountings {
                index: i,
                payload: (!empty).then(|| Box::new(mountings)),
            });
        }
        let recessed = |depth: i32| Recessed {
            recessed_depth: depth,
            rectangular_cutout: None,
            circular_cutout: None,
        };
        let mm = |v: Option<i32>| number_text(v.map(f64::from));
        let ceiling = m.ceiling.clone().unwrap_or_default();
        let wall = m.wall.clone();
        let ground = m.ground.clone().unwrap_or_default();

        ui.section("ceiling", g("gldf.mountings.ceiling", lang), |ui| {
            let base = m.clone();
            ui.toggle(
                "recessed",
                g("gldf.mountings.recessed", lang),
                ceiling.recessed.is_some(),
            )
            .on_change(move |e, on, _| {
                let mut n = base.clone();
                let mut c = n.ceiling.clone().unwrap_or_default();
                c.recessed = on.then(|| recessed(100));
                n.ceiling = Some(c);
                tidy(&mut n);
                set(e, i, n);
            });
            if let Some(r) = &ceiling.recessed {
                let base = m.clone();
                ui.text(
                    "recessed_depth",
                    g("gldf.mountings.depth_mm", lang),
                    &mm(Some(r.recessed_depth)),
                )
                .on_change(move |e, t, _| {
                    if let Some(v) = parse_number(t) {
                        let mut n = base.clone();
                        if let Some(r) = n.ceiling.as_mut().and_then(|c| c.recessed.as_mut()) {
                            r.recessed_depth = v.round() as i32;
                        }
                        set(e, i, n);
                    }
                });
            }
            let base = m.clone();
            ui.toggle(
                "surface",
                g("gldf.mountings.surface_mounted", lang),
                ceiling.surface_mounted.is_some(),
            )
            .on_change(move |e, on, _| {
                let mut n = base.clone();
                let mut c = n.ceiling.clone().unwrap_or_default();
                c.surface_mounted = on.then_some(SurfaceMounted {});
                n.ceiling = Some(c);
                tidy(&mut n);
                set(e, i, n);
            });
            let base = m.clone();
            ui.toggle(
                "pendant",
                g("gldf.mountings.pendant", lang),
                ceiling.pendant.is_some(),
            )
            .on_change(move |e, on, _| {
                let mut n = base.clone();
                let mut c = n.ceiling.clone().unwrap_or_default();
                c.pendant = on.then_some(Pendant {
                    pendant_length: 1000,
                });
                n.ceiling = Some(c);
                tidy(&mut n);
                set(e, i, n);
            });
            if let Some(p) = &ceiling.pendant {
                let base = m.clone();
                ui.text(
                    "pendant_length",
                    g("gldf.mountings.length_mm", lang),
                    &mm(Some(p.pendant_length)),
                )
                .on_change(move |e, t, _| {
                    if let Some(v) = parse_number(t) {
                        let mut n = base.clone();
                        if let Some(p) = n.ceiling.as_mut().and_then(|c| c.pendant.as_mut()) {
                            p.pendant_length = v.round() as i32;
                        }
                        set(e, i, n);
                    }
                });
            }
        });

        ui.section("wall", g("gldf.mountings.wall", lang), |ui| {
            let base = m.clone();
            ui.toggle("on", g("gldf.mountings.wall", lang), wall.is_some())
                .on_change(move |e, on, _| {
                    let mut n = base.clone();
                    n.wall = on.then_some(Wall {
                        mounting_height: 2500,
                        recessed: None,
                        surface_mounted: Some(SurfaceMounted {}),
                    });
                    set(e, i, n);
                });
            if let Some(w) = &wall {
                let base = m.clone();
                ui.text(
                    "height",
                    g("gldf.mountings.mounting_height_mm", lang),
                    &mm(Some(w.mounting_height)),
                )
                .on_change(move |e, t, _| {
                    if let Some(v) = parse_number(t) {
                        let mut n = base.clone();
                        if let Some(w) = n.wall.as_mut() {
                            w.mounting_height = v.round() as i32;
                        }
                        set(e, i, n);
                    }
                });
                let base = m.clone();
                ui.toggle(
                    "recessed",
                    g("gldf.mountings.recessed", lang),
                    w.recessed.is_some(),
                )
                .on_change(move |e, on, _| {
                    let mut n = base.clone();
                    if let Some(w) = n.wall.as_mut() {
                        w.recessed = on.then(|| recessed(100));
                        w.surface_mounted = (!on).then_some(SurfaceMounted {});
                    }
                    set(e, i, n);
                });
                if let Some(r) = &w.recessed {
                    let base = m.clone();
                    ui.text(
                        "recessed_depth",
                        g("gldf.mountings.depth_mm", lang),
                        &mm(Some(r.recessed_depth)),
                    )
                    .on_change(move |e, t, _| {
                        if let Some(v) = parse_number(t) {
                            let mut n = base.clone();
                            if let Some(r) = n.wall.as_mut().and_then(|w| w.recessed.as_mut()) {
                                r.recessed_depth = v.round() as i32;
                            }
                            set(e, i, n);
                        }
                    });
                }
            }
        });

        ui.section("ground", g("gldf.mountings.ground", lang), |ui| {
            let base = m.clone();
            ui.toggle(
                "pole_top",
                g("gldf.mountings.pole_top", lang),
                ground.pole_top.is_some(),
            )
            .on_change(move |e, on, _| {
                let mut n = base.clone();
                let mut gr = n.ground.clone().unwrap_or_default();
                gr.pole_top = on.then_some(PoleTop {
                    pole_height: Some(6000),
                    pole_height_element: None,
                });
                n.ground = Some(gr);
                tidy(&mut n);
                set(e, i, n);
            });
            if let Some(p) = &ground.pole_top {
                let base = m.clone();
                ui.text(
                    "pole_height",
                    g("gldf.mountings.pole_height_mm", lang),
                    &mm(p.pole_height),
                )
                .on_change(move |e, t, _| {
                    let mut n = base.clone();
                    if let Some(p) = n.ground.as_mut().and_then(|g| g.pole_top.as_mut()) {
                        p.pole_height = parse_number(t).map(|v| v.round() as i32);
                    }
                    set(e, i, n);
                });
            }
            let base = m.clone();
            ui.toggle(
                "pole_integrated",
                g("gldf.mountings.pole_integrated", lang),
                ground.pole_integrated.is_some(),
            )
            .on_change(move |e, on, _| {
                let mut n = base.clone();
                let mut gr = n.ground.clone().unwrap_or_default();
                gr.pole_integrated = on.then_some(PoleIntegrated {
                    pole_height: Some(1000),
                    pole_height_element: None,
                });
                n.ground = Some(gr);
                tidy(&mut n);
                set(e, i, n);
            });
            if let Some(p) = &ground.pole_integrated {
                let base = m.clone();
                ui.text(
                    "pole_integrated_height",
                    g("gldf.mountings.pole_height_mm", lang),
                    &mm(p.pole_height),
                )
                .on_change(move |e, t, _| {
                    let mut n = base.clone();
                    if let Some(p) = n.ground.as_mut().and_then(|g| g.pole_integrated.as_mut()) {
                        p.pole_height = parse_number(t).map(|v| v.round() as i32);
                    }
                    set(e, i, n);
                });
            }
            let base = m.clone();
            ui.toggle(
                "surface",
                g("gldf.mountings.surface_mounted", lang),
                ground.surface_mounted.is_some(),
            )
            .on_change(move |e, on, _| {
                let mut n = base.clone();
                let mut gr = n.ground.clone().unwrap_or_default();
                gr.surface_mounted = on.then_some(SurfaceMounted {});
                n.ground = Some(gr);
                tidy(&mut n);
                set(e, i, n);
            });
            let base = m.clone();
            ui.toggle(
                "free_standing",
                g("gldf.mountings.free_standing", lang),
                ground.free_standing.is_some(),
            )
            .on_change(move |e, on, _| {
                let mut n = base.clone();
                let mut gr = n.ground.clone().unwrap_or_default();
                gr.free_standing = on.then_some(FreeStanding {});
                n.ground = Some(gr);
                tidy(&mut n);
                set(e, i, n);
            });
            let base = m.clone();
            ui.toggle(
                "recessed",
                g("gldf.mountings.recessed", lang),
                ground.recessed.is_some(),
            )
            .on_change(move |e, on, _| {
                let mut n = base.clone();
                let mut gr = n.ground.clone().unwrap_or_default();
                gr.recessed = on.then(|| recessed(100));
                n.ground = Some(gr);
                tidy(&mut n);
                set(e, i, n);
            });
            if let Some(r) = &ground.recessed {
                let base = m.clone();
                ui.text(
                    "recessed_depth",
                    g("gldf.mountings.depth_mm", lang),
                    &mm(Some(r.recessed_depth)),
                )
                .on_change(move |e, t, _| {
                    if let Some(v) = parse_number(t) {
                        let mut n = base.clone();
                        if let Some(r) = n.ground.as_mut().and_then(|g| g.recessed.as_mut()) {
                            r.recessed_depth = v.round() as i32;
                        }
                        set(e, i, n);
                    }
                });
            }
        });

        let base = m.clone();
        ui.toggle(
            "working_plane",
            g("gldf.mountings.working_plane", lang),
            m.working_plane.is_some(),
        )
        .help(g("gldf.mountings.working_plane_hint", lang))
        .on_change(move |e, on, _| {
            let mut n = base.clone();
            n.working_plane = on.then_some(WorkingPlane {
                free_standing: Some(FreeStanding {}),
            });
            set(e, i, n);
        });
    }

    pub(super) fn emergency_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        use gldf_rs::validation::xsd_enums::EMERGENCY_LIGHTING_TYPES;
        let lang = env.lang.as_str();
        let scope = self.scope_choice(ui, env);
        let emergency = {
            let doc = self.doc();
            attributes(&doc.state.product, Self::scope_index(&scope))
                .and_then(|a| a.emergency.clone())
                .unwrap_or_default()
        };
        ui.hint(g("gldf.emergency.description", lang)).id("about");
        let none = g("gldf.common.none", lang);
        let mut types = vec![Opt::new("", &none)];
        types.extend(EMERGENCY_LIGHTING_TYPES.iter().map(|t| Opt::new(*t, *t)));
        ui.choice(
            "type",
            g("gldf.emergency.title", lang),
            emergency
                .dedicated_emergency_lighting_type
                .as_deref()
                .unwrap_or(""),
            types,
        )
        .on_change(move |m, key, _| {
            m.apply(GldfAction::SetDedicatedEmergencyLightingType(
                scope,
                (!key.is_empty()).then(|| key.to_string()),
            ))
        });
        // the rated flux after so many hours in emergency mode
        let rows = emergency
            .duration_time_and_flux
            .map(|d| d.flux)
            .unwrap_or_default();
        ui.list("flux", |ui| {
            for (i, f) in rows.iter().enumerate() {
                ui.item(&format!("f{i}"), |ui| {
                    let (hours, flux) = (f.hours, f.value);
                    ui.text("hours", "h", &hours.to_string())
                        .on_change(move |m, t, _| {
                            if let Some(h) = parse_number(t) {
                                m.apply(GldfAction::UpdateEmergencyFlux {
                                    scope,
                                    index: i,
                                    hours: h.round() as i32,
                                    flux,
                                })
                            }
                        });
                    ui.text("lm", "lm", &flux.to_string())
                        .on_change(move |m, t, _| {
                            if let Some(v) = parse_number(t) {
                                m.apply(GldfAction::UpdateEmergencyFlux {
                                    scope,
                                    index: i,
                                    hours,
                                    flux: v.round() as i32,
                                })
                            }
                        });
                    ui.button("remove", g("gldf.common.remove", lang))
                        .on_press(move |m, _| {
                            m.apply(GldfAction::RemoveEmergencyFlux { scope, index: i })
                        });
                })
                .wrap();
            }
        })
        .fact("rows", rows.len());
        ui.button("add", g("gldf.common.add", lang))
            .on_press(move |m, _| m.apply(GldfAction::AddEmergencyFlux(scope)));
    }

    pub(super) fn sensors_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        use gldf_rs::validation::xsd_enums::{
            DETECTION_METHODS, DETECTOR_CHARACTERISTICS, DETECTOR_TYPES,
        };
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        let (sensors, files) = {
            let doc = self.doc();
            let gd = &doc.state.product.general_definitions;
            (
                gd.sensors
                    .as_ref()
                    .map(|s| s.sensor.clone())
                    .unwrap_or_default(),
                gd.files
                    .file
                    .iter()
                    .filter(|f| f.content_type.starts_with("sensor/"))
                    .map(|f| (f.id.clone(), f.file_name.clone()))
                    .collect::<Vec<_>>(),
            )
        };
        ui.hint(g("gldf.sensors.description", lang)).id("about");
        if sensors.is_empty() {
            ui.hint(g("gldf.sensors.empty", lang)).id("empty");
        }
        let none = g("gldf.sensors.sensor_file_none", lang);
        let mut file_opts = vec![Opt::new("", &none)];
        file_opts.extend(
            files
                .iter()
                .map(|(id, name)| Opt::new(id, format!("{name} ({id})"))),
        );
        let opts = |list: &[&str]| list.iter().map(|v| Opt::new(*v, *v)).collect::<Vec<_>>();
        ui.list("list", |ui| {
            for (i, s) in sensors.iter().enumerate() {
                ui.item(&format!("s_{}", key_part(&s.id)), |ui| {
                    id_field(ui, &s.id, lang, |old_id, new_id| GldfAction::RenameSensor {
                        old_id,
                        new_id,
                    });
                    let file = s
                        .sensor_file_reference
                        .as_ref()
                        .map(|r| r.file_id.clone())
                        .unwrap_or_default();
                    ui.choice(
                        "file",
                        g("gldf.sensors.sensor_file_label", lang),
                        &file,
                        file_opts.clone(),
                    )
                    .on_change(move |m, key, _| {
                        m.apply(GldfAction::SetSensorFileId {
                            index: i,
                            file_id: (!key.is_empty()).then(|| key.to_string()),
                        })
                    });
                    ui.hint(g("gldf.sensors.sensor_file_hint", lang))
                        .id("file_hint");
                    // the schema's limits: 4 types, 6 methods, 3 shapes
                    let over = |ui: &mut Ui<'_, Self>, id: &str, n: usize, max: usize| {
                        if n > max {
                            ui.notice(
                                id,
                                fill(
                                    &g("gldf.sensors.over_cap_warning", lang),
                                    &[("{count}", n.to_string()), ("{max}", max.to_string())],
                                ),
                            )
                            .tone(Tone::Warning);
                        }
                    };
                    let types = s
                        .detector_types
                        .as_ref()
                        .map(|d| d.detector_type.clone())
                        .unwrap_or_default();
                    ui.choice_multi(
                        "types",
                        g("gldf.sensors.detector_type", lang),
                        types.clone(),
                        opts(DETECTOR_TYPES),
                    )
                    .on_change_multi(move |m, keys, _| {
                        m.apply(GldfAction::SetSensorDetectorTypes {
                            index: i,
                            values: keys.to_vec(),
                        })
                    });
                    over(ui, "types_over", types.len(), 4);
                    ui.hint(g("gldf.sensors.detector_type_hint", lang))
                        .id("types_hint");
                    let methods = s
                        .detection_methods
                        .as_ref()
                        .map(|d| d.detection_method.clone())
                        .unwrap_or_default();
                    ui.choice_multi(
                        "methods",
                        g("gldf.sensors.detection_method", lang),
                        methods.clone(),
                        opts(DETECTION_METHODS),
                    )
                    .on_change_multi(move |m, keys, _| {
                        m.apply(GldfAction::SetSensorDetectionMethods {
                            index: i,
                            values: keys.to_vec(),
                        })
                    });
                    over(ui, "methods_over", methods.len(), 6);
                    ui.hint(g("gldf.sensors.detection_method_hint", lang))
                        .id("methods_hint");
                    let shapes = s
                        .detector_characteristics
                        .as_ref()
                        .map(|d| d.detector_characteristic.clone())
                        .unwrap_or_default();
                    ui.choice_multi(
                        "characteristics",
                        g("gldf.sensors.detector_characteristic", lang),
                        shapes.clone(),
                        opts(DETECTOR_CHARACTERISTICS),
                    )
                    .on_change_multi(move |m, keys, _| {
                        m.apply(GldfAction::SetSensorDetectorCharacteristics {
                            index: i,
                            values: keys.to_vec(),
                        })
                    });
                    over(ui, "characteristics_over", shapes.len(), 3);
                    ui.hint(g("gldf.sensors.detector_characteristic_hint", lang))
                        .id("characteristics_hint");
                    if !file.is_empty() {
                        self.sensor_panel(ui, "detection", &file, env);
                    }
                    ui.row(|ui| {
                        if !file.is_empty() {
                            let name = files
                                .iter()
                                .find(|(id, _)| *id == file)
                                .map(|(_, n)| n.clone())
                                .unwrap_or_default();
                            let fid = file.clone();
                            // the sensor in Candelabra's sensor tool
                            if crate::screens::has_route(env, "sensors") {
                                ui.button("open_in_app", &t.open_in_app)
                                    .on_press(move |m, cx| {
                                        let bytes = super::embedded(&m.doc().state, &fid).cloned();
                                        if let Some(bytes) = bytes {
                                            match cx.env.app.open_file(&name, &bytes) {
                                                Ok(_) => cx.effect(Effect::Navigate {
                                                    route: "sensors".into(),
                                                    link: Vec::new(),
                                                }),
                                                Err(e) => m.notice = Some((Tone::Error, e)),
                                            }
                                        }
                                    });
                            }
                        }
                        ui.button("remove", g("gldf.common.remove", lang))
                            .confirm(g("gldf.sensors.remove_confirm", lang))
                            .on_press(move |m, _| m.apply(GldfAction::RemoveSensor { index: i }));
                    })
                    .wrap()
                    .id("actions");
                })
                .vertical();
            }
        })
        .fact("sensors", sensors.len())
        .hook("gldf-sensors");
        ui.button("add", g("gldf.sensors.add", lang))
            .on_press(|m, _| m.apply(GldfAction::AddSensor));
    }

    pub(super) fn spectra_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let t = &env.locale.ui.gldf;
        let (spectra, sources, files, text_lang) = {
            let doc = self.doc();
            let gd = &doc.state.product.general_definitions;
            (
                gd.spectrums
                    .as_ref()
                    .map(|s| s.spectrum.clone())
                    .unwrap_or_default(),
                gd.light_sources.clone().unwrap_or_default(),
                gd.files
                    .file
                    .iter()
                    .map(|f| (f.id.clone(), f.file_name.clone()))
                    .collect::<Vec<_>>(),
                doc.state.active_language.clone(),
            )
        };
        ui.hint(g("gldf.spectra.description", lang)).id("about");
        if spectra.is_empty() {
            ui.hint(g("gldf.spectra.empty", lang)).id("empty");
        }
        ui.list("list", |ui| {
            for s in &spectra {
                ui.item(&format!("s_{}", key_part(&s.id)), |ui| {
                    let file = s
                        .spectrum_file_reference
                        .as_ref()
                        .map(|r| r.file_id.clone());
                    let name = file
                        .as_ref()
                        .and_then(|id| files.iter().find(|(f, _)| f == id))
                        .map(|(_, n)| n.clone())
                        .unwrap_or_default();
                    let points = if s.intensity.is_empty() {
                        name.clone()
                    } else {
                        format!("{} nm", s.intensity.len())
                    };
                    ui.label(format!("{} · {points}", s.id)).id("id");
                    match self.spectrum_of(s) {
                        Some(spd) => self.spectrum_panel(
                            ui,
                            "panel",
                            crate::ui::key_of(&(
                                &s.id,
                                spd.values.len(),
                                spd.values
                                    .iter()
                                    .map(|v| v.to_bits())
                                    .fold(0u64, |a, b| a.rotate_left(5) ^ b),
                            )),
                            &spd,
                            env,
                        ),
                        None => {
                            ui.hint(g("gldf.spectra.unusable", lang)).id("unusable");
                        }
                    }
                    if let Some(fid) = file {
                        // the spectrum on the luminaire in work (Spectral, Spectrum Lab …)
                        if crate::screens::has_route(env, "spectral") {
                            ui.button("attach", &t.open_in_app).on_press(move |m, cx| {
                                let bytes = super::embedded(&m.doc().state, &fid).cloned();
                                if let Some(bytes) = bytes {
                                    let text = String::from_utf8_lossy(&bytes).into_owned();
                                    match cx.env.app.attach_spectrum(&name, &text) {
                                        Ok(()) => cx.effect(Effect::Navigate {
                                            route: "spectral".into(),
                                            link: Vec::new(),
                                        }),
                                        Err(e) => m.notice = Some((Tone::Error, e)),
                                    }
                                }
                            });
                        }
                    }
                })
                .wrap();
            }
        })
        .fact("spectra", spectra.len())
        .hook("gldf-spectra");
        // which spectrum each light source has
        if spectra.is_empty()
            || sources.fixed_light_source.is_empty() && sources.changeable_light_source.is_empty()
        {
            return;
        }
        let none = g("gldf.common.none", lang);
        let mut opts = vec![Opt::new("", &none)];
        opts.extend(spectra.iter().map(|s| Opt::new(&s.id, &s.id)));
        let rows: Vec<(String, String, String)> = sources
            .fixed_light_source
            .iter()
            .map(|s| {
                (
                    s.id.clone(),
                    text_in(Some(&s.name), &text_lang),
                    s.spectrum_reference
                        .as_ref()
                        .map(|r| r.spectrum_id.clone())
                        .unwrap_or_default(),
                )
            })
            .chain(sources.changeable_light_source.iter().map(|s| {
                (
                    s.id.clone(),
                    text_in(Some(&s.name), &text_lang),
                    s.spectrum_reference
                        .as_ref()
                        .map(|r| r.spectrum_id.clone())
                        .unwrap_or_default(),
                )
            }))
            .collect();
        ui.section("sources", g("gldf.nav.light_sources", lang), |ui| {
            for (k, (id, name, chosen)) in rows.iter().enumerate() {
                let label = if name.is_empty() {
                    id.clone()
                } else {
                    format!("{name} ({id})")
                };
                let id = id.clone();
                ui.choice(&format!("ls{k}"), label, chosen, opts.clone())
                    .on_change(move |m, key, _| {
                        m.apply(GldfAction::SetLightSourceSpectrum {
                            light_source_id: id.clone(),
                            spectrum_id: (!key.is_empty()).then(|| key.to_string()),
                        })
                    });
            }
        });
    }
}

/// A ceiling or ground mounting without any kind is none.
fn tidy(m: &mut gldf_rs::gldf::Mountings) {
    if m.ceiling
        .as_ref()
        .is_some_and(|c| c.recessed.is_none() && c.surface_mounted.is_none() && c.pendant.is_none())
    {
        m.ceiling = None;
    }
    if m.ground.as_ref().is_some_and(|g| {
        g.pole_top.is_none()
            && g.pole_integrated.is_none()
            && g.free_standing.is_none()
            && g.surface_mounted.is_none()
            && g.recessed.is_none()
    }) {
        m.ground = None;
    }
}

/// A light source's colour information (CCT, CRI, CCT range, colour
/// tolerances, TLCI, melanopic factor), each its own reducer action.
pub(super) fn colour_fields(
    ui: &mut Ui<'_, GldfEditor>,
    source: &str,
    colour: &gldf_rs::gldf::general_definitions::lightsources::ColorInformation,
    env: &Env,
) {
    use gldf_rs::validation::xsd_enums::COLOR_TOLERANCES;
    let lang = env.lang.as_str();
    let t = &env.locale.ui.gldf;
    let whole = |v: Option<f64>| v.map(|v| v.round() as i32);
    let id = source.to_string();
    number_field(
        ui,
        "cct",
        t.cct.clone(),
        colour.correlated_color_temperature.map(f64::from),
        move |v| GldfAction::SetLightSourceCct {
            light_source_id: id.clone(),
            value: whole(v),
        },
    );
    let id = source.to_string();
    number_field(
        ui,
        "cri",
        t.cri.clone(),
        colour.color_rendering_index.map(f64::from),
        move |v| GldfAction::SetLightSourceCri {
            light_source_id: id.clone(),
            value: whole(v),
        },
    );
    let range = colour
        .color_temperature_adjusting_range
        .clone()
        .unwrap_or_default();
    let (lower, upper) = (range.lower, range.upper);
    let id = source.to_string();
    number_field(
        ui,
        "cct_from",
        t.cct_from.clone(),
        lower.map(f64::from),
        move |v| GldfAction::SetLightSourceCctRange {
            light_source_id: id.clone(),
            lower: whole(v),
            upper,
        },
    );
    let id = source.to_string();
    number_field(
        ui,
        "cct_to",
        t.cct_to.clone(),
        upper.map(f64::from),
        move |v| GldfAction::SetLightSourceCctRange {
            light_source_id: id.clone(),
            lower,
            upper: whole(v),
        },
    );
    let none = g("gldf.common.none", lang);
    let id = source.to_string();
    listed_field(
        ui,
        "tolerance_initial",
        t.tolerance_initial.clone(),
        colour.initial_color_tolerance.as_ref(),
        COLOR_TOLERANCES,
        &none,
        move |v| GldfAction::SetLightSourceInitialColorTolerance {
            light_source_id: id.clone(),
            value: v,
        },
    );
    let id = source.to_string();
    listed_field(
        ui,
        "tolerance_maintained",
        t.tolerance_maintained.clone(),
        colour.maintained_color_tolerance.as_ref(),
        COLOR_TOLERANCES,
        &none,
        move |v| GldfAction::SetLightSourceMaintainedColorTolerance {
            light_source_id: id.clone(),
            value: v,
        },
    );
    let id = source.to_string();
    number_field(
        ui,
        "tlci",
        t.tlci.clone(),
        colour.tlci.map(f64::from),
        move |v| GldfAction::SetLightSourceTlci {
            light_source_id: id.clone(),
            value: whole(v),
        },
    );
    let id = source.to_string();
    number_field(
        ui,
        "melanopic",
        t.melanopic.clone(),
        colour.melanopic_factor,
        move |v| GldfAction::SetLightSourceMelanopicFactor {
            light_source_id: id.clone(),
            value: v,
        },
    );
}

impl GldfEditor {
    /// The variants that have a 3D model, the one chosen drawn in its own
    /// housing colour (gldf.icu's 3D variant view, as a picture).
    fn variant_model(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let t = &env.locale.ui.gldf;
        let with_model: Vec<(usize, String, String)> = {
            let doc = self.doc();
            let p = &doc.state.product;
            let lang = doc.state.active_language.clone();
            let file_of = |geometry: &str| {
                p.general_definitions
                    .geometries
                    .as_ref()?
                    .model_geometry
                    .iter()
                    .find(|m| m.id == geometry)?
                    .geometry_file_reference
                    .first()
                    .map(|r| r.file_id.clone())
            };
            p.product_definitions
                .variants
                .as_ref()
                .map(|v| v.variant.as_slice())
                .unwrap_or_default()
                .iter()
                .enumerate()
                .filter_map(|(i, v)| {
                    let geometry = v.geometry.as_ref()?.model_geometry_reference.as_ref()?;
                    let file = file_of(&geometry.geometry_id)?;
                    let name = text_in(v.name.as_ref(), &lang);
                    Some((i, if name.is_empty() { v.id.clone() } else { name }, file))
                })
                .collect()
        };
        let Some(first) = with_model.first() else {
            return;
        };
        let shown = self
            .variant_3d
            .and_then(|i| with_model.iter().find(|(k, _, _)| *k == i))
            .unwrap_or(first)
            .clone();
        ui.section("model", &t.model_3d, |ui| {
            if with_model.len() > 1 {
                let options = with_model
                    .iter()
                    .map(|(i, name, _)| Opt::new(i.to_string(), name))
                    .collect();
                ui.choice(
                    "variant",
                    g("gldf.bevy.variant_picker_label", &env.lang),
                    &shown.0.to_string(),
                    options,
                )
                .on_change(|m, key, _| m.variant_3d = key.parse().ok());
            }
            self.l3d_picture_of(ui, "picture", &shown.2, Some(shown.0), env);
        })
        .collapsible();
    }
}

/// The light-emitting objects of a 3D model seen from above: each with its
/// name and the emitter bound to it (unbound ones dashed).
fn leo_plan(
    leos: &[gldf_rs::l3d_leo::LeoFootprint],
    bound: &[gldf_rs_editor::ModelEmitterBinding],
) -> String {
    // (a model's objects hang on joints the plan does not follow: where
    // they come to lie on one another, they are set side by side)
    let mut placed = leos.to_vec();
    let stacked = placed.iter().enumerate().any(|(i, a)| {
        placed[..i]
            .iter()
            .any(|b| (a.x - b.x).abs() < 0.001 && (a.y - b.y).abs() < 0.001)
    });
    if stacked {
        let step = placed
            .iter()
            .map(|l| {
                let (hx, hy) = l.half_extent();
                hx.max(hy) * 3.0
            })
            .fold(0.03, f64::max);
        for (i, l) in placed.iter_mut().enumerate() {
            l.x = (i as f64 * step) as f32;
            l.y = 0.0;
        }
    }
    let leos = &placed[..];
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for l in leos {
        let (hx, hy) = l.half_extent();
        let r = hx.hypot(hy);
        x0 = x0.min(l.x as f64 - r);
        x1 = x1.max(l.x as f64 + r);
        y0 = y0.min(l.y as f64 - r);
        y1 = y1.max(l.y as f64 + r);
    }
    let (w, h) = ((x1 - x0).max(0.02), (y1 - y0).max(0.02));
    let scale = (420.0 / w).min(180.0 / h);
    let (ox, oy) = (
        240.0 - (x0 + w / 2.0) * scale,
        120.0 + (y0 + h / 2.0) * scale,
    );
    let mut out = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 260" font-family="sans-serif" font-size="11">"##,
    );
    for l in leos {
        let emitter = bound
            .iter()
            .find(|b| b.external_name == l.part_name)
            .map(|b| b.emitter_id.as_str());
        let (fill, dash) = match emitter {
            Some(_) => ("#f5c542", ""),
            None => ("none", r#" stroke-dasharray="4 3""#),
        };
        let (cx, cy) = (ox + l.x as f64 * scale, oy - l.y as f64 * scale);
        let (hx, hy) = l.half_extent();
        let (hx, hy) = ((hx * scale).max(4.0), (hy * scale).max(4.0));
        let style = format!(
            r##"fill="{fill}" fill-opacity="0.55" stroke="#8a6d00" stroke-width="1.5"{dash}"##
        );
        match l.shape {
            gldf_rs::l3d_leo::LeoShape::Rectangle { .. } => out.push_str(&format!(
                r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" transform="rotate({:.1} {cx:.1} {cy:.1})" {style}/>"#,
                cx - hx,
                cy - hy,
                hx * 2.0,
                hy * 2.0,
                -l.rot_z_deg
            )),
            _ => out.push_str(&format!(
                r#"<ellipse cx="{cx:.1}" cy="{cy:.1}" rx="{hx:.1}" ry="{hy:.1}" {style}/>"#
            )),
        }
        let text = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;");
        out.push_str(&format!(
            r##"<text x="{cx:.1}" y="{:.1}" text-anchor="middle" fill="#888">{}</text>"##,
            cy + hy + 13.0,
            text(&match emitter {
                Some(e) => format!("{} → {e}", l.part_name),
                None => l.part_name.clone(),
            })
        ));
    }
    out.push_str("</svg>");
    out
}
