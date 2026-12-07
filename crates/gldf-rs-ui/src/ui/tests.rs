//! The runtime on a small screen: trees, events, patches, the wire format.

use super::node::*;
use super::*;

#[derive(Default)]
struct Sub {
    level: f64,
}

impl Sub {
    fn view(&self, ui: &mut Ui<'_, Sub>) {
        ui.slider("level", "Level", self.level, 0.0..=1.0)
            .step(0.1)
            .on_change(|m, v, _| m.level = v);
    }
}

struct Demo {
    height: f64,
    width: f64,
    note: bool,
    kind: String,
    name: String,
    sub: Sub,
    pressed: u32,
    dialog: bool,
}

impl Screen for Demo {
    const ROUTE: &'static str = "demo";

    fn open(_env: &Env, link: &LinkPairs) -> Self {
        let height = link
            .iter()
            .find(|(k, _)| k == "height")
            .and_then(|(_, v)| v.parse().ok())
            .unwrap_or(2.5);
        Self {
            height,
            width: 4.0,
            note: false,
            kind: "a".into(),
            name: String::new(),
            sub: Sub::default(),
            pressed: 0,
            dialog: false,
        }
    }

    fn view(&self, ui: &mut Ui<'_, Self>) {
        ui.screen().title("Demo");
        ui.section("room", "Room", |ui| {
            if self.note {
                ui.hint("A note that comes and goes");
            }
            ui.row(|ui| {
                ui.slider("height", "Height", self.height, 2.0..=6.0)
                    .step(0.05)
                    .unit("m")
                    .live()
                    .on_change(|m, v, _| m.height = v);
                ui.number("width", "Width", self.width)
                    .range(1.0..=50.0)
                    .unit("m")
                    .on_change(|m, v, _| m.width = v);
            });
            ui.hint(format!("Area {:.1} m²", self.height * self.width));
            ui.toggle("note", "Show the note", self.note)
                .on_change(|m, v, _| m.note = v);
        });
        ui.section("more", "More", |ui| {
            ui.choice(
                "kind",
                "Kind",
                &self.kind,
                vec![
                    Opt::new("a", "A"),
                    Opt::new("b", "B"),
                    Opt::new("c", "C").disabled(),
                ],
            )
            .segmented()
            .on_change(|m, key, _| m.kind = key.to_string());
            ui.text("name", "Name", &self.name)
                .on_change(|m, text, _| m.name = text.to_string());
            ui.button("go", "Go").primary().on_press(|m, cx| {
                m.pressed += 1;
                cx.intent_with("went", m.pressed);
            });
            ui.button("ask", "Ask").on_press(|m, _| m.dialog = true);
            ui.svg(
                "picture",
                (100.0, 50.0),
                key_of(&(self.height.to_bits(),)),
                |m, _| Resource::svg(format!("<svg data-h=\"{}\"/>", m.height)),
            );
        })
        .closed();
        ui.scope(
            "sub",
            |m: &Self| &m.sub,
            |m: &mut Self| &mut m.sub,
            |ui| self.sub.view(ui),
        );
        if self.dialog {
            ui.dialog("sure", "Sure?", |ui| {
                ui.label("Really?");
            })
            .modal()
            .action(Action::new("yes", "Yes"))
            .on_action(|m, _, _| m.dialog = false)
            .on_dismiss(|m, _| m.dialog = false);
        }
    }

    fn link(&self) -> LinkPairs {
        vec![("height".into(), format!("{}", self.height))]
    }
}

fn open() -> Session<Demo> {
    Session::<Demo>::open(Env::new("en"), &Vec::new())
}

fn ids(nodes: &[Node]) -> Vec<&str> {
    nodes.iter().map(|n| n.id.as_str()).collect()
}

fn change(node: &str, value: Value, seq: u64) -> UiEvent {
    let mut e = UiEvent::change(node, value);
    e.seq = seq;
    e
}

