//! A GLDF container of a luminaire, as gldf.icu makes one (gldf-rs): the
//! photometry (EULUMDAT, IES or TM-33) embedded, the product's header,
//! light source and emitter taken from the file. The project's luminaires
//! can be made into GLDF files the same way, one each.

use gldf_rs::convert::{ldt_to_gldf, tm33_to_gldf};
use gldf_rs::editable::EditableGldf;

/// The GLDF of a luminaire file (`name` with its ending: `.ldt`, `.ies`,
/// `.xml`), as the bytes of a `.gldf` file.
pub fn luminaire_gldf(name: &str, content: &[u8]) -> Result<Vec<u8>, String> {
    let xml = content
        .iter()
        .find(|b| !b.is_ascii_whitespace())
        .is_some_and(|b| *b == b'<');
    let converted = if xml {
        // TM-33-23 as it is; another document (ATLA S001 …) through its LDT
        match tm33_to_gldf(content, name) {
            Ok(c) => c,
            Err(_) => {
                let l = crate::app::Luminaire::from_file(name, content)?;
                let ldt = gldf_name(name).replace(".gldf", ".ldt");
                ldt_to_gldf(l.ldt.to_ldt().as_bytes(), &ldt)?
            }
        }
    } else {
        ldt_to_gldf(content, name)?
    };
    let mut product = converted.gldf;
    meet_the_schema(&mut product, content, name);
    let mut gldf = EditableGldf::from_product(product);
    // the embedded files by the key the product names them with
    gldf.embedded_files = converted
        .files
        .into_iter()
        .filter_map(|f| {
            let content = f.content?;
            Some((f.file_id.or(f.path).or(f.name)?, content))
        })
        .collect();
    gldf.save_to_buf().map_err(|e| e.to_string())
}

/// A UUID made from `content` (the same file, the same id; version 8, the
/// one for ids made in an own way).
pub(crate) fn uuid_of(content: &[u8], salt: &str) -> String {
    let a = crate::ui::fnv1a(&[salt.as_bytes(), content].concat());
    let b = crate::ui::fnv1a(&[content, b"|", salt.as_bytes()].concat());
    let hex = format!("{a:016x}{b:016x}");
    let variant = (u8::from_str_radix(&hex[16..17], 16).unwrap_or(0) & 0x3) | 0x8;
    format!(
        "{}-{}-8{}-{variant:x}{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..32]
    )
}

/// What gldf-rs's converters leave out or write that the GLDF schema
/// (rc-4, checked with gldf.icu's validator) does not take: the GLDF's and
/// the product's unique ids, the product number (the luminaire's article
/// number, else its file name), an emitter reference's light source count.
pub(crate) fn meet_the_schema(product: &mut gldf_rs::GldfProduct, content: &[u8], name: &str) {
    use gldf_rs::gldf::{Locale, LocaleFoo};
    if product
        .header
        .unique_gldf_id
        .as_deref()
        .unwrap_or("")
        .is_empty()
    {
        product.header.unique_gldf_id = Some(uuid_of(content, "gldf"));
    }
    let meta = product
        .product_definitions
        .product_meta_data
        .get_or_insert_with(Default::default);
    if meta.unique_product_id.is_empty() {
        meta.unique_product_id = uuid_of(content, "product");
    }
    let missing = meta
        .product_number
        .as_ref()
        .is_none_or(|n| n.locale.iter().all(|l| l.value.trim().is_empty()));
    if missing {
        let number = crate::app::Luminaire::from_file(name, content)
            .ok()
            .map(|l| l.ldt.luminaire_number.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| gldf_name(name).trim_end_matches(".gldf").to_string());
        meta.product_number = Some(LocaleFoo {
            locale: vec![Locale {
                language: "en".into(),
                value: number,
            }],
        });
    }
    if let Some(emitters) = product.general_definitions.emitters.as_mut() {
        for e in &mut emitters.emitter {
            for f in &mut e.fixed_light_emitter {
                f.light_source_reference.light_source_count = None;
            }
        }
    }
}

