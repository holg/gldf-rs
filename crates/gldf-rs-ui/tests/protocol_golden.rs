//! The protocol as it goes over the wire, kept as files.
//!
//! `tests/golden/gallery.snapshot.json` is the gallery (every node kind in
//! its usual forms) as a renderer first gets it, tab by tab;
//! `tests/golden/gallery.script.json` is a run of events, each as a renderer
//! writes it, with what the screen answers (the patch and the effects). A
//! renderer in another language is built and tested against these files:
//! it reads every node of the snapshot with no kind unknown, and writes
//! events that read like the script's.
//!
//! The files are also the protocol's ratchet: a change to what crosses the
//! wire shows as a difference here and has to be meant. Rewrite them with
//! `PROTOCOL_GOLDEN=update cargo test -p gldf-rs-ui --features gallery --test protocol_golden`
//! and look at the diff; a change that breaks renderers in the field needs
//! a new [`gldf_rs_ui::ui::PROTOCOL`].

use std::path::PathBuf;

use gldf_rs_ui::screens::gallery::Gallery;
use gldf_rs_ui::ui::{Effect, Env, Kind, LinkPairs, Patch, Session, UiEvent, PROTOCOL};
use serde_json::{json, Value};

fn golden(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name)
}

fn env() -> Env {
    let mut env = Env::new("en");
    env.today = "2026-12-02".into();
    env
}

fn open(link: &[(&str, &str)]) -> Session<Gallery> {
    let link: LinkPairs = link
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    Session::open(env(), &link)
}

/// Compare with the file, or write it when asked to.
fn check(name: &str, now: &Value) {
    let path = golden(name);
    let text = serde_json::to_string_pretty(now).expect("JSON") + "\n";
    if std::env::var("PROTOCOL_GOLDEN").is_ok_and(|v| v == "update") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        eprintln!("wrote {}", path.display());
        return;
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        kept == text,
        "{name} is not what the screens say now.\n\
         If the protocol was meant to change: PROTOCOL_GOLDEN=update cargo test -p gldf-rs-ui --features gallery \
         --test protocol_golden, then read the diff (renderers in other languages follow it).\n\
         First difference at line {}",
        kept.lines()
            .zip(text.lines())
            .position(|(a, b)| a != b)
            .map_or(kept.lines().count().min(text.lines().count()) + 1, |i| i
                + 1)
    );
}

const TABS: [&str; 4] = ["controls", "output", "graphics", "shell"];

#[test]
fn the_gallery_as_a_renderer_first_gets_it() {
    let mut tabs = serde_json::Map::new();
    let mut kinds = std::collections::BTreeSet::new();
    for tab in TABS {
        let s = open(&[("tab", tab)]);
        let snapshot = s.snapshot();
        kinds.extend(snapshot.changed.iter().map(|n| n.kind.name()));
        tabs.insert(tab.into(), serde_json::to_value(&snapshot).unwrap());
    }
    // a dialog over the screen
    let s = open(&[("dialog", "1")]);
    let dialog: Vec<_> = s
        .snapshot()
        .changed
        .into_iter()
        .filter(|n| n.id == "ask" || n.id.starts_with("ask/"))
        .collect();
    kinds.extend(dialog.iter().map(|n| n.kind.name()));
    // every kind of the protocol is in the file
    let all: std::collections::BTreeSet<_> = Kind::NAMES.into_iter().collect();
    assert_eq!(kinds, all);
    check(
        "gallery.snapshot.json",
        &json!({
            "protocol": PROTOCOL,
            "screen": "gallery",
            "kinds": Kind::NAMES,
            "tabs": tabs,
            "dialog": dialog,
        }),
    );
}

