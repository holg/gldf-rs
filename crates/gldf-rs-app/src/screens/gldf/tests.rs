//! The GLDF editor on the app's luminaire: made, edited page by page
//! through gldf-rs-editor's reducer, saved, opened again.

use super::*;
use crate::app::AppCtx;
use crate::ui::{Session, UiEvent, Value};

fn editor(app: &AppCtx) -> Session<GldfEditor> {
    Session::<GldfEditor>::open(Env::new("en").in_app(app), &Vec::new())
}

fn with_road() -> AppCtx {
    let app = AppCtx::new();
    app.set_luminaire(crate::demo::luminaire("road-luminaire").unwrap());
    app
}

fn set(s: &mut Session<GldfEditor>, node: &str, text: &str) {
    s.dispatch(UiEvent::change(node, Value::Text(text.into())));
}

fn tab(s: &mut Session<GldfEditor>, page: &str) {
    s.dispatch(UiEvent::change("page", Value::Text(page.into())));
    assert_eq!(s.model().page, page);
}

#[test]
fn a_product_from_the_luminaire_in_work() {
    let app = with_road();
    let mut s = editor(&app);
    assert!(s.table().get("nothing").is_some());
    s.dispatch(UiEvent::press("new_from"));
    assert!(s.model().doc().open, "{:?}", s.model().notice);
    let n = |s: &Session<GldfEditor>, id: &str| s.table().get(id).unwrap().facts["n"].clone();
    assert_eq!(n(&s, "page/photometries"), "1");
    assert_eq!(n(&s, "page/variants"), "1");
    assert!(
        s.table().problems().is_empty(),
        "{:?}",
        s.table().problems()
    );

    // the header and the product's texts
    tab(&mut s, "header");
    set(&mut s, "page/author", "Ada");
    assert_eq!(s.model().doc().state.product.header.author, "Ada");
    tab(&mut s, "identity");
    set(&mut s, "page/name", "Road, in German too");
    s.dispatch(UiEvent::change("language", Value::Text("de".into())));
    set(&mut s, "page/name", "Straße");
    let name = s
        .model()
        .doc()
        .state
        .product
        .product_definitions
        .product_meta_data
        .clone();
    let name = name.unwrap().name.unwrap();
    assert_eq!(text_in(Some(&name), "en"), "Road, in German too");
    assert_eq!(text_in(Some(&name), "de"), "Straße");
    s.dispatch(UiEvent::change("language", Value::Text("en".into())));

    // variants: one more, duplicated, a GTIN
    tab(&mut s, "variants");
    set(&mut s, "page/new_name", "Second");
    s.dispatch(UiEvent::press("page/add"));
    let count = |s: &Session<GldfEditor>| {
        s.model()
            .doc()
            .state
            .product
            .product_definitions
            .variants
            .as_ref()
            .map_or(0, |v| v.variant.len())
    };
    assert_eq!(count(&s), 2, "{:?}", s.model().notice);
    assert!(
        s.table().problems().is_empty(),
        "{:?}",
        s.table().problems()
    );

    // the electrical properties of the product
    tab(&mut s, "electrical");
    set(&mut s, "page/ip_code", "IP66");
    set(&mut s, "page/power_factor", "0,95");
    let e = attributes(&s.model().doc().state.product, None)
        .and_then(|a| a.electrical.clone())
        .unwrap();
    assert_eq!(e.ingress_protection_ip_code.as_deref(), Some("IP66"));
    assert_eq!(e.power_factor, Some(0.95));

    // a housing colour: RAL 9016, "traffic white"
    tab(&mut s, "marketing");
    s.dispatch(UiEvent::press("page/colours/add"));
    set(&mut s, "page/colours/c0/ral", "9016");
    set(&mut s, "page/colours/c0/name", "traffic white");
    let colours = attributes(&s.model().doc().state.product, None)
        .and_then(|a| a.marketing.clone())
        .and_then(|m| m.housing_colors)
        .map(|h| h.housing_color)
        .unwrap_or_default();
    assert_eq!(colours.len(), 1, "{:?}", s.model().notice);
    assert_eq!(colours[0].ral, Some(9016));
    assert_eq!(text_in(Some(&colours[0].locale), "en"), "traffic white");

    // a cuboid, given to the first variant with the emitter it carries
    tab(&mut s, "geometry");
    s.dispatch(UiEvent::press("page/simple/add_cuboid"));
    let simple = s
        .model()
        .doc()
        .state
        .product
        .general_definitions
        .geometries
        .as_ref()
        .map(|g| g.simple_geometry.clone())
        .unwrap_or_default();
    assert_eq!(simple.len(), 1, "{:?}", s.model().notice);
    let key = format!("s:{}", simple[0].id);
    let item = s
        .table()
        .nodes
        .iter()
        .find(|n| n.id.starts_with("page/variants/v_") && n.id.ends_with("/geometry"))
        .map(|n| n.id.clone())
        .expect("a variant's geometry choice");
    s.dispatch(UiEvent::change(&item, Value::Text(key)));
    let bound = s
        .model()
        .doc()
        .state
        .product
        .product_definitions
        .variants
        .as_ref()
        .unwrap()
        .variant[0]
        .geometry
        .clone()
        .and_then(|g| g.simple_geometry_reference);
    assert_eq!(bound.map(|b| b.geometry_id), Some(simple[0].id.clone()));

    // labels from the schema's list
    tab(&mut s, "applications");
    s.dispatch(UiEvent::change("page/labels/new", Value::Text("CE".into())));
    let labels = attributes(&s.model().doc().state.product, None)
        .and_then(|a| a.marketing.clone())
        .and_then(|m| m.labels)
        .map(|l| l.label)
        .unwrap_or_default();
    assert_eq!(labels, vec!["CE".to_string()]);

    // the first variant: recessed in the ceiling, 100 mm deep
    tab(&mut s, "mountings");
    s.dispatch(UiEvent::change("page/scope", Value::Text("v0".into())));
    s.dispatch(UiEvent::change("page/ceiling/recessed", Value::Bool(true)));
    let mountings = s
        .model()
        .doc()
        .state
        .product
        .product_definitions
        .variants
        .as_ref()
        .unwrap()
        .variant[0]
        .mountings
        .clone()
        .expect("mountings");
    assert_eq!(
        mountings
            .ceiling
            .and_then(|c| c.recessed)
            .map(|r| r.recessed_depth),
        Some(100)
    );
    s.dispatch(UiEvent::change("page/scope", Value::Text("product".into())));

    // emergency: a dedicated type and 3 h at 120 lm
    tab(&mut s, "emergency");
    s.dispatch(UiEvent::press("page/add"));
    set(&mut s, "page/flux/f0/hours", "3");
    set(&mut s, "page/flux/f0/lm", "120");
    let rows = attributes(&s.model().doc().state.product, None)
        .and_then(|a| a.emergency.clone())
        .and_then(|e| e.duration_time_and_flux)
        .map(|d| d.flux)
        .unwrap_or_default();
    assert_eq!(
        rows.iter().map(|f| (f.hours, f.value)).collect::<Vec<_>>(),
        vec![(3, 120)]
    );

    // a sensor: a presence detector
    tab(&mut s, "sensors");
    s.dispatch(UiEvent::press("page/add"));
    let item = s
        .table()
        .nodes
        .iter()
        .find(|n| n.id.starts_with("page/list/s_") && n.id.ends_with("/types"))
        .map(|n| n.id.clone())
        .expect("the sensor's detector types");
    s.dispatch(UiEvent::change(
        &item,
        Value::List(vec!["Presence Detector".into()]),
    ));
    let sensors = s
        .model()
        .doc()
        .state
        .product
        .general_definitions
        .sensors
        .clone()
        .unwrap()
        .sensor;
    assert_eq!(
        sensors[0]
            .detector_types
            .as_ref()
            .map(|d| d.detector_type.clone()),
        Some(vec!["Presence Detector".to_string()])
    );

    // every page draws without problems
    for (page, _) in PAGES {
        tab(&mut s, page);
        assert!(
            s.table().problems().is_empty(),
            "{page}: {:?}",
            s.table().problems()
        );
    }

    // saved, and opened again as it was
    s.take_effects();
    s.dispatch(UiEvent::press("save"));
    let effects = s.take_effects();
    let Some(Effect::SaveFile { resource, name, .. }) = effects.first() else {
        panic!("{effects:?}")
    };
    assert!(name.ends_with(".gldf"), "{name}");
    let Some(Resource::Bytes { bytes, .. }) = s.resource(resource) else {
        panic!("no bytes")
    };
    let mut again = GldfEditor::alone();
    let env = Env::new("en").in_app(&app);
    let mut cx_session = Session::with_model(env, GldfEditor::alone());
    let _ = &mut cx_session;
    let editable = gldf_rs::EditableGldf::from_buf(bytes.clone()).unwrap();
    again.apply(GldfAction::LoadWithFiles {
        product: editable.product,
        embedded_files: editable.embedded_files,
    });
    assert_eq!(again.doc().state.product.header.author, "Ada");
    assert_eq!(
        again
            .doc()
            .state
            .product
            .product_definitions
            .variants
            .as_ref()
            .map(|v| v.variant.len()),
        Some(2)
    );
}

