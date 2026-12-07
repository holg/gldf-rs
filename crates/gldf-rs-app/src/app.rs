//! What the tools of a running GLDF app share: the luminaire in work (a
//! photometry with its 3D body) beside the GLDF document the editor keeps.
//! One [`AppCtx`] per app; every screen's environment carries it
//! ([`crate::ui::Env::app`]).
//!
//! The context itself is the protocol's ([`gldf_rs_ui::app::AppCtx`], it
//! knows no tool); [`AppExt`] is what this app keeps in it. Candelabra
//! (eulumdat-rs) keeps the same things in its own state, under the same
//! method names, so the screens here read the same in both apps.

use std::sync::{Arc, Mutex};

use eulumdat::atla::LuminaireOpticalData;
use eulumdat::Eulumdat;

pub use gldf_rs_ui::app::{AppCtx, Watch};

/// The luminaire the app works on.
#[derive(Clone)]
pub struct Luminaire {
    /// What it is called for the user: a file's name, a sample's.
    pub name: String,
    /// The document: photometry, spectrum, header (what is saved).
    pub doc: Arc<LuminaireOpticalData>,
    /// The same as an LDT, for the tools that read one (kept in step).
    pub ldt: Arc<Eulumdat>,
    /// The lamp set the tools look at.
    pub lamp_set: usize,
    /// Its 3D body as an L3D file (a GLDF variant's model), when it has
    /// one.
    pub body: Option<Arc<Vec<u8>>>,
}

impl Luminaire {
    pub fn from_doc(name: impl Into<String>, doc: LuminaireOpticalData) -> Self {
        let ldt = doc.to_eulumdat();
        Self {
            name: name.into(),
            doc: Arc::new(doc),
            ldt: Arc::new(ldt),
            lamp_set: 0,
            body: None,
        }
    }

    /// The same luminaire with its 3D body (an L3D file's bytes).
    pub fn with_body(mut self, l3d: Vec<u8>) -> Self {
        self.body = Some(Arc::new(l3d));
        self
    }

    pub fn from_ldt(name: impl Into<String>, ldt: Eulumdat) -> Self {
        // the document keeps the LDT it was made from, so the way back is exact
        Self::from_doc(name, LuminaireOpticalData::from_eulumdat(&ldt))
    }

    /// A luminaire file's content by its name's ending: EULUMDAT (`.ldt`),
    /// IES LM-63 (`.ies`), a TM-33 / ATLA document (`.xml`, `.json`). The
    /// error says why it could not be read.
    pub fn from_file(name: &str, bytes: &[u8]) -> Result<Self, String> {
        Self::by_ending(name, bytes).or_else(|e| Self::by_content(name, bytes).ok_or(e))
    }

    /// What the file holds whatever its name says: a GLDF often carries a
    /// photometry under an ending of its own (`.xml` for EULUMDAT, none at
    /// all). IES is told by its first line, TM-33 by its root element; what
    /// is left is tried as EULUMDAT.
    fn by_content(name: &str, bytes: &[u8]) -> Option<Self> {
        let text = text_of(bytes);
        let head: String = text.chars().take(400).collect();
        if head.trim_start().starts_with("IES") {
            return eulumdat::IesParser::parse(&text)
                .ok()
                .map(|ldt| Self::from_ldt(name, ldt));
        }
        if head.contains("<IESTM33") || head.contains("<LuminaireOpticalData") {
            return eulumdat::atla::parse(&text)
                .ok()
                .map(|doc| Self::from_doc(name, doc));
        }
        if bytes.starts_with(b"PK") || head.trim_start().starts_with(['<', '{']) {
            return None;
        }
        Eulumdat::parse(&text)
            .ok()
            .filter(|ldt| !ldt.intensities.is_empty())
            .map(|ldt| Self::from_ldt(name, ldt))
    }

    fn by_ending(name: &str, bytes: &[u8]) -> Result<Self, String> {
        let text = text_of(bytes);
        let ending = name
            .rsplit_once('.')
            .map_or(String::new(), |(_, e)| e.to_lowercase());
        match ending.as_str() {
            "ldt" => {
                let ldt = Eulumdat::parse(&text).map_err(|e| e.to_string())?;
                Ok(Self::from_ldt(name, ldt))
            }
            "ies" => {
                let ldt = eulumdat::IesParser::parse(&text).map_err(|e| e.to_string())?;
                Ok(Self::from_ldt(name, ldt))
            }
            "xml" | "json" => {
                let doc = eulumdat::atla::parse(&text).map_err(|e| e.to_string())?;
                Ok(Self::from_doc(name, doc))
            }
            _ => Err(format!("{name}: not a kind of file the app opens")),
        }
    }
}

