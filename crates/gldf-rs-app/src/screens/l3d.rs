//! The L3D editor: the screen of l3d-rs-app ([`L3dEditor`], route `l3d`),
//! and what ties it to this app: the 3D models of the GLDF product in work
//! are edited in place (link `gldf_file=<file id>`), each edit going to
//! the GLDF editor's document through [`GldfAction::EditL3d`].

use std::sync::Arc;

use gldf_rs_editor::{GldfAction, L3dAction, L3dState};
pub use l3d_rs_app::screen::*;
use l3d_rs_app::L3dHost;

use super::gldf::{doc_of, embedded, GldfEditor};
use crate::app::AppCtx;
use crate::ui::{key_of, Effect, Env, Screen};

/// The GLDF product in work as the L3D editor's container.
struct GldfModels;

impl L3dHost for GldfModels {
    fn models(&self, env: &Env) -> Vec<(String, String)> {
        let gldf = doc_of(env);
        let gldf = gldf.lock().unwrap_or_else(|e| e.into_inner());
        if !gldf.open {
            return Vec::new();
        }
        let files = &gldf.state.product.general_definitions.files.file;
        gldf.state
            .l3d_file_ids()
            .into_iter()
            .map(|id| {
                let name = files
                    .iter()
                    .find(|f| f.id == id)
                    .map_or(id.clone(), |f| f.file_name.clone());
                (id, name)
            })
            .collect()
    }

    fn key(&self, env: &Env, id: &str) -> u64 {
        let gldf = doc_of(env);
        let gldf = gldf.lock().unwrap_or_else(|e| e.into_inner());
        embedded(&gldf.state, id).map_or(0, key_of)
    }

    fn open(&self, env: &Env, id: &str) -> Result<L3dState, String> {
        let gldf = doc_of(env);
        let gldf = gldf.lock().unwrap_or_else(|e| e.into_inner());
        gldf.state.l3d_state(id)
    }

    fn apply(&self, env: &Env, id: &str, action: L3dAction) -> Option<String> {
        let gldf = doc_of(env);
        let mut gldf = gldf.lock().unwrap_or_else(|e| e.into_inner());
        gldf.state.apply(GldfAction::EditL3d {
            file_id: id.to_string(),
            action,
        });
        gldf.rev += 1;
        gldf.state.last_error.clone()
    }

    fn back(&self) -> Option<Effect> {
        Some(Effect::Navigate {
            route: GldfEditor::ROUTE.into(),
            link: vec![("page".into(), "geometry".into())],
        })
    }
}