#[test]
fn files_go_where_they_belong() {
    let app = with_road();
    let mut ed = GldfEditor::alone();
    ed.apply(GldfAction::Reset);
    ed.doc().open = true;
    let road = include_bytes!("../../../samples/road_luminaire.ldt").to_vec();
    ed.add_file("road.ldt", road);
    let doc = ed.doc();
    let gd = &doc.state.product.general_definitions;
    assert_eq!(
        gd.photometries.as_ref().map(|p| p.photometry.len()),
        Some(1)
    );
    assert!(gd
        .files
        .file
        .iter()
        .any(|f| f.content_type.starts_with("ldc/")));
    drop(doc);
    // a picture becomes the product's picture
    let png = include_bytes!("../../../tests/data/chart.png").to_vec();
    ed.add_file("photo.png", png);
    let pictures = ed
        .doc()
        .state
        .product
        .product_definitions
        .product_meta_data
        .as_ref()
        .and_then(|m| m.pictures.clone())
        .map_or(0, |p| p.image.len());
    assert_eq!(pictures, 1, "{:?}", ed.notice);
    // one GLDF per app: another editor of the same app sees it
    let mut s = editor(&app);
    s.dispatch(UiEvent::press("new_from"));
    let other = editor(&app);
    assert!(other.model().doc().open);
}

#[test]
fn checked_against_the_schema() {
    let app = with_road();
    let mut s = editor(&app);
    s.dispatch(UiEvent::press("new_from"));
    tab(&mut s, "validation");
    let report = s
        .model()
        .report
        .clone()
        .expect("checked when the page is shown");
    // the counts or "no issues" are shown, by the same numbers
    match s.table().get("page/clean") {
        Some(_) => assert!(report.2.is_clean()),
        None => {
            let n = |id: &str| {
                s.table().get(id).unwrap().facts["n"]
                    .parse::<usize>()
                    .unwrap()
            };
            assert_eq!(n("page/errors"), report.2.errors.len());
            assert_eq!(n("page/xsd"), report.2.xsd.len());
        }
    }
    // the other schema: checked again
    s.dispatch(UiEvent::change("page/schema", Value::Text("rc3".into())));
    assert!(s.model().report.as_ref().unwrap().1);
    assert!(
        s.table().problems().is_empty(),
        "{:?}",
        s.table().problems()
    );
}

#[test]
fn every_language() {
    let app = with_road();
    for lang in ["en", "de", "fr", "es", "it", "ru", "pt-BR", "zh"] {
        let mut s = Session::<GldfEditor>::open(Env::new(lang).in_app(&app), &Vec::new());
        s.dispatch(UiEvent::press("new_from"));
        for (page, _) in PAGES {
            tab(&mut s, page);
            assert!(s.table().problems().is_empty(), "{lang} {page}");
        }
    }
}

/// The app opens a .gldf: the GLDF editor gets the document, the first
/// variant's photometry becomes the luminaire in work, its 3D model the
/// body.
#[test]
fn a_gldf_opened_by_the_app() {
    let app = AppCtx::new();
    let road = include_bytes!("../../../samples/road_luminaire.ldt");
    let bytes = crate::gldf_export::luminaire_gldf("road_luminaire.ldt", road).unwrap();
    let opened = app.open_file("road.gldf", &bytes).expect("opened");
    assert_eq!(opened, crate::app::Opened::Luminaire);
    let l = app.luminaire().unwrap();
    assert_eq!(l.ldt.luminous_flux().round(), 33200.0);
    assert!(l.body.is_none(), "no 3D model in this one");
    let env = Env::new("en").in_app(&app);
    assert!(doc_of(&env).lock().unwrap().open);

    // a GLDF with an L3D model (the workspace's test data, when it is there:
    // the published crate comes without)
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data");
    let Ok(entries) = std::fs::read_dir(dir) else {
        eprintln!("skipped: no {dir}");
        return;
    };
    let mut with_body = 0;
    for e in entries.flatten() {
        let path = e.path();
        if path.extension().is_none_or(|x| x != "gldf") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let app = AppCtx::new();
        // (a product without photometry opens too, with no luminaire in work)
        if app.open_file(&name, &bytes).is_ok() && app.luminaire().is_some_and(|l| l.body.is_some())
        {
            with_body += 1;
        }
    }
    eprintln!("{with_body} GLDFs of the test data open with a body");
    assert!(with_body > 0, "some test GLDF has a 3D model");
}

/// The id of the one node whose id starts with `prefix` and ends with `suffix`.
fn node(s: &Session<GldfEditor>, prefix: &str, suffix: &str) -> String {
    s.table()
        .nodes
        .iter()
        .find(|n| n.id.starts_with(prefix) && n.id.ends_with(suffix))
        .map(|n| n.id.clone())
        .unwrap_or_else(|| panic!("no node {prefix}…{suffix}"))
}

