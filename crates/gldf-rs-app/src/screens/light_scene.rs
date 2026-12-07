//! The Light scene's control panel: quality, scene, view, placement,
//! sensors, sun and moon, emergency lighting, light and camera, tracer.
//!
//! The panel is a fragment. Its host (the web's Light scene tab, the native
//! Metal view) owns the viewer: it brings the viewer's [`Status`] in, and
//! follows the settings ([`LightScenePanel::s`]) after every event. What
//! only the host can do arrives as an intent (see [`intent`]).

use crate::i18n::{Locale, UiLightScene};
use eulumdat_scene::measure::format_lux;
use eulumdat_scene::moon::{self, SkyKind, SkyLight};
use eulumdat_scene::scene::{
    EmStandard, SceneKind, ScenePlan, GRID_EMPHASIS, GRID_EYE, GRID_OPEN_AREA, GRID_ROUTE,
    GRID_ROUTE_BAND, GRID_STAIRS, GRID_STAIRS_BAND, MAX_SENSORS,
};
use eulumdat_scene::sync::{scene_from_id, scene_id, GridStat, Status, SyncSettings};
use eulumdat_scene::viewer::EMERGENCY_ADAPT_STOPS;

use crate::ui::fmt::{fill, lx};
use crate::ui::{key_of, Column, Env, LinkPairs, Opt, Resource, Row, Screen, Tone, Ui};

/// What the panel asks its host to do.
pub mod intent {
    /// Keep the scene in the project.
    pub const SAVE_SCENE: &str = "save_scene";
    /// Put the demo sensors into the app's sensor list.
    pub const LOAD_DEMO_SENSORS: &str = "load_demo_sensors";
    /// Go back to the designer the plan came from; the argument is
    /// `"interior"`, `"outdoor"` or `"street"`.
    pub const BACK_TO_DESIGNER: &str = "back_to_designer";
    /// Start the tracer anew.
    pub const RESTART_TRACER: &str = "restart_tracer";
    /// Let the user pick the place for sun and moon (the host answers with
    /// [`super::LightScenePanel::set_place`]). Offered when the platform
    /// has the capability `"place_picker"`.
    pub const PICK_PLACE: &str = "pick_place";
}

/// The host has no projects to save a scene in (gldf-rs's shells).
pub const CAP_NO_PROJECTS: &str = "no_projects";

/// The platform can show a place picker.
pub const CAP_PLACE_PICKER: &str = "place_picker";

/// Where a plan came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanFrom {
    Interior,
    Outdoor,
    Street,
}

impl PlanFrom {
    pub fn key(self) -> &'static str {
        match self {
            PlanFrom::Interior => "interior",
            PlanFrom::Outdoor => "outdoor",
            PlanFrom::Street => "street",
        }
    }

    fn name(self, t: &UiLightScene) -> String {
        match self {
            PlanFrom::Interior => t.from_interior.clone(),
            PlanFrom::Outdoor => t.from_outdoor.clone(),
            PlanFrom::Street => t.from_street.clone(),
        }
    }
}

/// What the panel shows of a designer's plan.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanInfo {
    pub name: String,
    pub from: PlanFrom,
    pub note: Option<String>,
    /// The plan's sensors (at most what a scene takes) and their height.
    pub sensors: u32,
    pub sensor_height: f32,
    /// What the plan's emergency standard requires.
    pub standard: EmStandard,
}

impl PlanInfo {
    pub fn of(plan: &ScenePlan) -> Self {
        Self {
            name: plan.name.clone(),
            from: if plan.street {
                PlanFrom::Street
            } else if plan.indoor {
                PlanFrom::Interior
            } else {
                PlanFrom::Outdoor
            },
            note: plan.note.clone(),
            sensors: plan.sensors.len().min(MAX_SENSORS) as u32,
            sensor_height: plan.sensor_height,
            standard: plan
                .emergency
                .as_ref()
                .map(|e| e.standard.clone())
                .unwrap_or_default(),
        }
    }
}

/// A place for sun and moon.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Place {
    /// As shown ("🇨🇭 Zürich, Switzerland").
    pub label: String,
    pub lat: f64,
    pub lon: f64,
    /// Standard UTC offset (h) and the daylight-saving rule
    /// (`"eu"`, `"us"`, `"south"`, `"none"`).
    pub utc: f32,
    pub dst: String,
}

/// The panel's state.
#[derive(Clone, Debug, PartialEq)]
pub struct LightScenePanel {
    /// The settings the viewer follows.
    pub s: SyncSettings,
    /// What the viewer reports (from the host).
    pub status: Status,
    /// A GPU tracer is at hand (the web: WebGPU).
    pub gpu: bool,
    /// The sensor files of the app, and the one chosen here.
    pub sensor_names: Vec<String>,
    pub sensor_choice: Option<String>,
    /// The designer's plan the "Plan" scene shows, if there is one.
    pub plan: Option<PlanInfo>,
    /// The host can go back to the plan's designer.
    pub can_go_back: bool,
    /// The scene's name, whether it is saved in a project, and in which.
    pub scene_name: String,
    pub scene_saved: bool,
    pub project_name: String,
    /// The place picked last (used when sun and moon are switched on).
    pub place: Option<Place>,
    /// The user chose a scene here (a host that suggests a scene per
    /// luminaire stops doing so).
    pub scene_touched: bool,
}

impl Default for LightScenePanel {
    fn default() -> Self {
        Self {
            s: SyncSettings::default(),
            status: Status::default(),
            gpu: true,
            sensor_names: Vec::new(),
            sensor_choice: None,
            plan: None,
            can_go_back: false,
            scene_name: String::new(),
            scene_saved: false,
            project_name: String::new(),
            place: None,
            scene_touched: false,
        }
    }
}

impl LightScenePanel {
    /// The place the user picked: sun and moon are taken there.
    pub fn set_place(&mut self, place: Place) {
        self.s.moon_lat = place.lat;
        self.s.moon_lon = place.lon;
        self.s.moon_utc = place.utc;
        self.s.moon_dst = place.dst.clone();
        self.place = Some(place);
    }

