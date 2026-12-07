//! The panel driven like a renderer drives it.

use eulumdat_scene::glam::Vec3;
use eulumdat_scene::moon::{MoonSky, SkyLight};

use super::*;
use crate::ui::{Effect, EventKind, Kind, Session, UiEvent, Value};

fn open(lang: &str) -> Session<LightScenePanel> {
    let mut env = Env::new(lang);
    env.today = "2026-12-02".into();
    Session::open(env, &Vec::new())
}

fn change(s: &mut Session<LightScenePanel>, node: &str, value: Value) {
    s.dispatch(UiEvent::change(node, value));
}

fn press(s: &mut Session<LightScenePanel>, node: &str) {
    s.dispatch(UiEvent::press(node));
}

fn text(v: &str) -> Value {
    Value::Text(v.into())
}

fn plan() -> PlanInfo {
    PlanInfo {
        name: "Classroom 10.0 × 8.0 m".into(),
        from: PlanFrom::Interior,
        note: None,
        sensors: 3,
        sensor_height: 2.8,
        standard: EmStandard::default(),
    }
}

fn grid(name: &str, em: f32, emin: f32, emax: f32) -> GridStat {
    GridStat {
        name: name.into(),
        em,
        emin,
        uo: if em > 0.0 { emin / em } else { 0.0 },
        emax,
    }
}

fn intents(s: &mut Session<LightScenePanel>) -> Vec<(String, serde_json::Value)> {
    s.take_effects()
        .into_iter()
        .filter_map(|e| match e {
            Effect::Intent { name, arg } => Some((name, arg)),
            _ => None,
        })
        .collect()
}

#[test]
fn every_state_gives_a_sound_tree_in_every_language() {
    for lang in ["en", "de", "zh", "fr", "es", "it", "ru", "pt-BR"] {
        let mut s = open(lang);
        assert_eq!(s.table().problems(), Vec::<String>::new(), "{lang}");
        for scene in ["street", "parking", "facade", "office", "greenhouse"] {
            change(&mut s, "scene/kind", text(scene));
            assert_eq!(s.model().s.scene, scene);
            for mode in ["render", "isolux", "points"] {
                change(&mut s, "view/mode", text(mode));
                assert_eq!(
                    s.table().problems(),
                    Vec::<String>::new(),
                    "{lang} {scene} {mode}"
                );
            }
        }
        // everything switched on at once
        s.update(|m, _| {
            m.plan = Some(plan());
            m.can_go_back = true;
            m.sensor_names = vec!["Ceiling 360".into(), "Corridor".into()];
            m.status.emergency_lamps = 4;
            m.status.routes = vec![12.0, 30.0];
            m.status.walk = Some(0.25);
            m.status.grids = vec![
                grid(GRID_ROUTE, 3.0, 1.2, 9.0),
                grid(GRID_ROUTE_BAND, 2.0, 0.7, 6.0),
                grid(GRID_OPEN_AREA, 1.5, 0.6, 4.0),
                grid(GRID_EMPHASIS, 8.0, 6.0, 10.0),
                grid(GRID_EYE, 300.0, 280.0, 320.0),
            ];
            m.status.mel_der = 0.9;
        });
        change(&mut s, "scene/kind", text("planned"));
        for (node, on) in [
            ("emergency/mode", true),
            ("moon/on", true),
            ("sensors/dim", true),
        ] {
            change(&mut s, node, Value::Bool(on));
        }
        change(&mut s, "view/mode", text("points"));
        assert_eq!(
            s.table().problems(),
            Vec::<String>::new(),
            "{lang} everything"
        );
        // every control has a name a screen reader can say, except the
        // few that sit under their section's title
        for node in &s.table().nodes {
            let named = !node.label.is_empty();
            match &node.kind {
                Kind::Number(_) | Kind::Toggle(_) => {
                    assert!(named, "{lang}: {} has no label", node.id)
                }
                Kind::Button(p) => assert!(!p.title.is_empty(), "{lang}: {} has no title", node.id),
                _ => {}
            }
        }
    }
}

