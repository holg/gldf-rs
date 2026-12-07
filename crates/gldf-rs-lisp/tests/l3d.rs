//! The L3D verbs: a file opened, edited, checked, repaired and saved by
//! a script, then read back with `l3d_rs`.

use acadlisp::Expr;
use gldf_rs_lisp::{create_gldf_interpreter, GldfState};
use std::path::PathBuf;

fn path(parts: &[&str]) -> String {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for part in parts {
        p.push(part);
    }
    p.to_str().unwrap().replace('\\', "/")
}

fn scratch(name: &str) -> String {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name).to_str().unwrap().replace('\\', "/")
}

#[test]
fn a_file_is_opened_edited_and_saved() {
    let example = path(&["..", "..", "tests", "test-create", "example_007.l3d"]);
    let lens = scratch("lens.obj");
    // (a quad: the doctor has something to find)
    std::fs::write(&lens, "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n").unwrap();
    let out = scratch("edited.l3d");
    let mut interp = create_gldf_interpreter();
    let script = format!(
        r#"
(L3D-OPEN "{example}")
(length (L3D-PARTS))
(L3D-ADD-GEOMETRY "lens" "{lens}" "mm")
(L3D-ADD-PART "head-0" "lens-0" "lens")
(L3D-MOVE "lens-0" 0 0 -0.02)
(L3D-ROTATE "lens-0" 0 0 45)
(L3D-ADD-LEO "lens-0" "lens-leo" 0.05)
(L3D-RENAME "LEO1" "second")
(L3D-REMOVE "Sensor")
(L3D-ADD-PART "nobody" "x" "lens")
(L3D-DOCTOR)
(L3D-REPAIR)
(L3D-DOCTOR)
(L3D-SAVE "{out}")
"#
    );
    let r = interp.run(&script);
    assert!(matches!(r[0], Expr::T), "{:?} {:?}", r[0], interp.output);
    assert!(matches!(r[1], Expr::Integer(12)), "{:?}", r[1]);
    for (i, value) in r.iter().enumerate().take(9).skip(2) {
        assert!(!matches!(value, Expr::Nil), "step {i}: {:?}", interp.output);
    }
    assert!(matches!(r[9], Expr::Nil), "an unknown parent is refused");
    // (the example's missing material libraries stay as warnings; the
    // quad is the one finding the repair takes away)
    let (Expr::Integer(before), Expr::Integer(after)) = (&r[10], &r[12]) else {
        panic!("{:?} {:?}", r[10], r[12])
    };
    assert!(matches!(r[11], Expr::T), "{:?} {:?}", r[11], interp.output);
    assert_eq!(*after, before - 1, "{:?}", interp.output);
    assert!(matches!(r[13], Expr::T), "{:?} {:?}", r[13], interp.output);

    let bytes = std::fs::read(&out).unwrap();
    let saved = l3d_rs::from_buffer(&bytes).file.luminaire().unwrap();
    let part = saved.part("lens-0").expect("the new part");
    assert_eq!((part.position.z, part.rotation.z), (-0.02, 45.0));
    assert_eq!(saved.parent_of("lens-0").as_deref(), Some("lens-0_joint"));
    assert_eq!(
        saved.leo("lens-leo").unwrap().shape(),
        Some(l3d_rs::LeoShape::Circle { diameter: 0.05 })
    );
    assert!(saved.leo("second").is_some() && saved.leo("LEO1").is_none());
    assert!(saved.sensor("Sensor").is_none());
    assert!(!l3d_rs::doctor::diagnose_l3d(&bytes)
        .unwrap()
        .needs_triangulation());
    let state = interp.user_data.downcast_ref::<GldfState>().unwrap();
    assert!(state.l3d.is_some());
}

#[test]
fn a_file_is_made_from_nothing() {
    let obj = scratch("housing.obj");
    std::fs::write(&obj, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    let out = scratch("made.l3d");
    let mut interp = create_gldf_interpreter();
    let r = interp.run(&format!(
        r#"
(L3D-PARTS)
(L3D-SAVE "{out}")
(L3D-NEW "Made by a script")
(L3D-SAVE "{out}")
(L3D-ADD-GEOMETRY "housing" "{obj}")
(L3D-ADD-PART nil "housing" "housing")
(L3D-ADD-LEO "housing" "leo" 0.2 0.1)
(L3D-SAVE "{out}")
"#
    ));
    assert!(matches!(r[1], Expr::Nil), "no file is open");
    assert!(
        matches!(r[3], Expr::Nil),
        "a file without a part is not written"
    );
    assert!(matches!(r[7], Expr::T), "{:?}", interp.output);
    let saved = l3d_rs::from_buffer(&std::fs::read(&out).unwrap());
    let lum = saved.file.luminaire().unwrap();
    assert_eq!(lum.header.name.as_deref(), Some("Made by a script"));
    assert_eq!(lum.parts().len(), 1);
    assert!(saved.file.validate().iter().all(|i| !i.error));
}