#[test]
fn the_first_tree_is_sound() {
    let s = open();
    assert_eq!(s.table().problems(), Vec::<String>::new());
    let snap = s.snapshot();
    assert_eq!(snap.rev, 1);
    assert_eq!(snap.root, ROOT);
    let all = ids(&snap.changed);
    for id in [
        "root",
        "room",
        "room/height",
        "room/width",
        "room/height~row",
        "room/note",
        "more/kind",
        "more/go",
        "more/picture",
        "sub/level",
    ] {
        assert!(all.contains(&id), "missing {id} in {all:?}");
    }
    // the tree as JSON and back
    let json = serde_json::to_string(&snap).unwrap();
    let back: Patch = serde_json::from_str(&json).unwrap();
    assert_eq!(back, snap);
    // a link opens the screen in its state
    let s = Session::<Demo>::open(Env::new("en"), &vec![("height".into(), "3.2".into())]);
    assert_eq!(s.model().height, 3.2);
    assert_eq!(s.link(), vec![("height".to_string(), "3.2".to_string())]);
}

#[test]
fn a_node_on_the_wire() {
    let s = open();
    let node = s.table().get("room/height").unwrap();
    let json = serde_json::to_value(node).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "id": "room/height",
            "k": "number",
            "p": {"value": 2.5, "text": "2.50", "min": 2.0, "max": 6.0, "step": 0.05, "unit": "m", "widget": "slider", "live": true},
            "label": "Height",
        })
    );
    let section = serde_json::to_value(s.table().get("more").unwrap()).unwrap();
    assert_eq!(section["k"], "section");
    assert_eq!(
        section["p"],
        serde_json::json!({"collapsible": true, "start_open": false})
    );
    assert_eq!(section["c"][0], "more/kind");
}

#[test]
fn an_event_changes_only_what_it_shows() {
    let mut s = open();
    let patch = s.dispatch(change("room/height", Value::Num(3.0), 7));
    assert_eq!(s.model().height, 3.0);
    assert_eq!((patch.rev, patch.ack), (2, 7));
    // the slider, the area text, and the picture whose key depends on it
    let mut changed = ids(&patch.changed);
    changed.sort();
    assert_eq!(changed, ["more/picture", "room/height", "room/~0"]);
    assert!(patch.removed.is_empty());
    // the same value again: nothing to do, no new revision
    let patch = s.dispatch(change("room/height", Value::Num(3.0), 8));
    assert!(patch.is_empty());
    assert_eq!((patch.rev, patch.ack), (2, 8));
}

#[test]
fn sliders_snap_fields_hold_their_range() {
    let mut s = open();
    s.dispatch(change("room/height", Value::Num(3.0349), 1));
    assert!((s.model().height - 3.05).abs() < 1e-9);
    s.dispatch(change("room/height", Value::Num(99.0), 2));
    assert_eq!(s.model().height, 6.0);
    // a field takes what was typed (decimal comma too), held to its range
    s.dispatch(change("room/width", Value::Text("3,33".into()), 3));
    assert_eq!(s.model().width, 3.33);
    s.dispatch(change("room/width", Value::Text("0.2 m".into()), 4));
    assert_eq!(s.model().width, 1.0);
    let Kind::Number(p) = &s.table().get("room/width").unwrap().kind else {
        panic!()
    };
    assert_eq!((p.text.as_str(), p.error.as_str()), ("1", ""));
}

#[test]
fn text_that_is_no_number_stays_in_its_field() {
    let mut s = open();
    let patch = s.dispatch(change("room/width", Value::Text("abc".into()), 1));
    assert_eq!(s.model().width, 4.0);
    assert_eq!(ids(&patch.changed), ["room/width"]);
    let Kind::Number(p) = &patch.changed[0].kind else {
        panic!()
    };
    assert_eq!(
        (p.value, p.text.as_str(), p.error.as_str()),
        (4.0, "abc", "Invalid")
    );
    // another event leaves it there
    s.dispatch(change("room/note", Value::Bool(true), 2));
    let Kind::Number(p) = &s.table().get("room/width").unwrap().kind else {
        panic!()
    };
    assert_eq!(p.text, "abc");
    // a number clears it
    s.dispatch(change("room/width", Value::Text("5".into()), 3));
    let Kind::Number(p) = &s.table().get("room/width").unwrap().kind else {
        panic!()
    };
    assert_eq!((p.value, p.text.as_str(), p.error.as_str()), (5.0, "5", ""));
}

