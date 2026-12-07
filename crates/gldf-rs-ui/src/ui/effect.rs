//! What a screen asks its shell to do: things only the platform can
//! (files, the clipboard, navigation, the address bar).

use serde::{Deserialize, Serialize};

use super::node::Tone;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "fx", rename_all = "snake_case")]
pub enum Effect {
    /// Let the user pick files; they come back as `file` events on `node`.
    OpenFile {
        node: String,
        accept: Vec<String>,
        #[serde(default)]
        multiple: bool,
    },
    /// Save / download the resource under this name.
    SaveFile {
        name: String,
        mime: String,
        resource: String,
    },
    /// The system's share sheet for the resource.
    Share {
        name: String,
        mime: String,
        resource: String,
    },
    CopyText {
        text: String,
    },
    OpenUrl {
        url: String,
    },
    /// Go to another screen.
    Navigate {
        route: String,
        #[serde(default)]
        link: Vec<(String, String)>,
    },
    /// The screen's link changed (the web writes it to the address bar).
    SetLink {
        pairs: Vec<(String, String)>,
    },
    /// Keep a small value (`None` removes it); the web: localStorage.
    Store {
        key: String,
        value: Option<String>,
    },
    /// Fetch a file; the shell gives the bytes to the session under the
    /// name `id` (`Screen::bytes`), empty when it could not. A `url`
    /// without a scheme (`ocr/det.onnx`) is one of the app's own files (a
    /// model, a table): on the web it lies beside the app, a native shell
    /// has it among its assets (its bundle, a folder beside the program).
    /// One with a scheme (`https://…`) is fetched from there.
    Fetch {
        id: String,
        url: String,
    },
    /// Read a file the user picked (the `token` of its `file` event); the
    /// shell gives the bytes to the session under the name `file:<token>`
    /// (`Screen::bytes`), empty when it could not.
    ReadFile {
        token: String,
    },
    /// Make a PDF from Typst source (the resource `typst`) and let the user
    /// save or share it as `name`. When it is made (or has failed) the
    /// shell tells the screen with a `data` event named `report`:
    /// `{"ok": true}` or `{"ok": false, "error": "…"}`.
    Report {
        name: String,
        typst: String,
    },
    /// A passing message.
    Toast {
        text: String,
        #[serde(default)]
        tone: Tone,
    },
    /// Something the screen's host does (a fragment inside an older view:
    /// "save the scene", "back to the designer"); `arg` as the host expects.
    Intent {
        name: String,
        #[serde(default)]
        arg: serde_json::Value,
    },
}

impl Effect {
    pub fn intent(name: impl Into<String>) -> Self {
        Effect::Intent {
            name: name.into(),
            arg: serde_json::Value::Null,
        }
    }

    pub fn intent_with(name: impl Into<String>, arg: impl Into<serde_json::Value>) -> Self {
        Effect::Intent {
            name: name.into(),
            arg: arg.into(),
        }
    }
}