#[test]
fn quality_and_scene() {
    let mut s = open("en");
    change(&mut s, "quality", text("quick"));
    assert_eq!(
        (
            s.model().s.quality.as_str(),
            s.model().s.bounces,
            s.model().s.samples
        ),
        ("quick", 1, 64)
    );
    // quick: nothing to switch to while moving
    assert!(s.table().get("auto_quick").is_none());
    change(&mut s, "quality", text("balanced"));
    assert!(s.table().get("auto_quick").is_some());

    assert!(!s.model().scene_touched);
    change(&mut s, "scene/kind", text("office"));
    let m = s.model();
    assert!(m.scene_touched);
    // another scene keeps the quality, the placement is the scene's
    assert_eq!(
        (m.s.scene.as_str(), m.s.quality.as_str()),
        ("office", "balanced")
    );
    // "planned" is only offered with a plan
    change(&mut s, "scene/kind", text("planned"));
    assert_eq!(s.model().s.scene, "office");
    s.update(|m, _| m.plan = Some(plan()));
    change(&mut s, "scene/kind", text("planned"));
    let m = s.model();
    assert_eq!(
        (m.s.scene.as_str(), m.s.sensors, m.s.sensor_height),
        ("planned", 3, 2.8)
    );
    // its placement is the plan's: no sliders
    assert!(s.table().get("placement/height").is_none());
    assert!(s.table().get("placement/figure").is_some());
    // the plan's name is on the panel
    let Kind::Label(desc) = &s.table().get("scene/desc").unwrap().kind else {
        panic!()
    };
    assert!(
        desc.text.contains("Classroom 10.0 × 8.0 m"),
        "{}",
        desc.text
    );
}

#[test]
fn placement() {
    let mut s = open("en");
    change(&mut s, "scene/kind", text("office"));
    change(&mut s, "placement/height", Value::Num(2.6049));
    assert!((s.model().s.height - 2.6).abs() < 1e-6);
    // the luminaire stays under the ceiling
    change(&mut s, "placement/ceiling", Value::Num(2.5));
    let m = s.model();
    assert!((m.s.ceiling_height - 2.5).abs() < 1e-6 && (m.s.height - 2.38).abs() < 1e-6);
    let Kind::Number(p) = &s.table().get("placement/height").unwrap().kind else {
        panic!()
    };
    assert_eq!((p.text.as_str(), p.unit.as_str()), ("2.38", "m"));
    assert!((p.max.unwrap() - 2.38).abs() < 1e-6);

    // aiming by hand starts from where the automatic aim stands
    assert!(s.table().get("placement/rotation").is_none());
    s.update(|m, _| m.status.rotation = 37.0);
    change(&mut s, "placement/aim_auto", Value::Bool(false));
    assert_eq!(s.model().s.rotation, Some(37.0));
    change(&mut s, "placement/rotation", Value::Num(-90.0));
    assert_eq!(s.model().s.rotation, Some(-90.0));
    change(&mut s, "placement/aim_auto", Value::Bool(true));
    assert_eq!(s.model().s.rotation, None);

    // an office has no spacing; a street has one from two luminaires on
    change(&mut s, "placement/count", text("4"));
    assert_eq!(s.model().s.count, 4);
    assert!(s.table().get("placement/spacing").is_none());
    change(&mut s, "scene/kind", text("street"));
    change(&mut s, "placement/count", text("3"));
    change(&mut s, "placement/spacing", Value::Num(30.4));
    assert_eq!(s.model().s.spacing, 30.0);
    change(&mut s, "placement/layout", text("staggered"));
    change(&mut s, "placement/finish", text("brick"));
    let m = s.model();
    assert_eq!(
        (m.s.street_layout.as_str(), m.s.wall_finish.as_str()),
        ("staggered", "brick")
    );
    // a count the scene does not offer is not taken
    change(&mut s, "placement/count", text("6"));
    assert_eq!(s.model().s.count, 3);
}