    /// The sensor file in use: the one chosen, else the first.
    pub fn sensor_file(&self) -> Option<&str> {
        self.sensor_choice
            .as_deref()
            .filter(|c| self.sensor_names.iter().any(|n| n == c))
            .or(self.sensor_names.first().map(String::as_str))
    }

    fn show_emergency(&self) -> bool {
        self.s.scene == "planned"
            && (self.status.emergency_lamps > 0 || !self.status.routes.is_empty())
    }

    /// Where along the walked route: the viewer's while it walks on.
    fn walk_pos(&self) -> f32 {
        self.status.walk.or(self.s.walk).unwrap_or(0.0)
    }
}

impl Screen for LightScenePanel {
    const ROUTE: &'static str = "light-scene-panel";

    /// A place the shell's globe gave (`data` named `place`).
    fn data(&mut self, name: &str, data: &serde_json::Value, _cx: &mut crate::ui::Cx<'_, Self>) {
        if name == "place" {
            if let Ok(place) = serde_json::from_value::<Place>(data.clone()) {
                self.set_place(place);
            }
        }
    }

    fn open(_env: &Env, link: &LinkPairs) -> Self {
        let mut panel = Self::default();
        panel.s.apply_query(link);
        panel
    }

    fn view(&self, ui: &mut Ui<'_, Self>) {
        let locale = ui.locale();
        let t = &locale.ui.light_scene;
        self.summary(ui, t);
        self.quality(ui, t);
        self.scene(ui, t);
        if self.show_emergency() {
            self.emergency(ui, t);
        }
        self.view_mode(ui, t);
        self.placement(ui, t);
        self.sensors(ui, locale);
        self.sky(ui, t);
        self.light_and_camera(ui, t);
        self.advanced(ui, t);
    }
}

fn height_range(s: &SyncSettings) -> (f32, f32) {
    match s.scene.as_str() {
        "parking" => (3.0, 14.0),
        "facade" => (0.2, 9.0),
        "office" => (1.2, (s.ceiling_height - 0.12).max(1.2)),
        "greenhouse" => (s.canopy_height + 0.2, 3.85),
        _ => (4.0, 14.0),
    }
}

fn count_options(s: &SyncSettings) -> &'static [u32] {
    match s.scene.as_str() {
        "street" => &[1, 2, 3, 4],
        "parking" => &[1, 2, 3, 4, 6],
        "facade" => &[1, 2, 3, 4, 5],
        _ => &[1, 2, 4, 6],
    }
}

/// Options for a choice among numbers.
fn numbers(values: &[u32]) -> Vec<Opt> {
    values
        .iter()
        .map(|n| Opt::new(n.to_string(), n.to_string()))
        .collect()
}

/// What the sky gives at a moment, in words: the sun, the twilight sky, the
/// moon (its phase, its height, its light on the ground, in its beam and
/// from the moonlit sky) or the night without it.
pub(crate) fn sky_readout(t: &UiLightScene, sk: &SkyLight) -> String {
    let lux = |v: f32| lx(f64::from(v));
    match sk.kind {
        SkyKind::Sun => fill(
            &t.sun_readout,
            &[
                ("{alt}", format!("{:.0}", sk.sun_altitude_deg)),
                ("{lx}", lux(sk.horizontal_lux)),
                ("{beam}", lux(sk.beam_lux)),
                ("{sky}", lux(sk.sky_lux)),
            ],
        ),
        SkyKind::Twilight => fill(
            &t.twilight_readout,
            &[
                ("{alt}", format!("{:.0}", sk.sun_altitude_deg)),
                ("{lx}", lux(sk.horizontal_lux)),
            ],
        ),
        _ if sk.moon.altitude_deg > 0.0 => {
            let m = &sk.moon;
            fill(
                &t.moon_readout,
                &[
                    ("{phase}", phase_icon(m.illuminated, m.waxing).to_string()),
                    ("{pct}", format!("{:.0}", m.illuminated * 100.0)),
                    ("{alt}", format!("{:.0}", m.altitude_deg)),
                    ("{lx}", lux(m.horizontal_lux)),
                    ("{beam}", lux(m.normal_lux)),
                    ("{sky}", lux(m.sky_lux)),
                ],
            )
        }
        _ => format!(
            "{} {}",
            t.moon_below,
            fill(&t.night_readout, &[("{lx}", lux(sk.horizontal_lux))])
        ),
    }
}

fn phase_icon(illuminated: f32, waxing: bool) -> &'static str {
    match (illuminated, waxing) {
        (f, _) if f < 0.04 => "🌑",
        (f, _) if f > 0.96 => "🌕",
        (f, true) if f < 0.4 => "🌒",
        (f, true) if f < 0.6 => "🌓",
        (_, true) => "🌔",
        (f, false) if f < 0.4 => "🌘",
        (f, false) if f < 0.6 => "🌗",
        _ => "🌖",
    }
}

impl LightScenePanel {
    fn summary(&self, ui: &mut Ui<'_, Self>, t: &UiLightScene) {
        let st = &self.status;
        let text = if st.name.is_empty() {
            t.waiting.clone()
        } else {
            let body = if st.body_tris > 0 {
                format!(" · L3D body, {} triangles", st.body_tris)
            } else {
                String::new()
            };
            fill(
                &t.summary,
                &[
                    ("{name}", st.name.clone()),
                    ("{lm}", (st.lumens as i64).to_string()),
                    ("{cd}", format!("{:.0}", st.peak_cd)),
                    ("{c}", format!("{:.0}", st.throw_c)),
                    ("{pct}", format!("{:.0}", st.asymmetry * 100.0)),
                ],
            ) + &body
        };
        ui.hint(text).id("summary");
    }

    fn quality(&self, ui: &mut Ui<'_, Self>, t: &UiLightScene) {
        let s = &self.s;
        ui.choice(
            "quality",
            &t.quality,
            &s.quality,
            vec![
                Opt::new("quick", &t.quality_quick),
                Opt::new("balanced", &t.quality_balanced),
                Opt::new("high", &t.quality_high),
            ],
        )
        .segmented()
        .on_change(|m, key, _| m.s.apply_quality(key));
        ui.hint(match s.quality.as_str() {
            "quick" => &t.quality_desc_quick,
            "high" => &t.quality_desc_high,
            _ => &t.quality_desc_balanced,
        })
        .id("quality_desc");
        if s.quality != "quick" {
            ui.toggle("auto_quick", &t.auto_quick, s.auto_quick)
                .on_change(|m, v, _| m.s.auto_quick = v);
        }
    }

