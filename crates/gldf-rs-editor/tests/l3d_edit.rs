//! The L3D reducer (l3d-rs-editor) through the GLDF document that embeds
//! the file; the reducer's own tests are in l3d-rs.

use gldf_rs_editor::l3d::build_l3d_from_parts;
use gldf_rs_editor::{
    GldfAction, GldfState, L3dAction, L3dPartInput, L3dState, ModelEmitterBinding,
};
use l3d_rs::LeoShape;

fn example() -> Vec<u8> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/test-create/example_007.l3d"
    );
    std::fs::read(path).expect("read example_007.l3d")
}

fn open() -> L3dState {
    L3dState::from_bytes(&example(), "example_007.l3d").expect("open")
}

fn ok(state: &mut L3dState, action: L3dAction) {
    assert!(state.apply(action), "{:?}", state.last_error);
    assert!(state.last_error.is_none());
}

const TRIANGLE: &[u8] = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";

#[test]
fn actions_travel_as_json() {
    let action = L3dAction::SetTransform {
        part_name: "head-0".into(),
        position: [0.1, 0.0, 0.0],
        rotation: [0.0, 45.0, 0.0],
    };
    let json = serde_json::to_string(&action).unwrap();
    assert!(
        json.starts_with(r#"{"action":"SetTransform","data":{"#),
        "{json}"
    );
    let back: L3dAction = serde_json::from_str(&json).unwrap();
    let mut s = open();
    ok(&mut s, back);
    assert_eq!(s.luminaire.part("head-0").unwrap().rotation.y, 45.0);

    let wrapped: GldfAction = serde_json::from_str(
        r#"{"action":"EditL3d","data":{"file_id":"f","action":{"action":"RemoveLeo","data":{"part_name":"LEO0"}}}}"#,
    )
    .unwrap();
    assert!(matches!(wrapped, GldfAction::EditL3d { .. }));
}

/// A GLDF document with the example embedded and LEO0 bound in a variant.
fn gldf_with_l3d() -> (GldfState, String) {
    let mut s = GldfState::default();
    s.apply(GldfAction::ImportL3dFile {
        bytes: example(),
        filename: "example_007.l3d".into(),
    });
    assert!(s.last_error.is_none(), "{:?}", s.last_error);
    let file_id = s.l3d_file_ids().pop().expect("the embedded l3d");
    (s, file_id)
}

#[test]
fn an_embedded_file_is_edited_in_place() {
    let (mut s, file_id) = gldf_with_l3d();
    let size = s.embedded_files[&file_id].len();
    s.is_modified = false;

    s.apply(GldfAction::EditL3d {
        file_id: file_id.clone(),
        action: L3dAction::SetTransform {
            part_name: "LEO0".into(),
            position: [0.0, 0.0, -0.02],
            rotation: [0.0; 3],
        },
    });
    assert!(s.last_error.is_none(), "{:?}", s.last_error);
    assert!(s.is_modified);
    let l3d = s.l3d_state(&file_id).unwrap();
    assert_eq!(l3d.luminaire.leo("LEO0").unwrap().position.z, -0.02);
    assert_ne!(s.embedded_files[&file_id].len(), 0);
    assert!(
        s.embedded_files[&file_id].len().abs_diff(size) < size,
        "still one archive"
    );

    // Refused actions report and leave the bytes alone.
    let bytes = s.embedded_files[&file_id].clone();
    s.is_modified = false;
    for action in [
        L3dAction::RemovePart {
            part_name: "base".into(),
        },
        L3dAction::Undo,
    ] {
        s.apply(GldfAction::EditL3d {
            file_id: file_id.clone(),
            action,
        });
        assert!(s
            .last_error
            .as_deref()
            .is_some_and(|e| e.starts_with("EditL3d:")));
        assert!(!s.is_modified);
        assert_eq!(s.embedded_files[&file_id], bytes);
    }
    s.apply(GldfAction::EditL3d {
        file_id: "nope".into(),
        action: L3dAction::Repair,
    });
    assert!(s.last_error.is_some());

    // New content as a whole: an L3D file is taken, anything else is not.
    s.apply(GldfAction::EditL3d {
        file_id: file_id.clone(),
        action: L3dAction::Load {
            bytes: b"not a zip".to_vec(),
            filename: "x.l3d".into(),
        },
    });
    assert!(s.last_error.is_some());
    assert_eq!(s.embedded_files[&file_id], bytes);
    s.apply(GldfAction::EditL3d {
        file_id: file_id.clone(),
        action: L3dAction::Load {
            bytes: example(),
            filename: "x.l3d".into(),
        },
    });
    assert!(s.last_error.is_none(), "{:?}", s.last_error);
    assert_eq!(s.embedded_files[&file_id], example());
}

#[test]
fn renaming_an_emitter_follows_into_the_variants() {
    let (mut s, file_id) = gldf_with_l3d();
    let geometry_id = s
        .product
        .general_definitions
        .geometries
        .as_ref()
        .unwrap()
        .model_geometry[0]
        .id
        .clone();
    s.apply(GldfAction::AddVariantSimple { name: "v1".into() });
    s.apply(GldfAction::SetVariantGeometryModel {
        variant_idx: 0,
        geometry_id,
        bindings: vec![
            ModelEmitterBinding {
                emitter_id: "e0".into(),
                external_name: "LEO0".into(),
                target_model_type: Some("l3d".into()),
            },
            ModelEmitterBinding {
                emitter_id: "e1".into(),
                external_name: "LEO1".into(),
                target_model_type: None,
            },
        ],
    });
    let names = |s: &GldfState| -> Vec<String> {
        s.product
            .product_definitions
            .variants
            .as_ref()
            .unwrap()
            .variant[0]
            .geometry
            .as_ref()
            .unwrap()
            .model_geometry_reference
            .as_ref()
            .unwrap()
            .emitter_reference
            .iter()
            .map(|e| e.emitter_object_external_name.clone())
            .collect()
    };
    assert_eq!(names(&s), ["LEO0", "LEO1"], "{:?}", s.last_error);
    s.apply(GldfAction::EditL3d {
        file_id: file_id.clone(),
        action: L3dAction::Rename {
            from: "LEO0".into(),
            to: "Main".into(),
        },
    });
    assert!(s.last_error.is_none(), "{:?}", s.last_error);
    assert_eq!(names(&s), ["Main", "LEO1"]);
    assert!(s
        .l3d_state(&file_id)
        .unwrap()
        .luminaire
        .leo("Main")
        .is_some());
}

#[test]
fn a_gldf_gets_an_l3d_built_from_parts() {
    let mut s = GldfState::default();
    s.apply(GldfAction::CreateL3dFromParts {
        filename: "panel".into(),
        name: "Panel".into(),
        created: "2026-01-01T00:00:00Z".into(),
        parts: vec![L3dPartInput {
            name: "Housing".into(),
            obj_filename: "housing.obj".into(),
            obj: TRIANGLE.to_vec(),
            extra_files: vec![],
            units: "mm".into(),
            position: [0.0; 3],
            rotation: [0.0; 3],
            emitter: Some(LeoShape::Circle { diameter: 0.1 }),
        }],
    });
    assert!(s.last_error.is_none(), "{:?}", s.last_error);
    assert!(s.is_modified);
    let ids = s.l3d_file_ids();
    assert_eq!(ids.len(), 1);
    let file = s
        .product
        .general_definitions
        .files
        .file
        .iter()
        .find(|f| f.id == ids[0])
        .unwrap();
    assert_eq!(file.file_name, "panel.l3d");
    assert_eq!(
        s.product
            .general_definitions
            .geometries
            .as_ref()
            .unwrap()
            .model_geometry
            .len(),
        1
    );
    assert!(s
        .l3d_state(&ids[0])
        .unwrap()
        .luminaire
        .leo("Housing_leo")
        .is_some());

    // No parts: refused, nothing added.
    s.is_modified = false;
    s.apply(GldfAction::CreateL3dFromParts {
        filename: "x".into(),
        name: "X".into(),
        created: "2026-01-01T00:00:00Z".into(),
        parts: vec![],
    });
    assert!(s.last_error.is_some() && !s.is_modified);
    assert_eq!(s.l3d_file_ids().len(), 1);
    assert!(build_l3d_from_parts("X", "2026-01-01T00:00:00Z", &[]).is_err());
}
