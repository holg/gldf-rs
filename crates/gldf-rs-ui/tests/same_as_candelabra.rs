//! The protocol here is eulumdat-rs's (Candelabra's `eulumdat-app::ui`), so
//! one renderer draws both apps' screens. Until eulumdat-rs takes this crate
//! as its protocol, the two are copies: where the sibling checkout is
//! present, its protocol sources and golden files must be ours, byte for
//! byte. (Without the checkout, as in CI, there is nothing to compare.)

use std::path::{Path, PathBuf};

fn theirs() -> Option<PathBuf> {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../eulumdat-rs/crates/eulumdat-app");
    dir.is_dir().then_some(dir)
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn same(ours: &Path, theirs: &Path) {
    assert_eq!(
        files(ours),
        files(theirs),
        "the files of {}",
        ours.display()
    );
    for name in files(ours) {
        let a = std::fs::read(ours.join(&name)).unwrap();
        let b = std::fs::read(theirs.join(&name)).unwrap();
        assert!(
            a == b,
            "{name} differs from eulumdat-rs's: the protocol has drifted. Take the change over \
             (or make it there too) so both apps keep one wire form."
        );
    }
}

#[test]
fn protocol_sources_and_golden_files() {
    let Some(theirs) = theirs() else {
        eprintln!("no ../eulumdat-rs checkout: nothing to compare");
        return;
    };
    let ours = Path::new(env!("CARGO_MANIFEST_DIR"));
    same(&ours.join("src/ui"), &theirs.join("src/ui"));
    same(&ours.join("tests/golden"), &theirs.join("tests/golden"));
}
