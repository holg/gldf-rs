//! Every node kind of the protocol on one screen, each in its usual forms
//! and wired to a model, so it can be used: what a renderer is built and
//! tested against (web, SwiftUI, egui; later Compose and ArkUI). A
//! developer's screen, in English.
//!
//! A renderer is complete when it draws this screen with no kind unknown
//! and every control here does what it does in the others.

use crate::ui::node::{Align, Claims, DiagLevel, Diagnostic, DrawOp, Space};
use crate::ui::{
    key_of, parse_number, Action, Column, Effect, Env, LinkPairs, Opt, PointerPhase, Resource, Row,
    Screen, Tone, Ui, ROOT,
};

/// The key the gallery keeps a value under between runs.
pub const KEPT: &str = "gallery_keep";

/// The gallery's state.
#[derive(Clone, Debug, PartialEq)]
pub struct Gallery {
    pub tab: String,
    // controls
    pub length: f64,
    pub level: f64,
    pub count: f64,
    pub fruit: String,
    pub size: String,
    pub way: String,
    pub colours: Vec<String>,
    pub check: bool,
    pub switch: bool,
    pub name: String,
    pub query: String,
    pub day: String,
    pub notes: String,
    pub files: Vec<String>,
    pub presses: u32,
    pub last: String,
    // output
    pub sort: String,
    pub descending: bool,
    pub picked: Vec<String>,
    pub progress: f32,
    pub working: bool,
    pub folded_open: bool,
    /// The table to edit: target (lx) and height (m) per room.
    pub rooms: Vec<[f64; 2]>,
    // graphics
    pub handle: [f64; 2],
    pub taps: Vec<[f64; 2]>,
    // overlay
    pub dialog: bool,
    pub answer: String,
    // shell
    /// The value kept between runs.
    pub keep: String,
}

impl Default for Gallery {
    fn default() -> Self {
        Self {
            tab: "controls".into(),
            length: 2.5,
            level: 0.4,
            count: 3.0,
            fruit: "apple".into(),
            size: "m".into(),
            way: "walk".into(),
            colours: vec!["amber".into()],
            check: true,
            switch: false,
            name: "Hall 3".into(),
            query: String::new(),
            day: "2026-01-03".into(),
            notes: "380 0.02\n555 1.0\nnot a number\n780 0.01".into(),
            files: Vec::new(),
            presses: 0,
            last: String::new(),
            sort: "name".into(),
            descending: false,
            picked: Vec::new(),
            progress: 0.35,
            working: true,
            folded_open: false,
            rooms: vec![[500.0, 0.75], [100.0, 0.0], [150.0, 0.0]],
            handle: [60.0, 40.0],
            taps: Vec::new(),
            dialog: false,
            answer: String::new(),
            keep: String::new(),
        }
    }
}

const TABLE: [(&str, &str, f64, f64); 4] = [
    ("carriageway", "Carriageway", 21.4, 0.46),
    ("cycle", "Cycle lane", 15.0, 0.10),
    ("sidewalk", "Sidewalk", 9.0, 0.12),
    ("facade", "Facade", 5.2, 0.06),
];

impl Gallery {
    /// The table's rows in the chosen order.
    fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<_> = TABLE.to_vec();
        match self.sort.as_str() {
            "em" => rows.sort_by(|a, b| a.2.total_cmp(&b.2)),
            "uo" => rows.sort_by(|a, b| a.3.total_cmp(&b.3)),
            _ => rows.sort_by(|a, b| a.1.cmp(b.1)),
        }
        if self.descending {
            rows.reverse();
        }
        rows.into_iter()
            .map(|(key, name, em, uo)| Row {
                key: key.into(),
                cells: vec![name.into(), format!("{em:.1}"), format!("{uo:.2}")],
                tone: if uo < 0.1 {
                    Tone::Warning
                } else {
                    Tone::Normal
                },
            })
            .collect()
    }

    /// Lines of the notes that are not "number number".
    fn remarks(&self) -> Vec<Diagnostic> {
        self.notes
            .lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty())
            .filter(|(_, line)| {
                let mut parts = line.split_whitespace();
                !(parts.next().and_then(parse_number).is_some()
                    && parts.next().and_then(parse_number).is_some()
                    && parts.next().is_none())
            })
            .map(|(i, _)| Diagnostic {
                line: i as u32 + 1,
                level: DiagLevel::Error,
                message: "two numbers per line".into(),
            })
            .collect()
    }
}

impl Screen for Gallery {
    const ROUTE: &'static str = "gallery";

    fn open(env: &Env, link: &LinkPairs) -> Self {
        let mut g = Self {
            keep: env.stored(KEPT).unwrap_or_default().to_string(),
            ..Self::default()
        };
        for (key, value) in link {
            match key.as_str() {
                "tab" => g.tab = value.clone(),
                "dialog" => g.dialog = value == "1",
                _ => {}
            }
        }
        g
    }