/// Events as renderers write them, in the order they are sent.
const SCRIPT: [(&str, &str); 24] = [
    (
        "a number typed with a decimal comma",
        r#"{"seq":1,"node":"tabs/numbers/length","e":"change","value":"3,5"}"#,
    ),
    (
        "a slider while it is dragged",
        r#"{"seq":2,"node":"tabs/numbers/level","e":"change","value":0.52,"phase":"live"}"#,
    ),
    (
        "chips: the chosen keys",
        r#"{"seq":3,"node":"tabs/choices/colours","e":"change","value":["red","blue"]}"#,
    ),
    (
        "a switch",
        r#"{"seq":4,"node":"tabs/toggles/switch","e":"change","value":true}"#,
    ),
    (
        "text no number can be read from: kept in the field, marked",
        r#"{"seq":5,"node":"tabs/numbers/length","e":"change","value":"abc"}"#,
    ),
    (
        "a button (its screen asks the host for something)",
        r#"{"seq":6,"node":"tabs/buttons/primary","e":"press"}"#,
    ),
    (
        "an item of a button's menu",
        r#"{"seq":7,"node":"tabs/buttons/menu","e":"press","item":"share"}"#,
    ),
    (
        "a picked file: its token, name and size",
        r#"{"seq":8,"node":"tabs/buttons/file","e":"file","token":"t1","name":"road.ldt","size":1234}"#,
    ),
    (
        "a button that opens a dialog",
        r#"{"seq":9,"node":"tabs/buttons/dialog","e":"press"}"#,
    ),
    (
        "the dialog closed by the user",
        r#"{"seq":10,"node":"ask","e":"dismiss"}"#,
    ),
    (
        "another tab: nodes go and come",
        r#"{"seq":11,"node":"tabs","e":"change","value":"output"}"#,
    ),
    (
        "a table's heading",
        r#"{"seq":12,"node":"tabs/table/grids","e":"sort","column":"em","descending":true}"#,
    ),
    (
        "a table's row",
        r#"{"seq":13,"node":"tabs/table/grids","e":"select","keys":["cycle"]}"#,
    ),
    (
        "a cell edited",
        r#"{"seq":14,"node":"tabs/table/edit","e":"cell","row":"corridor","column":"target","value":"150"}"#,
    ),
    (
        "a section the screen keeps: unfolded",
        r#"{"seq":15,"node":"tabs/folded","e":"open","open":true}"#,
    ),
    (
        "the graphics tab",
        r#"{"seq":16,"node":"tabs","e":"change","value":"graphics"}"#,
    ),
    (
        "a handle moved (the graphic's world)",
        r#"{"seq":17,"node":"tabs/picture/plan","e":"handle","handle":"lamp","phase":"move","x":80,"y":50}"#,
    ),
    (
        "a tap on the graphic's empty space",
        r#"{"seq":18,"node":"tabs/picture/plan","e":"pointer","phase":"tap","x":30,"y":20,"px_per_unit":4}"#,
    ),
    (
        "the camera after a zoom (a screen that does not ask is not changed)",
        r#"{"seq":19,"node":"tabs/diagram/curve","e":"camera","world":[10,5,60,40],"px_per_unit":8}"#,
    ),
    (
        "the shell tab",
        r#"{"seq":20,"node":"tabs","e":"change","value":"shell"}"#,
    ),
    (
        "a file to save: an effect naming a resource",
        r#"{"seq":21,"node":"tabs/files/save","e":"press"}"#,
    ),
    (
        "a value kept between runs",
        r#"{"seq":22,"node":"tabs/kept/keep","e":"change","value":"amber"}"#,
    ),
    (
        "data from the shell (the answer to an effect)",
        r#"{"seq":23,"node":"root","e":"data","name":"report","data":{"ok":true}}"#,
    ),
    (
        "an action of the screen's toolbar",
        r#"{"seq":24,"node":"root","e":"press","item":"reset"}"#,
    ),
];

