//! The app's start: the window, the event loop. Candelabra's, trimmed to
//! the GLDF tools.

use crate::app::DesktopApp;
use crate::paint::OffScreen;
use gldf_rs_app::ui::{Env, LinkPairs};
use gldf_rs_ui_egui::window::{run_window, WindowOptions};

struct Options {
    screen: Option<String>,
    link: LinkPairs,
    shot: Option<String>,
    size: (f32, f32),
    dark: Option<bool>,
    /// The language asked for (else the one kept, else English).
    lang: Option<String>,
    wire: bool,
    save_dir: Option<std::path::PathBuf>,
    /// Press these nodes' buttons before the picture (`--press report`).
    press: Vec<String>,
    /// Files for the app (the luminaire to work on, sensors).
    files: Vec<std::path::PathBuf>,
    /// A file for the screen, as its file dialog would give it.
    open: Option<std::path::PathBuf>,
    /// Folders with the app's own files (the text recognition's).
    assets: Vec<std::path::PathBuf>,
    /// Events for the screen as the protocol writes them, in order, after
    /// the file (`--send '{"node":"view","e":"change","value":"polar"}'`).
    send: Vec<String>,
    /// How long a picture waits for what is made beside the UI (s).
    wait: f64,
    /// Close the window after this long (s) and say what was drawn.
    seconds: Option<f64>,
    /// A picture of the whole window (the top bar and the tools too).
    whole: bool,
}

impl Options {
    fn parse() -> Self {
        let mut o = Self {
            screen: None,
            link: Vec::new(),
            shot: None,
            size: (1100.0, 800.0),
            dark: None,
            lang: None,
            wire: false,
            save_dir: None,
            press: Vec::new(),
            files: Vec::new(),
            open: None,
            assets: Vec::new(),
            send: Vec::new(),
            wait: 0.0,
            seconds: None,
            whole: false,
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--screen" => o.screen = args.next(),
                "--link" => {
                    o.link = args
                        .next()
                        .unwrap_or_default()
                        .trim_start_matches(['#', '?'])
                        .split('&')
                        .filter_map(|kv| kv.split_once('='))
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect();
                }
                "--shot" => o.shot = args.next(),
                "--size" => {
                    if let Some((w, h)) = args.next().as_deref().and_then(|s| s.split_once('x')) {
                        if let (Ok(w), Ok(h)) = (w.parse(), h.parse()) {
                            o.size = (w, h);
                        }
                    }
                }
                "--dark" => o.dark = Some(true),
                "--light" => o.dark = Some(false),
                "--lang" => o.lang = args.next(),
                "--whole" => o.whole = true,
                "--wire" => o.wire = true,
                "--save-dir" => o.save_dir = args.next().map(Into::into),
                "--press" => o.press.extend(args.next()),
                "--open" => o.open = args.next().map(Into::into),
                "--assets" => o.assets.extend(args.next().map(std::path::PathBuf::from)),
                "--send" => o.send.extend(args.next()),
                "--wait" => o.wait = args.next().and_then(|s| s.parse().ok()).unwrap_or(0.0),
                "--seconds" => o.seconds = args.next().and_then(|s| s.parse().ok()),
                // a file for the app: a GLDF to edit, a luminaire to make one from
                file if !file.starts_with("--") => o.files.push(file.into()),
                other => eprintln!("unknown argument {other}"),
            }
        }
        o
    }

    fn env(&self) -> Env {
        let mut env = Env::new(self.lang.as_deref().unwrap_or("en"));
        env.dark = self.dark.unwrap_or(false);
        // the date, for "tonight" and the reports
        env.today = gldf_rs_ui_egui::window::today();
        // the Light scene is shown under the 3D view's panel (light_scene)
        env.with_caps(&[
            gldf_rs_app::screens::gldf3d::CAP_LIGHT_SCENE,
            gldf_rs_app::screens::light_scene::CAP_NO_PROJECTS,
        ])
    }
}

