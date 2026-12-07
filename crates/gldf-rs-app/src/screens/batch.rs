//! Batch conversion: many photometry files (`.ldt`, `.ies`) and one
//! template give one GLDF (and, when asked, one IFC) per file.
//!
//! The engine is `gldf_rs_editor::batch` (what `gldf-cli batch` runs): the
//! template is a wizard draft (a JSON object, blanks filled from each
//! file) or an action script (a JSON array); `{ldt.name}`,
//! `{input.stem}` … are replaced per file, and `{"@file": "<name>"}`
//! names one of the files added here as shared (a housing's `.l3d`, a
//! sensor sheet). The screen holds the files in memory: it reads and
//! writes through its shell, on every platform alike.

use std::io::Write as _;

use gldf_rs_editor::batch::{process_one, BatchOptions, BatchTemplate, TemplateDraft};
use gldf_rs_editor::script::FileResolver;

use super::gldf::g;
use crate::ui::{key_of, Column, Cx, Effect, Env, LinkPairs, Opt, Resource, Row, Screen, Tone, Ui};

/// What a picked file is for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Purpose {
    Input,
    Shared,
    Template,
}

/// One input and what became of it.
#[derive(Clone, Debug, Default)]
pub struct Item {
    pub name: String,
    pub bytes: Vec<u8>,
    /// The product's name, or why it could not be made.
    pub result: Option<Result<String, String>>,
    pub gldf: Option<Vec<u8>>,
    pub ifc: Option<String>,
}

/// The batch screen.
#[derive(Clone, Debug)]
pub struct Batch {
    pub inputs: Vec<Item>,
    /// Files a template names with `@file`: `(name, bytes)`.
    pub shared: Vec<(String, Vec<u8>)>,
    /// The template as JSON text (what is run).
    pub template: String,
    pub write_gldf: bool,
    pub write_ifc: bool,
    pub notice: Option<(Tone, String)>,
    /// Counts the runs (the files to save are made anew).
    run: u64,
    reading: Vec<(String, String, Purpose)>,
}

impl Default for Batch {
    fn default() -> Self {
        Self {
            inputs: Vec::new(),
            shared: Vec::new(),
            template: "{}".to_string(),
            write_gldf: true,
            write_ifc: false,
            notice: None,
            run: 0,
            reading: Vec::new(),
        }
    }
}

/// The files of the screen as a template's `@file` sees them.
struct Shared<'a>(&'a [(String, Vec<u8>)]);

impl FileResolver for Shared<'_> {
    fn resolve(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        let wanted = path.rsplit(['/', '\\']).next().unwrap_or(path);
        self.0
            .iter()
            .find(|(name, _)| name == path || name == wanted)
            .map(|(_, bytes)| bytes.clone())
            .ok_or_else(|| anyhow::anyhow!("no shared file is called {path:?}"))
    }
}

/// The screen's wording of `batch.<key>`.
fn w(key: &str, lang: &str) -> String {
    g(&format!("batch.{key}"), lang)
}

/// A file's name without its ending.
fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

impl Batch {
    /// The template as the form reads it; `None` for an action script or
    /// text that is no template.
    fn draft(&self) -> Option<TemplateDraft> {
        let value: serde_json::Value = serde_json::from_str(&self.template).ok()?;
        value.is_object().then_some(())?;
        TemplateDraft::from_template_value(&value).ok()
    }

    /// One field of the form changed: the template's text follows.
    fn edit_draft(&mut self, change: impl FnOnce(&mut TemplateDraft)) {
        let Some(mut draft) = self.draft() else {
            return;
        };
        change(&mut draft);
        self.template = draft.to_template_json();
        self.forget_results();
    }

    fn forget_results(&mut self) {
        for item in &mut self.inputs {
            item.result = None;
            item.gldf = None;
            item.ifc = None;
        }
    }

    fn picked(&mut self, name: &str, token: &str, purpose: Purpose, cx: &mut Cx<'_, Self>) {
        self.reading
            .push((token.to_string(), name.to_string(), purpose));
        cx.effect(Effect::ReadFile {
            token: token.to_string(),
        });
    }