    fn scene(&self, ui: &mut Ui<'_, Self>, t: &UiLightScene) {
        let s = &self.s;
        ui.section("scene", &t.step_scene, |ui| {
            let mut options = vec![
                Opt::new(scene_id(SceneKind::Street), &t.scene_street),
                Opt::new(scene_id(SceneKind::Parking), &t.scene_parking),
                Opt::new(scene_id(SceneKind::Facade), &t.scene_facade),
                Opt::new(scene_id(SceneKind::Office), &t.scene_office),
                Opt::new(scene_id(SceneKind::Greenhouse), &t.scene_greenhouse),
            ];
            if self.plan.is_some() {
                options.push(Opt::new(scene_id(SceneKind::Planned), &t.scene_planned));
            }
            ui.choice("kind", "", &s.scene, options)
                .chips()
                .on_change(|m, key, _| {
                    m.scene_touched = true;
                    if m.s.scene != key {
                        let kind = scene_from_id(key);
                        m.s = m.s.switched_to(kind);
                        if kind == SceneKind::Planned {
                            if let Some(plan) = &m.plan {
                                m.s.sensors = plan.sensors;
                                m.s.sensor_height = plan.sensor_height;
                            }
                        }
                    }
                });
            let desc = match s.scene.as_str() {
                "parking" => t.desc_parking.clone(),
                "facade" => t.desc_facade.clone(),
                "office" => t.desc_office.clone(),
                "greenhouse" => t.desc_greenhouse.clone(),
                "planned" => self
                    .plan
                    .as_ref()
                    .map(|plan| {
                        let mut d = fill(
                            &t.desc_planned,
                            &[("{from}", plan.from.name(t)), ("{name}", plan.name.clone())],
                        );
                        if let Some(note) = &plan.note {
                            d.push(' ');
                            d.push_str(note);
                        }
                        d
                    })
                    .unwrap_or_default(),
                _ => t.desc_street.clone(),
            };
            ui.hint(desc).id("desc");
            // back to the designer the plan came from
            if let Some(plan) = self
                .plan
                .as_ref()
                .filter(|_| s.scene == "planned" && self.can_go_back)
            {
                let from = plan.from;
                ui.button(
                    "back",
                    fill(&t.back_to_designer, &[("{from}", from.name(t))]),
                )
                .on_press(move |_, cx| cx.intent_with(intent::BACK_TO_DESIGNER, from.key()));
            }
            // (a host without projects keeps the scene by itself)
            if !ui.env().has(CAP_NO_PROJECTS) {
                // the scene: its name, saved in the project (then kept current)
                ui.row(|ui| {
                    ui.text("name", "", &self.scene_name)
                        .placeholder(&t.scene_name)
                        .on_change(|m, text, _| m.scene_name = text.to_string());
                    if !self.scene_saved {
                        ui.button("save", &t.save_scene)
                            .primary()
                            .on_press(|_, cx| cx.intent(intent::SAVE_SCENE));
                    }
                });
                ui.hint(if self.scene_saved {
                    fill(&t.scene_saved, &[("{project}", self.project_name.clone())])
                } else {
                    t.scene_unsaved.clone()
                })
                .id("saved");
            }
        });
    }

    fn view_mode(&self, ui: &mut Ui<'_, Self>, t: &UiLightScene) {
        let s = &self.s;
        let st = &self.status;
        ui.section("view", &t.step_view, |ui| {
            ui.choice(
                "mode",
                "",
                &s.mode,
                vec![
                    Opt::new("render", &t.mode_render),
                    Opt::new("isolux", &t.mode_isolux),
                    Opt::new("points", &t.mode_points),
                ],
            )
            .segmented()
            .on_change(|m, key, _| m.s.mode = key.to_string());
            ui.hint(match s.mode.as_str() {
                "isolux" => &t.mode_isolux_desc,
                "points" => &t.mode_points_desc,
                _ => &t.mode_render_desc,
            })
            .id("mode_desc");
            ui.toggle("isolines", &t.isolines_on_photo, s.isolines)
                .on_change(|m, v, _| m.s.isolines = v);
            match s.mode.as_str() {
                "isolux" => {
                    let key = key_of(&(
                        st.lux_max.to_bits(),
                        st.ppfd_factor.to_bits(),
                        st.iso_step.to_bits(),
                        ui.env().lang.as_str(),
                    ));
                    ui.svg("legend", LEGEND_SIZE, key, |m, env| {
                        Resource::svg(legend_svg(&m.status, env))
                    })
                    .alt(fill(
                        &t.legend_lines,
                        &[("{step}", format!("{:.0}", st.iso_step * shown_factor(st)))],
                    ))
                    .height(LEGEND_SIZE.1 as f32);
                }
                "points" => self.points(ui, t),
                _ => {}
            }
        });
    }