#[test]
fn sensors() {
    let mut s = open("en");
    assert!(s.table().get("sensors/motion").is_none());
    change(&mut s, "sensors/count", text("2"));
    assert_eq!(s.model().s.sensors, 2);
    // no sensor file yet: the demo sensors are offered
    assert!(s.table().get("sensors/file").is_none());
    press(&mut s, "sensors/demo");
    assert_eq!(
        intents(&mut s),
        [(
            intent::LOAD_DEMO_SENSORS.to_string(),
            serde_json::Value::Null
        )]
    );
    s.update(|m, _| m.sensor_names = vec!["Ceiling 360".into(), "Corridor".into()]);
    assert_eq!(s.model().sensor_file(), Some("Ceiling 360"));
    change(&mut s, "sensors/file", text("Corridor"));
    assert_eq!(s.model().sensor_file(), Some("Corridor"));
    // the chosen file left the list: the first again
    s.update(|m, _| m.sensor_names = vec!["Ceiling 360".into()]);
    assert_eq!(s.model().sensor_file(), Some("Ceiling 360"));

    change(&mut s, "sensors/motion", text("presence"));
    change(&mut s, "sensors/control", text("nearest"));
    change(&mut s, "sensors/idle", text("0.3"));
    change(&mut s, "sensors/height", Value::Num(4.04));
    let m = s.model();
    assert_eq!(
        (m.s.sensor_motion.as_str(), m.s.sensor_control.as_str()),
        ("presence", "nearest")
    );
    assert!((m.s.sensor_idle - 0.3).abs() < 1e-6 && (m.s.sensor_height - 4.0).abs() < 1e-6);
    // sensors that only detect: nothing to say about dimming
    change(&mut s, "sensors/dim", Value::Bool(false));
    assert!(s.table().get("sensors/control").is_none() && s.table().get("sensors/idle").is_none());
}

#[test]
fn sun_and_moon() {
    let mut s = open("en");
    assert!(s.table().get("moon/time").is_none());
    s.update(|m, _| {
        m.place = Some(Place {
            label: "🇨🇭 Zürich, Switzerland".into(),
            lat: 47.37,
            lon: 8.54,
            utc: 1.0,
            dst: "eu".into(),
        });
    });
    // switched on: tonight, at the place picked last
    change(&mut s, "moon/on", Value::Bool(true));
    let m = s.model();
    assert!(m.s.moon);
    assert_eq!(m.s.moon_date, "2026-12-02");
    assert_eq!(
        (m.s.moon_lat, m.s.moon_lon, m.s.moon_dst.as_str()),
        (47.37, 8.54, "eu")
    );
    let Kind::Label(place) = &s.table().get("moon/place").unwrap().kind else {
        panic!()
    };
    assert!(place.text.contains("Zürich"));
    // no place picker on this platform: no button
    assert!(s.table().get("moon/pick").is_none());

    change(&mut s, "moon/date", text("2026-01-03"));
    change(&mut s, "moon/date", text("yesterday"));
    assert_eq!(s.model().s.moon_date, "2026-01-03");
    change(&mut s, "moon/time", Value::Num(0.5));
    change(&mut s, "moon/north", Value::Num(92.0));
    change(&mut s, "moon/lamps_off", Value::Bool(true));
    let m = s.model();
    assert_eq!(
        (m.s.moon_hour, m.s.north_deg, m.s.lamps_off),
        (0.5, 90.0, true)
    );
    press(&mut s, "moon/full");
    // the full moon after 3 January 2026
    assert_eq!(s.model().s.moon_date, "2026-02-01");

    // what the sky gives, from the viewer
    assert!(s.table().get("moon/readout").is_none());
    s.update(|m, _| {
        m.status.outdoor = true;
        m.status.sky = Some(SkyLight {
            kind: SkyKind::Moon,
            dir: Vec3::ZERO,
            beam_lux: 0.3,
            beam_cct: 4100.0,
            sky_lux: 0.02,
            horizontal_lux: 0.25,
            sun_altitude_deg: -40.0,
            sun_azimuth_deg: 0.0,
            moon: MoonSky {
                dir: Vec3::ZERO,
                normal_lux: 0.3,
                sky_lux: 0.02,
                horizontal_lux: 0.25,
                altitude_deg: 55.0,
                azimuth_deg: 180.0,
                illuminated: 0.99,
                waxing: true,
                distance_km: 384_400.0,
            },
        });
    });
    let Kind::Label(readout) = &s.table().get("moon/readout").unwrap().kind else {
        panic!()
    };
    assert!(
        readout.text.contains("🌕") && readout.text.contains("0.25"),
        "{}",
        readout.text
    );

    // with a place picker the host is asked, and answers
    let mut env = Env::new("en").with_caps(&[CAP_PLACE_PICKER]);
    env.today = "2026-12-02".into();
    s.set_env(env);
    press(&mut s, "moon/pick");
    assert_eq!(intents(&mut s)[0].0, intent::PICK_PLACE);
    s.update(|m, _| {
        m.set_place(Place {
            label: "Sydney".into(),
            lat: -33.87,
            lon: 151.21,
            utc: 10.0,
            dst: "south".into(),
        })
    });
    assert_eq!(
        (s.model().s.moon_utc, s.model().s.moon_dst.as_str()),
        (10.0, "south")
    );
}