#[test]
fn content_that_comes_and_goes_does_not_touch_its_neighbours() {
    let mut s = open();
    let patch = s.dispatch(change("room/note", Value::Bool(true), 1));
    let changed = ids(&patch.changed);
    // the row and its controls keep their ids and are not sent again
    assert!(
        !changed
            .iter()
            .any(|id| id.starts_with("room/height") || *id == "room/width"),
        "{changed:?}"
    );
    // the section lists a new child, the toggle is on, the numbered texts
    // are rewritten
    assert!(changed.contains(&"room") && changed.contains(&"room/note"));
    assert_eq!(
        s.table().get("room").unwrap().children,
        ["room/~0", "room/height~row", "room/~1", "room/note"]
    );
    assert_eq!(s.table().problems(), Vec::<String>::new());
    // and gone again
    let patch = s.dispatch(change("room/note", Value::Bool(false), 2));
    assert_eq!(patch.removed, ["room/~1"]);
}

#[test]
fn choices_buttons_effects_dialogs() {
    let mut s = open();
    s.dispatch(change("more/kind", Value::Text("b".into()), 1));
    assert_eq!(s.model().kind, "b");
    // a key that is not offered, or not enabled, is ignored
    s.dispatch(change("more/kind", Value::Text("zzz".into()), 2));
    s.dispatch(change("more/kind", Value::Text("c".into()), 3));
    assert_eq!(s.model().kind, "b");
    s.dispatch(change("more/name", Value::Text("Hall".into()), 4));
    assert_eq!(s.model().name, "Hall");

    s.dispatch(UiEvent::press("more/go"));
    s.dispatch(UiEvent::press("more/go"));
    assert_eq!(s.model().pressed, 2);
    let effects = s.take_effects();
    assert_eq!(effects.len(), 2);
    assert_eq!(
        serde_json::to_value(&effects[1]).unwrap(),
        serde_json::json!({"fx": "intent", "name": "went", "arg": 2})
    );
    assert!(s.take_effects().is_empty());

    let patch = s.dispatch(UiEvent::press("more/ask"));
    assert!(ids(&patch.changed).contains(&"sure"));
    let patch = s.dispatch(UiEvent::new("sure", EventKind::Dismiss));
    assert!(patch.removed.contains(&"sure".to_string()));
    // an event for a node that is gone is dropped
    let patch = s.dispatch(UiEvent::new(
        "sure",
        EventKind::Press { item: "yes".into() },
    ));
    assert!(patch.is_empty());
}

#[test]
fn a_sub_model_and_the_host() {
    let mut s = open();
    s.dispatch(change("sub/level", Value::Num(0.52), 1));
    assert!((s.model().sub.level - 0.5).abs() < 1e-9);
    // the host changes the model: the same patches
    let patch = s.update(|m, _| m.sub.level = 0.8);
    assert_eq!(ids(&patch.changed), ["sub/level"]);
    assert_eq!(patch.ack, 1);
}

#[test]
fn resources_are_made_when_asked_for() {
    let mut s = open();
    let Kind::Graphic(p) = &s.table().get("more/picture").unwrap().kind else {
        panic!()
    };
    let first = p.base.clone().unwrap();
    assert_eq!(first.id, "more/picture");
    assert_eq!(
        s.resource("more/picture"),
        Some(Resource::svg("<svg data-h=\"2.5\"/>"))
    );
    s.dispatch(change("room/height", Value::Num(4.0), 1));
    let Kind::Graphic(p) = &s.table().get("more/picture").unwrap().kind else {
        panic!()
    };
    assert_ne!(p.base.as_ref().unwrap().rev, first.rev);
    assert_eq!(
        s.resource("more/picture"),
        Some(Resource::svg("<svg data-h=\"4\"/>"))
    );
    assert_eq!(s.resource("nothing"), None);
}