    /// The grids' statistics, what they mean, and the melanopic card.
    fn points(&self, ui: &mut Ui<'_, Self>, t: &UiLightScene) {
        let st = &self.status;
        let ppfd = st.ppfd_factor > 0.0;
        let k = shown_factor(st);
        let mut columns = vec![
            Column::new("grid", &t.col_grid),
            Column::new("em", &t.col_em).end(),
            Column::new("emin", &t.col_emin).end(),
            Column::new("uo", &t.col_uo).end(),
        ];
        if ppfd {
            columns.push(Column::new("dli", &t.dli).end());
        }
        let rows = st
            .grids
            .iter()
            .map(|g| {
                let mut cells = vec![
                    g.name.clone(),
                    format_lux(g.em * k),
                    format_lux(g.emin * k),
                    format!("{:.2}", g.uo),
                ];
                if ppfd {
                    cells.push(format!(
                        "{:.1}",
                        g.em * st.ppfd_factor * st.photoperiod * 3600.0 / 1.0e6
                    ));
                }
                Row {
                    key: g.name.clone(),
                    cells,
                    tone: Tone::Normal,
                }
            })
            .collect();
        ui.table("grids", columns, rows).empty(&t.measuring);
        ui.hint(if ppfd {
            let f = [("{f}", format!("{:.4}", st.ppfd_factor))];
            let note = if st.ppfd_from_spectrum {
                fill(&t.ppfd_from_spd, &f)
            } else {
                fill(&t.ppfd_assumed, &f)
            };
            format!("{} {} {}", t.unit_ppfd, note, t.dli_explain)
        } else {
            t.stats_explain.clone()
        })
        .id("stats_explain");
        // melanopic EDI = vertical illuminance at eye height × melanopic DER
        if let Some(g) = st
            .grids
            .iter()
            .find(|g| g.name == GRID_EYE)
            .filter(|_| !ppfd)
        {
            let (mean, min, der) = (g.em, g.emin, st.mel_der);
            let ok = der > 0.0 && min * der >= 250.0;
            let lines = if der > 0.0 {
                vec![
                    fill(
                        &t.mel_values,
                        &[
                            ("{mean}", format_lux(mean * der)),
                            ("{min}", format_lux(min * der)),
                            ("{der}", format!("{der:.2}")),
                        ],
                    ),
                    if ok {
                        t.mel_day_ok.clone()
                    } else {
                        fill(&t.mel_day_low, &[("{min}", format_lux(min * der))])
                    },
                    t.mel_note.clone(),
                ]
            } else {
                vec![
                    fill(
                        &t.mel_no_spd,
                        &[("{mean}", format_lux(mean)), ("{min}", format_lux(min))],
                    ),
                    t.mel_note.clone(),
                ]
            };
            let mark = if der <= 0.0 {
                "◌"
            } else if ok {
                "✓"
            } else {
                "✗"
            };
            ui.notice("melanopic", lines.join("\n"))
                .title(format!("{mark} {}", t.mel_title))
                .tone(if der <= 0.0 {
                    Tone::Normal
                } else if ok {
                    Tone::Good
                } else {
                    Tone::Warning
                })
                .fact("mean", format!("{:.1}", mean * der.max(0.0)))
                .fact("min", format!("{:.1}", min * der.max(0.0)))
                .fact("der", format!("{der:.3}"))
                .hook("melanopic-edi");
        }
    }

    fn placement(&self, ui: &mut Ui<'_, Self>, t: &UiLightScene) {
        let s = &self.s;
        ui.section("placement", &t.step_placement, |ui| {
            // a plan brings its own placement
            if s.scene != "planned" {
                let (lo, hi) = height_range(s);
                ui.slider(
                    "height",
                    if s.scene == "office" || s.scene == "greenhouse" {
                        &t.height_above_floor
                    } else {
                        &t.mounting_height
                    },
                    s.height as f64,
                    lo as f64..=hi as f64,
                )
                .step(0.05)
                .unit("m")
                .live()
                .on_change(|m, v, _| m.s.height = v as f32);
                match s.scene.as_str() {
                    "office" => {
                        ui.slider(
                            "ceiling",
                            &t.ceiling_height,
                            s.ceiling_height as f64,
                            2.4..=4.5,
                        )
                        .step(0.05)
                        .unit("m")
                        .live()
                        .on_change(|m, v, _| {
                            m.s.ceiling_height = v as f32;
                            m.s.height = m.s.height.min(v as f32 - 0.12);
                        });
                    }
                    "facade" => {
                        ui.slider(
                            "wall",
                            &t.distance_to_facade,
                            s.wall_distance as f64,
                            0.2..=6.0,
                        )
                        .step(0.05)
                        .unit("m")
                        .live()
                        .on_change(|m, v, _| m.s.wall_distance = v as f32);
                    }
                    "greenhouse" => {
                        ui.slider(
                            "canopy",
                            &t.canopy_height,
                            s.canopy_height as f64,
                            0.5..=2.2,
                        )
                        .step(0.05)
                        .unit("m")
                        .live()
                        .on_change(|m, v, _| {
                            m.s.canopy_height = v as f32;
                            m.s.height = m.s.height.max(v as f32 + 0.2);
                        });
                        ui.slider(
                            "photoperiod",
                            &t.photoperiod,
                            s.photoperiod as f64,
                            6.0..=24.0,
                        )
                        .step(0.5)
                        .unit("h")
                        .live()
                        .on_change(|m, v, _| m.s.photoperiod = v as f32);
                    }
                    _ => {}
                }
                ui.slider("tilt", &t.tilt, s.tilt as f64, -90.0..=90.0)
                    .step(1.0)
                    .unit("°")
                    .live()
                    .on_change(|m, v, _| m.s.tilt = v as f32);
                ui.toggle("aim_auto", &t.aim_auto, s.rotation.is_none())
                    .on_change(|m, v, _| {
                        m.s.rotation = if v { None } else { Some(m.status.rotation) };
                    });
                if let Some(r) = s.rotation {
                    ui.slider("rotation", &t.rotation, r as f64, -180.0..=180.0)
                        .step(1.0)
                        .unit("°")
                        .live()
                        .on_change(|m, v, _| m.s.rotation = Some(v as f32));
                }
                ui.choice(
                    "count",
                    &t.luminaires,
                    &s.count.to_string(),
                    numbers(count_options(s)),
                )
                .segmented()
                .on_change(|m, key, _| {
                    if let Ok(n) = key.parse() {
                        m.s.count = n;
                    }
                });
                if s.count > 1 && s.scene != "office" {
                    let (lo, hi, step) = match s.scene.as_str() {
                        "street" => (12.0, 60.0, 1.0),
                        "parking" => (8.0, 40.0, 1.0),
                        _ => (0.5, 12.0, 0.1),
                    };
                    ui.slider("spacing", &t.spacing, s.spacing as f64, lo..=hi)
                        .step(step)
                        .unit("m")
                        .live()
                        .on_change(|m, v, _| m.s.spacing = v as f32);
                }
                if s.scene == "street" {
                    ui.choice(
                        "layout",
                        "",
                        &s.street_layout,
                        vec![
                            Opt::new("single", &t.layout_single),
                            Opt::new("opposite", &t.layout_opposite),
                            Opt::new("staggered", &t.layout_staggered),
                        ],
                    )
                    .segmented()
                    .on_change(|m, key, _| m.s.street_layout = key.to_string());
                }
                if matches!(s.scene.as_str(), "street" | "facade") {
                    ui.choice(
                        "finish",
                        "",
                        &s.wall_finish,
                        vec![
                            Opt::new("render", &t.facade_render),
                            Opt::new("brick", &t.facade_brick),
                        ],
                    )
                    .segmented()
                    .on_change(|m, key, _| m.s.wall_finish = key.to_string());
                }
            }
            ui.toggle("figure", &t.person_for_scale, s.show_figure)
                .on_change(|m, v, _| m.s.show_figure = v);
        });
    }