    fn view(&self, ui: &mut Ui<'_, Self>) {
        ui.screen()
            .title("Gallery")
            .action(Action::new("reset", "Reset"))
            .accept(&[".ldt", ".ies"])
            .on_action(|m, action, _| {
                if action == "reset" {
                    *m = Self {
                        keep: std::mem::take(&mut m.keep),
                        ..Self::default()
                    };
                }
            })
            .on_file(|m, file, _| m.files.push(format!("dropped {}", file.name)));
        ui.split(
            |ui| {
                ui.heading("Side");
                ui.hint("A split: this side panel and the main area. On a narrow screen the side becomes a sheet.");
                ui.toggle("side_note", "A toggle in the side panel", self.check)
                    .on_change(|m, v, _| m.check = v);
                ui.value("presses", "Presses", self.presses.to_string());
                ui.value("last", "Last", if self.last.is_empty() { "–" } else { &self.last });
            },
            |ui| {
                ui.tabs(
                    "tabs",
                    &self.tab,
                    vec![
                        Opt::new("controls", "Controls"),
                        Opt::new("output", "Output"),
                        Opt::new("graphics", "Graphics"),
                        Opt::new("shell", "Shell"),
                    ],
                    |ui| match self.tab.as_str() {
                        "output" => self.output(ui),
                        "graphics" => self.graphics(ui),
                        "shell" => self.shell(ui),
                        _ => self.controls(ui),
                    },
                )
                .on_change(|m, key, _| m.tab = key.to_string());
            },
        );
        if self.dialog {
            ui.dialog("ask", "A dialog", |ui| {
                ui.label("Its content is made of the same nodes.");
                ui.text("answer", "Answer", &self.answer)
                    .on_change(|m, text, _| m.answer = text.to_string());
            })
            .modal()
            .action(Action::new("cancel", "Cancel"))
            .action(Action::new("ok", "OK"))
            .on_action(|m, action, _| {
                m.last = format!("dialog {action}");
                m.dialog = false;
            })
            .on_dismiss(|m, _| {
                m.last = "dialog dismissed".into();
                m.dialog = false;
            });
        }
    }
}

impl Gallery {
    /// What a screen asks its shell to do: every effect of the protocol
    /// (a report is the Sensors screen's, an intent the Light scene
    /// panel's; reading a picked file and fetching one of the app's files
    /// the picture screen's).
    fn shell(&self, ui: &mut Ui<'_, Self>) {
        ui.section("files", "Files", |ui| {
            let note = ui.resource("note", key_of(&self.name), |m, _| {
                Resource::text(format!("Name: {}\n", m.name))
            });
            ui.row(|ui| {
                let id = note.id.clone();
                ui.button("save", "Save a file").on_press(move |_, cx| {
                    cx.effect(Effect::SaveFile {
                        name: "gallery-note.txt".into(),
                        mime: "text/plain".into(),
                        resource: id.clone(),
                    })
                });
                let id = note.id.clone();
                ui.button("share", "Share it").on_press(move |_, cx| {
                    cx.effect(Effect::Share {
                        name: "gallery-note.txt".into(),
                        mime: "text/plain".into(),
                        resource: id.clone(),
                    })
                });
                ui.button("pick", "Open files…").on_press(|_, cx| {
                    cx.effect(Effect::OpenFile {
                        node: ROOT.into(),
                        accept: vec![".ldt".into(), ".ies".into()],
                        multiple: true,
                    })
                });
            })
            .wrap()
            .id("file_bar");
            ui.hint("Saved and shared: a text file with the name from the Controls tab. Opened files come to the screen as dropped ones do.");
            ui.value(
                "opened",
                "Files",
                if self.files.is_empty() {
                    "–".to_string()
                } else {
                    self.files.join(", ")
                },
            );
        });
        ui.section("say", "Clipboard, messages, links", |ui| {
            ui.row(|ui| {
                ui.button("copy", "Copy the name").on_press(|m, cx| {
                    cx.effect(Effect::CopyText {
                        text: m.name.clone(),
                    })
                });
                ui.button("toast", "Say something")
                    .on_press(|m, cx| cx.toast(format!("Hello from {}", m.name)));
                ui.button("url", "Open a page").on_press(|_, cx| {
                    cx.effect(Effect::OpenUrl {
                        url: "https://candelabra.eu/".into(),
                    })
                });
                ui.button("go", "Go to Graphics").on_press(|_, cx| {
                    cx.effect(Effect::Navigate {
                        route: Self::ROUTE.into(),
                        link: vec![("tab".into(), "graphics".into())],
                    })
                });
            })
            .wrap()
            .id("say_bar");
        });
        ui.section("kept", "Kept between runs", |ui| {
            let kept = ui.env().stored(KEPT).map(str::to_string);
            ui.text("keep", "A value to keep", &self.keep)
                .on_change(|m, text, cx| {
                    m.keep = text.to_string();
                    // (when the field is left, not for every letter)
                    if !cx.live() {
                        cx.store(KEPT, Some(text));
                    }
                });
            ui.button("forget", "Forget it")
                .enabled(kept.is_some())
                .on_press(|m, cx| {
                    m.keep.clear();
                    cx.store(KEPT, None);
                });
            ui.value("stored", "Kept", kept.as_deref().unwrap_or("–"));
            ui.hint("The shell keeps it (the web: localStorage; a native app: its defaults) and brings it when a screen opens.");
        });
    }

