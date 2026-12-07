//! A picture of an L3D model (or a GLDF's first one), as the GLDF editor
//! draws it:
//!
//!   cargo run -p gldf-rs-app --example l3d_picture -- model.l3d|product.gldf out.png [azimuth elevation]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (input, out) = match (args.first(), args.get(1)) {
        (Some(i), Some(o)) => (i, o),
        _ => {
            eprintln!("l3d_picture <model.l3d|product.gldf> <out.png> [azimuth elevation]");
            std::process::exit(2);
        }
    };
    let bytes = std::fs::read(input).expect("read");
    let l3d = if input.to_lowercase().ends_with(".gldf") {
        let g = gldf_rs::EditableGldf::from_buf(bytes).expect("a GLDF");
        let state = gldf_rs_editor::GldfState {
            product: g.product,
            embedded_files: g.embedded_files,
            ..Default::default()
        };
        let id = state
            .product
            .general_definitions
            .files
            .file
            .iter()
            .find(|f| f.content_type.starts_with("geo/"))
            .map(|f| f.id.clone())
            .expect("an L3D in the GLDF");
        gldf_rs_app::screens::gldf::embedded(&state, &id)
            .cloned()
            .expect("its bytes")
    } else {
        bytes
    };
    let model = gldf_rs_app::l3d_render::model(&l3d).expect("a model");
    let mut view = gldf_rs_app::l3d_render::View::default();
    if let (Some(a), Some(e)) = (args.get(2), args.get(3)) {
        view.azimuth = a.parse().unwrap_or(view.azimuth);
        view.elevation = e.parse().unwrap_or(view.elevation);
    }
    let t = std::time::Instant::now();
    let png = gldf_rs_app::l3d_render::png(&model, view, (900, 640), Default::default());
    std::fs::write(out, png).expect("write");
    let s = model.size_mm();
    eprintln!(
        "{} triangles, {} LEOs, {:.0} × {:.0} × {:.0} mm, drawn in {:.0} ms",
        model.tris.len(),
        model.leos,
        s[0],
        s[1],
        s[2],
        t.elapsed().as_secs_f64() * 1000.0
    );
}