/// The app's L3D editor takes the models of its GLDF product from now on
/// (done once; [`super::open`] sees to it).
pub fn install(app: &AppCtx) {
    if l3d_rs_app::host::host_of(app).is_none() {
        l3d_rs_app::set_host(app, Arc::new(GldfModels));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::event::EventKind;
    use crate::ui::{Session, Tone, UiEvent, Value};

    fn example() -> Vec<u8> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/test-create/example_007.l3d"
        );
        std::fs::read(path).expect("read example_007.l3d")
    }

    fn editor(app: &AppCtx) -> Session<L3dEditor> {
        Session::<L3dEditor>::open(Env::new("en").in_app(app), &Vec::new())
    }

    /// A file picked on `node`, read by the shell and given to the screen.
    fn pick(s: &mut Session<L3dEditor>, node: &str, name: &str, bytes: &[u8]) {
        let token = format!("t-{name}");
        s.dispatch(UiEvent::new(
            node,
            EventKind::File {
                token: token.clone(),
                name: name.into(),
                size: bytes.len() as u64,
            },
        ));
        let effects = s.take_effects();
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::ReadFile { token: t } if *t == token)),
            "{node}: {effects:?}"
        );
        s.give(&format!("file:{token}"), bytes.to_vec());
    }

    fn set(s: &mut Session<L3dEditor>, node: &str, text: &str) {
        s.dispatch(UiEvent::change(node, Value::Text(text.into())));
    }

    fn number(s: &mut Session<L3dEditor>, node: &str, value: f64) {
        s.dispatch(UiEvent::change(node, Value::Num(value)));
    }

    fn select(s: &mut Session<L3dEditor>, part: &str) {
        s.dispatch(UiEvent::new(
            "page/tree",
            EventKind::Select {
                keys: vec![part.into()],
            },
        ));
        assert_eq!(s.model().selected, part);
    }

    fn item(s: &mut Session<L3dEditor>, node: &str, key: &str) {
        s.dispatch(UiEvent::new(node, EventKind::Press { item: key.into() }));
    }

    fn sound(s: &Session<L3dEditor>) {
        assert!(
            s.table().problems().is_empty(),
            "{:?}",
            s.table().problems()
        );
        assert!(
            !matches!(s.model().notice, Some((Tone::Error, _))),
            "{:?}",
            s.model().notice
        );
    }

    fn luminaire(s: &Session<L3dEditor>) -> l3d_rs::Luminaire {
        s.model().doc().state.as_ref().unwrap().luminaire.clone()
    }
    #[test]
    fn the_gldf_products_model_is_edited_in_place() {
        let app = AppCtx::new();
        install(&app);
        let env = Env::new("en").in_app(&app);
        // a product with the example as its 3D model, LEO0 bound in a variant
        let file_id = {
            let gldf = doc_of(&env);
            let mut gldf = gldf.lock().unwrap();
            gldf.state.apply(GldfAction::ImportL3dFile {
                bytes: example(),
                filename: "example_007.l3d".into(),
            });
            gldf.open = true;
            gldf.name = "product.gldf".into();
            gldf.state.l3d_file_ids().pop().unwrap()
        };
        let embedded = |env: &Env| {
            let gldf = doc_of(env);
            let gldf = gldf.lock().unwrap();
            gldf.state.l3d_state(&file_id).unwrap().luminaire
        };

        // offered in the toolbar; chosen, it is the document
        let mut s = editor(&app);
        item(&mut s, "from_gldf", &file_id);
        sound(&s);
        assert!(s.table().get("bound").is_some());
        assert_eq!(s.link(), vec![("gldf_file".to_string(), file_id.clone())]);
        let version = app.version();

        select(&mut s, "LEO0");
        number(&mut s, "page/node/pz", 0.02);
        assert_eq!(embedded(&env).leo("LEO0").unwrap().position.z, 0.02);
        assert!(app.version() > version, "the GLDF editor is told");
        set(&mut s, "page/node/name", "Main");
        assert!(embedded(&env).leo("Main").is_some());

        // undo reaches the product too
        s.dispatch(UiEvent::press("undo"));
        assert!(embedded(&env).leo("LEO0").is_some());
        assert_eq!(embedded(&env), luminaire(&s));

        // opened again by its link: the same document, its undo steps kept
        let again = Session::<L3dEditor>::open(env.clone(), &s.link());
        assert!(again.model().doc().state.as_ref().unwrap().can_undo());
        // changed elsewhere, the product's file is read anew
        {
            let gldf = doc_of(&env);
            let mut gldf = gldf.lock().unwrap();
            gldf.state.apply(GldfAction::EditL3d {
                file_id: file_id.clone(),
                action: L3dAction::SetName(Some("Elsewhere".into())),
            });
        }
        let again = Session::<L3dEditor>::open(env.clone(), &s.link());
        assert_eq!(luminaire(&again).header.name.as_deref(), Some("Elsewhere"));
        assert!(!again.model().doc().state.as_ref().unwrap().can_undo());

        // a file opened from disk is a document of its own again
        let mut s = again;
        pick(&mut s, "open", "other.l3d", &example());
        assert!(s.model().doc().bound.is_none());
        assert!(s.link().is_empty());
    }
}
