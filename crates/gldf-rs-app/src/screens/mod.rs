//! The tools' screens, written once for every platform. Each module holds
//! a screen's model, its `view` and its handlers (see [`crate::ui`]).
//!
//! - [`gldf`]: the GLDF editor (gldf.icu's editor: the pages of a product,
//!   every edit through gldf-rs-editor's reducer).
//! - [`gldf3d`]: the 3D view of a variant (its model; the Light scene where
//!   a shell hosts it).
//! - [`l3d`]: the L3D editor (a luminaire's 3D file: parts, joints, light
//!   emitting objects, geometry files; standalone or the model of the GLDF
//!   product).
//! - [`lisp`] (feature `lisp`): the Lisp console (AutoLISP with the GLDF
//!   functions; edits go through the editor's reducer).
//! - [`catalog`]: the tools as a shell lists them (titles, groups).
//!
//! The protocol's gallery (every node kind on one screen, what a renderer
//! is built and tested against) is [`gldf_rs_ui::screens::gallery`], opened
//! here too where the feature `gallery` is on.

use eulumdat::diagram::SvgTheme;

use crate::ui::{DynSession, Env, LinkPairs, Screen, Session};

pub mod batch;
pub mod catalog;
pub mod gldf;
pub mod gldf3d;
pub mod l3d;
pub mod light_scene;
#[cfg(feature = "lisp")]
pub mod lisp;

/// The platform draws SVG in the page's own colours (CSS variables): the
/// web. Elsewhere a picture carries the light or dark set.
pub const CAP_CSS_VARIABLES: &str = "css_variables";

/// The colours and labels of the core's diagrams for where the screen
/// runs: the web's own theme through CSS variables, else the light or the
/// dark set; labels in the user's language.
pub fn svg_theme(env: &Env) -> SvgTheme {
    if env.has(CAP_CSS_VARIABLES) {
        SvgTheme::css_variables_with_locale(&env.locale)
    } else if env.dark {
        SvgTheme::dark_with_locale(&env.locale)
    } else {
        SvgTheme::light_with_locale(&env.locale)
    }
}

/// The routes [`open`] knows.
pub const ROUTES: &[&str] = &[
    gldf::GldfEditor::ROUTE,
    gldf3d::Gldf3dPanel::ROUTE,
    l3d::L3dEditor::ROUTE,
    light_scene::LightScenePanel::ROUTE,
    batch::Batch::ROUTE,
    #[cfg(feature = "lisp")]
    lisp::LispConsole::ROUTE,
    #[cfg(feature = "gallery")]
    gldf_rs_ui::screens::gallery::Gallery::ROUTE,
];

/// True when the app has a screen (or the shell a tool) of this route: a
/// screen offers the way to another tool only then (Candelabra has the
/// diagrams, the Light scene, the sensor tool; this app has not).
pub fn has_route(env: &Env, route: &str) -> bool {
    ROUTES.contains(&route) || {
        let more = env.app.kept::<MoreRoutes>(MORE_ROUTES);
        let more = more.0.lock().unwrap_or_else(|e| e.into_inner());
        more.contains(&route)
    }
}

#[derive(Default)]
struct MoreRoutes(std::sync::Mutex<Vec<&'static str>>);

const MORE_ROUTES: &str = "more-routes";

/// The app these screens are part of has more tools (Candelabra: the
/// diagrams, the sensors, the Light scene …): [`has_route`] is true for
/// their routes too, so a screen offers the way there. Opening them is the
/// app's own business ([`open`] knows only [`ROUTES`]).
pub fn add_routes(app: &crate::app::AppCtx, routes: &[&'static str]) {
    let more = app.kept::<MoreRoutes>(MORE_ROUTES);
    let mut more = more.0.lock().unwrap_or_else(|e| e.into_inner());
    for route in routes {
        if !more.contains(route) {
            more.push(route);
        }
    }
}

#[cfg(test)]
mod route_tests {
    use super::*;

    #[test]
    fn an_embedding_app_adds_its_routes() {
        let env = Env::new("en");
        assert!(has_route(&env, "gldf"));
        assert!(!has_route(&env, "diagrams"));
        add_routes(&env.app, &["diagrams", "sensors"]);
        add_routes(&env.app, &["diagrams"]);
        assert!(has_route(&env, "diagrams") && has_route(&env, "sensors"));
        assert!(!has_route(&env, "spectral"));
    }
}

/// Open a screen by its route, in the state of a link.
pub fn open(route: &str, env: Env, link: &LinkPairs) -> Option<Box<dyn DynSession>> {
    fn boxed<S: Screen>(env: Env, link: &LinkPairs) -> Box<dyn DynSession> {
        Box::new(Session::<S>::open(env, link))
    }
    // the L3D editor edits the GLDF product's 3D models in place
    l3d::install(&env.app);
    match route {
        gldf::GldfEditor::ROUTE => Some(boxed::<gldf::GldfEditor>(env, link)),
        gldf3d::Gldf3dPanel::ROUTE => Some(boxed::<gldf3d::Gldf3dPanel>(env, link)),
        l3d::L3dEditor::ROUTE => Some(boxed::<l3d::L3dEditor>(env, link)),
        light_scene::LightScenePanel::ROUTE => {
            Some(boxed::<light_scene::LightScenePanel>(env, link))
        }
        batch::Batch::ROUTE => Some(boxed::<batch::Batch>(env, link)),
        #[cfg(feature = "lisp")]
        lisp::LispConsole::ROUTE => Some(boxed::<lisp::LispConsole>(env, link)),
        #[cfg(feature = "gallery")]
        gldf_rs_ui::screens::gallery::Gallery::ROUTE => {
            Some(boxed::<gldf_rs_ui::screens::gallery::Gallery>(env, link))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_route_opens() {
        for route in ROUTES {
            let session = open(route, Env::new("en"), &Vec::new()).expect(route);
            assert_eq!(session.route(), *route);
            assert!(!session.snapshot().changed.is_empty());
        }
        assert!(open("nothing", Env::new("en"), &Vec::new()).is_none());
    }
}
