//! L3D verbs: open a `.l3d` file, look at its structure, edit it, check
//! and repair its meshes, save it.
//!
//! The file being edited lives in [`GldfState::l3d`]; every verb works on
//! it through `l3d_rs`'s edit API, so a script does what the L3D editor
//! screen does. Distances are metres and angles degrees, as in the file
//! (and as the camera verbs take them).
//!
//! ```lisp
//! (L3D-OPEN "spot.l3d")
//! (L3D-ADD-GEOMETRY "lens" "lens.obj" "mm")
//! (L3D-ADD-PART "housing" "lens" "lens")
//! (L3D-MOVE "lens" 0 0 -0.02)
//! (L3D-ADD-LEO "lens" "leo" 0.05)
//! (if (> (L3D-DOCTOR) 0) (L3D-REPAIR))
//! (L3D-SAVE "spot-with-lens.l3d")
//! ```

use acadlisp::{Expr, ForeignContext, Interpreter};
use l3d_rs::edit::NodeKind;
use l3d_rs::{Geometry, L3dFile, LeoShape, LightEmittingObject, Luminaire, Vec3f};

use crate::{arg_error, expr_to_f32, expr_to_string, state_mut, state_ref};

/// The L3D file a script works on.
pub struct L3dDoc {
    /// The archive; its `structure.xml` is in step with `luminaire`.
    pub file: L3dFile,
    pub luminaire: Luminaire,
}

impl L3dDoc {
    /// Reads `.l3d` bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let l3d = l3d_rs::from_buffer(bytes);
        if l3d.file.structure.is_empty() {
            return Err("not an L3D file: the archive has no structure.xml".to_string());
        }
        let luminaire = l3d
            .file
            .luminaire()
            .map_err(|e| format!("structure.xml cannot be read: {e:#}"))?;
        Ok(L3dDoc {
            file: l3d.file,
            luminaire,
        })
    }

    /// The file as `.l3d` bytes.
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        self.file.to_buffer().map_err(|e| e.to_string())
    }

    /// One edit of the structure; the archive follows when it worked.
    fn edit<T>(
        &mut self,
        change: impl FnOnce(&mut Luminaire) -> Result<T, l3d_rs::edit::EditError>,
    ) -> Result<T, String> {
        let mut luminaire = self.luminaire.clone();
        let done = change(&mut luminaire).map_err(|e| e.to_string())?;
        self.file
            .set_luminaire(&luminaire)
            .map_err(|e| format!("{e:#}"))?;
        self.luminaire = luminaire;
        Ok(done)
    }
}

pub fn register_all(interp: &mut Interpreter) {
    interp.register_fn("L3D-OPEN", l3d_open);
    interp.register_fn("L3D-NEW", l3d_new);
    interp.register_fn("L3D-PARTS", l3d_parts);
    interp.register_fn("L3D-ADD-GEOMETRY", l3d_add_geometry);
    interp.register_fn("L3D-ADD-PART", l3d_add_part);
    interp.register_fn("L3D-MOVE", l3d_move);
    interp.register_fn("L3D-ROTATE", l3d_rotate);
    interp.register_fn("L3D-RENAME", l3d_rename);
    interp.register_fn("L3D-REMOVE", l3d_remove);
    interp.register_fn("L3D-ADD-LEO", l3d_add_leo);
    interp.register_fn("L3D-DOCTOR", l3d_doctor);
    interp.register_fn("L3D-REPAIR", l3d_repair);
    interp.register_fn("L3D-SAVE", l3d_save);
}

fn kind_word(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Geometry => "part",
        NodeKind::Joint => "joint",
        NodeKind::LightEmittingObject => "leo",
        NodeKind::SensorObject => "sensor",
        NodeKind::LightEmittingSurface => "surface",
    }
}

/// `Nil`, with the reason on the output.
fn refuse(ctx: &mut ForeignContext, verb: &str, why: impl std::fmt::Display) -> Expr {
    ctx.output.push(format!("({verb}) {why}\n"));
    Expr::Nil
}

/// Runs `work` on the open file; without one, or when it fails, `Nil`.
fn with_doc(
    ctx: &mut ForeignContext,
    verb: &str,
    work: impl FnOnce(&mut L3dDoc) -> Result<Expr, String>,
) -> Expr {
    let done = match state_mut(ctx).and_then(|s| s.l3d.as_mut()) {
        Some(doc) => work(doc),
        None => Err("no L3D file is open: (L3D-OPEN <path>) or (L3D-NEW <name>)".to_string()),
    };
    match done {
        Ok(value) => value,
        Err(why) => refuse(ctx, verb, why),
    }
}

