//! The egui renderer against the gallery (every node kind, wired): driven
//! through the accessibility tree, as a user's input. Run in process and in
//! wire mode (every event and patch through JSON).

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use gldf_rs_ui::screens::gallery::Gallery;
use gldf_rs_ui::ui::{Env, Session};
use gldf_rs_ui_egui::screen::ScreenUi;

fn gallery(link: &[(&str, &str)], wire: bool) -> Harness<'static, ScreenUi> {
    let link: Vec<(String, String)> = link
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let mut screen = ScreenUi::new(Box::new(Session::<Gallery>::open(Env::new("en"), &link)));
    screen.wire = wire;
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 1500.0))
        .with_context_setup(gldf_rs_ui_egui::setup)
        // a machine without the system's symbol fonts draws boxes
        .allow_missing_glyphs()
        .build_ui_state(|ui, screen: &mut ScreenUi| screen.show(ui), screen);
    settle(&mut harness);
    harness
}

/// A few frames: what was clicked arrives, and the screen answers. (Not
/// `run`: a spinner on the screen repaints for ever.)
fn settle(harness: &mut Harness<'_, ScreenUi>) {
    harness.run_steps(4);
}

fn model<R>(harness: &Harness<'_, ScreenUi>, read: impl FnOnce(&Gallery) -> R) -> R {
    harness.state().model(read).expect("the gallery's model")
}

