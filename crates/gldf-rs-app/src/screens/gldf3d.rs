//! The 3D view of a variant of the app's GLDF document (the GLDF
//! editor's): its model as a plain picture that turns (no light traced,
//! the same software drawing as the File Viewer's), and, where a shell
//! hosts eulumdat-scene's path tracer, the Light scene: the variant's light
//! from its photometry in a street, an office, with the illuminance
//! calculated. One 3D engine for both: eulumdat-scene's mesh of the .l3d.

use crate::l3d_render::{self, Colours, View};
use crate::ui::node::Claims;
use crate::ui::{key_of, Effect, Env, LinkPairs, Opt, PointerPhase, Resource, Screen, Ui};

use super::gldf::{doc_of, g, text_in};

/// A shell that shows the Light scene beside this panel (the web: under
/// it, in the page).
pub const CAP_LIGHT_SCENE: &str = "gldf_scene_beside";

/// What the Light scene (eulumdat-scene's path tracer) shows of one
/// variant: its light as one luminaire, and its body.
#[derive(Clone)]
pub struct SceneLuminaire {
    pub name: String,
    /// The first emitter's photometry, at the variant's flux and power.
    pub ldt: eulumdat::Eulumdat,
    /// The variant's .l3d as a mesh; none without a model.
    pub mesh: Option<std::sync::Arc<eulumdat_scene::mesh::LuminaireMesh>>,
    /// The scene its mounting speaks for (ceiling: the office; wall: the
    /// facade; ground: the street); none where it says nothing.
    pub scene: Option<eulumdat_scene::scene::SceneKind>,
}

/// Variant `index` of the product for the Light scene; none without a
/// photometry that reads as EULUMDAT or IES.
pub fn scene_luminaire(state: &gldf_rs_editor::GldfState, index: usize) -> Option<SceneLuminaire> {
    use gldf_rs::PhotometryExportFormat::Ldt;
    let product = &state.product;
    let variant = product
        .product_definitions
        .variants
        .as_ref()?
        .variant
        .get(index)?;
    let general = &product.general_definitions;
    let ldt = gldf_rs::resolve_variant_photometries(&product.product_definitions, variant, general)
        .iter()
        .find_map(|r| {
            let file = general
                .photometries
                .iter()
                .flat_map(|p| p.photometry.iter())
                .find(|p| p.id == r.photometry_id)?
                .photometry_file_reference
                .as_ref()?;
            let raw = super::gldf::embedded(state, &file.file_id)?;
            let text = gldf_rs::patch_photometry_for_variant(raw, r.lumens, r.watts, Ldt)
                .or_else(|| gldf_rs::photometry::convert_raw_photometry(raw, Ldt))?;
            eulumdat::Eulumdat::parse(&String::from_utf8_lossy(&text)).ok()
        })
        // (a variant that names no emitter: the product's first photometry)
        .or_else(|| {
            general
                .photometries
                .iter()
                .flat_map(|p| p.photometry.iter())
                .find_map(|p| {
                    let file = p.photometry_file_reference.as_ref()?;
                    let raw = super::gldf::embedded(state, &file.file_id)?;
                    let text = gldf_rs::photometry::convert_raw_photometry(raw, Ldt)?;
                    eulumdat::Eulumdat::parse(&String::from_utf8_lossy(&text)).ok()
                })
        })?;
    let mesh = model_file(state, index)
        .and_then(|file| super::gldf::embedded(state, file))
        .and_then(|l3d| eulumdat_scene::l3d::mesh_source_from_l3d(l3d))
        .and_then(|mut source| {
            // (the variant's housing colour on the housing, the other materials their own)
            source.body = housing_colour(product, variant);
            eulumdat_scene::mesh::LuminaireMesh::from_source(&source)
        })
        .map(std::sync::Arc::new);
    let scene = variant.mountings.as_ref().and_then(|m| {
        use eulumdat_scene::scene::SceneKind;
        if m.ceiling.is_some() || m.working_plane.is_some() {
            Some(SceneKind::Office)
        } else if m.wall.is_some() {
            Some(SceneKind::Facade)
        } else if m.ground.is_some() {
            Some(SceneKind::Street)
        } else {
            None
        }
    });
    let name = text_in(variant.name.as_ref(), &state.active_language);
    Some(SceneLuminaire {
        name: if name.is_empty() {
            variant.id.clone()
        } else {
            name
        },
        ldt,
        mesh,
        scene,
    })
}