/// What a file turned out to be when the app opened it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// A luminaire (or a GLDF container): it is the one in work now.
    Luminaire,
    /// A sensor file.
    Sensor,
    /// A spectrum: attached to the luminaire in work.
    Spectrum,
    /// An L3D file: the document of the L3D editor now.
    Model,
}

/// A spectrum file's content (`.spd`, `.csv`, `.spdx`).
pub fn spectrum_from_file(
    name: &str,
    text: &str,
) -> Result<eulumdat::atla::SpectralDistribution, String> {
    if name.to_lowercase().ends_with(".spdx") {
        let data = eulumdat::atla::spdx::parse(text).map_err(|e| e.to_string())?;
        let doc = eulumdat::atla::spdx::to_atla(&data);
        return doc
            .emitters
            .into_iter()
            .find_map(|e| e.spectral_distribution)
            .ok_or_else(|| "no spectrum in the file".to_string());
    }
    eulumdat::atla::spd_loader::parse(text)
        .map(|l| l.spd)
        .map_err(|e| e.to_string())
}

/// A spectrum file by its name (`.spd`, `.spdx`, `.csv`).
pub fn is_spectrum(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".spd", ".spdx", ".csv"].iter().any(|e| lower.ends_with(e))
}

/// A file's bytes as text: UTF-8 (without its byte order mark), else
/// Latin-1 (old EULUMDAT files).
pub fn text_of(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.trim_start_matches('\u{feff}').to_string(),
        Err(_) => bytes.iter().map(|b| *b as char).collect(),
    }
}

/// Where the app keeps its luminaire in work.
const KEPT: &str = "luminaire";

/// What the screens ask of the app through the protocol's [`AppCtx`]: the
/// luminaire in work, and files opened by what they are. Answered by the
/// app's [`AppHost`] when it has one, else by [`Standalone`].
pub trait AppExt {
    /// The luminaire in work (`None` until one is opened).
    fn luminaire(&self) -> Option<Luminaire>;
    /// Another luminaire is the one in work; every open screen is told.
    fn set_luminaire(&self, luminaire: Luminaire);
    /// Attach a spectrum file (`.spd`, `.csv`, `.spdx`) to the luminaire in
    /// work. The error says why not (no luminaire, no spectrum in the file).
    fn attach_spectrum(&self, name: &str, text: &str) -> Result<(), String>;
    /// Open a file by what it is: a GLDF container becomes the editor's
    /// document, a luminaire (EULUMDAT, IES LM-63, ATLA / TM-33) the one in
    /// work, a spectrum is attached to it; a sensor file is only told
    /// apart (the GLDF editor embeds it).
    fn open_file(&self, name: &str, bytes: &[u8]) -> Result<Opened, String>;
}

/// The app the screens run in, where it keeps the luminaire itself: an app
/// with its own state (Candelabra: its projects, its sensors, the luminaire
/// every other tool shows) installs one with [`set_host`], and [`AppExt`]
/// asks it. Without one the screens keep to themselves ([`Standalone`]).
pub trait AppHost: Send + Sync {
    /// The luminaire in work (`None` until one is opened).
    fn luminaire(&self, app: &AppCtx) -> Option<Luminaire>;
    /// Another luminaire is the one in work; every open screen is told.
    fn set_luminaire(&self, app: &AppCtx, luminaire: Luminaire);
    /// Attach a spectrum file to the luminaire in work.
    fn attach_spectrum(&self, app: &AppCtx, name: &str, text: &str) -> Result<(), String>;
    /// Open a file by what it is.
    fn open_file(&self, app: &AppCtx, name: &str, bytes: &[u8]) -> Result<Opened, String>;
}

#[derive(Default)]
struct HostSlot(Mutex<Option<Arc<dyn AppHost>>>);

const HOST: &str = "app-host";

/// The app's own state answers [`AppExt`] from now on.
pub fn set_host(app: &AppCtx, host: Arc<dyn AppHost>) {
    let slot = app.kept::<HostSlot>(HOST);
    *slot.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(host);
}

/// The host installed, else [`Standalone`].
fn host_of(app: &AppCtx) -> Arc<dyn AppHost> {
    let slot = app.kept::<HostSlot>(HOST);
    let host = slot.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    host.unwrap_or_else(|| Arc::new(Standalone))
}

impl AppExt for AppCtx {
    fn luminaire(&self) -> Option<Luminaire> {
        host_of(self).luminaire(self)
    }

    fn set_luminaire(&self, luminaire: Luminaire) {
        host_of(self).set_luminaire(self, luminaire);
    }

    fn attach_spectrum(&self, name: &str, text: &str) -> Result<(), String> {
        host_of(self).attach_spectrum(self, name, text)
    }