#[test]
fn emergency() {
    let mut s = open("en");
    assert!(s.table().get("emergency").is_none());
    s.update(|m, _| {
        m.plan = Some(plan());
        m.status.emergency_lamps = 4;
        m.status.routes = vec![12.0, 30.0];
    });
    change(&mut s, "scene/kind", text("planned"));
    let title = &s.table().get("emergency").unwrap().label;
    assert!(title.ends_with("· EN 1838:2013"), "{title}");
    // the check needs emergency mode and the measurement points
    assert!(s.table().get("emergency/measure").is_none());
    change(&mut s, "emergency/mode", Value::Bool(true));
    press(&mut s, "emergency/measure");
    assert_eq!(s.model().s.mode, "points");
    s.update(|m, _| {
        m.status.grids = vec![
            grid(GRID_ROUTE, 3.0, 1.2, 9.0),
            grid(GRID_ROUTE_BAND, 2.0, 0.4, 6.0),
            grid(GRID_OPEN_AREA, 1.5, 0.6, 4.0),
            grid(GRID_EMPHASIS, 8.0, 6.0, 10.0),
        ];
    });
    let fact =
        |s: &Session<LightScenePanel>, id: &str| s.table().get(id).map(|n| n.facts["ok"].clone());
    assert_eq!(fact(&s, "emergency/check_route").as_deref(), Some("true"));
    // the band's edge is under 0.5 lx
    assert_eq!(fact(&s, "emergency/check_band").as_deref(), Some("false"));
    assert_eq!(fact(&s, "emergency/check_open").as_deref(), Some("true"));
    assert_eq!(fact(&s, "emergency/check_points").as_deref(), Some("true"));
    let Kind::Label(values) = &s.table().get("emergency/check_route_values").unwrap().kind else {
        panic!()
    };
    assert!(
        values.text.contains("1.2") && values.text.contains("7.5"),
        "{}",
        values.text
    );

    // walking a route
    change(&mut s, "emergency/route", text("1"));
    assert_eq!((s.model().s.walk_route, s.model().s.walk), (1, Some(0.0)));
    change(&mut s, "emergency/walk", Value::Num(0.5));
    let Kind::Number(walk) = &s.table().get("emergency/walk").unwrap().kind else {
        panic!()
    };
    assert!(
        walk.text.contains("15.0") && walk.text.contains("30.0"),
        "{}",
        walk.text
    );
    press(&mut s, "emergency/play");
    assert_eq!((s.model().s.walk, s.model().s.walk_play), (Some(0.5), true));
    // the viewer walks on: the panel follows it, and pauses where it is
    s.update(|m, _| {
        m.status.walk = Some(0.8);
        m.status.walk_playing = true;
    });
    press(&mut s, "emergency/play");
    assert_eq!(
        (s.model().s.walk, s.model().s.walk_play),
        (Some(0.8), false)
    );
    press(&mut s, "emergency/exit");
    assert_eq!(s.model().s.walk, None);
    let before = s.model().s.emergency_replay;
    press(&mut s, "emergency/replay");
    assert_eq!(s.model().s.emergency_replay, before + 1);
}

#[test]
fn light_camera_tracer() {
    let mut s = open("en");
    s.update(|m, _| {
        m.status.cct = 3000.0;
        m.status.cct_file = Some(3000.0);
    });
    assert!(s
        .table()
        .get("light/cct_file")
        .unwrap()
        .label
        .contains("(3000 K)"));
    change(&mut s, "light/cct_file", Value::Bool(false));
    assert_eq!(s.model().s.cct, Some(3000.0));
    change(&mut s, "light/cct", Value::Num(4020.0));
    assert_eq!(s.model().s.cct, Some(4000.0));
    change(&mut s, "light/haze", Value::Num(20.0));
    assert!((s.model().s.haze - 0.2).abs() < 1e-6);
    change(&mut s, "light/exposure", Value::Num(-1.5));
    change(&mut s, "light/bounces", text("4"));
    assert_eq!((s.model().s.exposure_ev, s.model().s.bounces), (-1.5, 4));
    let before = s.model().s.reset_view;
    press(&mut s, "light/reset_view");
    assert_eq!(s.model().s.reset_view, before + 1);
    press(&mut s, "light/restart");
    assert_eq!(intents(&mut s)[0].0, intent::RESTART_TRACER);

    change(&mut s, "advanced/samples", text("2048"));
    change(&mut s, "advanced/point_samples", text("256"));
    change(&mut s, "advanced/passes", text("4"));
    change(&mut s, "advanced/compute", text("cpu"));
    let m = s.model();
    assert_eq!(
        (
            m.s.samples,
            m.s.point_samples,
            m.s.passes,
            m.s.compute.as_str()
        ),
        (2048, 256, 4, "cpu")
    );
    // without a GPU the choice shows CPU and GPU cannot be chosen
    s.update(|m, _| m.gpu = false);
    change(&mut s, "advanced/compute", text("gpu"));
    assert_eq!(s.model().s.compute, "cpu");
}