    /// A file dropped on the screen: by its kind.
    fn dropped(&mut self, name: &str, token: &str, cx: &mut Cx<'_, Self>) {
        let lower = name.to_lowercase();
        let purpose = if lower.ends_with(".json") {
            Purpose::Template
        } else if lower.ends_with(".ldt") || lower.ends_with(".ies") {
            Purpose::Input
        } else {
            Purpose::Shared
        };
        self.picked(name, token, purpose, cx);
    }

    /// Convert every input. True when all of them worked.
    pub fn run(&mut self, lang: &str) -> bool {
        self.run += 1;
        let template = match BatchTemplate::parse(&self.template) {
            Ok(template) => template,
            Err(e) => {
                self.notice = Some((Tone::Error, format!("{}: {e:#}", w("template", lang))));
                return false;
            }
        };
        let options = BatchOptions {
            write_gldf: self.write_gldf,
            write_ifc: self.write_ifc,
        };
        let resolver = Shared(&self.shared);
        let mut failed = 0;
        for item in &mut self.inputs {
            match process_one(&item.bytes, &item.name, &template, &resolver, &options) {
                Ok(out) => {
                    item.result = Some(Ok(out.product_name));
                    item.gldf = out.gldf;
                    item.ifc = out.ifc;
                }
                Err(e) => {
                    failed += 1;
                    item.result = Some(Err(format!("{e:#}")));
                    item.gldf = None;
                    item.ifc = None;
                }
            }
        }
        let done = self.inputs.len() - failed;
        let said = w("done", lang)
            .replace("{done}", &done.to_string())
            .replace("{failed}", &failed.to_string());
        self.notice = Some((
            if failed == 0 {
                Tone::Good
            } else {
                Tone::Warning
            },
            said,
        ));
        failed == 0
    }

    /// Every file made, as `(name, bytes)`.
    pub fn outputs(&self) -> Vec<(String, Vec<u8>)> {
        let mut files = Vec::new();
        for item in &self.inputs {
            if let Some(gldf) = &item.gldf {
                files.push((format!("{}.gldf", stem(&item.name)), gldf.clone()));
            }
            if let Some(ifc) = &item.ifc {
                files.push((
                    format!("{}.ifc", stem(&item.name)),
                    ifc.clone().into_bytes(),
                ));
            }
        }
        files
    }

    /// All of them in one archive.
    fn archive(&self) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, bytes) in self.outputs() {
            if zip.start_file(name, options).is_ok() {
                let _ = zip.write_all(&bytes);
            }
        }
        zip.finish().map(|c| c.into_inner()).unwrap_or_default()
    }
}

impl Screen for Batch {
    const ROUTE: &'static str = "batch";

    fn open(_env: &Env, _link: &LinkPairs) -> Self {
        Self::default()
    }

    fn link(&self) -> LinkPairs {
        Vec::new()
    }