    fn controls(&self, ui: &mut Ui<'_, Self>) {
        ui.section("numbers", "Numbers", |ui| {
            ui.number("length", "Length", self.length)
                .range(0.5..=50.0)
                .step(0.5)
                .unit("m")
                .help("A field: typed text is parsed here, 3,5 and 3.5 both read")
                .on_change(|m, v, _| m.length = v);
            ui.slider("level", "Level", self.level, 0.0..=1.0)
                .step(0.05)
                .live()
                .on_change(|m, v, _| m.level = v);
            ui.stepper("count", "Count", self.count, 1.0..=12.0)
                .step(1.0)
                .on_change(|m, v, _| m.count = v);
            ui.hint(format!(
                "length {} m · level {} · count {}",
                ui.num(self.length, 1),
                ui.num(self.level, 2),
                ui.num(self.count, 0)
            ))
            .id("numbers_read");
        });
        ui.section("choices", "Choices", |ui| {
            ui.choice(
                "fruit",
                "Menu",
                &self.fruit,
                vec![
                    Opt::new("apple", "Apple").group("Fruit"),
                    Opt::new("pear", "Pear").group("Fruit"),
                    Opt::new("leek", "Leek").group("Vegetables"),
                    Opt::new("kale", "Kale").group("Vegetables").disabled(),
                ],
            )
            .on_change(|m, key, _| m.fruit = key.to_string());
            ui.choice(
                "size",
                "Segmented",
                &self.size,
                vec![Opt::new("s", "S"), Opt::new("m", "M"), Opt::new("l", "L")],
            )
            .segmented()
            .on_change(|m, key, _| m.size = key.to_string());
            ui.choice(
                "way",
                "Radio",
                &self.way,
                vec![
                    Opt::new("walk", "Walking across the detection zone"),
                    Opt::new("towards", "Walking towards the sensor"),
                    Opt::new("seated", "Seated, small movements"),
                ],
            )
            .radio()
            .on_change(|m, key, _| m.way = key.to_string());
            ui.choice_multi(
                "colours",
                "Several (chips)",
                self.colours.clone(),
                vec![
                    Opt::new("amber", "Amber").color("#ffb000"),
                    Opt::new("red", "Red").color("#dc2626"),
                    Opt::new("blue", "Blue").color("#2563eb"),
                    Opt::new("green", "Green").color("#16a34a"),
                ],
            )
            .on_change_multi(|m, keys, _| m.colours = keys.to_vec());
            ui.hint(format!(
                "{} · {} · {} · {}",
                self.fruit,
                self.size,
                self.way,
                self.colours.join("+")
            ))
            .id("choices_read");
        });
        ui.section("toggles", "Toggles", |ui| {
            ui.toggle("check", "A checkbox", self.check)
                .on_change(|m, v, _| m.check = v);
            ui.toggle("switch", "A switch", self.switch)
                .switch()
                .on_change(|m, v, _| m.switch = v);
            ui.toggle("locked", "Not available here", false)
                .enabled(false);
        });
        ui.section("texts", "Text", |ui| {
            ui.text("name", "Name", &self.name)
                .placeholder("A name")
                .on_change(|m, text, _| m.name = text.to_string());
            ui.text("query", "Search", &self.query)
                .search()
                .live()
                .debounce(200)
                .placeholder("Tells while you type")
                .on_change(|m, text, _| m.query = text.to_string());
            ui.text("day", "Date", &self.day)
                .date()
                .on_change(|m, text, _| m.day = text.to_string());
            ui.text_area("notes", "Lines of two numbers", &self.notes)
                .mono()
                .rows(5)
                .debounce(250)
                .diagnostics(self.remarks())
                .on_change(|m, text, _| m.notes = text.to_string());
            ui.hint(format!(
                "{} · search “{}” · {} · {} lines, {} remarks",
                self.name,
                self.query,
                self.day,
                self.notes.lines().count(),
                self.remarks().len()
            ))
            .id("texts_read");
        });
        ui.section("buttons", "Buttons", |ui| {
            ui.row(|ui| {
                ui.button("plain", "Default").on_press(|m, _| {
                    m.presses += 1;
                    m.last = "default".into();
                });
                ui.button("primary", "Primary").primary().on_press(|m, cx| {
                    m.presses += 1;
                    m.last = "primary".into();
                    cx.intent_with("gallery", "primary");
                });
                ui.button("danger", "Delete")
                    .danger()
                    .confirm("Really delete?")
                    .on_press(|m, _| {
                        m.presses += 1;
                        m.last = "deleted".into();
                    });
            })
            .wrap();
            ui.row(|ui| {
                ui.button("link", "A link").link().on_press(|m, _| {
                    m.presses += 1;
                    m.last = "link".into();
                });
                ui.button("menu", "Menu")
                    .icon("⋯")
                    .menu(vec![
                        Opt::new("copy", "Copy"),
                        Opt::new("share", "Share"),
                        Opt::new("gone", "Not now").disabled(),
                    ])
                    .on_item(|m, item, _| {
                        m.presses += 1;
                        m.last = format!("menu {item}");
                    });
                ui.button("dialog", "Open a dialog")
                    .on_press(|m, _| m.dialog = true);
            })
            .wrap();
            ui.file_pick("file", "Pick files…")
                .accept(&[".ldt", ".ies", "image/*"])
                .multiple()
                .on_file(|m, file, _| m.files.push(format!("{} ({} bytes)", file.name, file.size)));
            ui.list("files", |ui| {
                for (i, file) in self.files.iter().enumerate() {
                    ui.item(&format!("f{i}"), |ui| {
                        ui.label(file);
                    });
                }
            })
            .empty("No file picked yet");
        });
    }