#[test]
fn scene_name_and_saving() {
    let mut s = open("en");
    change(&mut s, "scene/name", text("Car park east"));
    assert_eq!(s.model().scene_name, "Car park east");
    press(&mut s, "scene/save");
    assert_eq!(intents(&mut s)[0].0, intent::SAVE_SCENE);
    s.update(|m, _| {
        m.scene_saved = true;
        m.project_name = "Depot".into();
    });
    assert!(s.table().get("scene/save").is_none());
    let Kind::Label(saved) = &s.table().get("scene/saved").unwrap().kind else {
        panic!()
    };
    assert!(saved.text.contains("Depot"));
    // back to the designer a plan came from
    s.update(|m, _| {
        m.plan = Some(PlanInfo {
            from: PlanFrom::Street,
            ..plan()
        });
        m.can_go_back = true;
    });
    assert!(s.table().get("scene/back").is_none());
    change(&mut s, "scene/kind", text("planned"));
    press(&mut s, "scene/back");
    assert_eq!(
        intents(&mut s),
        [(
            intent::BACK_TO_DESIGNER.to_string(),
            serde_json::json!("street")
        )]
    );
}

#[test]
fn points_view_and_legend() {
    let mut s = open("en");
    change(&mut s, "view/mode", text("isolux"));
    s.update(|m, _| {
        m.status.lux_max = 120.0;
        m.status.iso_step = 10.0;
    });
    let Some(Resource::Text { mime, text: svg }) = s.resource("view/legend") else {
        panic!()
    };
    assert_eq!(mime, "image/svg+xml");
    assert!(
        svg.contains(">120 lx<") && svg.contains(">60<") && svg.contains("10"),
        "{svg}"
    );
    // the legend is named again when its numbers change
    let rev = |s: &Session<LightScenePanel>| match &s.table().get("view/legend").unwrap().kind {
        Kind::Graphic(g) => g.base.as_ref().unwrap().rev,
        _ => panic!(),
    };
    let before = rev(&s);
    s.update(|m, _| m.status.lux_max = 240.0);
    assert_ne!(rev(&s), before);

    change(&mut s, "view/mode", text("points"));
    assert!(s.table().get("view/legend").is_none());
    let rows = |s: &Session<LightScenePanel>| match &s.table().get("view/grids").unwrap().kind {
        Kind::Table(t) => (t.columns.len(), t.rows.clone(), t.empty.clone()),
        _ => panic!(),
    };
    assert!(rows(&s).1.is_empty() && !rows(&s).2.is_empty());
    s.update(|m, _| {
        m.status.grids = vec![
            grid("carriageway", 21.4, 9.8, 40.0),
            grid(GRID_EYE, 300.0, 200.0, 320.0),
        ]
    });
    let (columns, table, _) = rows(&s);
    assert_eq!(columns, 4);
    assert_eq!(table[0].cells, ["carriageway", "21", "9.8", "0.46"]);
    // no spectrum: the melanopic card says so
    assert_eq!(
        s.table().get("view/melanopic").unwrap().facts["der"],
        "0.000"
    );
    s.update(|m, _| m.status.mel_der = 0.9);
    let card = s.table().get("view/melanopic").unwrap();
    assert_eq!(
        (card.facts["mean"].as_str(), card.facts["min"].as_str()),
        ("270.0", "180.0")
    );
    assert_eq!(
        (card.tone, card.hook.as_str()),
        (Tone::Warning, "melanopic-edi")
    );
    // a PPFD scene: µmol and DLI, no melanopic card
    s.update(|m, _| {
        m.status.ppfd_factor = 0.015;
        m.status.photoperiod = 16.0;
    });
    assert_eq!(rows(&s).0, 5);
    assert!(s.table().get("view/melanopic").is_none());
}