#[test]
fn control_gear_equipment_properties_and_links() {
    let app = with_road();
    let mut s = editor(&app);
    s.dispatch(UiEvent::press("new_from"));
    let product = |s: &Session<GldfEditor>| s.model().doc().state.product.clone();

    // a control gear: values, then a new id
    tab(&mut s, "controlgear");
    s.dispatch(UiEvent::press("page/add"));
    let voltage = node(&s, "page/list/g_", "/voltage");
    set(&mut s, &voltage, "230");
    let dimmable = node(&s, "page/list/g_", "/dimmable");
    s.dispatch(UiEvent::change(&dimmable, Value::Bool(true)));
    let gear = product(&s)
        .general_definitions
        .control_gears
        .unwrap()
        .control_gear[0]
        .clone();
    assert_eq!(gear.nominal_voltage.unwrap().fixed_voltage, Some(230.0));
    assert_eq!(gear.dimmable, Some(true));
    let id = node(&s, "page/list/g_", "/id");
    set(&mut s, &id, "driver-1");
    let gears = product(&s).general_definitions.control_gears.unwrap();
    assert_eq!(gears.control_gear[0].id, "driver-1");
    assert_eq!(
        gears.control_gear[0].dimmable,
        Some(true),
        "kept on renaming"
    );

    // the emitter's light emitter uses it
    tab(&mut s, "emitters");
    let choice = node(&s, "page/list/e_", "/gear");
    s.dispatch(UiEvent::change(&choice, Value::Text("driver-1".into())));
    let emitters = product(&s).general_definitions.emitters.unwrap();
    let bound = emitters.emitter[0].fixed_light_emitter[0]
        .control_gear_reference
        .clone()
        .map(|r| r.control_gear_id);
    assert_eq!(bound.as_deref(), Some("driver-1"));

    // an equipment of a changeable light source (the schema's rule) and
    // the control gear
    tab(&mut s, "sources");
    set(&mut s, "page/new_name", "LED module");
    s.dispatch(UiEvent::press("page/add_changeable"));
    let source_id = product(&s)
        .general_definitions
        .light_sources
        .unwrap()
        .changeable_light_source[0]
        .id
        .clone();
    tab(&mut s, "equipment");
    s.dispatch(UiEvent::press("page/add"));
    let source = node(&s, "page/list/e_", "/source");
    s.dispatch(UiEvent::change(&source, Value::Text(source_id.clone())));
    let gear = node(&s, "page/list/e_", "/gear");
    s.dispatch(UiEvent::change(&gear, Value::Text("driver-1".into())));
    let power = node(&s, "page/list/e_", "/power");
    set(&mut s, &power, "45,5");
    let e = product(&s)
        .general_definitions
        .equipments
        .unwrap()
        .equipment[0]
        .clone();
    assert_eq!(e.rated_input_power, 45.5, "{:?}", s.model().notice);
    assert_eq!(
        e.light_source_reference
            .map(|r| r.changeable_light_source_id),
        Some(source_id)
    );
    assert_eq!(
        e.control_gear_reference
            .map(|r| r.control_gear_id)
            .as_deref(),
        Some("driver-1")
    );

    // a custom property of the product
    tab(&mut s, "custom");
    s.dispatch(UiEvent::press("page/add"));
    set(&mut s, "page/list/p0/source", "DIN 5032");
    set(&mut s, "page/list/p0/value", "42");
    let props = attributes(&product(&s), None)
        .and_then(|a| a.custom_properties.clone())
        .unwrap()
        .property;
    assert_eq!(
        (props[0].property_source.as_str(), props[0].value.as_str()),
        ("DIN 5032", "42")
    );

    // the light source's colour information
    tab(&mut s, "sources");
    let from = node(&s, "page/fixed/s_", "/cct_from");
    set(&mut s, &from, "2700");
    let to = node(&s, "page/fixed/s_", "/cct_to");
    set(&mut s, &to, "6500");
    let melanopic = node(&s, "page/fixed/s_", "/melanopic");
    set(&mut s, &melanopic, "0,62");
    let colour = product(&s)
        .general_definitions
        .light_sources
        .unwrap()
        .fixed_light_source[0]
        .color_information
        .clone()
        .unwrap();
    let range = colour.color_temperature_adjusting_range.unwrap();
    assert_eq!((range.lower, range.upper), (Some(2700), Some(6500)));
    assert_eq!(colour.melanopic_factor, Some(0.62));

    // what refers to what: the equipment is used by nothing
    tab(&mut s, "linkage");
    let links = s.table().get("page/links").unwrap();
    assert_eq!(links.facts["missing"], "0", "every reference resolves");
    assert!(
        links.facts["unused"].parse::<usize>().unwrap() >= 1,
        "the equipment"
    );

    // statistics and the raw model
    tab(&mut s, "statistics");
    let n = |s: &Session<GldfEditor>, id: &str| s.table().get(id).unwrap().facts["n"].clone();
    assert_eq!(n(&s, "page/gears"), "1");
    assert_eq!(n(&s, "page/equipment"), "1");
    assert_eq!(n(&s, "page/variants"), "1");
    tab(&mut s, "raw");
    let chars: usize = s.table().get("page/text").unwrap().facts["chars"]
        .parse()
        .unwrap();
    assert!(chars > 500);
    s.dispatch(UiEvent::change("page/format", Value::Text("xml".into())));
    assert!(s.model().raw_xml);
    s.dispatch(UiEvent::press("page/save_raw"));
    let saved = s.take_effects();
    assert!(
        saved
            .iter()
            .any(|e| matches!(e, Effect::SaveFile { name, .. } if name == "product.xml")),
        "{saved:?}"
    );
    let Some(Resource::Bytes { bytes: xml, .. }) = s.resource("page/raw_file") else {
        panic!("the file")
    };
    assert!(String::from_utf8_lossy(&xml).contains("driver-1"));
    assert!(
        s.table().problems().is_empty(),
        "{:?}",
        s.table().problems()
    );

    // all of it survives saving and opening again
    s.dispatch(UiEvent::press("save"));
    let Some(Resource::Bytes { bytes, .. }) = s.resource("gldf") else {
        panic!("the saved product")
    };
    let back = gldf_rs::EditableGldf::from_buf(bytes).unwrap();
    let gd = &back.product.general_definitions;
    assert_eq!(
        gd.control_gears.as_ref().unwrap().control_gear[0].id,
        "driver-1"
    );
    assert_eq!(
        gd.equipments.as_ref().unwrap().equipment[0].rated_input_power,
        45.5
    );
}