#[test]
fn every_kind_has_its_wire_name() {
    let kinds = vec![
        Kind::Screen(Default::default()),
        Kind::Split(Default::default()),
        Kind::Section(Default::default()),
        Kind::Stack(Default::default()),
        Kind::Tabs(Default::default()),
        Kind::List(Default::default()),
        Kind::Divider,
        Kind::Number(Default::default()),
        Kind::Choice(Default::default()),
        Kind::Toggle(Default::default()),
        Kind::Text(Default::default()),
        Kind::TextArea(Default::default()),
        Kind::Button(Default::default()),
        Kind::FilePick(Default::default()),
        Kind::Label(Default::default()),
        Kind::Value(Default::default()),
        Kind::Notice(Default::default()),
        Kind::Progress(Default::default()),
        Kind::Table(Default::default()),
        Kind::Card(Default::default()),
        Kind::Document(Default::default()),
        Kind::Graphic(Default::default()),
        Kind::Viewport(Default::default()),
        Kind::Dialog(Default::default()),
    ];
    let names: Vec<&str> = kinds.iter().map(Kind::name).collect();
    assert_eq!(names, Kind::NAMES);
    for kind in kinds {
        let node = Node::new("x", kind.clone());
        let json = serde_json::to_value(&node).unwrap();
        assert_eq!(json["k"], kind.name());
        let back: Node = serde_json::from_value(json).unwrap();
        assert_eq!(back, node, "{}", kind.name());
    }
}

#[test]
fn a_session_without_its_type() {
    let mut s: Box<dyn DynSession> = Box::new(open());
    assert_eq!(s.route(), "demo");
    let patch = s.dispatch(change("room/height", Value::Num(3.0), 1));
    assert_eq!(patch.rev, 2);
    assert_eq!(s.rev(), 2);
    let typed = s.as_any_mut().downcast_mut::<Session<Demo>>().unwrap();
    assert_eq!(typed.model().height, 3.0);
    // another language: the texts change, the ids stay
    let before = s.snapshot().changed.len();
    let mut env = Env::new("de");
    env.decimal_comma = true;
    let patch = s.set_env(env);
    assert_eq!(s.snapshot().changed.len(), before);
    let height = patch
        .changed
        .iter()
        .find(|n| n.id == "room/height")
        .unwrap();
    let Kind::Number(p) = &height.kind else {
        panic!()
    };
    assert_eq!(p.text, "3,00");
}

#[test]
fn which_dropped_files_a_screen_takes() {
    use crate::ui::node::{mime_of_name, ScreenProps};
    let takes = |accept: &[&str], name: &str, mime: &str| {
        ScreenProps {
            accept: accept.iter().map(|a| a.to_string()).collect(),
            ..Default::default()
        }
        .takes(name, mime)
    };
    // a screen that names nothing takes no files
    assert!(!takes(&[], "road.ldt", ""));
    // by its ending, whatever its case
    assert!(takes(&[".ldt", ".ies"], "Road.LDT", ""));
    assert!(!takes(&[".ldt", ".ies"], "road.ldt.txt", ""));
    // by its media type, or a family of them
    assert!(takes(&["application/pdf"], "sheet", "application/pdf"));
    assert!(takes(&["image/*"], "chart", "image/webp"));
    assert!(!takes(&["image/*"], "sheet.pdf", "application/pdf"));
    // where the platform does not say the type, the name tells the usual ones
    assert!(takes(&["image/*"], "chart.JPG", ""));
    assert!(takes(&["application/pdf"], "sheet.pdf", ""));
    assert!(!takes(&["image/*"], "notes.txt", ""));
    assert_eq!(mime_of_name("a.b.png"), "image/png");
    assert_eq!(mime_of_name("ldt"), "");
}
