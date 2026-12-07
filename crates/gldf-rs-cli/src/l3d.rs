//! `gldf-cli l3d …`: an L3D file looked at, checked, repaired, built from
//! OBJ parts and edited through the L3D editor's reducer.

use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use gldf_rs_editor::l3d::build_l3d_from_parts;
use gldf_rs_editor::{L3dAction, L3dPartInput, L3dState};
use l3d_rs::doctor::{diagnose_gldf, diagnose_l3d, repair_gldf, repair_l3d, L3dDiagnosis};
use l3d_rs::edit::NodeKind;
use l3d_rs::LeoShape;

use crate::L3dCmd;

pub(crate) fn run(command: L3dCmd) -> Result<()> {
    match command {
        L3dCmd::Info { input } => info(&input),
        L3dCmd::Doctor { input } => doctor(&input),
        L3dCmd::Repair { input, output } => repair(&input, &output),
        L3dCmd::New {
            name,
            parts,
            units,
            emitters,
            created,
            output,
        } => new(&name, &parts, &units, &emitters, created, &output),
        L3dCmd::Apply {
            input,
            script,
            output,
        } => apply(&input, &script, &output),
    }
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("read {}", path.display()))
}

fn is_gldf(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gldf"))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn open(path: &Path) -> Result<L3dState> {
    L3dState::from_bytes(&read(path)?, file_name(path))
        .map_err(|e| anyhow!("{}: {e}", path.display()))
}

fn write(state: &L3dState, output: &Path) -> Result<()> {
    let errors: Vec<String> = state
        .issues()
        .into_iter()
        .filter(|i| i.error)
        .map(|i| i.to_string())
        .collect();
    if !errors.is_empty() {
        bail!(
            "not written, the file would be invalid: {}",
            errors.join("; ")
        );
    }
    let bytes = state.to_bytes().map_err(|e| anyhow!(e))?;
    std::fs::write(output, bytes).with_context(|| format!("write {}", output.display()))?;
    eprintln!("✓ {}", output.display());
    Ok(())
}

fn info(input: &Path) -> Result<()> {
    let state = open(input)?;
    let lum = &state.luminaire;
    let header = &lum.header;
    println!("{}", input.display());
    if let Some(name) = &header.name {
        println!("  name         {name}");
    }
    if let Some(description) = &header.description {
        println!("  description  {description}");
    }
    println!("  created with {}", header.created_with_application);
    println!("  created      {}", header.creation_time_code);
    println!("structure");
    for row in lum.outline() {
        let kind = match row.kind {
            NodeKind::Geometry => "part",
            NodeKind::Joint => "joint",
            NodeKind::LightEmittingObject => "leo",
            NodeKind::SensorObject => "sensor",
            NodeKind::LightEmittingSurface => "surface",
        };
        let more = match row.kind {
            NodeKind::Geometry => lum
                .part(&row.part_name)
                .map(|p| format!("  → {}", p.geometry_reference.geometry_id)),
            NodeKind::LightEmittingObject => {
                lum.leo(&row.part_name)
                    .and_then(|l| l.shape())
                    .map(|shape| match shape {
                        LeoShape::Circle { diameter } => format!("  ⌀ {diameter} m"),
                        LeoShape::Rectangle { size_x, size_y } => {
                            format!("  {size_x} × {size_y} m")
                        }
                    })
            }
            _ => None,
        };
        println!(
            "  {}{:<8}{}{}",
            "  ".repeat(row.depth),
            kind,
            row.part_name,
            more.unwrap_or_default()
        );
    }
    println!("geometry files");
    for definition in &lum.geometry_definitions.geometry_file_definition {
        let files = state.file.geometry_assets(&definition.id);
        println!(
            "  {:<12} {} [{}]  {} file(s), used by {}",
            definition.id,
            definition.filename,
            definition.units,
            files.len(),
            match lum.geometry_users(&definition.id) {
                users if users.is_empty() => "nothing".to_string(),
                users => users.join(", "),
            }
        );
    }
    let issues = state.issues();
    if issues.is_empty() {
        println!("structure check: nothing found");
    } else {
        println!("structure check");
        for issue in &issues {
            println!("  {issue}");
        }
    }
    Ok(())
}

fn diagnose(input: &Path) -> Result<L3dDiagnosis> {
    let bytes = read(input)?;
    let diagnosis = if is_gldf(input) {
        diagnose_gldf(&bytes)
    } else {
        diagnose_l3d(&bytes)
    };
    diagnosis.map_err(|e| anyhow!("{}: {e}", input.display()))
}

