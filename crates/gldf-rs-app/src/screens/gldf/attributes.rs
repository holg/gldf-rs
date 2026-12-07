//! The properties a product has and a variant may state anew: electrical,
//! mechanical, applications and labels. A variant's page says what it
//! inherits from the product; the product's page ends with what all the
//! variants come to (one value, or which variant has which).

use std::collections::BTreeMap;

use gldf_rs::gldf::{DescriptiveAttributes, GldfProduct};
use gldf_rs::validation::xsd_enums::{
    APPLICATIONS, ELECTRICAL_SAFETY_CLASSES, IK_RATINGS, IP_CODES, LABELS, LIGHT_DISTRIBUTIONS,
    PRODUCT_FORMS,
};
use gldf_rs_editor::{GldfAction, Scope};

use super::pages::locale_field;
use super::{attributes, g, number_text, text_in, GldfEditor};
use crate::ui::{fill, parse_number, Column, Env, Opt, Row, Tone, Ui};

/// A field over the product and its variants: its name, what the product
/// says, what each variant says of its own.
type Across = (String, Option<String>, Vec<Option<String>>);

/// One of a list of values, each under a name of its own (or none); a value
/// the file has that the list has not is offered too, marked.
#[allow(clippy::too_many_arguments)]
fn chosen(
    ui: &mut Ui<'_, GldfEditor>,
    id: &str,
    label: String,
    value: Option<&String>,
    values: &[(String, String)],
    none: &str,
    help: Option<String>,
    make: impl Fn(Option<String>) -> GldfAction + Send + 'static,
) {
    let mut options = vec![Opt::new("", none)];
    options.extend(values.iter().map(|(k, name)| Opt::new(k, name)));
    if let Some(v) = value.filter(|v| !v.is_empty() && !values.iter().any(|(k, _)| k == *v)) {
        options.push(Opt::new(v, format!("{v} ⚠")));
    }
    let field = ui
        .choice(id, label, value.map_or("", |v| v.as_str()), options)
        .on_change(move |m, key, _| m.apply(make((!key.is_empty()).then(|| key.to_string()))));
    if let Some(help) = help {
        field.help(help);
    }
}

/// The schema's own values, named as they are.
fn plain(values: &[&str]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|v| (v.to_string(), v.to_string()))
        .collect()
}

fn safety_class_name(value: &str, lang: &str) -> String {
    let key = match value {
        "0" => "gldf.electrical.class_0",
        "I" => "gldf.electrical.class_i",
        "0I" => "gldf.electrical.class_0i",
        "II" => "gldf.electrical.class_ii",
        "III" => "gldf.electrical.class_iii",
        other => return other.to_string(),
    };
    g(key, lang)
}

/// What an empty field of a variant means: the product's value is taken.
fn inherited(scope: Scope, product: Option<String>, lang: &str) -> Option<String> {
    match (scope, product) {
        (Scope::Variant(_), Some(v)) if !v.is_empty() => {
            Some(g("gldf.electrical.inherits_fmt", lang).replace("{value}", &v))
        }
        _ => None,
    }
}

/// How the variants are called in a summary: product number, name or id.
fn variant_names(product: &GldfProduct, lang: &str) -> Vec<String> {
    product
        .product_definitions
        .variants
        .iter()
        .flat_map(|v| v.variant.iter())
        .map(|v| {
            [
                text_in(v.product_number.as_ref(), lang),
                text_in(v.name.as_ref(), lang),
            ]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| v.id.clone())
        })
        .collect()
}

/// One field of the product and of each variant.
fn across<T>(
    product: &GldfProduct,
    label: String,
    read: impl Fn(&DescriptiveAttributes) -> Option<T>,
    show: impl Fn(T) -> String,
) -> Across {
    let n = product
        .product_definitions
        .variants
        .as_ref()
        .map_or(0, |v| v.variant.len());
    (
        label,
        attributes(product, None).and_then(&read).map(&show),
        (0..n)
            .map(|i| attributes(product, Some(i)).and_then(&read).map(&show))
            .collect(),
    )
}