    fn sensors(&self, ui: &mut Ui<'_, Self>, locale: &Locale) {
        let t = &locale.ui.light_scene;
        let motions = &locale.ui.sensor;
        let s = &self.s;
        let st = &self.status;
        ui.section("sensors", &t.step_sensors, |ui| {
            ui.hint(&t.sensors_desc);
            let mut counts = vec![0u32, 1, 2, 3, 4, 6];
            if !counts.contains(&s.sensors) {
                counts.push(s.sensors.min(MAX_SENSORS as u32));
            }
            ui.choice(
                "count",
                &t.sensor_count,
                &s.sensors.to_string(),
                numbers(&counts),
            )
            .segmented()
            .on_change(|m, key, _| {
                if let Ok(n) = key.parse() {
                    m.s.sensors = n;
                }
            });
            if s.sensors == 0 {
                return;
            }
            match self.sensor_file() {
                None => {
                    ui.hint(&t.sensor_none);
                    ui.button("demo", &t.sensor_load_demo)
                        .on_press(|_, cx| cx.intent(intent::LOAD_DEMO_SENSORS));
                }
                Some(current) => {
                    ui.choice(
                        "file",
                        &t.sensor_file,
                        current,
                        self.sensor_names.iter().map(|n| Opt::new(n, n)).collect(),
                    )
                    .on_change(|m, key, _| m.sensor_choice = Some(key.to_string()));
                }
            }
            if s.scene != "office" {
                let height = if s.sensor_height > 0.0 {
                    s.sensor_height
                } else {
                    st.sensor_height.max(1.0)
                };
                ui.slider("height", &t.sensor_height, height as f64, 1.0..=12.0)
                    .step(0.1)
                    .unit("m")
                    .live()
                    .on_change(|m, v, _| m.s.sensor_height = v as f32);
            }
            ui.choice(
                "motion",
                &t.sensor_motion,
                &s.sensor_motion,
                vec![
                    Opt::new("tangential", &motions.tangential),
                    Opt::new("radial", &motions.radial),
                    Opt::new("presence", &motions.presence),
                ],
            )
            .segmented()
            .on_change(|m, key, _| m.s.sensor_motion = key.to_string());
            ui.toggle("dim", &t.sensor_dim, s.sensor_dim)
                .on_change(|m, v, _| m.s.sensor_dim = v);
            if s.sensor_dim {
                ui.choice(
                    "control",
                    "",
                    &s.sensor_control,
                    vec![
                        Opt::new("together", &t.control_together),
                        Opt::new("nearest", &t.control_nearest),
                    ],
                )
                .radio()
                .on_change(|m, key, _| m.s.sensor_control = key.to_string());
                let levels = [0.0f32, 0.1, 0.3, 0.5];
                let level_key = |lv: f32| format!("{lv:.1}");
                let current = levels
                    .iter()
                    .find(|lv| (s.sensor_idle - **lv).abs() < 1e-3)
                    .map(|lv| level_key(*lv))
                    .unwrap_or_default();
                ui.choice(
                    "idle",
                    &t.idle_level,
                    &current,
                    levels
                        .iter()
                        .map(|lv| {
                            Opt::new(
                                level_key(*lv),
                                if *lv == 0.0 {
                                    t.idle_off.clone()
                                } else {
                                    format!("{:.0} %", lv * 100.0)
                                },
                            )
                        })
                        .collect(),
                )
                .segmented()
                .on_change(|m, key, _| {
                    if let Ok(lv) = key.parse() {
                        m.s.sensor_idle = lv;
                    }
                });
            } else {
                ui.hint(&t.sensor_dim_off_note);
            }
            ui.toggle("volume", &t.sensor_volume_3d, s.sensor_volume)
                .on_change(|m, v, _| m.s.sensor_volume = v);
            let h = ("{h}", format!("{:.1}", st.sensor_height));
            ui.hint(match st.sensor_diameter {
                Some(d) => fill(&t.sensor_area, &[("{d}", format!("{d:.1}")), h]),
                None => fill(&t.status_no_area, &[h]),
            })
            .id("area");
        });
    }

    /// Sun and moon over an outdoor scene: on / off, the night, the place,
    /// north in the scene, luminaires off, and what the sky gives.
    fn sky(&self, ui: &mut Ui<'_, Self>, t: &UiLightScene) {
        let s = &self.s;
        let st = &self.status;
        ui.section("moon", &t.moon_title, |ui| {
            // switched on: tonight, at the place picked last
            ui.toggle("on", &t.moon_on, s.moon).on_change(|m, on, cx| {
                m.s.moon = on;
                if on {
                    if moon::parse_date(&cx.env.today).is_some() {
                        m.s.moon_date = cx.env.today.clone();
                    }
                    if let Some(place) = m.place.clone() {
                        m.set_place(place);
                    }
                }
            });
            ui.hint(&t.moon_desc);
            if !st.outdoor {
                ui.hint(&t.moon_indoor).id("indoor");
            }
            if !s.moon {
                return;
            }
            ui.row(|ui| {
                ui.text("date", &t.moon_date, &s.moon_date)
                    .date()
                    .on_change(|m, text, _| {
                        if moon::parse_date(text).is_some() {
                            m.s.moon_date = text.to_string();
                        }
                    });
                ui.button("full", &t.moon_full).on_press(|m, _| {
                    if let Some(date) = m.s.moon_time().and_then(|mt| moon::next_full_moon(&mt)) {
                        m.s.moon_date = date;
                    }
                });
            });
            ui.slider("time", &t.moon_time, s.moon_hour as f64, 0.0..=23.75)
                .step(0.25)
                .unit("h")
                .live()
                .on_change(|m, v, _| m.s.moon_hour = v as f32);
            ui.row(|ui| {
                let place = self
                    .place
                    .as_ref()
                    .map(|p| p.label.clone())
                    .unwrap_or_else(|| format!("{:.2}°, {:.2}°", s.moon_lat, s.moon_lon));
                ui.label(fill(&t.moon_place, &[("{place}", place)]))
                    .id("place");
                if ui.env().has(CAP_PLACE_PICKER) {
                    ui.button("pick", &t.moon_pick)
                        .on_press(|_, cx| cx.intent(intent::PICK_PLACE));
                }
            });
            ui.slider("north", &t.moon_north, s.north_deg as f64, 0.0..=355.0)
                .step(5.0)
                .unit("°")
                .live()
                .on_change(|m, v, _| m.s.north_deg = v as f32);
            ui.toggle("lamps_off", &t.moon_lamps_off, s.lamps_off)
                .on_change(|m, v, _| m.s.lamps_off = v);
            let readout = st
                .sky
                .as_ref()
                .map(|sk| sky_readout(t, sk))
                .unwrap_or_default();
            if !readout.is_empty() {
                ui.label(readout).tone(Tone::Accent).id("readout");
            }
        })
        .closed();
    }