    fn open_file(&self, name: &str, bytes: &[u8]) -> Result<Opened, String> {
        host_of(self).open_file(self, name, bytes)
    }
}

/// The app without a state of its own: the luminaire in work is kept in
/// the context, a file opened becomes what it is. (A host may hand to it
/// what it does not do itself.)
pub struct Standalone;

impl AppHost for Standalone {
    fn luminaire(&self, app: &AppCtx) -> Option<Luminaire> {
        let kept = app.kept::<Mutex<Option<Luminaire>>>(KEPT);
        let luminaire = kept.lock().unwrap_or_else(|e| e.into_inner()).clone();
        luminaire
    }

    fn set_luminaire(&self, app: &AppCtx, luminaire: Luminaire) {
        let kept = app.kept::<Mutex<Option<Luminaire>>>(KEPT);
        *kept.lock().unwrap_or_else(|e| e.into_inner()) = Some(luminaire);
        // (the lock is let go: a watcher may read)
        app.touch();
    }

    fn attach_spectrum(&self, app: &AppCtx, name: &str, text: &str) -> Result<(), String> {
        let spectrum = spectrum_from_file(name, text)?;
        let Some(mut luminaire) = app.luminaire() else {
            return Err("no luminaire to attach it to".to_string());
        };
        let mut doc = (*luminaire.doc).clone();
        eulumdat::atla::spd_loader::attach_spd(&mut doc, &spectrum, Some(luminaire.lamp_set));
        luminaire.doc = Arc::new(doc);
        app.set_luminaire(luminaire);
        Ok(())
    }

    fn open_file(&self, app: &AppCtx, name: &str, bytes: &[u8]) -> Result<Opened, String> {
        let text = text_of(bytes);
        if is_spectrum(name) {
            app.attach_spectrum(name, &text)?;
            return Ok(Opened::Spectrum);
        }
        let ending = name
            .rsplit_once('.')
            .map_or(String::new(), |(_, e)| e.to_lowercase());
        if ending == "gldf" {
            return crate::screens::gldf::open_in_app(app, name, bytes);
        }
        if ending == "l3d" {
            return crate::screens::l3d::open_in_app(app, name, bytes).map(|()| Opened::Model);
        }
        let sens_xml = bytes.windows(8).take(800).any(|w| w == b"<SensXML");
        let sensor_ldt = ending == "ldt"
            && Eulumdat::parse(&text).is_ok_and(|ldt| eulumdat::sensor::is_sensor_ldt(&ldt));
        if sens_xml || sensor_ldt {
            return Ok(Opened::Sensor);
        }
        app.set_luminaire(Luminaire::from_file(name, bytes)?);
        Ok(Opened::Luminaire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROAD: &str = include_str!("../samples/road_luminaire.ldt");

    #[test]
    fn a_luminaire_opened_is_the_one_in_work_and_screens_are_told() {
        let app = AppCtx::new();
        assert!(app.luminaire().is_none());
        let before = app.version();
        assert_eq!(
            app.open_file("road.ldt", ROAD.as_bytes()),
            Ok(Opened::Luminaire)
        );
        assert_eq!(app.luminaire().unwrap().name, "road.ldt");
        assert!(app.version() > before);
        assert!(app.open_file("notes.txt", b"hello").is_err());
    }

    /// A host's own state answers instead of the context's slot.
    #[test]
    fn an_installed_host_answers() {
        struct Fixed(Mutex<Vec<String>>);
        impl AppHost for Fixed {
            fn luminaire(&self, _: &AppCtx) -> Option<Luminaire> {
                Luminaire::from_file("fixed.ldt", ROAD.as_bytes()).ok()
            }
            fn set_luminaire(&self, _: &AppCtx, luminaire: Luminaire) {
                self.0.lock().unwrap().push(luminaire.name);
            }
            fn attach_spectrum(&self, _: &AppCtx, _: &str, _: &str) -> Result<(), String> {
                Err("not here".into())
            }
            fn open_file(&self, app: &AppCtx, name: &str, bytes: &[u8]) -> Result<Opened, String> {
                // (what it does not do itself)
                Standalone.open_file(app, name, bytes)
            }
        }
        let app = AppCtx::new();
        let host = Arc::new(Fixed(Mutex::new(Vec::new())));
        set_host(&app, host.clone());
        assert_eq!(app.luminaire().unwrap().name, "fixed.ldt");
        assert_eq!(
            app.open_file("road.ldt", ROAD.as_bytes()),
            Ok(Opened::Luminaire)
        );
        assert_eq!(*host.0.lock().unwrap(), vec!["road.ldt".to_string()]);
        assert!(app.attach_spectrum("a.spd", "").is_err());
    }
}