/// The housing colour of a variant as sRGB: its first with a RAL number,
/// else the product's default.
pub fn housing_colour(
    product: &gldf_rs::GldfProduct,
    variant: &gldf_rs::gldf::Variant,
) -> Option<[f32; 3]> {
    let of = |attributes: Option<&gldf_rs::gldf::product_definitions::DescriptiveAttributes>| {
        attributes?
            .marketing
            .as_ref()?
            .housing_colors
            .as_ref()?
            .housing_color
            .iter()
            .find_map(|c| gldf_rs::ral::by_number(c.ral?))
            .map(|e| e.rgb_f32())
    };
    of(variant.descriptive_attributes.as_ref()).or_else(|| {
        of(product
            .product_definitions
            .product_meta_data
            .as_ref()?
            .descriptive_attributes
            .as_ref())
    })
}

/// The file of the model of variant `index`.
fn model_file(state: &gldf_rs_editor::GldfState, index: usize) -> Option<&str> {
    let product = &state.product;
    let geometry_id = &product
        .product_definitions
        .variants
        .as_ref()?
        .variant
        .get(index)?
        .geometry
        .as_ref()?
        .model_geometry_reference
        .as_ref()?
        .geometry_id;
    let model = product
        .general_definitions
        .geometries
        .as_ref()?
        .model_geometry
        .iter()
        .find(|g| &g.id == geometry_id)?;
    let id = &model.geometry_file_reference.first()?.file_id;
    state.embedded_files.contains_key(id).then_some(id.as_str())
}

/// The housing colour of variant `index` (its first RAL colour), sRGB.
fn housing_of(state: &gldf_rs_editor::GldfState, index: usize) -> Option<[f32; 3]> {
    state
        .product
        .product_definitions
        .variants
        .as_ref()?
        .variant
        .get(index)?
        .descriptive_attributes
        .as_ref()?
        .marketing
        .as_ref()?
        .housing_colors
        .as_ref()?
        .housing_color
        .iter()
        .find_map(|c| c.ral)
        .and_then(gldf_rs::ral::by_number)
        .map(|e| e.rgb_f32())
}

/// The picture's size (the File Viewer's).
const PICTURE: (u32, u32) = (900, 600);

/// The panel: the variant shown, and how.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gldf3dPanel {
    pub variant: usize,
    /// `"scene"`: the Light scene (where the shell hosts it); else the
    /// model alone.
    pub view: String,
    /// The view the model is seen from, and a drag under way.
    pub turn: View,
    grab: Option<([f64; 2], View)>,
}

impl Gldf3dPanel {
    /// The Light scene is shown (the shell follows this).
    pub fn in_scene(&self, env: &Env) -> bool {
        self.view == "scene" && env.has(CAP_LIGHT_SCENE)
    }