fn strings<const N: usize>(args: &[Expr]) -> Option<[String; N]> {
    let mut out: [String; N] = std::array::from_fn(|_| String::new());
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = expr_to_string(args.get(i)?)?;
    }
    Some(out)
}

fn three(args: &[Expr], from: usize) -> Option<Vec3f> {
    Some(Vec3f::new(
        expr_to_f32(args.get(from)?)?,
        expr_to_f32(args.get(from + 1)?)?,
        expr_to_f32(args.get(from + 2)?)?,
    ))
}

/// Where a node is and how it is turned.
fn transform_of(lum: &Luminaire, name: &str) -> Option<(Vec3f, Vec3f)> {
    let at = |p: &Vec3f, r: &Vec3f| (p.clone(), r.clone());
    match lum.kind_of(name)? {
        NodeKind::Geometry => lum.part(name).map(|n| at(&n.position, &n.rotation)),
        NodeKind::Joint => lum.joint(name).map(|n| at(&n.position, &n.rotation)),
        NodeKind::LightEmittingObject => lum.leo(name).map(|n| at(&n.position, &n.rotation)),
        NodeKind::SensorObject => lum.sensor(name).map(|n| at(&n.position, &n.rotation)),
        NodeKind::LightEmittingSurface => None,
    }
}

/// `(L3D-OPEN <path>)`: the file to work on. `T`, or `Nil` with the
/// reason on the output.
fn l3d_open(ctx: &mut ForeignContext, args: &[Expr]) -> Expr {
    let Some([path]) = strings::<1>(args) else {
        return arg_error(ctx.output, "L3D-OPEN", "<path-string>", args);
    };
    let doc = std::fs::read(&path)
        .map_err(|e| format!("{path}: {e}"))
        .and_then(|bytes| L3dDoc::from_bytes(&bytes).map_err(|e| format!("{path}: {e}")));
    match (doc, state_mut(ctx)) {
        (Ok(doc), Some(state)) => {
            state.l3d = Some(doc);
            Expr::T
        }
        (Err(why), _) => refuse(ctx, "L3D-OPEN", why),
        (_, None) => refuse(ctx, "L3D-OPEN", "state missing"),
    }
}

/// `(L3D-NEW <name> [<created>])`: an empty file. Its first part comes
/// with `(L3D-ADD-PART nil …)`. `created` is an `xs:dateTime`
/// (`2026-01-01T00:00:00Z`); the engine has no clock of its own.
fn l3d_new(ctx: &mut ForeignContext, args: &[Expr]) -> Expr {
    let Some([name]) = strings::<1>(args) else {
        return arg_error(ctx.output, "L3D-NEW", "<name> [<created>]", args);
    };
    let created = args
        .get(1)
        .and_then(expr_to_string)
        .unwrap_or_else(|| "2026-01-01T00:00:00Z".to_string());
    let luminaire = Luminaire::new(name, "gldf-rs-lisp", created);
    let mut file = L3dFile::default();
    if let Err(e) = file.set_luminaire(&luminaire) {
        return refuse(ctx, "L3D-NEW", format!("{e:#}"));
    }
    match state_mut(ctx) {
        Some(state) => {
            state.l3d = Some(L3dDoc { file, luminaire });
            Expr::T
        }
        None => refuse(ctx, "L3D-NEW", "state missing"),
    }
}

/// `(L3D-PARTS)`: the structure, depth first, as a list of
/// `(<name> <kind> <depth>)` with kind one of `"part"`, `"joint"`,
/// `"leo"`, `"sensor"`, `"surface"`.
fn l3d_parts(ctx: &mut ForeignContext, _args: &[Expr]) -> Expr {
    let rows = state_ref(ctx)
        .and_then(|s| s.l3d.as_ref())
        .map(|doc| doc.luminaire.outline())
        .unwrap_or_default();
    Expr::list(
        rows.into_iter()
            .map(|row| {
                Expr::list(vec![
                    Expr::String(row.part_name),
                    Expr::String(kind_word(row.kind).to_string()),
                    Expr::Integer(row.depth as i32),
                ])
            })
            .collect(),
    )
}