fn controls(wire: bool) {
    let mut h = gallery(&[], wire);
    // buttons
    h.get_by_role_and_label(Role::Button, "Primary").click();
    settle(&mut h);
    assert_eq!(
        model(&h, |m| (m.presses, m.last.clone())),
        (1, "primary".into())
    );
    assert_eq!(h.state_mut().take_effects().len(), 1);
    // a button that asks first: the question, then the press
    h.get_by_role_and_label(Role::Button, "Delete").click();
    settle(&mut h);
    assert_eq!(model(&h, |m| m.presses), 1);
    h.get_by_role_and_label(Role::Button, "Really delete?")
        .click();
    settle(&mut h);
    assert_eq!(model(&h, |m| m.last.clone()), "deleted");
    // toggles
    assert!(!model(&h, |m| m.switch));
    h.get_by_label("A switch").click();
    settle(&mut h);
    assert!(model(&h, |m| m.switch));
    // choices: segments, radio, several
    h.get_by_role_and_label(Role::Button, "L").click();
    h.get_by_label("Seated, small movements").click();
    h.get_by_role_and_label(Role::Button, "Blue").click();
    settle(&mut h);
    assert_eq!(
        model(&h, |m| (m.size.clone(), m.way.clone(), m.colours.clone())),
        (
            "l".into(),
            "seated".into(),
            vec!["amber".to_string(), "blue".to_string()]
        )
    );
    // a number typed with a decimal comma, held to its range
    let length = h.get_by_role_and_label(Role::TextInput, "Length");
    length.focus();
    settle(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Length")
        .set_text_value_accesskit("3,5");
    settle(&mut h);
    // told when the field is left
    h.get_by_role_and_label(Role::TextInput, "Name").focus();
    settle(&mut h);
    assert_eq!(model(&h, |m| m.length), 3.5);
    // text that is no number stays in its field, the value is the one before
    h.get_by_role_and_label(Role::TextInput, "Length").focus();
    settle(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Length")
        .set_text_value_accesskit("abc");
    settle(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Name").focus();
    settle(&mut h);
    assert_eq!(model(&h, |m| m.length), 3.5);
    assert_eq!(
        h.get_by_role_and_label(Role::TextInput, "Length")
            .value()
            .as_deref(),
        Some("abc")
    );
    // a stepper
    h.get_by_role_and_label(Role::Button, "+").click();
    settle(&mut h);
    assert_eq!(model(&h, |m| m.count), 4.0);
    // a slider: set through its value, snapped to its step
    h.get_by_role_and_label(Role::Slider, "Level")
        .set_value_accesskit(0.72);
    settle(&mut h);
    let level = model(&h, |m| m.level);
    assert!((level - 0.7).abs() < 1e-9, "{level}");
    // a dialog comes, takes text, and goes with its action
    h.get_by_role_and_label(Role::Button, "Open a dialog")
        .click();
    settle(&mut h);
    assert!(h.state().node("ask").is_some());
    h.get_by_role_and_label(Role::Button, "OK").click();
    settle(&mut h);
    assert!(h.state().node("ask").is_none());
    assert_eq!(model(&h, |m| m.last.clone()), "dialog ok");
    // the toolbar
    h.get_by_role_and_label(Role::Button, "Reset").click();
    settle(&mut h);
    assert_eq!(model(&h, |m| m.clone()), Gallery::default());
}

fn output_and_graphics(wire: bool) {
    let mut h = gallery(&[("tab", "output")], wire);
    // a header sorts, a row is picked
    h.get_by_role_and_label(Role::Button, "Em").click();
    settle(&mut h);
    assert_eq!(
        model(&h, |m| (m.sort.clone(), m.descending)),
        ("em".into(), false)
    );
    h.get_by_role_and_label(Role::Button, "Em ▲").click();
    settle(&mut h);
    assert!(model(&h, |m| m.descending));
    h.get_by_role_and_label(Role::Button, "Cycle lane").click();
    settle(&mut h);
    assert_eq!(model(&h, |m| m.picked.clone()), ["cycle"]);
    // a notice's action, a card
    h.get_by_role_and_label(Role::Button, "More").click();
    settle(&mut h);
    assert_eq!(model(&h, |m| m.last.clone()), "notice more");
    h.get_by_label_contains("A card").click();
    settle(&mut h);
    assert_eq!(model(&h, |m| m.last.clone()), "card");
    // the other tabs draw
    h.get_by_role_and_label(Role::Button, "Graphics").click();
    settle(&mut h);
    assert_eq!(model(&h, |m| m.tab.clone()), "graphics");
    assert!(h.state().node("tabs/picture/plan").is_some());
    h.get_by_role_and_label(Role::Button, "Controls").click();
    settle(&mut h);
    assert!(h.state().node("tabs/numbers/length").is_some());
}

#[test]
fn the_gallerys_controls() {
    controls(false);
}

#[test]
fn the_gallerys_controls_through_json() {
    controls(true);
}

#[test]
fn output_and_graphics_in_process_and_through_json() {
    output_and_graphics(false);
    output_and_graphics(true);
}

/// A file as the window system drops it.
#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Files dropped on the window come to a screen that takes files: those of
/// the kinds it takes, like picked ones.
#[test]
fn files_dropped_on_the_window() {
    let mut h = gallery(&[], false);
    for name in ["/somewhere/road.LDT", "/somewhere/notes.txt", "lamp.ies"] {
        h.input_mut()
            .dropped_files
            .push(std::sync::Arc::new(Dropped(name.into())));
    }
    settle(&mut h);
    assert_eq!(
        model(&h, |m| m.files.clone()),
        ["dropped road.LDT", "dropped lamp.ies"]
    );
}

/// A picture of the overlay (the plan's north arrow, a resource of its own)
/// is drawn where the screen puts it.
#[test]
fn a_picture_in_a_graphics_overlay() {
    if std::env::var_os("CI").is_some() {
        eprintln!("skipped: no GPU to rely on");
        return;
    }
    let mut off = match gldf_rs_ui_egui::paint::OffScreen::new(egui::vec2(900.0, 900.0), 1.0, false)
    {
        Ok(off) => off,
        Err(why) => {
            eprintln!("skipped: {why}");
            return;
        }
    };
    let link = vec![("tab".to_string(), "graphics".to_string())];
    let mut screen = ScreenUi::new(Box::new(Session::<Gallery>::open(Env::new("en"), &link)));
    for _ in 0..5 {
        off.frame(|ui| {
            egui::CentralPanel::default().show(ui, |ui| screen.show(ui));
        });
    }
    let image = off.image().expect("the picture");
    // the arrow is the only pure red on the screen: a ring and an arrow of
    // #dc2626, in the plan's upper right part
    let mut red = Vec::new();
    for (x, y, pixel) in image.enumerate_pixels() {
        let [r, g, b, _] = pixel.0;
        if r > 190 && g < 70 && b < 70 {
            red.push((x, y));
        }
    }
    assert!(red.len() > 60, "{} red pixels", red.len());
    let (x0, x1) = (
        red.iter().map(|p| p.0).min().unwrap(),
        red.iter().map(|p| p.0).max().unwrap(),
    );
    let (y0, y1) = (
        red.iter().map(|p| p.1).min().unwrap(),
        red.iter().map(|p| p.1).max().unwrap(),
    );
    // as wide as it is high (14 of the plan's 120 units), and small
    let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
    assert!(w.abs_diff(h) <= 3 && (30..140).contains(&w), "{w} x {h}");
}
