//! The shared screens belong to no platform.
//!
//! (The line is eulumdat-rs's, held the same way; here the GLDF editor is
//! part of what is looked at for the browser's target too.)
//!
//! `gldf-rs-app` is what the web and every native app are drawn from, so it
//! must build for all of them and know none of them: no browser API, no web
//! framework, no binding generator, no window, no GPU, no UI toolkit. This
//! test holds that line:
//!
//! - the crate names no such crate as a dependency of its own;
//! - nothing it depends on brings one in for a native target (for the
//!   browser's target `wasm-bindgen` and `js-sys` come in through crates
//!   that tell the time or draw random numbers there: that much is allowed,
//!   `web-sys` and a web framework are not).
//!
//! A shell's need (a file dialog, the clock, a fetch) is an effect or a part
//! of the runner (`gldf_rs_app::ui`), never a dependency here.

use std::path::Path;
use std::process::Command;

/// A crate of a platform, a shell or an engine: by its name or its family.
fn of_a_platform(name: &str) -> bool {
    const NAMES: [&str; 12] = [
        "web-sys",
        "js-sys",
        "wasm-bindgen",
        "wasm-bindgen-futures",
        "eframe",
        "wgpu",
        "winit",
        "rfd",
        "objc2",
        "jni",
        "ndk",
        "napi",
    ];
    const FAMILIES: [&str; 6] = ["leptos", "gloo", "uniffi", "egui", "bevy", "tauri"];
    NAMES.contains(&name)
        || FAMILIES.iter().any(|f| {
            name == *f || name.starts_with(&format!("{f}-")) || name.starts_with(&format!("{f}_"))
        })
}

/// What the browser's target may carry although it is the web's: crates of
/// ours tell the time and draw random numbers through them there.
const WEB_TARGET_MAY: [&str; 5] = [
    "js-sys",
    "wasm-bindgen",
    "wasm-bindgen-macro",
    "wasm-bindgen-macro-support",
    "wasm-bindgen-shared",
];

#[test]
fn the_crate_names_no_platform_as_its_dependency() {
    let manifest =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
            .expect("the manifest");
    let mut table = String::new();
    let mut found = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            table = name.to_string();
            continue;
        }
        if !table.ends_with("dependencies") || line.starts_with('#') {
            continue;
        }
        // `name = …`, `name.workspace = true`
        let name = line.split(['=', '.', ' ']).next().unwrap_or_default();
        if !name.is_empty() && of_a_platform(name) {
            found.push(format!("[{table}] {name}"));
        }
    }
    assert!(
        found.is_empty(),
        "gldf-rs-app must not depend on a platform's crates: {found:?}\n\
         What a screen needs from its shell is an effect (gldf_rs_app::ui::Effect)."
    );
}

/// The names of all crates `gldf-rs-app` is built from for `target`, or
/// nothing when cargo cannot tell (no registry at hand).
fn tree(target: &str) -> Option<Vec<String>> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let run = |offline: bool| {
        let mut command = Command::new(&cargo);
        command
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .args(["tree", "-p", "gldf-rs-app", "--target", target])
            .args(["-e", "normal", "--prefix", "none", "--format", "{p}"]);
        if offline {
            command.arg("--offline");
        }
        command.output().ok().filter(|o| o.status.success())
    };
    let output = run(true).or_else(|| run(false))?;
    let mut names: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .map(str::to_string)
        .collect();
    names.sort();
    names.dedup();
    Some(names)
}

#[test]
fn nothing_it_is_built_from_belongs_to_a_platform() {
    let targets = [
        "aarch64-apple-ios",
        "aarch64-apple-darwin",
        "x86_64-pc-windows-msvc",
        "x86_64-unknown-linux-gnu",
        "aarch64-linux-android",
        "aarch64-unknown-linux-ohos",
        "wasm32-unknown-unknown",
    ];
    let mut looked = 0;
    for target in targets {
        let Some(names) = tree(target) else {
            eprintln!("skipped {target}: cargo could not list the crates");
            continue;
        };
        assert!(
            names.iter().any(|n| n == "gldf-rs-app") && names.len() > 20,
            "{target}: {names:?}"
        );
        looked += 1;
        let web = target.starts_with("wasm32");
        let found: Vec<&String> = names
            .iter()
            .filter(|n| of_a_platform(n) && !(web && WEB_TARGET_MAY.contains(&n.as_str())))
            .collect();
        assert!(
            found.is_empty(),
            "built for {target}, gldf-rs-app would carry {found:?}.\n\
             Find what brings it in: cargo tree -p gldf-rs-app --target {target} -e normal -i <crate>"
        );
    }
    eprintln!("looked at {looked} of {} targets", targets.len());
}