    fn output(&self, ui: &mut Ui<'_, Self>) {
        ui.section("text", "Text", |ui| {
            ui.title("A title");
            ui.heading("A heading");
            ui.label("Body text.\nA second line.");
            ui.hint("A hint: small and secondary.");
            ui.mono("mono  12.50  0.46");
            ui.row(|ui| {
                ui.label("good").tone(Tone::Good);
                ui.label("warning").tone(Tone::Warning);
                ui.label("error").tone(Tone::Error);
                ui.label("accent").tone(Tone::Accent);
            });
            ui.divider();
        });
        ui.section("values", "Values", |ui| {
            ui.value("row", "Average", "512")
                .unit("lx")
                .detail("on the workplane");
            ui.grid(140.0, |ui| {
                ui.value("card", "Uniformity", "0.62").card();
                ui.value("big", "Luminaires", "24").big();
                ui.card("tile", "A card")
                    .subtitle("Press me")
                    .icon("💡")
                    .badge("new")
                    .on_press(|m, _| {
                        m.presses += 1;
                        m.last = "card".into();
                    });
                // a card with a picture over its text
                let sun = ui.resource("sun", 1, |_, _| {
                    Resource::svg(
                        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 90" width="160" height="90"><rect width="160" height="90" fill="#dbeafe"/><circle cx="80" cy="45" r="22" fill="#f59e0b"/><text x="80" y="84" font-size="10" text-anchor="middle" fill="currentColor">a picture</text></svg>"##,
                    )
                });
                ui.card("tile_picture", "With a picture")
                    .picture(sun)
                    .subtitle("A tool's diagram, a project's thumbnail")
                    .on_press(|m, _| {
                        m.presses += 1;
                        m.last = "picture card".into();
                    });
            });
        });
        ui.section("notices", "Notices and progress", |ui| {
            ui.notice("info", "A remark with a title and an action.")
                .title("Note")
                .tone(Tone::Accent)
                .action(Action::new("more", "More"))
                .on_action(|m, action, _| m.last = format!("notice {action}"));
            ui.notice("warn", "Something to look at.")
                .tone(Tone::Warning);
            if self.working {
                ui.progress("work", format!("{:.0} %", self.progress * 100.0))
                    .fraction(self.progress)
                    .on_cancel(|m, _| m.working = false);
                ui.progress("busy", "Busy");
            }
            ui.row(|ui| {
                ui.button("more", "+10 %").on_press(|m, _| {
                    m.working = true;
                    m.progress = (m.progress + 0.1).min(1.0);
                });
                ui.button("again", "Start again").on_press(|m, _| {
                    m.working = true;
                    m.progress = 0.0;
                });
            });
        });
        ui.section("table", "Table", |ui| {
            ui.table(
                "grids",
                vec![
                    Column::new("name", "Grid").sortable(),
                    Column::new("em", "Em").end().sortable(),
                    Column::new("uo", "Uo").end().sortable(),
                ],
                self.rows(),
            )
            .sorted(&self.sort, self.descending)
            .selection(self.picked.clone())
            .on_sort(|m, column, descending, _| {
                m.sort = column.to_string();
                m.descending = descending;
            })
            .on_select(|m, keys, _| m.picked = keys.to_vec());
            ui.hint(format!(
                "sorted by {}{} · picked {}",
                self.sort,
                if self.descending { " ↓" } else { " ↑" },
                self.picked.join(", ")
            ))
            .id("table_read");
            // a table whose cells are edited in place
            let rows = ROOMS
                .iter()
                .zip(&self.rooms)
                .map(|(name, v)| {
                    Row::new(
                        name.to_lowercase(),
                        vec![name.to_string(), ui.num(v[0], 0), ui.num(v[1], 2)],
                    )
                })
                .collect();
            ui.table(
                "edit",
                vec![
                    Column::new("room", "Room"),
                    Column::new("target", "Target (lx)").numeric().editable(),
                    Column::new("height", "Height (m)").numeric().editable(),
                ],
                rows,
            )
            .on_cell(|m, row, column, value, _| {
                let Some(i) = ROOMS.iter().position(|r| r.to_lowercase() == row) else {
                    return;
                };
                // what is no number (or below zero) is not taken
                let Some(v) = value.as_f64().filter(|v| *v >= 0.0) else {
                    return;
                };
                match column {
                    "target" => m.rooms[i][0] = v.round(),
                    "height" => m.rooms[i][1] = v.min(20.0),
                    _ => {}
                }
            });
            let total: f64 = self.rooms.iter().map(|v| v[0]).sum();
            ui.hint(format!(
                "targets together {} lx · heights {}",
                ui.num(total, 0),
                self.rooms
                    .iter()
                    .map(|v| ui.num(v[1], 2))
                    .collect::<Vec<_>>()
                    .join(" / ")
            ))
            .id("edit_read");
            let report = ui.resource("report", key_of(&self.presses), |m, _| {
                Resource::bytes(
                    "text/plain",
                    format!("presses: {}\n", m.presses).into_bytes(),
                )
            });
            ui.document("doc", "report.txt", "text/plain", report);
        });
        ui.section(
            "folded",
            "A section the screen keeps folded or open",
            |ui| {
                ui.hint("Its state is the model's.");
            },
        )
        .open(self.folded_open)
        .on_open(|m, open, _| m.folded_open = open);
        ui.section("closed", "A section that starts folded", |ui| {
            ui.hint("The renderer keeps whether it is open.");
        })
        .closed();
    }