/// The app: what `gldf-app` runs.
pub fn main() {
    gldf_rs_app::set_app_name("gldf-app");
    let options = Options::parse();
    let mut app = DesktopApp::new(options.env());
    app.wire = options.wire;
    app.host.save_dir = options.save_dir.clone();
    app.assets = options.assets.clone();
    // what screens keep between runs (not for a picture of a screen: that
    // shows it as it opens the first time)
    if options.shot.is_none() {
        if let Some(file) = gldf_rs_ui_egui::host::store_file("GLDF App") {
            app.keep_in(file);
        }
        // the language kept, unless one is asked for
        if options.lang.is_none() {
            if let Some(code) = app.kept_language() {
                app.set_language(&code);
            }
        }
    }
    for file in &options.files {
        if !app.open_file(file) {
            eprintln!("{}: {}", file.display(), app.host.note);
        }
    }
    // (the editor of the file given last, the GLDF editor without one,
    // unless another screen is asked for)
    let first = options.screen.clone().unwrap_or_else(|| {
        options
            .files
            .last()
            .map_or("gldf", |f| crate::app::route_for(f))
            .to_string()
    });
    if !app.open(&first, &options.link) {
        eprintln!(
            "no screen {first}; there are: {:?}",
            gldf_rs_app::screens::ROUTES
        );
        std::process::exit(2);
    }
    // a picture of the screen, without a window
    if let Some(path) = &options.shot {
        for node in &options.press {
            if let Some(screen) = app.screen_mut() {
                screen.send(gldf_rs_app::ui::UiEvent::press(node.clone()));
            }
        }
        let size = egui::vec2(options.size.0, options.size.1);
        let dark = options.dark.unwrap_or(false);
        // what is made beside the UI (a report, a picture read) gets this
        // long each time
        let patience = std::time::Duration::from_secs_f64(options.wait.max(5.0));
        // one context for every frame: the screen's textures live in it
        let image = OffScreen::new(size, 2.0, dark).and_then(|mut screen| {
            // the screen alone unless something is made for it meanwhile
            let whole = options.whole || !options.press.is_empty();
            let frame = |screen: &mut OffScreen, app: &mut DesktopApp| {
                screen.frame(|ui| {
                    if whole {
                        app.ui(ui);
                    } else {
                        egui::CentralPanel::default().show(ui, |ui| app.content(ui));
                        app.run_effects(ui.ctx());
                    }
                });
                let (gpu, painter) = screen.gpu_painter();
                app.trace(gpu, painter);
            };
            // frames until the screen and the app have nothing in the making
            let settle = |screen: &mut OffScreen, app: &mut DesktopApp| {
                let deadline = std::time::Instant::now() + patience;
                for _ in 0..4 {
                    frame(screen, app);
                }
                while (app.busy() || app.screen_mut().is_some_and(|s| s.working()))
                    && std::time::Instant::now() < deadline
                {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    frame(screen, app);
                }
                for _ in 0..2 {
                    frame(screen, app);
                }
            };
            settle(&mut screen, &mut app);
            if let Some(path) = &options.open {
                if !app.screen_mut().is_some_and(|s| s.open_file(path)) {
                    eprintln!("the screen takes no file");
                }
                settle(&mut screen, &mut app);
            }
            for event in &options.send {
                match serde_json::from_str::<gldf_rs_app::ui::UiEvent>(event) {
                    Ok(event) => {
                        if let Some(s) = app.screen_mut() {
                            s.send(event);
                        }
                    }
                    Err(error) => eprintln!("--send {event}: {error}"),
                }
                settle(&mut screen, &mut app);
            }
            screen.image()
        });
        match image.and_then(|image| image.save(path).map_err(|e| e.to_string())) {
            Ok(()) => println!(
                "{path}{}",
                if app.host.note.is_empty() {
                    String::new()
                } else {
                    format!("\n{}", app.host.note)
                }
            ),
            Err(error) => {
                eprintln!("no picture: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    let window = WindowOptions {
        title: "GLDF".into(),
        size: options.size,
        dark: options.dark,
        seconds: options.seconds,
    };
    if let Err(error) = run_window(window, &mut app) {
        eprintln!("{error}");
    }
}