/// `(L3D-ADD-GEOMETRY <id> <obj-path> [<units>])`: an OBJ file as a new
/// geometry of the file (units `mm` unless given). The id is what
/// `L3D-ADD-PART` takes.
fn l3d_add_geometry(ctx: &mut ForeignContext, args: &[Expr]) -> Expr {
    let Some([id, path]) = strings::<2>(args) else {
        return arg_error(
            ctx.output,
            "L3D-ADD-GEOMETRY",
            "<id> <obj-path> [<units>]",
            args,
        );
    };
    let units = args
        .get(2)
        .and_then(expr_to_string)
        .unwrap_or_else(|| "mm".to_string());
    let content = match std::fs::read(&path) {
        Ok(content) => content,
        Err(e) => return refuse(ctx, "L3D-ADD-GEOMETRY", format!("{path}: {e}")),
    };
    let filename = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
    with_doc(ctx, "L3D-ADD-GEOMETRY", |doc| {
        let luminaire = doc
            .file
            .add_geometry_file(&id, &filename, &units, content)
            .map_err(|e| format!("{e:#}"))?;
        doc.luminaire = luminaire;
        Ok(Expr::String(id))
    })
}

/// `(L3D-ADD-PART <parent> <name> <geometry-id>)`: a part under `parent`
/// on a joint of its own (`<name>_joint`); with `nil` as parent a root
/// part. Returns the part's name.
fn l3d_add_part(ctx: &mut ForeignContext, args: &[Expr]) -> Expr {
    let parent = args.first().and_then(expr_to_string);
    let rest = args.get(1..).and_then(strings::<2>);
    let Some([name, geometry]) = rest else {
        return arg_error(
            ctx.output,
            "L3D-ADD-PART",
            "<parent|nil> <name> <geometry-id>",
            args,
        );
    };
    let root = matches!(args.first(), Some(Expr::Nil));
    with_doc(ctx, "L3D-ADD-PART", |doc| {
        let part = Geometry::new(name.clone(), geometry);
        match (&parent, root) {
            (_, true) => doc.edit(|lum| lum.add_root_part(part))?,
            (Some(parent), false) => {
                doc.edit(|lum| lum.add_part(parent, None, part).map(|_| ()))?
            }
            (None, false) => return Err("the parent is a name or nil".to_string()),
        }
        Ok(Expr::String(name))
    })
}

/// `(L3D-MOVE <name> <x> <y> <z>)`: where a part, joint, emitter or
/// sensor sits relative to the node above it, in metres.
fn l3d_move(ctx: &mut ForeignContext, args: &[Expr]) -> Expr {
    place(ctx, args, "L3D-MOVE", true)
}

/// `(L3D-ROTATE <name> <rx> <ry> <rz>)`: its rotation in degrees.
fn l3d_rotate(ctx: &mut ForeignContext, args: &[Expr]) -> Expr {
    place(ctx, args, "L3D-ROTATE", false)
}

fn place(ctx: &mut ForeignContext, args: &[Expr], verb: &str, position: bool) -> Expr {
    let (Some([name]), Some(value)) = (strings::<1>(args), three(args, 1)) else {
        return arg_error(ctx.output, verb, "<name> <x> <y> <z>", args);
    };
    with_doc(ctx, verb, |doc| {
        let (at, turned) = transform_of(&doc.luminaire, &name)
            .ok_or_else(|| format!("nothing to place is called {name:?}"))?;
        let (at, turned) = if position {
            (value, turned)
        } else {
            (at, value)
        };
        doc.edit(|lum| lum.set_transform(&name, at, turned))?;
        Ok(Expr::T)
    })
}

/// `(L3D-RENAME <from> <to>)`: a new name for any node.
fn l3d_rename(ctx: &mut ForeignContext, args: &[Expr]) -> Expr {
    let Some([from, to]) = strings::<2>(args) else {
        return arg_error(ctx.output, "L3D-RENAME", "<from> <to>", args);
    };
    with_doc(ctx, "L3D-RENAME", |doc| {
        doc.edit(|lum| lum.rename(&from, &to))?;
        Ok(Expr::T)
    })
}

/// `(L3D-REMOVE <name>)`: a part (with what hangs under it and the joint
/// it was on), a joint, an emitter, a sensor or a surface.
fn l3d_remove(ctx: &mut ForeignContext, args: &[Expr]) -> Expr {
    let Some([name]) = strings::<1>(args) else {
        return arg_error(ctx.output, "L3D-REMOVE", "<name>", args);
    };
    with_doc(ctx, "L3D-REMOVE", |doc| {
        let kind = doc
            .luminaire
            .kind_of(&name)
            .ok_or_else(|| format!("nothing is called {name:?}"))?;
        doc.edit(|lum| match kind {
            NodeKind::Geometry => lum.remove_part(&name).map(|_| ()),
            NodeKind::Joint => lum.remove_joint(&name).map(|_| ()),
            NodeKind::LightEmittingObject => lum.remove_leo(&name).map(|_| ()),
            NodeKind::SensorObject => lum.remove_sensor(&name).map(|_| ()),
            NodeKind::LightEmittingSurface => lum.remove_surface(&name).map(|_| ()),
        })?;
        Ok(Expr::T)
    })
}