#[test]
fn a_run_of_events_and_what_the_screen_answers() {
    let mut s = open(&[]);
    let mut steps = Vec::new();
    for (what, event) in SCRIPT {
        let parsed: UiEvent = serde_json::from_str(event).unwrap_or_else(|e| panic!("{what}: {e}"));
        let patch: Patch = s.dispatch(parsed);
        let effects: Vec<Effect> = s.take_effects();
        // an answer goes over the wire and comes back the same
        let wire = serde_json::to_string(&patch).unwrap();
        assert_eq!(
            serde_json::from_str::<Patch>(&wire).unwrap(),
            patch,
            "{what}"
        );
        for effect in &effects {
            let wire = serde_json::to_string(effect).unwrap();
            assert_eq!(&serde_json::from_str::<Effect>(&wire).unwrap(), effect);
        }
        steps.push(json!({
            "what": what,
            "event": serde_json::from_str::<Value>(event).unwrap(),
            "patch": patch,
            "effects": effects,
        }));
    }
    // what the script is to show
    let m = s.model();
    assert_eq!((m.tab.as_str(), m.keep.as_str()), ("controls", "amber"));
    check(
        "gallery.script.json",
        &json!({ "protocol": PROTOCOL, "screen": "gallery", "steps": steps }),
    );
}

#[test]
fn the_script_does_what_it_says() {
    let mut s = open(&[]);
    let send = |s: &mut Session<Gallery>, n: usize| {
        let event: UiEvent = serde_json::from_str(SCRIPT[n - 1].1).unwrap();
        assert_eq!(
            event.seq, n as u64,
            "the script's events are numbered in order"
        );
        let patch = s.dispatch(event);
        assert_eq!(patch.ack, n as u64);
        (patch, s.take_effects())
    };
    send(&mut s, 1);
    assert_eq!(s.model().length, 3.5);
    send(&mut s, 2);
    assert!((s.model().level - 0.5).abs() < 1e-9);
    send(&mut s, 3);
    assert_eq!(s.model().colours, ["red", "blue"]);
    send(&mut s, 4);
    assert!(s.model().switch);
    let (patch, _) = send(&mut s, 5);
    assert!(
        matches!(&patch.changed[..], [n] if matches!(&n.kind, Kind::Number(p) if p.text == "abc" && !p.error.is_empty())),
        "{patch:?}"
    );
    assert_eq!(s.model().length, 3.5);
    let (_, effects) = send(&mut s, 6);
    assert!(matches!(&effects[..], [Effect::Intent { .. }]));
    send(&mut s, 7);
    assert_eq!(s.model().last, "menu share");
    send(&mut s, 8);
    assert_eq!(s.model().files.len(), 1);
    let (patch, _) = send(&mut s, 9);
    assert!(patch.changed.iter().any(|n| n.id == "ask"));
    let (patch, _) = send(&mut s, 10);
    assert!(patch.removed.iter().any(|id| id == "ask"));
    let (patch, _) = send(&mut s, 11);
    assert!(patch.removed.len() > 20 && patch.changed.len() > 20);
    send(&mut s, 12);
    assert_eq!(
        (s.model().sort.as_str(), s.model().descending),
        ("em", true)
    );
    send(&mut s, 13);
    assert_eq!(s.model().picked, ["cycle"]);
    send(&mut s, 14);
    assert_eq!(s.model().rooms[1][0], 150.0);
    send(&mut s, 15);
    assert!(s.model().folded_open);
    send(&mut s, 16);
    send(&mut s, 17);
    assert_eq!(s.model().handle, [80.0, 50.0]);
    send(&mut s, 18);
    assert_eq!(s.model().taps, [[30.0, 20.0]]);
    let (patch, _) = send(&mut s, 19);
    assert!(patch.is_empty());
    send(&mut s, 20);
    let (_, effects) = send(&mut s, 21);
    assert!(matches!(&effects[..], [Effect::SaveFile { .. }]));
    let (_, effects) = send(&mut s, 22);
    assert!(matches!(&effects[..], [Effect::Store { .. }]));
    let (patch, effects) = send(&mut s, 23);
    assert!(patch.is_empty() && effects.is_empty());
    send(&mut s, 24);
    assert_eq!(s.model().tab, "controls");
}