    fn graphics(&self, ui: &mut Ui<'_, Self>) {
        ui.section("picture", "An SVG with an overlay", |ui| {
            let base = ui.resource("plan", key_of(&0u8), |_, _| Resource::svg(PLAN_SVG));
            // a picture over the base (a map tile, a plan's scan): here a
            // north arrow, a resource of its own
            let north = ui.resource("north", key_of(&2u8), |_, _| Resource::svg(NORTH_SVG));
            let mut overlay = vec![
                DrawOp::Image {
                    rect: [92.0, 14.0, 14.0, 14.0],
                    resource: Some(north),
                    url: String::new(),
                    opacity: 0.85,
                },
                DrawOp::Path {
                    points: vec![[10.0, 10.0], [110.0, 10.0], [110.0, 70.0], [10.0, 70.0]],
                    closed: true,
                    stroke: "#16a34a".into(),
                    fill: String::new(),
                    width: 2.0,
                    width_in: Space::Px,
                    dash: vec![6.0, 4.0],
                },
                DrawOp::Text {
                    at: [60.0, 8.0],
                    text: format!("{:.1} / {:.1}", self.handle[0], self.handle[1]),
                    size: 11.0,
                    align: Align::Center,
                    color: "#16a34a".into(),
                },
            ];
            for tap in &self.taps {
                overlay.push(DrawOp::Circle {
                    at: *tap,
                    r: 4.0,
                    r_in: Space::Px,
                    stroke: String::new(),
                    fill: "#dc2626".into(),
                });
            }
            overlay.push(DrawOp::Handle {
                id: "lamp".into(),
                at: self.handle,
                r: 9.0,
                label: "L".into(),
                color: "#2563eb".into(),
                draggable: true,
                active: false,
            });
            ui.graphic("plan", [0.0, 0.0, 120.0, 80.0])
                .base(base)
                .overlay(overlay)
                .zoom()
                .claims(Claims::Tap)
                .alt("A room with a luminaire to drag")
                .on_handle(|m, grab, _| {
                    if grab.handle == "lamp" && grab.phase != PointerPhase::Tap {
                        m.handle = [grab.x.clamp(10.0, 110.0), grab.y.clamp(10.0, 70.0)];
                    }
                })
                .on_pointer(|m, p, _| {
                    if p.phase == PointerPhase::Tap {
                        m.taps.push([p.x, p.y]);
                        if m.taps.len() > 5 {
                            m.taps.remove(0);
                        }
                    }
                });
            ui.hint("Drag the luminaire; tap the plan to leave a mark; pinch, ctrl + wheel or the buttons zoom, a drag moves the zoomed picture.");
        });
        ui.section("diagram", "A picture the wheel zooms", |ui| {
            ui.svg("curve", (120.0, 80.0), key_of(&1u8), |_, _| {
                Resource::svg(CURVE_SVG)
            })
            .wheel_zoom()
            .height(200.0)
            .alt("A curve");
            ui.hint("For a diagram that is the main thing of its page: the plain wheel zooms it.");
        });
        ui.section("engine", "A viewport", |ui| {
            ui.viewport("view", "none");
            ui.hint("A view an engine of its own draws (the Light scene's tracer, a Bevy app). \"none\" names no engine: the renderer shows that it has none.");
        });
    }
}

