//! The console runs scripts on the app's GLDF product: values and output
//! shown, edits through the editor's reducer, definitions kept.

use super::*;
use crate::app::{AppCtx, AppExt as _};
use crate::screens::gldf::doc_of;
use crate::ui::{Session, UiEvent, Value};

fn console(app: &AppCtx) -> Session<LispConsole> {
    Session::<LispConsole>::open(Env::new("en").in_app(app), &Vec::new())
}

fn run(s: &mut Session<LispConsole>, code: &str) {
    s.dispatch(UiEvent::change("code", Value::Text(code.into())));
    s.dispatch(UiEvent::press("run"));
}

fn last(s: &Session<LispConsole>) -> Entry {
    s.model().console().history.last().cloned().unwrap()
}

#[test]
fn scripts_edit_the_editors_product() {
    let app = AppCtx::new();
    let env = Env::new("en").in_app(&app);
    let mut s = console(&app);
    assert!(s.table().get("history/nothing").is_some());
    assert!(!doc_of(&env).lock().unwrap().open);
    let before = app.version();
    run(&mut s, "(GLDF-NEW \"ACME\" \"Scripted luminaire\")");
    let e = last(&s);
    assert!(e.value.is_ok(), "{e:?}");
    // the editor's document is the script's product now, and screens are told
    assert!(doc_of(&env).lock().unwrap().open, "{e:?}");
    assert!(app.version() > before);
    // the luminaire in work under its script name
    app.set_luminaire(crate::demo::luminaire("road-luminaire").unwrap());
    run(&mut s, "(GLDF-ADD-PHOTOMETRY \"luminaire.ldt\")");
    let e = last(&s);
    assert!(e.value.is_ok(), "{e:?}");
    {
        let doc = doc_of(&env);
        let doc = doc.lock().unwrap();
        assert_eq!(doc.state.product.header.manufacturer, "ACME");
        assert!(doc.state.last_error.is_none(), "{:?}", doc.state.last_error);
        assert!(!doc.state.embedded_files.is_empty(), "{e:?}");
    }
    // definitions stay for the next run
    run(&mut s, "(defun twice (x) (* 2 x))");
    run(&mut s, "(twice 21)");
    assert_eq!(last(&s).value, Ok("42".into()));
    // an error is shown, not thrown
    run(&mut s, "(NOPE)");
    assert!(last(&s).value.is_err());
    assert_eq!(s.table().get("history").unwrap().facts["runs"], "5");
    assert!(
        s.table().problems().is_empty(),
        "{:?}",
        s.table().problems()
    );
}

#[test]
fn scene_commands_wait_for_a_3d_view() {
    let app = AppCtx::new();
    let mut s = console(&app);
    run(&mut s, "(CAMERA-SET 0 1.6 8  0 0 0)");
    let e = last(&s);
    assert!(e.value.is_ok(), "{e:?}");
    assert_eq!(s.model().console().queued.len(), 1, "{e:?}");
    assert_eq!(e.said.len(), 1);
    s.dispatch(UiEvent::press("clear"));
    assert!(s.model().console().history.is_empty());
    assert!(s.model().console().queued.is_empty());
}

#[test]
fn a_script_names_its_files_and_the_demo_builds_a_whole_product() {
    let app = AppCtx::new();
    let env = Env::new("en").in_app(&app);
    let mut s = console(&app);
    // a file nobody has: nothing is done, the console says which
    run(
        &mut s,
        "(NEEDS-FILES \"mine.ldt\")\n(GLDF-NEW \"ACME\" \"X\")",
    );
    assert_eq!(s.model().console().missing, vec!["mine.ldt".to_string()]);
    assert!(!doc_of(&env).lock().unwrap().open);
    assert!(s.table().get("missing").is_some());
    // given to the console, the same script runs
    let ldt = DEMO_FILES[0].1.to_vec();
    s.dispatch(UiEvent::new(
        "files",
        crate::ui::EventKind::File {
            token: "t".into(),
            name: "mine.ldt".into(),
            size: ldt.len() as u64,
        },
    ));
    s.take_effects();
    s.give("file:t", ldt);
    assert!(s.model().console().missing.is_empty());
    run(
        &mut s,
        "(NEEDS-FILES \"mine.ldt\")\n(GLDF-NEW \"ACME\" \"X\")\n(GLDF-ADD-PHOTOMETRY \"mine.ldt\")",
    );
    let e = last(&s);
    assert!(e.value.is_ok(), "{e:?}");
    assert!(doc_of(&env).lock().unwrap().open, "{e:?}");

    // gldf.icu's demo: its files come with the app
    run(&mut s, DEMO_BUILD);
    let e = last(&s);
    assert!(e.value.is_ok(), "{e:?}");
    assert!(s.model().console().missing.is_empty(), "{e:?}");
    let doc = doc_of(&env);
    let doc = doc.lock().unwrap();
    let p = &doc.state.product;
    assert_eq!(
        p.product_definitions
            .variants
            .as_ref()
            .unwrap()
            .variant
            .len(),
        4,
        "{:?}",
        e.said
    );
    assert_eq!(p.header.manufacturer, "Prolumia");
    assert!(p.general_definitions.files.file.len() >= 6);
    drop(doc);
    // the choreography waits for a 3D view, which takes it
    assert!(!s.model().console().queued.is_empty());
    assert!(!LispConsole::take_queued(&env).is_empty());
    assert!(s.model().console().queued.is_empty());
}