#[test]
fn the_3d_model_and_the_file_viewer() {
    // a GLDF with an L3D model (gldf-rs's test data, when the checkout is there)
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../gldf-rs/tests/data/alurays-3000mm.gldf"
    );
    let Ok(bytes) = std::fs::read(path) else {
        eprintln!("skipped: no {path}");
        return;
    };
    let app = AppCtx::new();
    app.open_file("alurays-3000mm.gldf", &bytes)
        .expect("opened");
    let mut s = editor(&app);
    assert!(s.model().doc().open);

    tab(&mut s, "geometry");
    let picture = s
        .table()
        .get("page/models/picture")
        .expect("the model's picture");
    assert!(picture.facts["triangles"].parse::<usize>().unwrap() > 1000);
    let Some(Resource::Bytes { bytes: png, .. }) = s.resource("page/models/picture") else {
        panic!("drawn")
    };
    assert!(png.starts_with(b"\x89PNG"));
    // turned by a drag
    let before = s.model().l3d_view;
    for (phase, x, y) in [
        (crate::ui::PointerPhase::Down, 100.0, 100.0),
        (crate::ui::PointerPhase::Move, 180.0, 60.0),
        (crate::ui::PointerPhase::Up, 180.0, 60.0),
    ] {
        s.dispatch(UiEvent::new(
            "page/models/picture",
            crate::ui::EventKind::Pointer {
                phase,
                x,
                y,
                px_per_unit: 1.0,
                button: 0,
                mods: 0,
            },
        ));
    }
    let after = s.model().l3d_view;
    assert!((after.azimuth - (before.azimuth + 40.0).rem_euclid(360.0)).abs() < 1e-3);
    assert!((after.elevation - (before.elevation - 16.0)).abs() < 1e-3);
    s.dispatch(UiEvent::press("page/models/picture_front"));
    assert_eq!(s.model().l3d_view.azimuth, 0.0);

    // the Variants page: the variant's model, in its housing colour
    tab(&mut s, "variants");
    let picture = |s: &Session<GldfEditor>| {
        let Some(Resource::Bytes { bytes, .. }) = s.resource("page/model/picture") else {
            panic!("the variant's model")
        };
        let img = image::load_from_memory(&bytes).unwrap().to_rgba8();
        // the mean colour of what is drawn
        let (mut r, mut g, mut n) = (0u64, 0u64, 0u64);
        for p in img.pixels().filter(|p| p[3] == 255) {
            r += u64::from(p[0]);
            g += u64::from(p[1]);
            n += 1;
        }
        (r / n.max(1), g / n.max(1))
    };
    let (r0, g0) = picture(&s);
    tab(&mut s, "marketing");
    s.dispatch(UiEvent::change("page/scope", Value::Text("v0".into())));
    assert_eq!(s.model().scope, Some(0));
    s.dispatch(UiEvent::press("page/colours/add"));
    set(&mut s, "page/colours/c0/ral", "3020");
    tab(&mut s, "variants");
    let (r1, g1) = picture(&s);
    assert!(
        r1 > g1 + 30 && (r1 as i64 - g1 as i64) > (r0 as i64 - g0 as i64) + 30,
        "{r0},{g0} → {r1},{g1}"
    );

    // the File Viewer shows each file by what it is
    tab(&mut s, "viewer");
    let files: Vec<(String, String)> = s
        .model()
        .doc()
        .state
        .product
        .general_definitions
        .files
        .file
        .iter()
        .map(|f| (f.id.clone(), f.content_type.clone()))
        .collect();
    for (id, kind) in &files {
        s.dispatch(UiEvent::change("page/file", Value::Text(id.clone())));
        let shown = if kind.starts_with("geo") {
            "page/model"
        } else if kind.starts_with("ldc") {
            "page/diagram/svg"
        } else if kind.starts_with("image") {
            "page/picture"
        } else {
            continue;
        };
        assert!(s.table().get(shown).is_some(), "{id} ({kind}): no {shown}");
        assert!(
            s.table().problems().is_empty(),
            "{:?}",
            s.table().problems()
        );
    }
}

/// Every file a press saves can be fetched by the name the effect gives.
fn saved(s: &mut Session<GldfEditor>, button: &str) -> (String, Vec<u8>) {
    s.take_effects();
    s.dispatch(UiEvent::press(button));
    let effects = s.take_effects();
    let Some(Effect::SaveFile { name, resource, .. }) = effects
        .iter()
        .find(|e| matches!(e, Effect::SaveFile { .. }))
        .cloned()
    else {
        panic!("{button}: {effects:?}")
    };
    let bytes = match s.resource(&resource) {
        Some(Resource::Bytes { bytes, .. }) => bytes,
        Some(Resource::Text { text, .. }) => text.into_bytes(),
        other => panic!("{button}: resource {resource} is {other:?}"),
    };
    (name, bytes)
}

#[test]
fn exports_of_the_product() {
    let app = with_road();
    let mut s = editor(&app);
    s.dispatch(UiEvent::press("new_from"));

    // the raw model and the export page's files
    tab(&mut s, "raw");
    let (name, json) = saved(&mut s, "page/save_raw");
    assert_eq!(name, "product.json");
    assert!(json.starts_with(b"{"));
    tab(&mut s, "export");
    assert!(s.table().get("page/dialux_check").is_some());
    s.dispatch(UiEvent::change("page/dialux", Value::Bool(true)));
    s.dispatch(UiEvent::change("page/tm33", Value::Bool(true)));
    let (name, gldf) = saved(&mut s, "page/save");
    assert!(name.ends_with(".gldf"), "{name}");
    let back = gldf_rs::EditableGldf::from_buf(gldf).expect("a GLDF again");
    assert!(!back.product.general_definitions.files.file.is_empty());
    let (name, ifc) = saved(&mut s, "page/ifc");
    assert!(name.ends_with(".ifc"), "{name}");
    assert!(
        String::from_utf8_lossy(&ifc).starts_with("ISO-10303-21"),
        "{}",
        String::from_utf8_lossy(&ifc[..60.min(ifc.len())])
    );

    // a light source's photometry as LDT and IES
    tab(&mut s, "sources");
    let button = node(&s, "page/fixed/s_", "/export_ldt");
    let (name, ldt) = saved(&mut s, &button);
    assert!(name.ends_with(".ldt"), "{name}");
    let ldt = String::from_utf8_lossy(&ldt).to_string();
    assert!(
        eulumdat::Eulumdat::parse(&ldt).is_ok(),
        "{}",
        &ldt[..80.min(ldt.len())]
    );
    let button = node(&s, "page/fixed/s_", "/export_ies");
    let (_, ies) = saved(&mut s, &button);
    assert!(String::from_utf8_lossy(&ies).starts_with("IES"));
    assert!(
        s.table().problems().is_empty(),
        "{:?}",
        s.table().problems()
    );
}