/// The rows of the table to edit.
const ROOMS: [&str; 3] = ["Office", "Corridor", "Stairs"];

/// The base picture of the graphics tab: a room's plan.
const PLAN_SVG: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 80" width="120" height="80">"##,
    r##"<rect x="10" y="10" width="100" height="60" fill="none" stroke="currentColor" stroke-width="1.5"/>"##,
    r##"<path d="M10 40h100M60 10v60" stroke="currentColor" stroke-width="0.4" stroke-dasharray="2 2"/>"##,
    r##"<text x="14" y="20" font-size="6" fill="currentColor" font-family="-apple-system, 'Segoe UI', 'Helvetica Neue', Arial, sans-serif">Room 10 × 6 m</text>"##,
    r##"</svg>"##
);

/// A north arrow, drawn over the plan as a picture of its own.
const NORTH_SVG: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 28 28" width="28" height="28">"##,
    r##"<circle cx="14" cy="14" r="12.5" fill="#ffffff" stroke="#dc2626" stroke-width="1.5"/>"##,
    r##"<path d="M14 4l5 15-5-3.5-5 3.5z" fill="#dc2626"/>"##,
    r##"</svg>"##
);

/// The picture of the zoom section: a curve over a grid.
const CURVE_SVG: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 80" width="120" height="80">"##,
    r##"<path d="M10 10v60h100M10 55h100M10 40h100M10 25h100M35 10v60M60 10v60M85 10v60" fill="none" stroke="currentColor" stroke-width="0.3"/>"##,
    r##"<path d="M10 68C30 66 40 20 60 18S90 60 110 64" fill="none" stroke="#2563eb" stroke-width="1.4"/>"##,
    r##"</svg>"##
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::node::Kind;
    use crate::ui::{EventKind, Phase, Session, UiEvent, Value};

    fn open(link: &[(&str, &str)]) -> Session<Gallery> {
        let link: LinkPairs = link
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Session::open(Env::new("en"), &link)
    }

    #[test]
    fn the_gallery_shows_every_kind() {
        let mut kinds = std::collections::BTreeSet::new();
        for tab in ["controls", "output", "graphics", "shell"] {
            let s = open(&[("tab", tab), ("dialog", "1")]);
            assert_eq!(s.table().problems(), Vec::<String>::new(), "{tab}");
            kinds.extend(s.table().nodes.iter().map(|n| n.kind.name()));
        }
        let all: std::collections::BTreeSet<_> = Kind::NAMES.into_iter().collect();
        assert_eq!(kinds, all);
    }

    #[test]
    fn the_shell_tab_asks_for_every_service() {
        let mut s = open(&[("tab", "shell")]);
        assert_eq!(s.table().problems(), Vec::<String>::new());
        let press = |s: &mut Session<Gallery>, node: &str| {
            s.dispatch(UiEvent::press(node));
            s.take_effects()
        };
        let note = "tabs/files/note".to_string();
        assert_eq!(
            press(&mut s, "tabs/files/save"),
            [Effect::SaveFile {
                name: "gallery-note.txt".into(),
                mime: "text/plain".into(),
                resource: note.clone()
            }]
        );
        assert!(
            matches!(s.resource(&note), Some(Resource::Text { text, .. }) if text == "Name: Hall 3\n")
        );
        assert!(matches!(
            &press(&mut s, "tabs/files/share")[..],
            [Effect::Share { resource, .. }] if *resource == note
        ));
        assert_eq!(
            press(&mut s, "tabs/files/pick"),
            [Effect::OpenFile {
                node: "root".into(),
                accept: vec![".ldt".into(), ".ies".into()],
                multiple: true
            }]
        );
        // what the shell's dialog gives comes as a file of the screen
        s.dispatch(UiEvent::new(
            "root",
            EventKind::File {
                token: "t9".into(),
                name: "road.ldt".into(),
                size: 12,
            },
        ));
        assert!(
            matches!(&s.table().get("tabs/files/opened").unwrap().kind, Kind::Value(v) if v.text.contains("road.ldt"))
        );
        assert_eq!(
            press(&mut s, "tabs/say/copy"),
            [Effect::CopyText {
                text: "Hall 3".into()
            }]
        );
        assert!(matches!(
            &press(&mut s, "tabs/say/toast")[..],
            [Effect::Toast { text, .. }] if text == "Hello from Hall 3"
        ));
        assert!(
            matches!(&press(&mut s, "tabs/say/url")[..], [Effect::OpenUrl { url }] if url.starts_with("https://"))
        );
        assert_eq!(
            press(&mut s, "tabs/say/go"),
            [Effect::Navigate {
                route: "gallery".into(),
                link: vec![("tab".into(), "graphics".into())]
            }]
        );
    }

    #[test]
    fn a_value_is_kept_for_the_next_run() {
        let kept = |s: &Session<Gallery>| match &s.table().get("tabs/kept/stored").unwrap().kind {
            Kind::Value(v) => v.text.clone(),
            _ => panic!(),
        };
        let mut s = open(&[("tab", "shell")]);
        assert_eq!(kept(&s), "–");
        assert!(!s.table().get("tabs/kept/forget").unwrap().enabled);
        // typed: nothing is kept until the field is left
        s.dispatch(UiEvent::new(
            "tabs/kept/keep",
            EventKind::Change {
                value: Value::Text("amb".into()),
                phase: Phase::Live,
            },
        ));
        assert_eq!(s.take_effects(), []);
        s.dispatch(UiEvent::change(
            "tabs/kept/keep",
            Value::Text("amber".into()),
        ));
        // the screen sees it at once, the shell is asked to keep it
        assert_eq!(kept(&s), "amber");
        assert!(s.table().get("tabs/kept/forget").unwrap().enabled);
        assert_eq!(
            s.take_effects(),
            [Effect::Store {
                key: KEPT.into(),
                value: Some("amber".into())
            }]
        );
        // the next run: the shell brings what it kept
        let mut env = Env::new("en");
        env.stored.insert(KEPT.into(), "amber".into());
        let mut next = Session::<Gallery>::open(env, &vec![("tab".into(), "shell".into())]);
        assert_eq!(next.model().keep, "amber");
        assert_eq!(kept(&next), "amber");
        next.dispatch(UiEvent::press("tabs/kept/forget"));
        assert_eq!(kept(&next), "–");
        assert_eq!(
            next.take_effects(),
            [Effect::Store {
                key: KEPT.into(),
                value: None
            }]
        );
    }

    #[test]
    fn its_controls_work() {
        let mut s = open(&[]);
        let change = |s: &mut Session<Gallery>, node: &str, value: Value| {
            s.dispatch(UiEvent::change(node, value))
        };
        change(&mut s, "tabs/numbers/length", Value::Text("3,5".into()));
        change(&mut s, "tabs/numbers/level", Value::Num(0.52));
        change(&mut s, "tabs/numbers/count", Value::Num(13.0));
        assert_eq!((s.model().length, s.model().count), (3.5, 12.0));
        assert!((s.model().level - 0.5).abs() < 1e-9);
        change(&mut s, "tabs/choices/fruit", Value::Text("kale".into()));
        assert_eq!(s.model().fruit, "apple");
        change(
            &mut s,
            "tabs/choices/colours",
            Value::List(vec!["red".into(), "nope".into(), "blue".into()]),
        );
        assert_eq!(s.model().colours, ["red", "blue"]);
        change(&mut s, "tabs/texts/notes", Value::Text("1 2\nx".into()));
        let Kind::TextArea(area) = &s.table().get("tabs/texts/notes").unwrap().kind else {
            panic!()
        };
        assert_eq!(area.diagnostics.len(), 1);
        assert_eq!(area.diagnostics[0].line, 2);
        s.dispatch(UiEvent::press("tabs/buttons/primary"));
        s.dispatch(UiEvent::new(
            "tabs/buttons/menu",
            EventKind::Press {
                item: "share".into(),
            },
        ));
        assert_eq!(
            (s.model().presses, s.model().last.as_str()),
            (2, "menu share")
        );
        assert_eq!(s.take_effects().len(), 1);
        s.dispatch(UiEvent::new(
            "tabs/buttons/file",
            EventKind::File {
                token: "t1".into(),
                name: "road.ldt".into(),
                size: 1200,
            },
        ));
        assert!(s.table().get("tabs/buttons/files/f0").is_some());
        // a dialog comes and goes
        s.dispatch(UiEvent::press("tabs/buttons/dialog"));
        assert!(s.table().get("ask").is_some());
        s.dispatch(UiEvent::new("ask", EventKind::Press { item: "ok".into() }));
        assert!(s.table().get("ask").is_none());
        assert_eq!(s.model().last, "dialog ok");
        // the toolbar resets everything
        s.dispatch(UiEvent::new(
            "root",
            EventKind::Press {
                item: "reset".into(),
            },
        ));
        assert_eq!(*s.model(), Gallery::default());
    }

    #[test]
    fn a_table_edited_in_place() {
        let mut s = open(&[("tab", "output")]);
        let cells = |s: &Session<Gallery>| match &s.table().get("tabs/table/edit").unwrap().kind {
            Kind::Table(t) => t.rows.iter().map(|r| r.cells.clone()).collect::<Vec<_>>(),
            _ => panic!(),
        };
        let Kind::Table(t) = &s.table().get("tabs/table/edit").unwrap().kind else {
            panic!()
        };
        assert!(!t.columns[0].editable && t.columns[1].editable && t.columns[1].numeric);
        assert_eq!(cells(&s)[0], ["Office", "500", "0.75"]);
        let edit = |s: &mut Session<Gallery>, row: &str, column: &str, text: &str| {
            s.dispatch(UiEvent::new(
                "tabs/table/edit",
                EventKind::Cell {
                    row: row.into(),
                    column: column.into(),
                    value: Value::Text(text.into()),
                },
            ))
        };
        // typed with a decimal comma; one cell changes, the patch is the table
        let patch = edit(&mut s, "office", "height", "0,85");
        assert_eq!(s.model().rooms[0], [500.0, 0.85]);
        assert_eq!(cells(&s)[0], ["Office", "500", "0.85"]);
        assert!(patch.changed.iter().any(|n| n.id == "tabs/table/edit"));
        edit(&mut s, "stairs", "target", "200 lx");
        assert_eq!(s.model().rooms[2][0], 200.0);
        // what is no number, a row or a column that is not there: nothing
        let before = s.model().rooms.clone();
        edit(&mut s, "office", "target", "bright");
        edit(&mut s, "office", "target", "-5");
        edit(&mut s, "cellar", "target", "100");
        edit(&mut s, "office", "room", "Lab");
        assert_eq!(s.model().rooms, before);
        // a renderer for readers of a decimal comma shows one
        let mut env = Env::new("de");
        env.decimal_comma = true;
        let s = Session::<Gallery>::open(env, &vec![("tab".into(), "output".into())]);
        assert_eq!(cells(&s)[0], ["Office", "500", "0,75"]);
    }

    #[test]
    fn output_and_graphics() {
        let mut s = open(&[("tab", "output")]);
        s.dispatch(UiEvent::new(
            "tabs/table/grids",
            EventKind::Sort {
                column: "em".into(),
                descending: true,
            },
        ));
        let Kind::Table(t) = &s.table().get("tabs/table/grids").unwrap().kind else {
            panic!()
        };
        assert_eq!(t.rows[0].key, "carriageway");
        assert_eq!((t.sort.as_str(), t.descending), ("em", true));
        s.dispatch(UiEvent::new(
            "tabs/table/grids",
            EventKind::Select {
                keys: vec!["cycle".into()],
            },
        ));
        assert_eq!(s.model().picked, ["cycle"]);
        s.dispatch(UiEvent::new("tabs/folded", EventKind::Open { open: true }));
        assert!(s.model().folded_open);
        s.dispatch(UiEvent::press("tabs/notices/work"));
        assert!(s.table().get("tabs/notices/work").is_none());
        assert!(matches!(
            s.resource("tabs/table/report"),
            Some(Resource::Bytes { .. })
        ));

        s.dispatch(UiEvent::change("tabs", Value::Text("graphics".into())));
        s.dispatch(UiEvent::new(
            "tabs/picture/plan",
            EventKind::Handle {
                handle: "lamp".into(),
                phase: PointerPhase::Move,
                x: 300.0,
                y: 33.0,
            },
        ));
        assert_eq!(s.model().handle, [110.0, 33.0]);
        s.dispatch(UiEvent::new(
            "tabs/picture/plan",
            EventKind::Pointer {
                phase: PointerPhase::Tap,
                x: 20.0,
                y: 30.0,
                px_per_unit: 4.0,
                button: 0,
                mods: 0,
            },
        ));
        assert_eq!(s.model().taps, [[20.0, 30.0]]);
    }
}
