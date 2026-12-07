//! The app's sample luminaires: something to start a GLDF from.

use crate::app::Luminaire;

/// Id, title, file name, the file's text.
pub const SAMPLES: [(&str, &str, &str, &str); 3] = [
    (
        "road-luminaire",
        "Road luminaire",
        "road_luminaire.ldt",
        include_str!("../samples/road_luminaire.ldt"),
    ),
    (
        "projector",
        "Projector",
        "projector.ldt",
        include_str!("../samples/projector.ldt"),
    ),
    (
        "tm-33-23-horticultural-led",
        "Horticultural LED (with spectrum)",
        "tm-33-23_horticultural_led.xml",
        include_str!("../samples/tm-33-23_horticultural_led.xml"),
    ),
];

/// The sample with this id, read.
pub fn luminaire(id: &str) -> Option<Luminaire> {
    let (_, _, file, text) = SAMPLES.iter().find(|s| s.0 == id)?;
    Luminaire::from_file(file, text.as_bytes()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sample_reads() {
        for (id, ..) in SAMPLES {
            assert!(luminaire(id).is_some(), "{id}");
        }
    }
}