/// What the variants come to, field by field: the one value they share, or
/// each value with the variants that have it (a variant that says nothing
/// takes the product's).
fn summary(ui: &mut Ui<'_, GldfEditor>, lang: &str, names: &[String], fields: Vec<Across>) {
    if names.is_empty() {
        return;
    }
    let mut rows = Vec::new();
    let mut varying = 0;
    for (n, (label, product, variants)) in fields.into_iter().enumerate() {
        let mut by_value: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for (i, own) in variants.iter().enumerate() {
            if let Some(v) = own.clone().or_else(|| product.clone()) {
                by_value.entry(v).or_default().push(&names[i]);
            }
        }
        let row = match by_value.len() {
            0 => match product {
                Some(v) => Row::new(format!("f{n}"), vec![label, v]),
                None => continue,
            },
            1 => {
                let value = by_value.into_keys().next().unwrap_or_default();
                Row::new(format!("f{n}"), vec![label, value])
            }
            _ => {
                varying += 1;
                let text = by_value
                    .iter()
                    .map(|(v, who)| format!("{v}: {}", who.join(", ")))
                    .collect::<Vec<_>>()
                    .join("  ·  ");
                Row::new(
                    format!("f{n}"),
                    vec![
                        format!("{label} ({})", g("gldf.aggregate.varies", lang)),
                        text,
                    ],
                )
                .tone(Tone::Warning)
            }
        };
        rows.push(row);
    }
    if rows.is_empty() {
        return;
    }
    ui.section("summary", g("gldf.aggregate.title", lang), |ui| {
        ui.hint(g("gldf.aggregate.about", lang)).id("about");
        ui.table(
            "fields",
            vec![
                Column::new("field", g("gldf.aggregate.field", lang)),
                Column::new("value", g("gldf.common.value", lang)),
            ],
            rows,
        );
    })
    .fact("varying", varying);
}

impl GldfEditor {
    pub(super) fn electrical_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let scope = self.scope_choice(ui, env);
        let (e, base, product) = {
            let doc = self.doc();
            let p = &doc.state.product;
            (
                attributes(p, Self::scope_index(&scope))
                    .and_then(|a| a.electrical.clone())
                    .unwrap_or_default(),
                attributes(p, None)
                    .and_then(|a| a.electrical.clone())
                    .unwrap_or_default(),
                p.clone(),
            )
        };
        ui.hint(g("gldf.electrical.description", lang)).id("about");
        let none = g("gldf.common.none", lang);
        let or_none = |v: Option<String>| inherited(scope, v, lang).unwrap_or_else(|| none.clone());
        ui.grid(240.0, |ui| {
            let s = scope;
            let classes: Vec<(String, String)> = ELECTRICAL_SAFETY_CLASSES
                .iter()
                .map(|v| (v.to_string(), safety_class_name(v, lang)))
                .collect();
            chosen(
                ui,
                "safety_class",
                g("gldf.electrical.safety_class", lang),
                e.electrical_safety_class.as_ref(),
                &classes,
                &or_none(
                    base.electrical_safety_class
                        .as_deref()
                        .map(|v| safety_class_name(v, lang)),
                ),
                Some(g("gldf.electrical.safety_class_help", lang)),
                move |v| GldfAction::SetElectricalSafetyClass(s, v),
            );
            let s = scope;
            chosen(
                ui,
                "ip_code",
                g("gldf.electrical.ip_code", lang),
                e.ingress_protection_ip_code.as_ref(),
                &plain(IP_CODES),
                &or_none(base.ingress_protection_ip_code.clone()),
                Some(g("gldf.electrical.ip_code_help", lang)),
                move |v| GldfAction::SetIngressProtectionIPCode(s, v),
            );
            let s = scope;
            let ghost = inherited(scope, base.power_factor.map(|v| number_text(Some(v))), lang)
                .unwrap_or_else(|| g("gldf.electrical.power_factor_placeholder", lang));
            ui.text(
                "power_factor",
                g("gldf.electrical.power_factor", lang),
                &number_text(e.power_factor),
            )
            .placeholder(ghost)
            .help(g("gldf.electrical.power_factor_help", lang))
            .on_change(move |m, text, _| {
                let text = text.trim();
                if text.is_empty() {
                    m.apply(GldfAction::SetPowerFactor(s, None));
                } else if let Some(v) = parse_number(text).filter(|v| *v > 0.0 && *v <= 1.0) {
                    // a power factor is a ratio above 0, at most 1
                    m.apply(GldfAction::SetPowerFactor(s, Some(v)));
                }
            });
            let s = scope;
            let distributions: Vec<(String, String)> = LIGHT_DISTRIBUTIONS
                .iter()
                .map(|v| {
                    (
                        v.to_string(),
                        gldf_rs_i18n::light_distribution::display_label(v, lang),
                    )
                })
                .collect();
            chosen(
                ui,
                "light_distribution",
                g("gldf.electrical.light_distribution", lang),
                e.light_distribution.as_ref(),
                &distributions,
                &or_none(
                    base.light_distribution
                        .as_deref()
                        .map(|v| gldf_rs_i18n::light_distribution::display_label(v, lang)),
                ),
                Some(g("gldf.electrical.distribution_hint", lang)),
                move |v| GldfAction::SetLightDistribution(s, v),
            );
            let s = scope;
            let ghost = inherited(scope, base.switching_capacity.clone(), lang)
                .unwrap_or_else(|| g("gldf.electrical.switching_capacity_placeholder", lang));
            ui.text(
                "switching_capacity",
                g("gldf.electrical.switching_capacity", lang),
                e.switching_capacity.as_deref().unwrap_or(""),
            )
            .placeholder(ghost)
            .on_change(move |m, text, _| {
                let text = text.trim();
                m.apply(GldfAction::SetSwitchingCapacity(
                    s,
                    (!text.is_empty()).then(|| text.to_string()),
                ));
            });
        })
        .id("fields")
        .hook("gldf-electrical");
        let s = scope;
        ui.toggle(
            "clo",
            g("gldf.electrical.clo", lang),
            e.constant_light_output.unwrap_or(false),
        )
        .help(g("gldf.electrical.clo_help", lang))
        .on_change(move |m, on, _| m.apply(GldfAction::SetConstantLightOutput(s, Some(on))));
        if let (Scope::Variant(_), None, Some(on)) =
            (scope, e.constant_light_output, base.constant_light_output)
        {
            let word = g(
                if on {
                    "gldf.common.yes"
                } else {
                    "gldf.common.no"
                },
                lang,
            );
            ui.hint(g("gldf.electrical.inherits_fmt", lang).replace("{value}", &word))
                .id("clo_inherits");
        }