/// The GLDF of a luminaire in work (`base`: its file name without ending):
/// through its TM-33 document when it holds what an LDT cannot (a
/// spectrum, BIM data), else through its LDT.
pub fn document_gldf(
    base: &str,
    doc: &eulumdat::atla::LuminaireOpticalData,
    ldt: &eulumdat::Eulumdat,
) -> Result<Vec<u8>, String> {
    use eulumdat::atla::tm33;
    let contents = tm33::contents(doc);
    if contents.spectrum || contents.bim {
        let opts = tm33::WriteOptions {
            today: None,
            creator: None,
        };
        if let Ok(xml) = tm33::write_xml(doc, &opts) {
            if let Ok(bytes) = luminaire_gldf(&format!("{base}.xml"), xml.as_bytes()) {
                return Ok(bytes);
            }
        }
    }
    luminaire_gldf(&format!("{base}.ldt"), ldt.to_ldt().as_bytes())
}

/// A file name for the GLDF of `name` (its ending replaced).
pub fn gldf_name(name: &str) -> String {
    let stem = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim_end_matches(".xml")
        .trim_end_matches(".atla")
        .trim_end_matches(".tm33");
    let stem = match stem.rsplit_once('.') {
        Some((s, ending)) if ending.len() <= 5 => s,
        _ => stem,
    };
    let stem = if stem.trim().is_empty() {
        "luminaire"
    } else {
        stem
    };
    format!("{stem}.gldf")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An LDT and a TM-33 document become GLDF files gldf-rs reads back,
    /// the photometry inside.
    #[test]
    fn luminaires_become_gldf_files() {
        let ldt = crate::demo::SAMPLES[0];
        let bytes = luminaire_gldf(ldt.2, ldt.3.as_bytes()).expect("a GLDF of the LDT");
        assert!(bytes.starts_with(b"PK"), "a zip");
        let back = EditableGldf::from_buf(bytes).expect("read back");
        // the photometry inside is the LDT itself
        assert!(
            back.embedded_files
                .values()
                .any(|v| v.as_slice() == ldt.3.as_bytes()),
            "{:?}",
            back.embedded_files.keys().collect::<Vec<_>>()
        );
        let xml = crate::demo::SAMPLES
            .iter()
            .find(|s| s.2.ends_with(".xml"))
            .expect("an ATLA / TM-33 sample");
        let bytes = luminaire_gldf(xml.2, xml.3.as_bytes()).expect("a GLDF of the document");
        assert!(EditableGldf::from_buf(bytes).is_ok());
        assert_eq!(gldf_name("road_luminaire.ldt"), "road_luminaire.gldf");
        // what gldf.icu's validator says: nothing against the schema
        for sample in crate::demo::SAMPLES {
            let bytes = luminaire_gldf(sample.2, sample.3.as_bytes()).expect(sample.2);
            let back = EditableGldf::from_buf(bytes).unwrap();
            let report = gldf_rs_editor::validation_report(
                &back.product,
                &back.embedded_files,
                gldf_rs::GldfSchemaVersion::Rc4,
            );
            assert!(
                report.xsd.is_empty() && report.errors.is_empty(),
                "{}: {:?} {:?}",
                sample.2,
                report.xsd,
                report.errors
            );
        }
        // the same file, the same id
        assert_eq!(uuid_of(b"x", "gldf"), uuid_of(b"x", "gldf"));
        assert_ne!(uuid_of(b"x", "gldf"), uuid_of(b"y", "gldf"));
        assert_eq!(uuid_of(b"x", "gldf").len(), 36);
        assert_eq!(gldf_name("x.gldf/ldc/y.ies"), "y.gldf");
        assert_eq!(gldf_name("demo.atla.xml"), "demo.gldf");
    }
}