    /// Emergency lighting of a planned scene: emergency mode, the plan's
    /// markings on / off (off = as a person escaping sees it), walking a
    /// route at eye height, and the check of the measured points against
    /// the plan's standard.
    fn emergency(&self, ui: &mut Ui<'_, Self>, t: &UiLightScene) {
        let s = &self.s;
        let st = &self.status;
        let standard = self
            .plan
            .as_ref()
            .map(|p| p.standard.clone())
            .unwrap_or_default();
        ui.section(
            "emergency",
            format!("{} · {}", t.em_title, standard.name),
            |ui| {
                ui.toggle("mode", &t.em_mode, s.emergency_mode)
                    .on_change(|m, v, _| m.s.emergency_mode = v);
                ui.hint(&t.em_mode_desc);
                if s.emergency_mode {
                    // in steps of 1 %
                    let a = (st.adaptation * 100.0).round() / 100.0;
                    ui.label(if a < 0.98 {
                        fill(&t.em_adapting, &[("{pct}", format!("{:.0}", a * 100.0))])
                    } else {
                        fill(
                            &t.em_adapted,
                            &[("{stops}", format!("{:.0}", a * EMERGENCY_ADAPT_STOPS))],
                        )
                    })
                    .id("adaptation");
                    ui.button("replay", &t.em_replay).on_press(|m, _| {
                        m.s.emergency_replay = m.s.emergency_replay.wrapping_add(1);
                    });
                }
                ui.toggle("marks", &t.em_marks, s.emergency_marks)
                    .on_change(|m, v, _| m.s.emergency_marks = v);
                if !s.emergency_marks {
                    ui.hint(&t.em_marks_off).id("marks_off");
                }
                let routes = st.routes.len();
                if routes > 0 {
                    if routes > 1 {
                        ui.choice(
                            "route",
                            "",
                            &s.walk_route.to_string(),
                            (0..routes)
                                .map(|i| {
                                    Opt::new(
                                        i.to_string(),
                                        fill(&t.em_route, &[("{n}", (i + 1).to_string())]),
                                    )
                                })
                                .collect(),
                        )
                        .chips()
                        .on_change(|m, key, _| {
                            if let Ok(i) = key.parse() {
                                m.s.walk_route = i;
                                m.s.walk = Some(0.0);
                                m.s.walk_play = false;
                            }
                        });
                    }
                    let pos = self.walk_pos();
                    let len = st.routes.get(s.walk_route as usize).copied().unwrap_or(0.0);
                    ui.slider("walk", &t.em_walk, pos as f64, 0.0..=1.0)
                        .step(0.005)
                        .shown_as(fill(
                            &t.em_walk_at,
                            &[
                                ("{m}", format!("{:.1}", pos * len)),
                                ("{len}", format!("{len:.1}")),
                            ],
                        ))
                        .live()
                        .on_change(|m, v, _| {
                            m.s.walk = Some(v as f32);
                            m.s.walk_play = false;
                        });
                    ui.row(|ui| {
                        ui.button(
                            "play",
                            if st.walk_playing {
                                &t.em_walk_pause
                            } else {
                                &t.em_walk_play
                            },
                        )
                        .on_press(|m, _| {
                            let pos = m.walk_pos();
                            if m.status.walk_playing {
                                m.s.walk = Some(pos);
                                m.s.walk_play = false;
                            } else {
                                m.s.walk = Some(if pos >= 0.999 { 0.0 } else { pos });
                                m.s.walk_play = true;
                            }
                        });
                        if st.walk.is_some() {
                            ui.button("exit", &t.em_walk_exit).on_press(|m, _| {
                                m.s.walk = None;
                                m.s.walk_play = false;
                            });
                        }
                    });
                }
                self.emergency_checks(ui, t, &standard);
            },
        );
    }

    fn emergency_checks(&self, ui: &mut Ui<'_, Self>, t: &UiLightScene, standard: &EmStandard) {
        let s = &self.s;
        if !s.emergency_mode {
            ui.hint(&t.em_off_hint).id("checks_hint");
            return;
        }
        if s.mode != "points" {
            ui.button("measure", &t.em_measure)
                .on_press(|m, _| m.s.mode = "points".into());
            return;
        }
        let checks = emergency_checks(&self.status.grids, standard, t);
        if checks.is_empty() {
            ui.hint(&t.measuring).id("checks_hint");
            return;
        }
        for check in checks {
            ui.column(|ui| {
                ui.label(format!(
                    "{} {}",
                    if check.ok { "✓" } else { "✗" },
                    check.label
                ))
                .tone(if check.ok { Tone::Good } else { Tone::Error })
                .fact("ok", check.ok)
                .id(&format!("check_{}", check.key));
                ui.hint(check.text)
                    .id(&format!("check_{}_values", check.key));
            })
            .tight();
        }
        ui.hint(&t.em_check_note).id("checks_note");
    }