    fn bytes(&mut self, name: &str, bytes: Vec<u8>, cx: &mut Cx<'_, Self>) {
        let Some(at) = self
            .reading
            .iter()
            .position(|(token, _, _)| name == format!("file:{token}"))
        else {
            return;
        };
        let (_, file, purpose) = self.reading.remove(at);
        if bytes.is_empty() {
            self.notice = Some((
                Tone::Error,
                w("unreadable", &cx.env.lang).replace("{name}", &file),
            ));
            return;
        }
        self.notice = None;
        match purpose {
            Purpose::Input => {
                self.inputs.retain(|i| i.name != file);
                self.inputs.push(Item {
                    name: file,
                    bytes,
                    ..Default::default()
                });
            }
            Purpose::Shared => {
                self.shared.retain(|(name, _)| *name != file);
                self.shared.push((file, bytes));
                self.forget_results();
            }
            Purpose::Template => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                match BatchTemplate::parse(&text) {
                    Ok(_) => {
                        self.template = text;
                        self.forget_results();
                    }
                    Err(e) => self.notice = Some((Tone::Error, format!("{file}: {e:#}"))),
                }
            }
        }
    }

    fn view(&self, ui: &mut Ui<'_, Self>) {
        let lang = ui.env().lang.clone();
        let lang = lang.as_str();
        ui.screen()
            .title(w("title", lang))
            .accept(&[".ldt", ".ies", ".json", ".l3d", ".xml"])
            .on_file(|m, file, cx| m.dropped(file.name, file.token, cx));
        ui.hint(w("intro", lang)).id("intro");
        if let Some((tone, text)) = &self.notice {
            ui.notice("notice", text).tone(*tone);
        }

        // the photometries
        ui.section("inputs", w("inputs", lang), |ui| {
            ui.row(|ui| {
                ui.file_pick("add", w("add_inputs", lang))
                    .accept(&[".ldt", ".ies"])
                    .multiple()
                    .on_file(|m, file, cx| m.picked(file.name, file.token, Purpose::Input, cx));
                ui.button("clear", w("clear", lang))
                    .enabled(!self.inputs.is_empty())
                    .on_press(|m, _| {
                        m.inputs.clear();
                        m.notice = None;
                    });
            })
            .wrap()
            .id("bar");
            if self.inputs.is_empty() {
                ui.hint(w("no_inputs", lang)).id("none");
                return;
            }
            let rows: Vec<Row> = self
                .inputs
                .iter()
                .map(|item| {
                    let (state, tone) = match &item.result {
                        None => ("–".to_string(), Tone::Normal),
                        Some(Ok(name)) => (format!("✓ {name}"), Tone::Good),
                        Some(Err(why)) => (format!("✗ {why}"), Tone::Error),
                    };
                    Row::new(
                        &item.name,
                        vec![
                            item.name.clone(),
                            format!("{:.1} kB", item.bytes.len() as f64 / 1000.0),
                            state,
                        ],
                    )
                    .tone(tone)
                })
                .collect();
            let count = rows.len();
            ui.table(
                "list",
                vec![
                    Column::new("name", g("gldf.nav.files", lang)),
                    Column::new("size", w("size", lang)),
                    Column::new("result", w("result", lang)),
                ],
                rows,
            )
            .fact("files", count)
            .hook("batch-inputs");
        })
        .fact("files", self.inputs.len());

        // the template
        let draft = self.draft();
        let valid = BatchTemplate::parse(&self.template);
        ui.section("template", w("template", lang), |ui| {
            ui.hint(w("template_about", lang)).id("about");
            ui.file_pick("load", w("load_template", lang))
                .accept(&[".json"])
                .on_file(|m, file, cx| m.picked(file.name, file.token, Purpose::Template, cx));
            if let Some(draft) = &draft {
                ui.text(
                    "author",
                    g("gldf.header.author", lang),
                    &draft.draft.header_author,
                )
                .on_change(|m, text, _| {
                    let text = text.to_string();
                    m.edit_draft(|d| d.draft.header_author = text)
                });
                ui.text(
                    "manufacturer",
                    g("gldf.header.manufacturer", lang),
                    &draft.draft.header_manufacturer,
                )
                .placeholder("{ldt.manufacturer}")
                .on_change(|m, text, _| {
                    let text = text.to_string();
                    m.edit_draft(|d| d.draft.header_manufacturer = text)
                });
                ui.text(
                    "variant",
                    w("variant_name", lang),
                    &draft.draft.variant_name,
                )
                .placeholder("{ldt.name}")
                .on_change(|m, text, _| {
                    let text = text.to_string();
                    m.edit_draft(|d| d.draft.variant_name = text)
                });
                // the housing every product gets: one of the shared files
                let mut models = vec![Opt::new("", "–")];
                models.extend(
                    self.shared
                        .iter()
                        .filter(|(name, _)| name.to_lowercase().ends_with(".l3d"))
                        .map(|(name, _)| Opt::new(name, name)),
                );
                if models.len() > 1 || !draft.geometry_file.is_empty() {
                    if !models.iter().any(|o| o.key == draft.geometry_file) {
                        models.push(Opt::new(&draft.geometry_file, &draft.geometry_file));
                    }
                    ui.choice(
                        "geometry",
                        w("geometry", lang),
                        &draft.geometry_file,
                        models,
                    )
                    .on_change(|m, key, _| {
                        let key = key.to_string();
                        m.edit_draft(|d| d.geometry_file = key)
                    });
                }
            }
            ui.text_area("json", "JSON", &self.template)
                .mono()
                .rows(8)
                .debounce(300)
                .hook("batch-template")
                .on_change(|m, text, _| {
                    m.template = text.to_string();
                    m.forget_results();
                });
            if let Err(e) = &valid {
                ui.notice("invalid", format!("{e:#}")).tone(Tone::Error);
            }
            ui.hint(w("placeholders", lang)).id("placeholders");
        });

        // what a template's @file names
        ui.section("shared", w("shared", lang), |ui| {
            ui.hint(w("shared_about", lang)).id("about");
            ui.file_pick("add", w("add_shared", lang))
                .multiple()
                .on_file(|m, file, cx| m.picked(file.name, file.token, Purpose::Shared, cx));
            ui.list("files", |ui| {
                for (i, (name, bytes)) in self.shared.iter().enumerate() {
                    let name = name.clone();
                    ui.item(&format!("f{i}"), |ui| {
                        ui.row(|ui| {
                            ui.mono(format!("{name} · {:.1} kB", bytes.len() as f64 / 1000.0))
                                .id("name");
                            let gone = name.clone();
                            ui.button("remove", g("gldf.common.remove", lang))
                                .danger()
                                .on_press(move |m, _| {
                                    m.shared.retain(|(n, _)| *n != gone);
                                    m.forget_results();
                                });
                        })
                        .wrap()
                        .id("row");
                    });
                }
            });
        })
        .fact("files", self.shared.len());

        // run, and what was made
        let outputs = self.outputs();
        ui.section("run", w("run", lang), |ui| {
            ui.row(|ui| {
                ui.toggle("gldf", "GLDF", self.write_gldf)
                    .on_change(|m, on, _| {
                        m.write_gldf = on;
                        m.forget_results();
                    });
                ui.toggle("ifc", "IFC", self.write_ifc)
                    .on_change(|m, on, _| {
                        m.write_ifc = on;
                        m.forget_results();
                    });
                ui.button("go", w("convert", lang))
                    .primary()
                    .enabled(
                        !self.inputs.is_empty()
                            && valid.is_ok()
                            && (self.write_gldf || self.write_ifc),
                    )
                    .hook("batch-run")
                    .on_press(|m, cx| {
                        m.run(&cx.env.lang.clone());
                    });
                ui.button("save_all", w("save_all", lang))
                    .enabled(!outputs.is_empty())
                    .hook("batch-save-all")
                    .on_press(|_, cx| {
                        cx.effect(Effect::SaveFile {
                            name: "gldf-batch.zip".into(),
                            mime: "application/zip".into(),
                            resource: "run/all".into(),
                        })
                    });
            })
            .wrap()
            .id("bar");
            if outputs.is_empty() {
                return;
            }
            ui.resource("all", key_of(&self.run), |m, _| {
                Resource::bytes("application/zip", m.archive())
            });
            ui.list("made", |ui| {
                for (i, (name, bytes)) in outputs.iter().enumerate() {
                    let name = name.clone();
                    let mime = if name.ends_with(".ifc") {
                        "application/x-step"
                    } else {
                        "application/zip"
                    };
                    ui.item(&format!("o{i}"), |ui| {
                        ui.resource("file", key_of(&(self.run, i)), move |m, _| {
                            let bytes = m.outputs().into_iter().nth(i).map(|(_, b)| b);
                            Resource::bytes(mime, bytes.unwrap_or_default())
                        });
                        ui.row(|ui| {
                            ui.mono(format!("{name} · {:.1} kB", bytes.len() as f64 / 1000.0))
                                .id("name");
                            let saved = name.clone();
                            ui.button("save", g("gldf.common.save", lang)).on_press(
                                move |_, cx| {
                                    cx.effect(Effect::SaveFile {
                                        name: saved.clone(),
                                        mime: mime.into(),
                                        resource: format!("run/made/o{i}/file"),
                                    })
                                },
                            );
                        })
                        .wrap()
                        .id("row");
                    });
                }
            });
        })
        .fact("made", outputs.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::AppCtx;
    use crate::ui::event::EventKind;
    use crate::ui::{Session, UiEvent, Value};

    const ROAD: &[u8] = include_bytes!("../../samples/road_luminaire.ldt");
    const PROJECTOR: &[u8] = include_bytes!("../../samples/projector.ldt");

    fn pick(s: &mut Session<Batch>, node: &str, name: &str, bytes: &[u8]) {
        let token = format!("t-{name}");
        s.dispatch(UiEvent::new(
            node,
            EventKind::File {
                token: token.clone(),
                name: name.into(),
                size: bytes.len() as u64,
            },
        ));
        s.take_effects();
        s.give(&format!("file:{token}"), bytes.to_vec());
    }

    #[test]
    fn photometries_become_products() {
        let app = AppCtx::new();
        let mut s = Session::<Batch>::open(Env::new("en").in_app(&app), &Vec::new());
        assert!(!s.table().get("run/go").unwrap().enabled);
        pick(&mut s, "inputs/add", "road.ldt", ROAD);
        pick(&mut s, "inputs/add", "projector.ldt", PROJECTOR);
        pick(&mut s, "inputs/add", "broken.ldt", b"not a photometry");
        assert_eq!(s.table().get("inputs").unwrap().facts["files"], "3");
        // the form writes the template
        s.dispatch(UiEvent::change(
            "template/author",
            Value::Text("Batch of {input.stem}".into()),
        ));
        assert!(s.model().template.contains("Batch of {input.stem}"));
        s.dispatch(UiEvent::change("run/ifc", Value::Bool(true)));
        s.dispatch(UiEvent::press("run/go"));
        assert!(
            s.table().problems().is_empty(),
            "{:?}",
            s.table().problems()
        );
        let m = s.model();
        assert!(
            matches!(m.inputs[0].result, Some(Ok(_))),
            "{:?}",
            m.inputs[0].result
        );
        assert!(matches!(m.inputs[2].result, Some(Err(_))));
        assert_eq!(m.outputs().len(), 4, "two GLDF and two IFC");
        // what was made opens as a product, with the template's author
        let (name, gldf) = &m.outputs()[0];
        assert_eq!(name, "road.gldf");
        let product = gldf_rs::GldfProduct::load_gldf_from_buf_all(gldf.clone()).unwrap();
        assert_eq!(product.gldf.header.author, "Batch of road");
        // saved one by one, or all in one archive
        s.dispatch(UiEvent::press("run/made/o0/save"));
        let effects = s.take_effects();
        let Some(Effect::SaveFile { resource, .. }) = effects.first() else {
            panic!("{effects:?}")
        };
        assert!(matches!(s.resource(resource), Some(Resource::Bytes { .. })));
        s.dispatch(UiEvent::press("run/save_all"));
        let Some(Resource::Bytes { bytes, .. }) = s.resource("run/all") else {
            panic!("the archive")
        };
        let zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(zip.len(), 4);

        // a template that is no JSON is said, and nothing runs
        s.dispatch(UiEvent::change("template/json", Value::Text("{".into())));
        assert!(s.table().get("template/invalid").is_some());
        assert!(!s.table().get("run/go").unwrap().enabled);
        // an action script runs too (the form is not shown for it)
        let script = r#"[{"action":"AddPhotometryFile","data":{"bytes":{"@file":"@input"},"filename":"{input.filename}"}}]"#;
        s.dispatch(UiEvent::change("template/json", Value::Text(script.into())));
        assert!(s.table().get("template/author").is_none());
        s.dispatch(UiEvent::press("run/go"));
        assert!(
            matches!(s.model().inputs[0].result, Some(Ok(_))),
            "{:?}",
            s.model().inputs[0].result
        );
    }
}
