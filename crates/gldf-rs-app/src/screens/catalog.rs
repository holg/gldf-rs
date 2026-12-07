//! The tools of the app, as every shell lists them: a shell builds its
//! navigation from this, so a tool that is written appears everywhere.
//! (The wire form is Candelabra's: one shell code lists both apps' tools.)

use serde::Serialize;

use crate::ui::{Env, Screen as _};

/// Where a tool stands in the app's navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// The luminaire itself: the GLDF product, its 3D view.
    Luminaire,
    /// Tools around the product's data and files.
    Tools,
    /// For those who build renderers.
    Developer,
}

impl Group {
    pub const ALL: [Group; 3] = [Group::Luminaire, Group::Tools, Group::Developer];

    /// Its heading in the user's language.
    pub fn title(self, env: &Env) -> String {
        let t = &env.locale.dashboard.groups;
        match self {
            Group::Luminaire => t.luminaire.clone(),
            Group::Tools => t.tools.clone(),
            Group::Developer => "Developer".into(),
        }
    }
}

/// The 3D view of a variant: its model, and the Light scene where the
/// shell hosts it. (`gldf-3d` is the route's older name: links keep it.)
pub const GLDF_3D: &str = super::gldf3d::Gldf3dPanel::ROUTE;

/// One tool: a screen a shell can open by its route.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tool {
    pub route: &'static str,
    pub title: String,
    /// A sign for it where a shell shows one.
    pub icon: &'static str,
    pub group: Group,
    /// One line on what it does.
    pub about: String,
    /// It works on the app's luminaire (a shell may dim it until one is
    /// opened).
    pub needs_luminaire: bool,
}

/// The tools a shell offers, in the order of its navigation. Screens that
/// are only parts of others (a panel beside a view of its own) are not
/// tools; the developer's gallery is listed when `developer` is set (and
/// the feature `gallery` is on).
pub fn catalog(env: &Env, developer: bool) -> Vec<Tool> {
    let t = &env.locale;
    let tool = |route, title: &str, icon, group, about: &str, needs_luminaire| Tool {
        route,
        title: title.to_string(),
        icon,
        group,
        about: about.to_string(),
        needs_luminaire,
    };
    let mut tools = vec![tool(
        "gldf",
        // (the title carries its icon on the screen itself)
        t.ui.gldf.title.trim_start_matches('📦').trim(),
        "📦",
        Group::Luminaire,
        &t.ui.gldf.about,
        false,
    )];
    // the 3D view of a variant
    {
        let title = super::gldf::g("gldf.bevy_viewer.title", &env.lang);
        let about = super::gldf::g("gldf.bevy_viewer.model_description", &env.lang);
        tools.push(tool(
            GLDF_3D,
            title.trim_start_matches('🎬').trim(),
            "🎬",
            Group::Luminaire,
            &about,
            false,
        ));
    }
    // the 3D file of a luminaire, on its own or the product's model
    {
        let title = super::gldf::g("l3d.title", &env.lang);
        let about = super::gldf::g("l3d.about", &env.lang);
        tools.push(tool(
            "l3d",
            title.trim_start_matches('🧊').trim(),
            "🧊",
            Group::Luminaire,
            &about,
            false,
        ));
    }
    tools.push(tool(
        "batch",
        &super::gldf::g("batch.title", &env.lang),
        "🗂",
        Group::Tools,
        &super::gldf::g("batch.about", &env.lang),
        false,
    ));
    // AutoLISP on the product (the shells that carry acadlisp)
    #[cfg(feature = "lisp")]
    tools.push(tool(
        "lisp-console",
        t.ui.lisp.title.trim_start_matches('λ').trim(),
        "λ",
        Group::Tools,
        &t.ui.lisp.about,
        false,
    ));
    #[cfg(feature = "gallery")]
    if developer {
        tools.push(tool(
            "gallery",
            "Gallery",
            "🧩",
            Group::Developer,
            "Every node kind of the UI protocol on one screen",
            false,
        ));
    }
    #[cfg(not(feature = "gallery"))]
    let _ = developer;
    tools
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::{open, ROUTES};

    #[test]
    fn every_tool_is_a_screen_that_opens_and_every_screen_is_listed_or_a_part() {
        // parts of other screens: no tools of their own
        const PARTS: [&str; 1] = ["light-scene-panel"];
        for lang in ["en", "de", "zh"] {
            let env = Env::new(lang);
            let tools = catalog(&env, true);
            let mut routes: Vec<&str> = tools.iter().map(|t| t.route).collect();
            for tool in &tools {
                assert!(ROUTES.contains(&tool.route), "{}", tool.route);
                assert!(
                    !tool.title.is_empty() && !tool.about.is_empty(),
                    "{lang} {}",
                    tool.route
                );
                assert!(open(tool.route, env.clone(), &Vec::new()).is_some());
            }
            routes.extend(PARTS);
            routes.sort_unstable();
            let mut all = ROUTES.to_vec();
            all.sort_unstable();
            assert_eq!(routes, all, "a screen that is neither a tool nor a part");
            // without the developer's switch the gallery is not offered
            assert!(catalog(&env, false).iter().all(|t| t.route != "gallery"));
            for group in Group::ALL {
                assert!(!group.title(&env).is_empty());
            }
        }
    }

    #[test]
    fn the_catalogue_goes_over_the_wire() {
        let json = serde_json::to_value(catalog(&Env::new("en"), false)).unwrap();
        assert_eq!(json[0]["route"], "gldf");
        assert_eq!(json[0]["group"], "luminaire");
        assert_eq!(json[0]["needs_luminaire"], false);
    }
}