    /// The variant's model, turned by dragging it.
    fn model(&self, ui: &mut Ui<'_, Self>, env: &Env) {
        let lang = env.lang.as_str();
        let doc = doc_of(env);
        let (rev, file, colours) = {
            let d = doc.lock().unwrap_or_else(|e| e.into_inner());
            (
                d.rev,
                model_file(&d.state, self.variant).map(str::to_string),
                Colours {
                    housing: housing_of(&d.state, self.variant)
                        .unwrap_or(Colours::default().housing),
                    ..Colours::default()
                },
            )
        };
        let Some(file) = file else {
            ui.hint(g("gldf.bevy.no_l3d", lang)).id("no_model");
            return;
        };
        let view = self.turn;
        let key = key_of(&(
            &file,
            rev,
            self.variant,
            (view.azimuth * 10.0) as i32,
            (view.elevation * 10.0) as i32,
            (view.zoom * 100.0) as i32,
        ));
        let picture = ui.resource("model", key, move |_, _| {
            let d = doc.lock().unwrap_or_else(|e| e.into_inner());
            let drawn = super::gldf::embedded(&d.state, &file).and_then(|b| l3d_render::model(b));
            Resource::bytes(
                "image/png",
                drawn
                    .map(|m| l3d_render::png(&m, view, PICTURE, colours))
                    .unwrap_or_default(),
            )
        });
        ui.graphic("model", [0.0, 0.0, PICTURE.0 as f64, PICTURE.1 as f64])
            .image(picture)
            .claims(Claims::Drag)
            .cursor("grab")
            // (as high as the window gives)
            .height(-1.0)
            .alt(&env.locale.ui.gldf.model_3d)
            .on_pointer(|m, p, _| match p.phase {
                PointerPhase::Down => m.grab = Some(([p.x, p.y], m.turn)),
                PointerPhase::Move | PointerPhase::Up => {
                    if let Some((from, start)) = m.grab {
                        m.turn = start.dragged((p.x - from[0]) as f32, (p.y - from[1]) as f32);
                        if p.phase == PointerPhase::Up {
                            m.grab = None;
                        }
                    }
                }
                PointerPhase::Cancel => m.grab = None,
                _ => {}
            })
            .hook("gldf-l3d");
        ui.row(|ui| {
            ui.hint(&env.locale.ui.gldf.drag_turn).id("hint");
            let t = &env.locale.ui.gldf;
            for (key, label, az, el) in [
                ("below", &t.view_below, 35.0, -20.0),
                ("front", &t.view_front, 0.0, 0.0),
                ("side", &t.view_side, 90.0, 0.0),
                ("top", &t.view_top, 0.0, 89.0),
            ] {
                ui.button(key, label).on_press(move |m, _| {
                    m.turn = View {
                        azimuth: az,
                        elevation: el,
                        zoom: 1.0,
                    }
                });
            }
            for (key, label, by) in [("zoom_in", "+", 1.25_f32), ("zoom_out", "−", 0.8)] {
                ui.button(key, label)
                    .on_press(move |m, _| m.turn.zoom = (m.turn.zoom * by).clamp(0.2, 8.0));
            }
        })
        .wrap()
        .id("views");
    }
}

impl Screen for Gldf3dPanel {
    const ROUTE: &'static str = "gldf-3d-panel";

    fn open(_env: &Env, link: &LinkPairs) -> Self {
        let of = |key: &str| link.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
        Self {
            variant: of("variant").and_then(|v| v.parse().ok()).unwrap_or(0),
            view: of("view")
                .filter(|v| *v == "scene")
                .unwrap_or_default()
                .to_string(),
            ..Default::default()
        }
    }

    fn link(&self) -> LinkPairs {
        let mut link = vec![("variant".into(), self.variant.to_string())];
        if !self.view.is_empty() {
            link.push(("view".into(), self.view.clone()));
        }
        link
    }