fn doctor(input: &Path) -> Result<()> {
    let diagnosis = diagnose(input)?;
    let mut found = 0;
    for issue in diagnosis.errors().chain(diagnosis.warnings()) {
        println!("{issue}");
        found += 1;
    }
    if found == 0 {
        eprintln!("✓ {}: nothing found", input.display());
    } else if diagnosis.needs_triangulation() {
        eprintln!("`gldf-cli l3d repair` triangulates the meshes that need it");
    }
    if diagnosis.has_errors() {
        std::process::exit(1);
    }
    Ok(())
}

fn repair(input: &Path, output: &Path) -> Result<()> {
    let bytes = read(input)?;
    let (repaired, report) = if is_gldf(input) {
        let r = repair_gldf(&bytes).map_err(|e| anyhow!("{}: {e}", input.display()))?;
        (r.gldf, r.report)
    } else {
        let r = repair_l3d(&bytes).map_err(|e| anyhow!("{}: {e}", input.display()))?;
        (r.l3d, r.report)
    };
    if report.changed() {
        for action in &report.actions {
            println!("{action}");
        }
    } else {
        eprintln!("nothing to repair; the file is copied as it is");
    }
    for issue in report.after.errors() {
        eprintln!("left: {issue}");
    }
    std::fs::write(output, repaired).with_context(|| format!("write {}", output.display()))?;
    eprintln!("✓ {}", output.display());
    Ok(())
}

/// `<size>` of `--emitter <part>=<size>`: a diameter or `<x>x<y>`.
fn shape_of(text: &str) -> Result<LeoShape> {
    let number = |t: &str| {
        t.trim()
            .parse::<f64>()
            .ok()
            .filter(|v| *v > 0.0)
            .ok_or_else(|| anyhow!("--emitter: {t:?} is not a size in metres"))
    };
    Ok(match text.split_once(['x', 'X', '×']) {
        Some((x, y)) => LeoShape::Rectangle {
            size_x: number(x)?,
            size_y: number(y)?,
        },
        None => LeoShape::Circle {
            diameter: number(text)?,
        },
    })
}

fn new(
    name: &str,
    parts: &[String],
    units: &str,
    emitters: &[String],
    created: Option<String>,
    output: &Path,
) -> Result<()> {
    let mut inputs: Vec<L3dPartInput> = Vec::new();
    for spec in parts {
        // `<name>=<file>`; a Windows path's `C:\…` has no `=`, a file
        // name with one is given as `<name>=<file>` too
        let (part_name, file) = match spec.split_once('=') {
            Some((part_name, file)) => (Some(part_name), Path::new(file)),
            None => (None, Path::new(spec.as_str())),
        };
        let obj = read(file)?;
        let stem = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut extra_files = Vec::new();
        let mtl = file.with_extension("mtl");
        if mtl.is_file() {
            extra_files.push((file_name(&mtl), read(&mtl)?));
        }
        inputs.push(L3dPartInput {
            name: part_name.map_or(stem, str::to_string),
            obj_filename: file_name(file),
            obj,
            extra_files,
            units: units.to_string(),
            position: [0.0; 3],
            rotation: [0.0; 3],
            emitter: None,
        });
    }
    for spec in emitters {
        let (part, size) = spec
            .split_once('=')
            .ok_or_else(|| anyhow!("--emitter {spec:?}: <part-name>=<size>"))?;
        let input = inputs
            .iter_mut()
            .find(|p| p.name == part)
            .ok_or_else(|| anyhow!("--emitter {spec:?}: no part is called {part:?}"))?;
        input.emitter = Some(shape_of(size)?);
    }
    let created =
        created.unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string());
    let file = build_l3d_from_parts(name, &created, &inputs).map_err(|e| anyhow!(e))?;
    let state = L3dState::from_file(file, file_name(output)).map_err(|e| anyhow!(e))?;
    write(&state, output)
}

fn apply(input: &Path, script: &Path, output: &Path) -> Result<()> {
    let mut state = open(input)?;
    let raw = std::fs::read_to_string(script)
        .with_context(|| format!("read script {}", script.display()))?;
    let actions: Vec<L3dAction> =
        serde_json::from_str(&raw).with_context(|| format!("parse {}", script.display()))?;
    let total = actions.len();
    for (index, action) in actions.into_iter().enumerate() {
        if !state.apply(action) {
            bail!(
                "action {} of {total}: {}",
                index + 1,
                state.last_error.clone().unwrap_or_default()
            );
        }
    }
    for line in &state.last_report {
        println!("{line}");
    }
    write(&state, output)
}