#[test]
fn the_viewers_status_costs_nothing_when_nothing_shows() {
    let mut s = open("en");
    let status = Status {
        name: "Road luminaire".into(),
        lumens: 33_200.0,
        samples: 12,
        max_samples: 768,
        ..Default::default()
    };
    let first = s.update(|m, _| m.status = status.clone());
    let mut changed: Vec<&str> = first.changed.iter().map(|n| n.id.as_str()).collect();
    changed.sort();
    assert_eq!(changed, ["advanced/samples_line", "summary"]);
    // the same status again: no patch, no new revision
    let rev = s.rev();
    assert!(s.update(|m, _| m.status = status.clone()).is_empty());
    assert_eq!(s.rev(), rev);
    // tracing on: one text
    let next = s.update(|m, _| m.status.samples = 13);
    assert_eq!(next.changed.len(), 1);
    assert!(serde_json::to_string(&next).unwrap().len() < 600);
    // an event that changes nothing
    assert!(s
        .dispatch(UiEvent::new("quality", EventKind::Dismiss))
        .is_empty());
}

#[test]
fn a_link_opens_the_panel_in_its_state() {
    let link: LinkPairs = [
        ("scene", "office"),
        ("mode", "points"),
        ("height", "2.6"),
        ("quality", "quick"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    let s = Session::<LightScenePanel>::open(Env::new("en"), &link);
    let m = s.model();
    assert_eq!(
        (m.s.scene.as_str(), m.s.mode.as_str(), m.s.quality.as_str()),
        ("office", "points", "quick")
    );
    assert!((m.s.height - 2.6).abs() < 1e-6);
}

/// What one event costs: the handler, `view`, the comparison with the tree
/// before, the patch as JSON. Printed (`cargo test -p eulumdat-app budget --
/// --nocapture`); the bound is generous, it catches a blow-up, not jitter.
#[test]
fn budget_of_one_event() {
    let mut s = open("en");
    s.update(|m, _| {
        m.plan = Some(plan());
        m.sensor_names = vec!["Ceiling 360".into()];
        m.status.emergency_lamps = 4;
        m.status.routes = vec![12.0, 30.0];
        m.status.grids = (0..12)
            .map(|i| grid(&format!("grid {i}"), 20.0 + i as f32, 5.0, 60.0))
            .collect();
        m.s.sensors = 2;
        m.s.moon = true;
        m.s.mode = "points".into();
    });
    change(&mut s, "scene/kind", text("planned"));
    change(&mut s, "scene/kind", text("street"));
    let nodes = s.table().len();
    let whole = serde_json::to_string(&s.snapshot()).unwrap().len();
    let runs = 400;
    let start = std::time::Instant::now();
    let mut bytes = 0;
    for i in 0..runs {
        let value = 4.0 + (i % 200) as f64 * 0.05;
        let patch = s.dispatch(UiEvent::change("placement/height", Value::Num(value)));
        bytes += serde_json::to_string(&patch).unwrap().len();
    }
    let per_event = start.elapsed().as_secs_f64() * 1e6 / runs as f64;
    println!(
        "light scene panel: {nodes} nodes, snapshot {whole} bytes; a slider step: {per_event:.0} µs, patch {} bytes",
        bytes / runs
    );
    assert!(per_event < 20_000.0, "{per_event:.0} µs per event");
    assert!(
        bytes / runs < 1_000,
        "a slider step sends {} bytes",
        bytes / runs
    );
}

#[test]
fn a_designers_plan_gives_the_planned_scene() {
    use eulumdat_scene::scene::{SceneKind, ScenePlan};
    let mut plan = ScenePlan {
        name: "Office".into(),
        sensor_height: 2.9,
        ..Default::default()
    };
    plan.sensors = vec![Default::default(); 2];
    let mut sync = SyncSettings::for_scene(SceneKind::Street);
    sync.sensor_dim = true;
    let s = planned(&sync, &plan);
    assert_eq!(s.scene, scene_id(SceneKind::Planned));
    assert_eq!((s.sensors, s.sensor_height), (2, 2.9));
    // the designed lighting first: the sensors only detect
    assert!(!s.sensor_dim);
    // an emergency plan shown in emergency mode replays the power failure
    plan.emergency = Some(Default::default());
    plan.emergency_mode = true;
    let s = planned(&sync, &plan);
    assert!(s.emergency_mode);
    assert_eq!(s.emergency_replay, sync.emergency_replay.wrapping_add(1));
}