    fn light_and_camera(&self, ui: &mut Ui<'_, Self>, t: &UiLightScene) {
        let s = &self.s;
        let st = &self.status;
        ui.section("light", &t.light_camera, |ui| {
            let from_file = st
                .cct_file
                .map(|c| format!(" ({c:.0} K)"))
                .unwrap_or_default();
            ui.toggle(
                "cct_file",
                format!("{}{}", t.cct_from_file, from_file),
                s.cct.is_none(),
            )
            .on_change(|m, v, _| {
                m.s.cct = if v {
                    None
                } else {
                    Some(m.status.cct.max(2000.0))
                };
            });
            if let Some(cct) = s.cct {
                ui.slider("cct", &t.cct, cct as f64, 2000.0..=6500.0)
                    .step(50.0)
                    .unit("K")
                    .live()
                    .on_change(|m, v, _| m.s.cct = Some(v as f32));
            }
            ui.slider("haze", &t.haze, (s.haze * 100.0) as f64, 0.0..=100.0)
                .step(1.0)
                .unit("%")
                .live()
                .on_change(|m, v, _| m.s.haze = (v / 100.0) as f32);
            ui.slider("exposure", &t.exposure, s.exposure_ev as f64, -4.0..=4.0)
                .step(0.1)
                .unit("EV")
                .live()
                .on_change(|m, v, _| m.s.exposure_ev = v as f32);
            ui.toggle("glare", &t.glare, s.glare)
                .on_change(|m, v, _| m.s.glare = v);
            ui.toggle("denoise", &t.denoise, s.denoise)
                .on_change(|m, v, _| m.s.denoise = v);
            ui.choice(
                "bounces",
                &t.bounces,
                &s.bounces.to_string(),
                numbers(&[1, 2, 3, 4, 6]),
            )
            .segmented()
            .on_change(|m, key, _| {
                if let Ok(n) = key.parse() {
                    m.s.bounces = n;
                }
            });
            ui.row(|ui| {
                ui.button("reset_view", &t.reset_view)
                    .on_press(|m, _| m.s.reset_view += 1);
                ui.button("restart", &t.restart)
                    .help(&t.restart_tip)
                    .on_press(|_, cx| cx.intent(intent::RESTART_TRACER));
            });
            ui.hint(&t.nav_hint);
        })
        .closed();
    }

    fn advanced(&self, ui: &mut Ui<'_, Self>, t: &UiLightScene) {
        let s = &self.s;
        let st = &self.status;
        ui.section("advanced", &t.advanced, |ui| {
            let mut gpu = Opt::new("gpu", "GPU");
            gpu.enabled = self.gpu;
            ui.choice(
                "compute",
                &t.compute,
                if self.gpu { s.compute.as_str() } else { "cpu" },
                vec![gpu, Opt::new("cpu", "CPU")],
            )
            .segmented()
            .on_change(|m, key, _| m.s.compute = key.to_string());
            ui.choice(
                "samples",
                &t.per_pixel,
                &s.samples.to_string(),
                numbers(&[64, 256, 768, 2048]),
            )
            .segmented()
            .on_change(|m, key, _| {
                if let Ok(n) = key.parse() {
                    m.s.samples = n;
                }
            });
            ui.choice(
                "point_samples",
                &t.per_point,
                &s.point_samples.to_string(),
                numbers(&[256, 1024, 4096]),
            )
            .segmented()
            .on_change(|m, key, _| {
                if let Ok(n) = key.parse() {
                    m.s.point_samples = n;
                }
            });
            ui.choice(
                "passes",
                &t.per_frame,
                &s.passes.to_string(),
                numbers(&[1, 2, 4]),
            )
            .segmented()
            .on_change(|m, key, _| {
                if let Ok(n) = key.parse() {
                    m.s.passes = n;
                }
            });
            ui.hint(format!(
                "{}\n{}",
                fill(
                    &t.samples_line,
                    &[
                        ("{s}", st.samples.to_string()),
                        ("{smax}", st.max_samples.to_string()),
                        ("{p}", st.probe_samples.to_string()),
                        ("{pmax}", st.probe_max_samples.to_string()),
                        ("{key}", format!("{:.0}", st.key_lux)),
                    ],
                ),
                t.cpu_note
            ))
            .id("samples_line");
        })
        .closed();
    }
}

/// Lux, or µmol/m²/s where the scene shows PPFD.
fn shown_factor(st: &Status) -> f32 {
    if st.ppfd_factor > 0.0 {
        st.ppfd_factor
    } else {
        1.0
    }
}

/// One line of the emergency check.
#[derive(Clone, Debug, PartialEq)]
pub struct EmergencyCheck {
    /// `"route"`, `"band"`, `"stairs"`, `"open"`, `"points"`.
    pub key: &'static str,
    pub label: String,
    pub ok: bool,
    /// The measured values against what is required.
    pub text: String,
}

/// The measured grids of a planned scene in emergency mode against what
/// the plan's standard requires.
/// The panel's settings for a designer's plan: the planned scene, its
/// sensors (only detecting until their control is turned on, else nobody
/// in a zone dims every luminaire to its idle level), the designer's
/// emergency mode (arriving in it replays the power failure).
pub fn planned(sync: &SyncSettings, plan: &ScenePlan) -> SyncSettings {
    let mut s = sync.switched_to(eulumdat_scene::scene::SceneKind::Planned);
    s.sensors = plan.sensors.len().min(MAX_SENSORS) as u32;
    s.sensor_height = plan.sensor_height;
    s.sensor_dim = false;
    if plan.emergency.is_some() {
        s.emergency_mode = plan.emergency_mode;
        if plan.emergency_mode {
            s.emergency_replay = s.emergency_replay.wrapping_add(1);
        }
    }
    s
}