#[test]
fn a_product_from_the_builder() {
    let app = with_road();
    let mut s = editor(&app);
    s.dispatch(UiEvent::press("builder"));
    assert!(s.model().builder.is_some());
    assert!(
        s.table().get("b_photometry/photometry_file").is_some(),
        "the luminaire in work"
    );
    set(&mut s, "b_header/author", "Ada");
    set(&mut s, "b_variant/variant", "Road 33");
    s.dispatch(UiEvent::change(
        "b_mounting/mounting",
        Value::Text("ceiling/pendant".into()),
    ));
    set(&mut s, "b_mounting/pendant", "500");
    s.dispatch(UiEvent::change("b_driver/driver", Value::Bool(true)));
    set(&mut s, "b_driver/driver_name", "Driver 1");
    s.dispatch(UiEvent::change("b_driver/dimmable", Value::Bool(true)));
    // an emergency photometry, as a picked file brings it
    let projector = include_bytes!("../../../samples/projector.ldt").to_vec();
    s.update(|m, _| m.builder_file(builder::Slot::Emergency, "projector.ldt".into(), projector));
    assert!(s.table().get("b_more/emergency_file").is_some());
    assert!(
        s.table().problems().is_empty(),
        "{:?}",
        s.table().problems()
    );

    s.dispatch(UiEvent::press("make"));
    assert!(s.model().builder.is_none());
    let doc = s.model().doc().state.clone();
    let gd = &doc.product.general_definitions;
    assert_eq!(
        gd.photometries.as_ref().map_or(0, |p| p.photometry.len()),
        2,
        "main and emergency"
    );
    assert_eq!(gd.emitters.as_ref().map_or(0, |e| e.emitter.len()), 1);
    assert_eq!(
        gd.control_gears
            .as_ref()
            .map_or(0, |c| c.control_gear.len()),
        1
    );
    assert_eq!(doc.product.header.author, "Ada");
    let variants = doc
        .product
        .product_definitions
        .variants
        .clone()
        .unwrap()
        .variant;
    assert_eq!(text_in(variants[0].name.as_ref(), "en"), "Road 33");
    let pendant = variants[0]
        .mountings
        .as_ref()
        .and_then(|m| m.ceiling.as_ref())
        .and_then(|c| c.pendant.as_ref())
        .map(|p| p.pendant_length);
    assert_eq!(pendant, Some(500));
    // as gldf.icu checks it: no errors against the rc-4 schema
    tab(&mut s, "validation");
    let report = &s.model().report.as_ref().unwrap().2;
    let errors: Vec<_> = report
        .errors
        .iter()
        .chain(report.xsd.iter())
        .map(|r| format!("{}: {}", r.location, r.message))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn emitters_of_every_kind_and_a_product_series() {
    let app = with_road();
    let mut s = editor(&app);
    s.dispatch(UiEvent::press("new_from"));
    let emitters = |s: &Session<GldfEditor>| {
        s.model()
            .doc()
            .state
            .product
            .general_definitions
            .emitters
            .clone()
            .unwrap()
            .emitter
    };
    tab(&mut s, "emitters");
    // a changeable light emitter beside the fixed one
    let add = node(&s, "page/list/e_", "/add_changeable");
    s.dispatch(UiEvent::press(&add));
    assert_eq!(
        emitters(&s)[0].changeable_light_emitter.len(),
        1,
        "{:?}",
        s.model().notice
    );
    // the fixed one can go now: the emitter keeps the changeable one
    let remove = node(&s, "page/list/e_", "/remove_child");
    s.dispatch(UiEvent::press(&remove));
    assert!(emitters(&s)[0].fixed_light_emitter.is_empty());
    // the emitter renamed
    let id = node(&s, "page/list/e_", "/id");
    set(&mut s, &id, "main");
    assert_eq!(emitters(&s)[0].id, "main");
    // a new emitter of the changeable kind
    set(&mut s, "page/new_name", "Lamp slot");
    set(&mut s, "page/new_kind", "changeable");
    s.dispatch(UiEvent::press("page/add"));
    assert_eq!(emitters(&s).len(), 2);
    assert_eq!(emitters(&s)[1].changeable_light_emitter.len(), 1);
    assert!(
        s.table().problems().is_empty(),
        "{:?}",
        s.table().problems()
    );

    // the variant's product series, by its name
    tab(&mut s, "variants");
    let series = node(&s, "page/list/v_", "/series");
    set(&mut s, &series, "Road Line");
    let variant = s
        .model()
        .doc()
        .state
        .product
        .product_definitions
        .variants
        .clone()
        .unwrap()
        .variant[0]
        .clone();
    let serie = variant.product_series.unwrap().product_serie[0].clone();
    assert_eq!(serie.id, "road-line");
    assert_eq!(text_in(serie.name.as_ref(), "en"), "Road Line");
}

/// The node ids under `prefix` (what a failing test shows).
fn ids(s: &Session<GldfEditor>, prefix: &str) -> Vec<String> {
    let (nodes, _) = s
        .table()
        .diff(&crate::ui::Table::new(Default::default(), Vec::new()));
    nodes
        .iter()
        .map(|n| n.id.to_string())
        .filter(|id| id.starts_with(prefix))
        .collect()
}

#[test]
fn light_sources_all_fields_ids_channels_and_exports() {
    let app = with_road();
    let mut s = editor(&app);
    s.dispatch(UiEvent::press("new_from"));
    tab(&mut s, "sources");
    let first = |s: &Session<GldfEditor>| {
        s.model()
            .doc()
            .state
            .product
            .general_definitions
            .light_sources
            .clone()
            .unwrap()
    };
    let id = first(&s).fixed_light_source[0].id.clone();
    let at = format!("page/fixed/s_{}", key_part(&id));
    assert!(
        s.table().get(&format!("{at}/manufacturer")).is_some(),
        "{:?}",
        ids(&s, "page/fixed")
    );

    // fields the reducer has no action of their own for
    set(&mut s, &format!("{at}/manufacturer"), "Lumen Works");
    set(&mut s, &format!("{at}/gtin"), "4006381333931");
    set(&mut s, &format!("{at}/power"), "42,5");
    set(&mut s, &format!("{at}/voltage"), "230");
    set(&mut s, &format!("{at}/lifetime"), "50000");
    set(&mut s, &format!("{at}/description"), "A board of LEDs");
    s.dispatch(UiEvent::change(format!("{at}/zhaga"), Value::Bool(true)));
    let src = first(&s).fixed_light_source[0].clone();
    assert_eq!(src.manufacturer.as_deref(), Some("Lumen Works"));
    assert_eq!(src.gtin.as_deref(), Some("4006381333931"));
    assert_eq!(src.rated_input_power, Some(42.5));
    assert_eq!(src.rated_input_voltage.unwrap().fixed_voltage, Some(230.0));
    assert_eq!(src.light_source_maintenance.unwrap().lifetime, Some(50000));
    assert_eq!(text_in(src.description.as_ref(), "en"), "A board of LEDs");
    assert_eq!(src.zhaga_standard, Some(true));
    // an emptied field is no longer given
    set(&mut s, &format!("{at}/gtin"), "");
    assert_eq!(first(&s).fixed_light_source[0].gtin, None);

    // the id: what refers to it follows
    set(&mut s, &format!("{at}/id"), "led-board");
    assert_eq!(first(&s).fixed_light_source[0].id, "led-board");
    let refs: Vec<String> = s
        .model()
        .doc()
        .state
        .product
        .general_definitions
        .emitters
        .clone()
        .unwrap()
        .emitter
        .iter()
        .flat_map(|e| e.fixed_light_emitter.clone())
        .filter_map(|f| f.light_source_reference.fixed_light_source_id)
        .collect();
    assert!(refs.iter().all(|r| r == "led-board"), "{refs:?}");

    // exports: a file, or a remark on the page and no file
    s.take_effects();
    s.dispatch(UiEvent::press("page/fixed/s_led-board/export_ldt"));
    let fx = s.take_effects();
    let Some(Effect::SaveFile { name, resource, .. }) = fx.first() else {
        panic!("{fx:?} {:?}", s.model().notice)
    };
    assert!(name.ends_with(".ldt"));
    let Some(Resource::Bytes { bytes, .. }) = s.resource(resource) else {
        panic!("no file")
    };
    assert!(bytes.len() > 200);
    s.dispatch(UiEvent::press("page/fixed/s_led-board/export_ifc"));
    let fx = s.take_effects();
    assert!(
        matches!(fx.first(), Some(Effect::SaveFile { name, .. }) if name.ends_with(".ifc")),
        "{fx:?} {:?}",
        s.model().notice
    );

    // a changeable source and its photometry
    set(&mut s, "page/new_name", "Retrofit lamp");
    s.dispatch(UiEvent::press("page/add_changeable"));
    let cid = first(&s).changeable_light_source[0].id.clone();
    let cat = format!("page/changeable/c_{}", key_part(&cid));
    // it has no photometry yet: the export says so and saves nothing
    s.take_effects();
    s.dispatch(UiEvent::press(format!("{cat}/export_ldt")));
    assert!(s.take_effects().is_empty());
    assert!(s.model().notice.is_some());
    set(&mut s, &format!("{cat}/socket"), "E27");
    let photometry = s
        .model()
        .doc()
        .state
        .product
        .general_definitions
        .photometries
        .clone()
        .unwrap()
        .photometry[0]
        .id
        .clone();
    set(&mut s, &format!("{cat}/photometry"), &photometry);
    let c = first(&s).changeable_light_source[0].clone();
    assert_eq!(c.socket.as_deref(), Some("E27"));
    assert_eq!(c.photometry_reference.unwrap().photometry_id, photometry);

    // a multi-channel source
    set(&mut s, "page/new_name", "Tunable white");
    s.dispatch(UiEvent::press("page/add_multi"));
    let m = first(&s).multi_channel_light_source[0].clone();
    let mat = format!("page/multi/m_{}", key_part(&m.id));
    set(&mut s, &format!("{mat}/power"), "30");
    set(&mut s, &format!("{mat}/manufacturer"), "Lumen Works");
    let m = first(&s).multi_channel_light_source[0].clone();
    assert_eq!(m.rated_input_power, 30.0);
    assert_eq!(m.manufacturer.as_deref(), Some("Lumen Works"));
    assert!(
        s.table().problems().is_empty(),
        "{:?}",
        s.table().problems()
    );
}

/// A sample product opened in the editor.
fn sample(name: &str) -> (AppCtx, Session<GldfEditor>) {
    let path = format!("{}/../../tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let app = AppCtx::new();
    let mut s = editor(&app);
    s.dispatch(UiEvent::new(
        "open",
        crate::ui::EventKind::File {
            token: "t".into(),
            name: name.into(),
            size: bytes.len() as u64,
        },
    ));
    s.take_effects();
    s.give("file:t", bytes);
    assert!(s.model().doc().open, "{:?}", s.model().notice);
    (app, s)
}

#[test]
fn what_gldf_icu_showed_of_a_full_product() {
    let (_app, mut s) = sample("full_demo.gldf");
    let product = |s: &Session<GldfEditor>| s.model().doc().state.product.clone();
    let clean = |s: &Session<GldfEditor>, at: &str| {
        assert!(
            s.table().problems().is_empty(),
            "{at}: {:?}",
            s.table().problems()
        )
    };

    // photometry: the file's own values stand grey in the empty fields and
    // one press takes them
    tab(&mut s, "photometry");
    clean(&s, "photometry");
    let p0 = product(&s)
        .general_definitions
        .photometries
        .unwrap()
        .photometry[0]
        .clone();
    let at = format!("page/list/p_{}", key_part(&p0.id));
    assert!(
        s.table().get(&format!("{at}/diagram/svg")).is_some(),
        "{:?}",
        ids(&s, &at)
    );
    s.dispatch(UiEvent::change(
        format!("{at}/diagram/kind"),
        Value::Text("heatmap".into()),
    ));
    assert_eq!(s.model().diagram, "heatmap");
    let Some(Resource::Text { text, .. }) = s.resource(&format!("{at}/diagram/svg")) else {
        panic!("the diagram")
    };
    assert!(text.contains("<svg"));
    set(&mut s, &format!("{at}/lor"), "");
    set(&mut s, &format!("{at}/ugr_x"), "");
    s.dispatch(UiEvent::press(format!("{at}/fill_calc")));
    let d = product(&s)
        .general_definitions
        .photometries
        .unwrap()
        .photometry[0]
        .descriptive_photometry
        .clone()
        .unwrap();
    let lor = d.light_output_ratio.expect("LOR from the file");
    assert!(lor > 0.0 && lor <= 1.0, "a fraction: {lor}");
    set(&mut s, &format!("{at}/ugr_y"), "18,5");
    let d = product(&s)
        .general_definitions
        .photometries
        .unwrap()
        .photometry[0]
        .descriptive_photometry
        .clone()
        .unwrap();
    assert_eq!(d.ugr4_h8_h705020_lq.unwrap().y, Some(18.5));
    set(&mut s, &format!("{at}/id"), "photometry-main");
    assert_eq!(
        product(&s)
            .general_definitions
            .photometries
            .unwrap()
            .photometry[0]
            .id,
        "photometry-main"
    );

    // a file's entry: its id (the bytes follow), name and content type
    tab(&mut s, "files");
    clean(&s, "files");
    let f0 = product(&s).general_definitions.files.file[0].clone();
    let at = format!("page/list/f_{}", key_part(&f0.id));
    let embedded_before = embedded(&s.model().doc().state, &f0.id).map(Vec::len);
    set(&mut s, &format!("{at}/id"), "first-file");
    assert_eq!(
        product(&s).general_definitions.files.file[0].id,
        "first-file"
    );
    assert_eq!(
        embedded(&s.model().doc().state, "first-file").map(Vec::len),
        embedded_before
    );
    set(&mut s, "page/list/f_first-file/name", "renamed.bin");
    assert_eq!(
        product(&s).general_definitions.files.file[0].file_name,
        "renamed.bin"
    );

    // the pages that draw
    for page in [
        "sources",
        "sensors",
        "spectra",
        "viewer",
        "linkage",
        "statistics",
        "raw",
        "header",
        "identity",
    ] {
        tab(&mut s, page);
        clean(&s, page);
    }
    tab(&mut s, "raw");
    let Some(Resource::Bytes { bytes, .. }) = s.resource("page/raw_file") else {
        panic!("the raw file: {:?}", ids(&s, "page"))
    };
    assert!(
        String::from_utf8_lossy(&bytes).contains("\n  "),
        "pretty JSON"
    );

    // a row of the linkage map leads to its page
    tab(&mut s, "linkage");
    s.dispatch(UiEvent::new(
        "page/links",
        crate::ui::EventKind::Select {
            keys: vec!["file:first-file".into()],
        },
    ));
    assert_eq!(s.model().page, "viewer");
    assert_eq!(s.model().viewer_file, "first-file");
}

#[test]
fn names_in_other_languages_and_a_links_attributes_stay() {
    let app = with_road();
    let mut s = editor(&app);
    s.dispatch(UiEvent::press("new_from"));
    tab(&mut s, "marketing");
    let marketing = |s: &Session<GldfEditor>| {
        s.model()
            .doc()
            .state
            .product
            .product_definitions
            .product_meta_data
            .clone()
            .unwrap()
            .descriptive_attributes
            .unwrap()
            .marketing
            .unwrap()
    };
    // a colour: its RAL number names it; the name in a second language
    // leaves the first alone
    s.dispatch(UiEvent::press("page/colours/add"));
    set(&mut s, "page/colours/c0/ral", "9005");
    let c = marketing(&s).housing_colors.unwrap().housing_color[0].clone();
    assert_eq!(c.ral, Some(9005));
    assert_eq!(text_in(Some(&c.locale), "en"), "Jet black");
    s.dispatch(UiEvent::change("language", Value::Text("de".into())));
    set(&mut s, "page/colours/c0/name", "Tiefschwarz");
    let c = marketing(&s).housing_colors.unwrap().housing_color[0].clone();
    assert_eq!(text_in(Some(&c.locale), "en"), "Jet black");
    assert_eq!(text_in(Some(&c.locale), "de"), "Tiefschwarz");
    // a colour's name gives its number
    set(&mut s, "page/colours/c0/name", "Verkehrsrot");
    assert_eq!(
        marketing(&s).housing_colors.unwrap().housing_color[0].ral,
        Some(3020)
    );

    // a market
    s.dispatch(UiEvent::press("page/markets/add"));
    set(&mut s, "page/markets/m0/region", "Europa");
    s.dispatch(UiEvent::change("language", Value::Text("en".into())));
    set(&mut s, "page/markets/m0/region", "Europe");
    let r = marketing(&s).markets.unwrap().region[0].clone();
    assert_eq!(text_in(Some(&r), "de"), "Europa");
    assert_eq!(text_in(Some(&r), "en"), "Europe");

    // a link: what it is for stays when its address changes
    s.dispatch(UiEvent::press("page/links/add"));
    set(
        &mut s,
        "page/links/h0/href",
        "https://example.com/sheet.pdf",
    );
    set(&mut s, "page/links/h0/region", "Europe");
    set(&mut s, "page/links/h0/country", "DE");
    set(&mut s, "page/links/h0/language", "de");
    set(&mut s, "page/links/h0/text", "Datenblatt");
    set(
        &mut s,
        "page/links/h0/href",
        "https://example.com/datenblatt.pdf",
    );
    let h = marketing(&s).hyperlinks.unwrap().hyperlink[0].clone();
    assert_eq!(h.href, "https://example.com/datenblatt.pdf");
    assert_eq!(h.region.as_deref(), Some("Europe"));
    assert_eq!(h.country_code.as_deref(), Some("DE"));
    assert_eq!(h.language.as_deref(), Some("de"));
    assert_eq!(h.value, "Datenblatt");
    s.take_effects();
    s.dispatch(UiEvent::press("page/links/h0/open"));
    assert!(matches!(
        s.take_effects().first(),
        Some(Effect::OpenUrl { .. })
    ));
    assert!(
        s.table().problems().is_empty(),
        "{:?}",
        s.table().problems()
    );
}

#[test]
fn a_variant_inherits_and_the_variants_are_summed_up() {
    let app = with_road();
    let mut s = editor(&app);
    s.dispatch(UiEvent::press("new_from"));
    tab(&mut s, "variants");
    set(&mut s, "page/new_name", "Second");
    s.dispatch(UiEvent::press("page/add"));
    let product = |s: &Session<GldfEditor>| s.model().doc().state.product.clone();
    assert_eq!(
        product(&s)
            .product_definitions
            .variants
            .unwrap()
            .variant
            .len(),
        2,
        "{:?}",
        ids(&s, "page").iter().take(30).collect::<Vec<_>>()
    );

    // the product's values; a light distribution is one of the schema's
    tab(&mut s, "electrical");
    set(&mut s, "page/ip_code", "IP65");
    set(&mut s, "page/light_distribution", "Direct");
    set(&mut s, "page/power_factor", "1,4"); // no power factor: not taken
    set(&mut s, "page/power_factor", "0,95");
    let e = attributes(&product(&s), None)
        .unwrap()
        .electrical
        .clone()
        .unwrap();
    assert_eq!(e.ingress_protection_ip_code.as_deref(), Some("IP65"));
    assert_eq!(e.light_distribution.as_deref(), Some("Direct"));
    assert_eq!(e.power_factor, Some(0.95));

    // a variant: the empty choice says what it takes from the product
    s.dispatch(UiEvent::change("page/scope", Value::Text("v1".into())));
    let node = serde_json::to_string(s.table().get("page/ip_code").unwrap()).unwrap();
    assert!(node.contains("inherits: IP65"), "{node}");
    set(&mut s, "page/ip_code", "IP20");
    s.dispatch(UiEvent::change("page/scope", Value::Text("product".into())));
    let summary = s.table().get("page/summary").expect("the summary");
    assert_eq!(summary.facts["varying"], "1");
    let rows = serde_json::to_string(s.table().get("page/summary/fields").unwrap()).unwrap();
    assert!(rows.contains("IP20") && rows.contains("IP65"), "{rows}");

    // mechanical: a sealing material in the texts' language
    tab(&mut s, "mechanical");
    set(&mut s, "page/sealing", "Silicone");
    let m = attributes(&product(&s), None)
        .unwrap()
        .mechanical
        .clone()
        .unwrap();
    assert_eq!(text_in(m.sealing_material.as_ref(), "en"), "Silicone");

    // applications: the schema's areas, ticked and narrowed
    tab(&mut s, "applications");
    set(&mut s, "page/applications/filter", "office");
    let offered = ids(&s, "page/applications/pick/");
    assert!(
        !offered.is_empty() && offered.len() < 40,
        "{}",
        offered.len()
    );
    let first = offered
        .iter()
        .find(|id| id.ends_with("/on"))
        .unwrap()
        .clone();
    s.dispatch(UiEvent::change(first.clone(), Value::Bool(true)));
    let apps = |s: &Session<GldfEditor>| {
        attributes(&product(s), None)
            .and_then(|a| a.marketing.clone())
            .and_then(|m| m.applications)
            .map(|a| a.application)
            .unwrap_or_default()
    };
    assert_eq!(apps(&s).len(), 1);
    assert!(apps(&s)[0].to_lowercase().contains("office"));
    s.dispatch(UiEvent::change(first, Value::Bool(false)));
    assert!(apps(&s).is_empty());
    assert!(
        s.table().problems().is_empty(),
        "{:?}",
        s.table().problems()
    );
}

#[test]
fn a_variant_says_what_it_lights_with_and_gives_the_file() {
    let app = with_road();
    let mut s = editor(&app);
    s.dispatch(UiEvent::press("new_from"));
    tab(&mut s, "variants");
    let variant = |s: &Session<GldfEditor>| {
        s.model()
            .doc()
            .state
            .product
            .product_definitions
            .variants
            .clone()
            .unwrap()
            .variant[0]
            .clone()
    };
    let at = format!("page/list/v_{}", key_part(&variant(&s).id));
    set(&mut s, &format!("{at}/sort_order"), "3");
    set(
        &mut s,
        &format!("{at}/tender_text"),
        "Road luminaire, 4000 K",
    );
    assert_eq!(variant(&s).sort_order, Some(3));
    assert_eq!(
        text_in(variant(&s).tender_text.as_ref(), "en"),
        "Road luminaire, 4000 K"
    );

    // two series, the second with an id of its own
    set(&mut s, &format!("{at}/series"), "Road Line");
    s.dispatch(UiEvent::press(format!("{at}/add_series")));
    set(&mut s, &format!("{at}/series_list/ps1/id"), "road-pro");
    set(&mut s, &format!("{at}/series_list/ps1/name"), "Road Pro");
    let series = variant(&s).product_series.unwrap().product_serie;
    assert_eq!(series.len(), 2);
    assert_eq!(series[1].id, "road-pro");
    assert_eq!(text_in(series[1].name.as_ref(), "en"), "Road Pro");

    // what it lights with (its emitter bound first), and the file in
    // another format
    let emitter = s
        .model()
        .doc()
        .state
        .product
        .general_definitions
        .emitters
        .clone()
        .unwrap()
        .emitter[0]
        .id
        .clone();
    s.dispatch(UiEvent::change(
        format!("{at}/emitters"),
        Value::List(vec![emitter]),
    ));
    assert_eq!(
        s.table()
            .get(&format!("{at}/light"))
            .unwrap_or_else(|| panic!("{:?} {:?}", ids(&s, &at), variant(&s).geometry))
            .facts["n"],
        "1",
        "{:?}",
        ids(&s, &at)
    );
    s.dispatch(UiEvent::change(
        format!("{at}/format"),
        Value::Text("ies".into()),
    ));
    s.take_effects();
    s.dispatch(UiEvent::press(format!("{at}/light/p0/download")));
    let fx = s.take_effects();
    let Some(Effect::SaveFile { name, resource, .. }) = fx.first() else {
        panic!("{fx:?} {:?}", s.model().notice)
    };
    assert!(name.ends_with(".ies"), "{name}");
    let Some(Resource::Bytes { bytes, .. }) = s.resource(resource) else {
        panic!("no file")
    };
    assert!(String::from_utf8_lossy(&bytes).starts_with("IES"));

    // an emitter with a name, of a kind chosen first
    tab(&mut s, "emitters");
    set(&mut s, "page/new_name", "Uplight");
    s.dispatch(UiEvent::press("page/add"));
    let emitters = s
        .model()
        .doc()
        .state
        .product
        .general_definitions
        .emitters
        .clone()
        .unwrap()
        .emitter;
    assert_eq!(emitters.len(), 2);
    assert_eq!(
        text_in(emitters[1].fixed_light_emitter[0].name.as_ref(), "en"),
        "Uplight"
    );
    assert!(
        s.table().problems().is_empty(),
        "{:?}",
        s.table().problems()
    );
}

#[test]
fn a_light_emitting_object_is_bound_unbound_and_given_an_emitter() {
    let variants = |s: &Session<GldfEditor>| {
        s.model()
            .doc()
            .state
            .product
            .product_definitions
            .variants
            .clone()
            .unwrap()
            .variant
    };
    // a product whose variant sits on a 3D model with such objects
    let (_app, mut s, leo) = [
        "SLV - Tria 2.gldf",
        "Freestand_Belviso-2l3d.gldf",
        "R2MCOBSIK-30.gldf",
        "gldf_demo_icu.gldf",
    ]
    .into_iter()
    .find_map(|name| {
        let (app, mut s) = sample(name);
        tab(&mut s, "geometry");
        let leo = ids(&s, "page/variants/")
            .into_iter()
            .find(|id| id.ends_with("/leo0"))?;
        Some((app, s, leo))
    })
    .expect("a sample with light-emitting objects");
    let all = ids(&s, "page/variants/");
    let at = leo.trim_end_matches("/leo0").to_string();
    let plan = format!("{at}/plan");
    assert!(all.contains(&plan), "{all:?}");
    let index = variants(&s)
        .iter()
        .position(|v| at.ends_with(&key_part(&v.id)))
        .unwrap();
    let bindings = |s: &Session<GldfEditor>| {
        variants(s)[index]
            .geometry
            .clone()
            .unwrap()
            .model_geometry_reference
            .unwrap()
            .emitter_reference
    };
    let before = bindings(&s).len();
    // taken away
    set(&mut s, &leo, "");
    assert_eq!(bindings(&s).len(), before - 1);
    // an emitter of its own
    s.dispatch(UiEvent::press(format!("{leo}_new")));
    let now = bindings(&s);
    assert_eq!(now.len(), before);
    let made = now.last().unwrap();
    assert_eq!(made.target_model_type.as_deref(), Some("l3d"));
    let emitters = s
        .model()
        .doc()
        .state
        .product
        .general_definitions
        .emitters
        .clone()
        .unwrap()
        .emitter;
    assert!(emitters.iter().any(|e| e.id == made.emitter_id));
}

#[test]
fn a_photometry_alone_opens_as_a_product_and_the_overview_says_how_it_stands() {
    // dropped onto the empty screen: a whole product, not a lone file
    let (_app, mut s) = sample("road.ldt");
    let doc_name = s.model().doc().name.clone();
    assert_eq!(doc_name, "road.gldf", "{:?}", s.model().notice);
    let product = s.model().doc().state.product.clone();
    assert_eq!(product.general_definitions.files.file.len(), 1);
    assert!(product.product_definitions.variants.is_some());
    assert_eq!(s.model().page, "overview");
    // the checks' verdict, the cards, the tabs' numbers
    let shown = ids(&s, "page/");
    for id in [
        "page/validation",
        "page/files_card/photometric",
        "page/sources_card/s0",
        "page/variants_card/v0",
    ] {
        assert!(shown.iter().any(|i| i == id), "{id}: {shown:?}");
    }
    let tabs = s.table().get("page").unwrap();
    let json = format!("{:?}", tabs.kind);
    assert!(json.contains("(1)"), "{json}");
    // put away
    s.dispatch(UiEvent::press("close"));
    assert!(!s.model().doc().open);
    assert!(s.table().get("page").is_none());
}

#[test]
fn the_product_as_ifc_read_back_and_a_file_of_ones_own() {
    let (_app, mut s) = sample("road.ldt");
    tab(&mut s, "ifc");
    let shown = ids(&s, "page/");
    for id in ["page/file", "page/read/tree", "page/step/text"] {
        assert!(shown.iter().any(|i| i == id), "{id}: {shown:?}");
    }
    assert_ne!(s.table().get("page/read").unwrap().facts["variants"], "0");
    // the file to take away is STEP
    s.dispatch(UiEvent::press("page/save"));
    let fx = s.take_effects();
    let Some(Effect::SaveFile { name, resource, .. }) = fx.first() else {
        panic!("{fx:?}")
    };
    assert_eq!(name, "road.ifc");
    let Some(Resource::Bytes { bytes, .. }) = s.resource(resource) else {
        panic!("no file")
    };
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.starts_with("ISO-10303-21"), "{}", &text[..40]);
    // an .ifc of one's own, then back
    s.dispatch(UiEvent::new(
        "page/open_ifc",
        crate::ui::EventKind::File {
            token: "i".into(),
            name: "other.ifc".into(),
            size: text.len() as u64,
        },
    ));
    s.take_effects();
    s.give("file:i", text.into_bytes());
    assert_eq!(s.model().ifc_file.as_ref().unwrap().0, "other.ifc");
    s.dispatch(UiEvent::press("page/own"));
    assert!(s.model().ifc_file.is_none());
}

#[test]
fn a_demo_or_a_product_the_link_names_is_asked_of_the_shell() {
    let app = AppCtx::new();
    // no demos where the shell has none
    let s = editor(&app);
    assert!(s.table().get("demos").is_none());
    let env = Env::new("en").in_app(&app).with_caps(&[CAP_GLDF_DEMOS]);
    let mut s = Session::<GldfEditor>::open(env.clone(), &Vec::new());
    s.dispatch(UiEvent::press("demo0"));
    let fx = s.take_effects();
    let Some(Effect::Fetch { id, url }) = fx.first() else {
        panic!("{fx:?}")
    };
    assert_eq!(
        (id.as_str(), url.as_str()),
        ("open:prolumia_demo.gldf", "prolumia_demo.gldf")
    );
    // not there: said; there: opened
    s.give(id, Vec::new());
    assert!(s.model().notice.is_some());
    assert!(!s.model().doc().open);
    let path = format!(
        "{}/../../tests/data/full_demo.gldf",
        env!("CARGO_MANIFEST_DIR")
    );
    s.give(id, std::fs::read(path).unwrap());
    assert!(s.model().doc().open, "{:?}", s.model().notice);

    // gldf.icu's old links: ?url=…
    let app = AppCtx::new();
    let env = Env::new("en").in_app(&app);
    let mut s = Session::<GldfEditor>::open(
        env,
        &vec![(
            "url".to_string(),
            "https://example.org/a/lamp.ldt?x=1".to_string(),
        )],
    );
    let fx = s.take_effects();
    assert!(
        matches!(fx.first(), Some(Effect::Fetch { id, url }) if id == "open:lamp.ldt" && url.starts_with("https://")),
        "{fx:?}"
    );
}