    fn view(&self, ui: &mut Ui<'_, Self>) {
        let env = ui.env();
        let lang = env.lang.as_str();
        let title = g("gldf.bevy_viewer.title", lang);
        ui.screen().title(&title);
        let about = if self.in_scene(env) {
            "gldf.bevy_viewer.scene_description"
        } else {
            "gldf.bevy_viewer.model_description"
        };
        ui.hint(g(about, lang)).id("about");
        let (open, name, variants) = {
            let doc = doc_of(env);
            let doc = doc.lock().unwrap_or_else(|e| e.into_inner());
            let text_lang = doc.state.active_language.clone();
            let variants: Vec<String> = doc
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
                            let name = if name.is_empty() { v.id.clone() } else { name };
                            // the housing colour tells the variants apart
                            let colour = v
                                .descriptive_attributes
                                .as_ref()
                                .and_then(|a| a.marketing.as_ref())
                                .and_then(|m| m.housing_colors.as_ref())
                                .and_then(|hc| hc.housing_color.first())
                                .and_then(|c| c.ral)
                                .and_then(gldf_rs::ral::by_number)
                                .map(|ral| ral.fallback_name(lang).to_string());
                            match colour {
                                Some(colour) => format!("{name} · {colour}"),
                                None => name,
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            (doc.open, doc.name.clone(), variants)
        };
        if !open {
            ui.hint(g("gldf.overview.no_file", lang)).id("no_file");
        } else if variants.is_empty() {
            ui.hint(g("gldf.bevy_viewer.no_variants", lang))
                .id("no_variants");
        } else {
            ui.value("file", "GLDF", &name);
            let options: Vec<Opt> = variants
                .iter()
                .enumerate()
                .map(|(i, v)| Opt::new(i.to_string(), v))
                .collect();
            ui.choice(
                "variant",
                g("gldf.bevy_viewer.variant_label", lang).trim_end_matches(':'),
                &self.variant.min(variants.len() - 1).to_string(),
                options,
            )
            .hook("gldf-3d-variant")
            .on_change(|m, key, _| {
                if let Ok(i) = key.parse() {
                    m.variant = i;
                }
            });
            if env.has(CAP_LIGHT_SCENE) {
                ui.choice(
                    "view",
                    g("gldf.bevy_viewer.engine", lang),
                    if self.view == "scene" {
                        "scene"
                    } else {
                        "model"
                    },
                    vec![
                        Opt::new("model", g("gldf.bevy_viewer.view_model", lang)),
                        Opt::new("scene", g("gldf.bevy_viewer.engine_scene", lang)),
                    ],
                )
                .segmented()
                .on_change(|m, key, _| {
                    m.view = if key == "scene" {
                        "scene".into()
                    } else {
                        String::new()
                    };
                });
            }
            if !self.in_scene(env) {
                self.model(ui, env);
            }
        }
        // back to (or into) the editor of the document
        ui.button("editor", &env.locale.ui.gldf.title)
            .on_press(|_, cx| {
                cx.effect(Effect::Navigate {
                    route: super::gldf::GldfEditor::ROUTE.into(),
                    link: Vec::new(),
                })
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::AppCtx;
    use crate::app::AppExt as _;
    use crate::ui::{Session, UiEvent, Value};

    /// The body keeps the colours of its materials (the L3D's MTL files).
    #[test]
    fn the_body_of_a_model_has_its_colours() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../gldf-rs-wasm/src/static/slv_tria_2.gldf"
        );
        let app = AppCtx::new();
        app.open_file("slv_tria_2.gldf", &std::fs::read(path).unwrap())
            .unwrap();
        let env = Env::new("en").in_app(&app);
        let doc = doc_of(&env);
        let doc = doc.lock().unwrap();
        // (this model names materials but carries no MTL: the usual grey)
        let mesh = scene_luminaire(&doc.state, 0)
            .unwrap()
            .mesh
            .expect("a model");
        assert!(mesh.tris.iter().all(|t| t.e1[3].to_bits() == 0));
        // the variant's housing colour paints the whole body
        let mut state = doc.state.clone();
        {
            use gldf_rs::gldf::product_definitions::{HousingColor, HousingColors};
            let variant = &mut state
                .product
                .product_definitions
                .variants
                .as_mut()
                .unwrap()
                .variant[0];
            let marketing = variant
                .descriptive_attributes
                .get_or_insert_with(Default::default)
                .marketing
                .get_or_insert_with(Default::default);
            marketing.housing_colors = Some(HousingColors {
                housing_color: vec![HousingColor {
                    ral: Some(3020),
                    locale: Default::default(),
                }],
            });
        }
        let mesh = scene_luminaire(&state, 0).unwrap().mesh.expect("a model");
        let red = eulumdat_scene::mesh::unpack_colour(mesh.tris[0].e1[3].to_bits()).unwrap();
        assert!(red.x > 3.0 * red.y && red.x > 3.0 * red.z, "{red}");
    }

    #[test]
    fn the_variant_of_the_apps_gldf() {
        let app = AppCtx::new();
        let env = Env::new("en").in_app(&app);
        let s = Session::<Gldf3dPanel>::open(env.clone(), &Vec::new());
        assert!(s.table().get("no_file").is_some());
        // the GLDF of the road luminaire, opened by the app
        let road = include_bytes!("../../samples/road_luminaire.ldt");
        let bytes = crate::gldf_export::luminaire_gldf("road_luminaire.ldt", road).unwrap();
        app.open_file("road.gldf", &bytes).unwrap();
        let mut s = Session::<Gldf3dPanel>::open(env, &vec![("variant".into(), "0".into())]);
        assert!(s.table().get("variant").is_some());
        s.dispatch(UiEvent::change("variant", Value::Text("0".into())));
        assert_eq!(s.model().variant, 0);
        assert_eq!(
            s.model().link(),
            vec![("variant".to_string(), "0".to_string())]
        );
        // the Light scene's luminaire: the variant's light (no model here)
        let doc = doc_of(s.env());
        let doc = doc.lock().unwrap();
        let lum = scene_luminaire(&doc.state, 0).expect("a photometry");
        assert!(lum.ldt.luminous_flux() > 0.0 && lum.mesh.is_none());
        assert!(
            s.table().problems().is_empty(),
            "{:?}",
            s.table().problems()
        );
    }
}