pub fn emergency_checks(
    grids: &[GridStat],
    req: &EmStandard,
    t: &UiLightScene,
) -> Vec<EmergencyCheck> {
    struct Raw {
        key: &'static str,
        label: String,
        emin: f32,
        emax: f32,
        avg: f32,
        /// Required minimum, largest Emax / Emin, required average (0 = no
        /// such rule).
        min: f32,
        ratio: f32,
        avg_min: f32,
    }
    let find = |name: &str| grids.iter().find(|g| g.name == name);
    // a grid's minimum together with its band edges (the central band)
    let with_band = |centre: &str, band: &str| match (find(centre), find(band)) {
        (Some(c), Some(b)) => Some((c.emin.min(b.emin), c.emax.max(b.emax))),
        (Some(c), None) => Some((c.emin, c.emax)),
        _ => None,
    };
    let mut raw: Vec<Raw> = Vec::new();
    if let Some(g) = find(GRID_ROUTE).filter(|_| req.route_centre_lx > 0.0) {
        // the centre line (with its ratio unless that is taken over the band)
        raw.push(Raw {
            key: "route",
            label: t.em_check_route.clone(),
            emin: g.emin,
            emax: g.emax,
            avg: 0.0,
            min: req.route_centre_lx,
            ratio: if req.ratio_over_band {
                0.0
            } else {
                req.route_ratio
            },
            avg_min: 0.0,
        });
    }
    if let Some((emin, emax)) =
        with_band(GRID_ROUTE, GRID_ROUTE_BAND).filter(|_| req.route_band_lx > 0.0)
    {
        let avg = find(GRID_ROUTE).map_or(0.0, |c| match find(GRID_ROUTE_BAND) {
            // the band grid holds both edges: it weighs twice
            Some(b) => (c.em + 2.0 * b.em) / 3.0,
            None => c.em,
        });
        raw.push(Raw {
            key: "band",
            label: t.em_check_band.clone(),
            emin,
            emax,
            avg,
            min: req.route_band_lx,
            ratio: if req.ratio_over_band {
                req.route_ratio
            } else {
                0.0
            },
            avg_min: req.route_avg_lx,
        });
    }
    if let Some((emin, emax)) = with_band(GRID_STAIRS, GRID_STAIRS_BAND) {
        raw.push(Raw {
            key: "stairs",
            label: t.em_check_stairs.clone(),
            emin,
            emax,
            avg: 0.0,
            min: req.stairs_lx,
            ratio: 0.0,
            avg_min: 0.0,
        });
    }
    if let Some(g) = find(GRID_OPEN_AREA) {
        raw.push(Raw {
            key: "open",
            label: if req.area_border_m > 0.0 {
                t.em_check_open.clone()
            } else {
                t.em_check_room.clone()
            },
            emin: g.emin,
            emax: g.emax,
            avg: g.em,
            min: req.area_lx,
            ratio: req.area_ratio,
            avg_min: req.area_avg_lx,
        });
    }
    if let Some(g) = find(GRID_EMPHASIS).filter(|_| req.vertical_lx > 0.0) {
        raw.push(Raw {
            key: "points",
            label: t.em_check_points.clone(),
            emin: g.emin,
            emax: g.emax,
            avg: 0.0,
            min: req.vertical_lx,
            ratio: 0.0,
            avg_min: 0.0,
        });
    }
    raw.into_iter()
        .map(|c| {
            let mut ok = c.emin >= c.min;
            let mut text = fill(
                &t.em_check_min,
                &[("{v}", format_lux(c.emin)), ("{req}", format!("{}", c.min))],
            );
            if c.avg_min > 0.0 {
                ok &= c.avg >= c.avg_min;
                text.push_str(" · ");
                text.push_str(&fill(
                    &t.em_check_avg,
                    &[
                        ("{v}", format_lux(c.avg)),
                        ("{req}", format!("{}", c.avg_min)),
                    ],
                ));
            }
            if c.ratio > 0.0 {
                let v = if c.emin > 0.0 {
                    c.emax / c.emin
                } else {
                    f32::INFINITY
                };
                ok &= v <= c.ratio;
                let shown = if v.is_finite() {
                    format!("{v:.1}")
                } else {
                    "∞".into()
                };
                text.push_str(" · ");
                text.push_str(&fill(
                    &t.em_check_ratio,
                    &[("{v}", shown), ("{req}", format!("{}", c.ratio))],
                ));
            }
            EmergencyCheck {
                key: c.key,
                label: c.label,
                ok,
                text,
            }
        })
        .collect()
}

/// The false-colour legend's size (points).
const LEGEND_SIZE: (f64, f64) = (236.0, 118.0);

/// The false-colour ramp with its values and the isoline step. The text is
/// drawn in `currentColor`: the renderer gives it the ink of its theme.
pub fn legend_svg(st: &Status, env: &Env) -> String {
    let t = &env.locale.ui.light_scene;
    let k = shown_factor(st);
    let top = if st.ppfd_factor > 0.0 {
        format!("{:.0} {}", st.lux_max * k, t.unit_ppfd)
    } else {
        format!("{:.0} lx", st.lux_max)
    };
    let mid = format!("{:.0}", st.lux_max * 0.5 * k);
    let lines = fill(
        &t.legend_lines,
        &[("{step}", format!("{:.0}", st.iso_step * k))],
    );
    let (w, h) = LEGEND_SIZE;
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    format!(
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">"##,
            r##"<defs><linearGradient id="ramp" x1="0" y1="1" x2="0" y2="0">"##,
            r##"<stop offset="0" stop-color="#440154"/><stop offset="0.25" stop-color="#3b528b"/>"##,
            r##"<stop offset="0.5" stop-color="#21918c"/><stop offset="0.75" stop-color="#5ec962"/>"##,
            r##"<stop offset="1" stop-color="#fde725"/></linearGradient></defs>"##,
            r##"<rect x="0" y="4" width="10" height="110" rx="3" fill="url(#ramp)"/>"##,
            r##"<g font-family="-apple-system, 'Segoe UI', 'Helvetica Neue', Arial, sans-serif" font-size="10" fill="currentColor">"##,
            r##"<text x="18" y="13">{top}</text><text x="18" y="62">{mid}</text><text x="18" y="113">0</text>"##,
            r##"<text x="{w}" y="113" text-anchor="end">{lines}</text></g></svg>"##
        ),
        w = w,
        h = h,
        top = esc(&top),
        mid = esc(&mid),
        lines = esc(&lines),
    )
}

#[cfg(test)]
mod tests;