/// `(L3D-ADD-LEO <part> <name> <diameter>)` or
/// `(L3D-ADD-LEO <part> <name> <size-x> <size-y>)`: a light emitting
/// object on a part, round or rectangular, sizes in metres.
fn l3d_add_leo(ctx: &mut ForeignContext, args: &[Expr]) -> Expr {
    // (read as written: 0.05 through an f32 would be saved as 0.0500000007…)
    let size = |e: &Expr| match e {
        Expr::Integer(i) => Some(*i as f64),
        Expr::Real(r) => Some(*r),
        _ => None,
    };
    let sizes: Vec<f64> = args.iter().skip(2).filter_map(size).collect();
    let shape = match (sizes.as_slice(), args.len()) {
        ([diameter], 3) => Some(LeoShape::Circle {
            diameter: *diameter,
        }),
        ([x, y], 4) => Some(LeoShape::Rectangle {
            size_x: *x,
            size_y: *y,
        }),
        _ => None,
    };
    let (Some([part, name]), Some(shape)) = (strings::<2>(args), shape) else {
        return arg_error(
            ctx.output,
            "L3D-ADD-LEO",
            "<part> <name> <diameter> | <part> <name> <size-x> <size-y>",
            args,
        );
    };
    with_doc(ctx, "L3D-ADD-LEO", |doc| {
        let leo = LightEmittingObject::new(name.clone(), shape);
        doc.edit(|lum| lum.add_leo(&part, leo))?;
        Ok(Expr::String(name))
    })
}

/// `(L3D-DOCTOR)`: checks the structure and the meshes; every finding
/// goes to the output, the number of them is returned (0: all well).
fn l3d_doctor(ctx: &mut ForeignContext, _args: &[Expr]) -> Expr {
    let mut lines: Vec<String> = Vec::new();
    let found = with_doc(ctx, "L3D-DOCTOR", |doc| {
        for issue in doc.file.validate() {
            lines.push(issue.to_string());
        }
        let bytes = doc.to_bytes()?;
        let diagnosis = l3d_rs::doctor::diagnose_l3d(&bytes).map_err(|e| e.to_string())?;
        for issue in diagnosis.errors().chain(diagnosis.warnings()) {
            lines.push(issue.to_string());
        }
        Ok(Expr::Integer(lines.len() as i32))
    });
    ctx.output
        .extend(lines.into_iter().map(|l| format!("{l}\n")));
    found
}

/// `(L3D-REPAIR)`: triangulates the meshes that need it (face
/// assignments follow). `T` when something was changed; what was done
/// goes to the output.
fn l3d_repair(ctx: &mut ForeignContext, _args: &[Expr]) -> Expr {
    let mut lines: Vec<String> = Vec::new();
    let changed = with_doc(ctx, "L3D-REPAIR", |doc| {
        let bytes = doc.to_bytes()?;
        let repair = l3d_rs::doctor::repair_l3d(&bytes).map_err(|e| e.to_string())?;
        if !repair.report.changed() {
            return Ok(Expr::Nil);
        }
        lines = repair.report.actions.clone();
        *doc = L3dDoc::from_bytes(&repair.l3d)?;
        Ok(Expr::T)
    });
    ctx.output
        .extend(lines.into_iter().map(|l| format!("{l}\n")));
    changed
}

/// `(L3D-SAVE <path>)`: writes the file. A file that breaks the schema
/// is not written; the reasons go to the output.
fn l3d_save(ctx: &mut ForeignContext, args: &[Expr]) -> Expr {
    let Some([path]) = strings::<1>(args) else {
        return arg_error(ctx.output, "L3D-SAVE", "<path-string>", args);
    };
    with_doc(ctx, "L3D-SAVE", |doc| {
        let errors: Vec<String> = doc
            .file
            .validate()
            .into_iter()
            .filter(|i| i.error)
            .map(|i| i.to_string())
            .collect();
        if !errors.is_empty() {
            return Err(errors.join("; "));
        }
        let bytes = doc.to_bytes()?;
        std::fs::write(&path, bytes).map_err(|e| format!("{path}: {e}"))?;
        Ok(Expr::T)
    })
}