        let names = variant_names(&product, &self.doc().state.active_language);
        let el = |a: &DescriptiveAttributes| a.electrical.clone();
        summary(
            ui,
            lang,
            &names,
            vec![
                across(
                    &product,
                    g("gldf.electrical.safety_class", lang),
                    |a| el(a)?.electrical_safety_class,
                    |v| safety_class_name(&v, lang),
                ),
                across(
                    &product,
                    g("gldf.electrical.ip_code", lang),
                    |a| el(a)?.ingress_protection_ip_code,
                    |v| v,
                ),
                across(
                    &product,
                    g("gldf.electrical.power_factor", lang),
                    |a| el(a)?.power_factor,
                    |v| number_text(Some(v)),
                ),
                across(
                    &product,
                    g("gldf.electrical.light_distribution", lang),
                    |a| el(a)?.light_distribution,
                    |v| gldf_rs_i18n::light_distribution::display_label(&v, lang),
                ),
                across(
                    &product,
                    g("gldf.electrical.switching_capacity", lang),
                    |a| el(a)?.switching_capacity,
                    |v| v,
                ),
                across(
                    &product,
                    g("gldf.electrical.clo", lang),
                    |a| el(a)?.constant_light_output,
                    |on| {
                        g(
                            if on {
                                "gldf.common.yes"
                            } else {
                                "gldf.common.no"
                            },
                            lang,
                        )
                    },
                ),
            ],
        );
    }

    pub(super) fn mechanical_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let scope = self.scope_choice(ui, env);
        let (mech, base, product, text_lang) = {
            let doc = self.doc();
            let p = &doc.state.product;
            (
                attributes(p, Self::scope_index(&scope))
                    .and_then(|a| a.mechanical.clone())
                    .unwrap_or_default(),
                attributes(p, None)
                    .and_then(|a| a.mechanical.clone())
                    .unwrap_or_default(),
                p.clone(),
                doc.state.active_language.clone(),
            )
        };
        let size = mech.product_size.clone();
        let base_size = base.product_size.clone();
        ui.hint(g("gldf.mechanical.description", lang)).id("about");
        let none = g("gldf.common.none", lang);
        let or_none = |v: Option<String>| inherited(scope, v, lang).unwrap_or_else(|| none.clone());
        ui.grid(200.0, |ui| {
            let s = scope;
            chosen(
                ui,
                "ik",
                "IK".into(),
                mech.ik_rating.as_ref(),
                &plain(IK_RATINGS),
                &or_none(base.ik_rating.clone()),
                Some(g("gldf.mechanical.ik_help", lang)),
                move |v| GldfAction::SetMechanicalIKRating(s, v),
            );
            let s = scope;
            chosen(
                ui,
                "form",
                g("gldf.common.type", lang),
                mech.product_form.as_ref(),
                &plain(PRODUCT_FORMS),
                &or_none(base.product_form.clone()),
                None,
                move |v| GldfAction::SetMechanicalProductForm(s, v),
            );
            type Make = fn(Scope, Option<f64>) -> GldfAction;
            type Number<'a> = (&'a str, &'a str, Option<f64>, Option<f64>, Make);
            let numbers: [Number<'_>; 4] = [
                ("weight", "kg", mech.weight, base.weight, |s, v| {
                    GldfAction::SetMechanicalWeight(s, v)
                }),
                (
                    "length",
                    "L (mm)",
                    size.as_ref().map(|s| f64::from(s.length)),
                    base_size.as_ref().map(|s| f64::from(s.length)),
                    |s, v| GldfAction::SetMechanicalLength(s, v.map(|v| v.round() as i32)),
                ),
                (
                    "width",
                    "W (mm)",
                    size.as_ref().map(|s| f64::from(s.width)),
                    base_size.as_ref().map(|s| f64::from(s.width)),
                    |s, v| GldfAction::SetMechanicalWidth(s, v.map(|v| v.round() as i32)),
                ),
                (
                    "height",
                    "H (mm)",
                    size.as_ref().map(|s| f64::from(s.height)),
                    base_size.as_ref().map(|s| f64::from(s.height)),
                    |s, v| GldfAction::SetMechanicalHeight(s, v.map(|v| v.round() as i32)),
                ),
            ];
            for (id, label, value, product_value, make) in numbers {
                let s = scope;
                let ghost = inherited(scope, product_value.map(|v| number_text(Some(v))), lang)
                    .unwrap_or_default();
                ui.text(id, label, &number_text(value))
                    .placeholder(ghost)
                    .on_change(move |m, text, _| {
                        let text = text.trim();
                        if text.is_empty() {
                            m.apply(make(s, None));
                        } else if let Some(v) = parse_number(text) {
                            m.apply(make(s, Some(v)));
                        }
                    });
            }
        })
        .id("fields")
        .hook("gldf-mechanical");
        let s = scope;
        locale_field(
            ui,
            "sealing",
            g("gldf.mechanical.sealing_material", lang),
            mech.sealing_material.as_ref(),
            &text_lang,
            false,
            move |texts| GldfAction::SetMechanicalSealingMaterial(s, texts),
        );
        if let Some(text) = inherited(
            scope,
            mech.sealing_material
                .is_none()
                .then(|| text_in(base.sealing_material.as_ref(), &text_lang)),
            lang,
        ) {
            ui.hint(text).id("sealing_inherits");
        }

        let names = variant_names(&product, &text_lang);
        let me = |a: &DescriptiveAttributes| a.mechanical.clone();
        let l = text_lang.clone();
        summary(
            ui,
            lang,
            &names,
            vec![
                across(&product, "IK".into(), |a| me(a)?.ik_rating, |v| v),
                across(
                    &product,
                    g("gldf.common.type", lang),
                    |a| me(a)?.product_form,
                    |v| v,
                ),
                across(
                    &product,
                    "L × W × H (mm)".into(),
                    |a| me(a)?.product_size,
                    |s| format!("{} × {} × {}", s.length, s.width, s.height),
                ),
                across(
                    &product,
                    "kg".into(),
                    |a| me(a)?.weight,
                    |v| number_text(Some(v)),
                ),
                across(
                    &product,
                    g("gldf.mechanical.sealing_material", lang),
                    |a| {
                        Some(text_in(me(a)?.sealing_material.as_ref(), &l))
                            .filter(|s| !s.is_empty())
                    },
                    |v| v,
                ),
            ],
        );
    }

    pub(super) fn applications_page(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let scope = self.scope_choice(ui, env);
        let (own, base, product, text_lang) = {
            let doc = self.doc();
            let p = &doc.state.product;
            (
                attributes(p, Self::scope_index(&scope)).and_then(|a| a.marketing.clone()),
                attributes(p, None)
                    .and_then(|a| a.marketing.clone())
                    .unwrap_or_default(),
                p.clone(),
                doc.state.active_language.clone(),
            )
        };
        let variant = matches!(scope, Scope::Variant(_));
        let own = own.unwrap_or_default();
        let applications = own
            .applications
            .clone()
            .map(|a| a.application)
            .unwrap_or_default();
        let labels = own.labels.clone().map(|l| l.label).unwrap_or_default();
        let base_applications = base
            .applications
            .clone()
            .map(|a| a.application)
            .unwrap_or_default();
        let base_labels = base.labels.clone().map(|l| l.label).unwrap_or_default();
        let shown = |value: &str| gldf_rs_i18n::applications::display_label(value, lang);
        ui.hint(g("gldf.applications.description", lang))
            .id("about");

        // ── applications ────────────────────────────────────────────────
        ui.section("applications", g("gldf.applications.title", lang), |ui| {
            if variant && own.applications.is_none() && !base_applications.is_empty() {
                // a variant that names none takes the product's
                ui.notice(
                    "inherits",
                    format!(
                        "{}\n{}",
                        fill(
                            &g("gldf.applications.inheritance_banner", lang),
                            &[("{n}", base_applications.len().to_string())],
                        ),
                        base_applications
                            .iter()
                            .map(|a| shown(a))
                            .collect::<Vec<_>>()
                            .join(" · ")
                    ),
                );
            } else if applications.is_empty() {
                ui.hint(g("gldf.applications.empty_selection", lang))
                    .id("empty");
            }
            ui.list("list", |ui| {
                for (i, item) in applications.iter().enumerate() {
                    ui.item(&format!("i{i}"), |ui| {
                        ui.row(|ui| {
                            if APPLICATIONS.contains(&item.as_str()) {
                                ui.label(shown(item)).id("name");
                            } else {
                                // not one of the schema's areas
                                ui.label(format!("⚠ {item}")).id("name");
                            }
                            let s = scope;
                            ui.button("remove", g("gldf.common.remove", lang))
                                .on_press(move |m, _| m.apply(GldfAction::RemoveApplication(s, i)));
                        })
                        .id("line");
                    });
                }
            });
            if applications
                .iter()
                .any(|a| !APPLICATIONS.contains(&a.as_str()))
            {
                ui.hint(format!(
                    "⚠ {}",
                    g("gldf.labels.non_canonical_warning", lang)
                ))
                .id("not_listed");
            }
            // the schema's areas: ticked = the product (variant) has it
            ui.heading(g("gldf.applications.add", lang))
                .id("pick_title");
            ui.text(
                "filter",
                g("gldf.applications.filter", lang),
                &self.app_filter,
            )
            .on_change(|m, text, _| m.app_filter = text.to_string());
            let needle = self.app_filter.trim().to_lowercase();
            ui.list("pick", |ui| {
                for (n, area) in APPLICATIONS.iter().enumerate() {
                    let name = shown(area);
                    if !needle.is_empty()
                        && !area.to_lowercase().contains(&needle)
                        && !name.to_lowercase().contains(&needle)
                    {
                        continue;
                    }
                    let at = applications.iter().position(|a| a == area);
                    // an area under another is set in
                    let depth = area.matches(": ").count();
                    let leaf = name.rsplit(": ").next().unwrap_or(&name).to_string();
                    let label = format!("{}{leaf}", "    ".repeat(depth));
                    let (s, value) = (scope, area.to_string());
                    ui.item(&format!("a{n}"), |ui| {
                        ui.toggle("on", label, at.is_some())
                            .on_change(move |m, on, _| match (on, at) {
                                (true, None) => {
                                    m.apply(GldfAction::AddApplication(s, value.clone()))
                                }
                                (false, Some(i)) => m.apply(GldfAction::RemoveApplication(s, i)),
                                _ => {}
                            });
                    });
                }
            });
            // any other text (the schema will not take it; kept for files
            // that carry such)
            ui.row(|ui| {
                ui.text("new", g("gldf.common.value", lang), &self.new_application)
                    .on_change(|m, text, _| m.new_application = text.to_string());
                let s = scope;
                ui.button("add", g("gldf.common.add", lang))
                    .enabled(!self.new_application.trim().is_empty())
                    .on_press(move |m, _| {
                        let v = std::mem::take(&mut m.new_application);
                        m.apply(GldfAction::AddApplication(s, v.trim().to_string()));
                    });
            })
            .wrap()
            .id("add_row");
        })
        .fact("n", applications.len());

        // ── labels ──────────────────────────────────────────────────────
        ui.section("labels", g("gldf.labels.title", lang), |ui| {
            if variant && own.labels.is_none() && !base_labels.is_empty() {
                ui.notice(
                    "inherits",
                    format!(
                        "{}\n{}",
                        fill(
                            &g("gldf.labels.inheritance_hint", lang),
                            &[("{count}", base_labels.len().to_string())],
                        ),
                        base_labels.join(" · ")
                    ),
                );
            } else if labels.is_empty() {
                ui.hint(g("gldf.labels.no_labels", lang)).id("empty");
            }
            ui.list("list", |ui| {
                for (i, item) in labels.iter().enumerate() {
                    ui.item(&format!("i{i}"), |ui| {
                        ui.row(|ui| {
                            if LABELS.contains(&item.as_str()) {
                                ui.label(item).id("name");
                            } else {
                                ui.label(format!("⚠ {item}")).id("name");
                            }
                            let s = scope;
                            ui.button("remove", g("gldf.common.remove", lang))
                                .on_press(move |m, _| m.apply(GldfAction::RemoveLabel(s, i)));
                        })
                        .id("line");
                    });
                }
            });
            if labels.iter().any(|l| !LABELS.contains(&l.as_str())) {
                ui.hint(format!(
                    "⚠ {}",
                    g("gldf.labels.non_canonical_warning", lang)
                ))
                .id("not_listed");
            }
            let s = scope;
            let mut options = vec![Opt::new("", g("gldf.labels.add_canonical", lang))];
            options.extend(
                LABELS
                    .iter()
                    .filter(|l| !labels.iter().any(|i| i == *l))
                    .map(|l| Opt::new(*l, *l)),
            );
            ui.choice("new", g("gldf.common.add", lang), "", options)
                .on_change(move |m, key, _| {
                    if !key.is_empty() {
                        m.apply(GldfAction::AddLabel(s, key.to_string()));
                    }
                });
        })
        .fact("n", labels.len());

        // ── which variant has what ──────────────────────────────────────
        let names = variant_names(&product, &text_lang);
        if names.is_empty() {
            return;
        }
        let of_variant = |i: usize| attributes(&product, Some(i)).and_then(|a| a.marketing.clone());
        let mut rows = Vec::new();
        let where_is =
            |value: &str, base: &[String], own: &dyn Fn(usize) -> Option<Vec<String>>| -> String {
                let mut places = Vec::new();
                if base.iter().any(|b| b == value) {
                    places.push(g("gldf.scope.product", lang));
                }
                for (i, name) in names.iter().enumerate() {
                    if own(i).is_some_and(|list| list.iter().any(|v| v == value)) {
                        places.push(name.clone());
                    }
                }
                places.join(" · ")
            };
        let app_of = |i: usize| of_variant(i)?.applications.map(|a| a.application);
        let label_of = |i: usize| of_variant(i)?.labels.map(|l| l.label);
        let mut all_apps: Vec<String> = base_applications.clone();
        let mut all_labels: Vec<String> = base_labels.clone();
        for i in 0..names.len() {
            for a in app_of(i).unwrap_or_default() {
                if !all_apps.contains(&a) {
                    all_apps.push(a);
                }
            }
            for l in label_of(i).unwrap_or_default() {
                if !all_labels.contains(&l) {
                    all_labels.push(l);
                }
            }
        }
        for (n, a) in all_apps.iter().enumerate() {
            rows.push(Row::new(
                format!("a{n}"),
                vec![shown(a), where_is(a, &base_applications, &app_of)],
            ));
        }
        for (n, l) in all_labels.iter().enumerate() {
            rows.push(Row::new(
                format!("l{n}"),
                vec![l.clone(), where_is(l, &base_labels, &label_of)],
            ));
        }
        if !rows.is_empty() {
            ui.section("summary", g("gldf.aggregate.title", lang), |ui| {
                ui.table(
                    "where",
                    vec![
                        Column::new("what", g("gldf.common.value", lang)),
                        Column::new("where", g("gldf.aggregate.where", lang)),
                    ],
                    rows,
                );
            });
        }
    }
}
