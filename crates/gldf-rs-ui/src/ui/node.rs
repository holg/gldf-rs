//! The nodes of a screen: what every renderer (web, SwiftUI, egui, Compose,
//! ArkUI) knows how to draw. Protocol v1, 24 kinds.
//!
//! A screen is a flat table of nodes addressed by stable string ids; a
//! node names its children by id. Ids are paths the screen chooses
//! (`"placement/height"`), entity ids inside lists, never indices: a
//! renderer keeps a control (its focus, its drag) as long as the id lives.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::resource::ResRef;

/// A node's address in its screen.
pub type NodeId = String;

fn yes() -> bool {
    true
}
fn is_true(v: &bool) -> bool {
    *v
}
fn is_false(v: &bool) -> bool {
    !*v
}
fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// How a node is meant (colour and weight are the renderer's).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Normal,
    /// Secondary text, hints.
    Muted,
    Accent,
    Good,
    Warning,
    Error,
}

/// One node of a screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    #[serde(flatten)]
    pub kind: Kind,
    /// Children, by id, in order.
    #[serde(rename = "c", default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<NodeId>,
    /// The control's label (left of / above it), a section's title.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// A longer explanation (tooltip, ⓘ, accessibility hint).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub help: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub tone: Tone,
    /// Facts for tests and automation (the web writes them as `data-*`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub facts: BTreeMap<String, String>,
    /// A class the web keeps so older browser checks still find the node.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hook: String,
}

impl Node {
    pub fn new(id: impl Into<NodeId>, kind: Kind) -> Self {
        Self {
            id: id.into(),
            kind,
            children: Vec::new(),
            label: String::new(),
            help: String::new(),
            enabled: true,
            tone: Tone::Normal,
            facts: BTreeMap::new(),
            hook: String::new(),
        }
    }
}

/// The 24 kinds of protocol v1 with their own properties.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k", content = "p", rename_all = "snake_case")]
pub enum Kind {
    // ---- layout
    Screen(ScreenProps),
    Split(SplitProps),
    Section(SectionProps),
    Stack(StackProps),
    Tabs(TabsProps),
    List(ListProps),
    Divider,
    // ---- controls
    Number(NumberProps),
    Choice(ChoiceProps),
    Toggle(ToggleProps),
    Text(TextProps),
    TextArea(TextAreaProps),
    Button(ButtonProps),
    FilePick(FilePickProps),
    // ---- output
    Label(LabelProps),
    Value(ValueProps),
    Notice(NoticeProps),
    Progress(ProgressProps),
    Table(TableProps),
    Card(CardProps),
    Document(DocumentProps),
    // ---- graphics
    Graphic(GraphicProps),
    Viewport(ViewportProps),
    // ---- overlay
    Dialog(DialogProps),
}

impl Kind {
    /// The kind's wire name (`"number"`, `"choice"` …).
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Screen(_) => "screen",
            Kind::Split(_) => "split",
            Kind::Section(_) => "section",
            Kind::Stack(_) => "stack",
            Kind::Tabs(_) => "tabs",
            Kind::List(_) => "list",
            Kind::Divider => "divider",
            Kind::Number(_) => "number",
            Kind::Choice(_) => "choice",
            Kind::Toggle(_) => "toggle",
            Kind::Text(_) => "text",
            Kind::TextArea(_) => "text_area",
            Kind::Button(_) => "button",
            Kind::FilePick(_) => "file_pick",
            Kind::Label(_) => "label",
            Kind::Value(_) => "value",
            Kind::Notice(_) => "notice",
            Kind::Progress(_) => "progress",
            Kind::Table(_) => "table",
            Kind::Card(_) => "card",
            Kind::Document(_) => "document",
            Kind::Graphic(_) => "graphic",
            Kind::Viewport(_) => "viewport",
            Kind::Dialog(_) => "dialog",
        }
    }

    /// Every kind's wire name, in protocol order (renderers check that they
    /// handle each).
    pub const NAMES: [&'static str; 24] = [
        "screen",
        "split",
        "section",
        "stack",
        "tabs",
        "list",
        "divider",
        "number",
        "choice",
        "toggle",
        "text",
        "text_area",
        "button",
        "file_pick",
        "label",
        "value",
        "notice",
        "progress",
        "table",
        "card",
        "document",
        "graphic",
        "viewport",
        "dialog",
    ];
}

// ------------------------------------------------------------------ layout

/// A toolbar / dialog / notice action: a small button.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub style: ButtonStyle,
}

impl Action {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            icon: String::new(),
            enabled: true,
            style: ButtonStyle::Default,
        }
    }
}

/// The root of a screen (or of a fragment hosted inside another view).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScreenProps {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Toolbar actions (export, share, PDF); a press arrives as
    /// `press{item}` on the screen node.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Action>,
    /// File kinds the screen takes when dropped (`".ldt"`, `"image/*"`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accept: Vec<String>,
}

impl ScreenProps {
    /// True when the screen takes a dropped file of this name (its
    /// `accept`: extensions with their dot, media types, families such as
    /// `image/*`; nothing = no files). `mime` may be empty where the
    /// platform does not say: the name's ending then tells the usual kinds.
    pub fn takes(&self, name: &str, mime: &str) -> bool {
        let name = name.to_lowercase();
        let mime = if mime.is_empty() {
            mime_of_name(&name)
        } else {
            mime
        };
        self.accept.iter().any(|a| {
            let a = a.to_lowercase();
            match a.strip_suffix("/*") {
                Some(family) => mime.split_once('/').is_some_and(|(of, _)| of == family),
                None if a.starts_with('.') => name.ends_with(&a),
                None => mime == a,
            }
        })
    }
}

/// The media type a file's name tells (the kinds screens take by family:
/// pictures, PDF, text), or "".
pub fn mime_of_name(name: &str) -> &'static str {
    let ending = name.rsplit_once('.').map_or("", |(_, e)| e).to_lowercase();
    match ending.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "xml" => "application/xml",
        "txt" | "csv" => "text/plain",
        _ => "",
    }
}

/// Side panel + main area (children: side, main). How the two share a
/// narrow screen is the renderer's (one above the other; a sheet).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SplitProps {}

/// A titled group; the title is the node's `label`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SectionProps {
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapsible: bool,
    /// `Some` = the screen owns the state (an `open` event comes back),
    /// `None` = the renderer keeps it, starting from `start_open`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<bool>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub start_open: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    Row,
    #[default]
    Column,
    /// Columns of at least `min_column` points, as many as fit.
    Grid,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StackProps {
    #[serde(default)]
    pub axis: Axis,
    /// Grid: narrowest column in points.
    #[serde(default, skip_serializing_if = "is_default")]
    pub min_column: f32,
    /// A row may wrap onto more lines.
    #[serde(default, skip_serializing_if = "is_false")]
    pub wrap: bool,
    /// Tighter spacing (a label with its hint, a row of small buttons).
    #[serde(default, skip_serializing_if = "is_false")]
    pub tight: bool,
}

/// One option of a choice / tab bar / menu.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Opt {
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// A swatch (`"#ffdb1b"`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
}

impl Opt {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            group: String::new(),
            icon: String::new(),
            color: String::new(),
            enabled: true,
        }
    }
    pub fn group(mut self, group: impl Into<String>) -> Self {
        self.group = group.into();
        self
    }
    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
    /// A sign before the label (`"✓"` for the one in use).
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = icon.into();
        self
    }
    pub fn color(mut self, color: impl Into<String>) -> Self {
        self.color = color.into();
        self
    }
}

/// Sub-views; only the active tab's children are in the tree.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TabsProps {
    pub value: String,
    pub options: Vec<Opt>,
}

/// A long keyed list of rows made of controls (rooms, lamp sets, layers).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListProps {
    /// Shown when the list has no children.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub empty: String,
}

// ---------------------------------------------------------------- controls

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberWidget {
    #[default]
    Field,
    Slider,
    Stepper,
}

/// A number. The renderer sends what was typed (or the slider's value);
/// Rust parses, clamps, snaps and answers with `value` and `text`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NumberProps {
    pub value: f64,
    /// The value as it reads (decimals and decimal sign from Rust).
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub widget: NumberWidget,
    /// Send changes while typing / dragging (`phase: live`), not only the
    /// final value.
    #[serde(default, skip_serializing_if = "is_false")]
    pub live: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChoiceWidget {
    #[default]
    Menu,
    /// Buttons side by side (a renderer may fall back to a menu when they
    /// do not fit).
    Segmented,
    Radio,
    Chips,
}

/// One of several options (or several, with `multi`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChoiceProps {
    /// The chosen key (single choice).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// The chosen keys (`multi`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    pub options: Vec<Opt>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub widget: ChoiceWidget,
    #[serde(default, skip_serializing_if = "is_false")]
    pub multi: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToggleWidget {
    #[default]
    Check,
    Switch,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToggleProps {
    pub value: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub widget: ToggleWidget,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextInput {
    #[default]
    Plain,
    Search,
    /// `"YYYY-MM-DD"`.
    Date,
}

/// One line of text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextProps {
    pub value: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub input: TextInput,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub placeholder: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub live: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub debounce_ms: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagLevel {
    #[default]
    Error,
    Warning,
    Info,
}

/// A remark on one line of a text area (1-based).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub line: u32,
    #[serde(default)]
    pub level: DiagLevel,
    pub message: String,
}

/// Several lines of text, optionally with a line gutter and remarks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextAreaProps {
    pub text: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mono: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub rows: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<Diagnostic>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub debounce_ms: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub placeholder: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonStyle {
    #[default]
    Default,
    Primary,
    Danger,
    /// Looks like a link.
    Link,
    /// No frame (an icon button, a fold arrow).
    Plain,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ButtonProps {
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub style: ButtonStyle,
    /// Ask before it fires ("Delete the project?"); the question is the
    /// renderer's dialog, the press only arrives after a yes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub confirm: String,
    /// A menu button: a press arrives as `press{item}`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<Opt>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileSource {
    #[default]
    Files,
    Photos,
    Camera,
}

/// A button (and drop area) that takes files; they arrive as `file`
/// events carrying a token the shell resolves (never the bytes).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FilePickProps {
    pub title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accept: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub multiple: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub source: FileSource,
}

// ------------------------------------------------------------------ output

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelStyle {
    Title,
    Heading,
    #[default]
    Body,
    Caption,
    Mono,
}

/// Text. Lines are separated by `\n`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LabelProps {
    pub text: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub style: LabelStyle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueStyle {
    /// Label left, value right.
    #[default]
    Row,
    Card,
    /// A headline number.
    Big,
}

/// A named result; the name is the node's `label`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ValueProps {
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub style: ValueStyle,
}

/// A boxed remark (the node's `tone` says how serious); `label` is its
/// title.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NoticeProps {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProgressProps {
    /// `None` = busy, no known end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fraction: Option<f32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub cancellable: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub key: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub align: Align,
    #[serde(default, skip_serializing_if = "is_false")]
    pub sortable: bool,
    /// Cells of the column can be edited (a `cell` event comes back when
    /// one was: on leaving it or Enter, not while typing).
    #[serde(default, skip_serializing_if = "is_false")]
    pub editable: bool,
    /// The cells hold numbers (a number pad on a touch screen).
    #[serde(default, skip_serializing_if = "is_false")]
    pub numeric: bool,
}

impl Column {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            ..Default::default()
        }
    }
    pub fn end(mut self) -> Self {
        self.align = Align::End;
        self
    }
    pub fn sortable(mut self) -> Self {
        self.sortable = true;
        self
    }
    /// Its cells can be edited (`on_cell`).
    pub fn editable(mut self) -> Self {
        self.editable = true;
        self
    }
    /// Numbers: right-aligned, typed with a number pad.
    pub fn numeric(mut self) -> Self {
        self.numeric = true;
        self.align = Align::End;
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub key: String,
    pub cells: Vec<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub tone: Tone,
}

impl Row {
    pub fn new(key: impl Into<String>, cells: Vec<String>) -> Self {
        Self {
            key: key.into(),
            cells,
            tone: Tone::Normal,
        }
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
}

/// Rows and columns, carried in the tree (a renderer draws only the rows
/// in sight and writes changed cells in place).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TableProps {
    pub columns: Vec<Column>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Row>,
    /// Sorted by this column key; `descending`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sort: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub descending: bool,
    /// Rows can be picked (`select` comes back).
    #[serde(default, skip_serializing_if = "is_false")]
    pub selectable: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selection: Vec<String>,
    /// Shown when there are no rows.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub empty: String,
}

/// A tile to press: a tool, a project, a template.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CardProps {
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subtitle: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub badge: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<Opt>,
    /// A picture over the card's text (a tool's diagram, a project's
    /// thumbnail), shown whole in a box of the card's width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<ResRef>,
    /// The picture is a file (PNG, JPEG), not an SVG.
    #[serde(default, skip_serializing_if = "is_default")]
    pub picture_kind: BaseKind,
}

/// A file the user can preview, save or share (a PDF report, an export).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DocumentProps {
    pub name: String,
    pub mime: String,
    pub resource: ResRef,
}

// ---------------------------------------------------------------- graphics

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Camera {
    /// Fixed.
    #[default]
    None,
    /// Wheel / pinch zooms, a drag pans (a diagram).
    Zoom,
    /// As `Zoom`; the screen is told where the camera stands (plans with
    /// tiles or detail that depends on the zoom).
    PanZoom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Claims {
    /// Pointer input belongs to the camera (and to handles).
    #[default]
    None,
    /// Taps on empty space go to the screen.
    Tap,
    /// Drags on empty space go to the screen (a drawing tool).
    Drag,
    All,
}

/// A size or position unit inside a graphic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Space {
    /// Units of the graphic's world (metres on a plan).
    #[default]
    World,
    /// Screen pixels / points: the same size at every zoom.
    Px,
}

/// One drawing instruction of a graphic's overlay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DrawOp {
    Path {
        points: Vec<[f64; 2]>,
        #[serde(default, skip_serializing_if = "is_false")]
        closed: bool,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        stroke: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        fill: String,
        #[serde(default, skip_serializing_if = "is_default")]
        width: f64,
        #[serde(default, skip_serializing_if = "is_default")]
        width_in: Space,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        dash: Vec<f64>,
    },
    Circle {
        at: [f64; 2],
        r: f64,
        #[serde(default, skip_serializing_if = "is_default")]
        r_in: Space,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        stroke: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        fill: String,
    },
    Text {
        at: [f64; 2],
        text: String,
        /// Height in px.
        #[serde(default, skip_serializing_if = "is_default")]
        size: f64,
        #[serde(default, skip_serializing_if = "is_default")]
        align: Align,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        color: String,
    },
    /// A picture: a resource, or a URL the renderer fetches and caches
    /// (map tiles).
    Image {
        rect: [f64; 4],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resource: Option<ResRef>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        url: String,
        #[serde(default, skip_serializing_if = "is_default")]
        opacity: f64,
    },
    /// Something the user can grab; the renderer does the hit test (touch
    /// and mouse need different sizes) and sends `handle` events.
    Handle {
        id: String,
        at: [f64; 2],
        /// Hit and drawn radius in px.
        #[serde(default, skip_serializing_if = "is_default")]
        r: f64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        label: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        color: String,
        #[serde(default = "yes", skip_serializing_if = "is_true")]
        draggable: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        active: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaseKind {
    #[default]
    Svg,
    Image,
}

/// A picture with an optional overlay: a diagram, a plan, a page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphicProps {
    /// The world the overlay is drawn in: x, y, width, height (y down).
    pub world: [f64; 4],
    /// The base picture, filling the world rect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<ResRef>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub base_kind: BaseKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlay: Vec<DrawOp>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub camera: Camera,
    /// The plain wheel zooms (a diagram that is the page's main thing).
    /// Without it only a pinch, ctrl / ⌘ + wheel and the zoom buttons do,
    /// and the wheel scrolls the page the graphic is part of.
    #[serde(default, skip_serializing_if = "is_false")]
    pub wheel: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub claims: Claims,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cursor: String,
    /// What the picture shows, for screen readers.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub alt: String,
    /// Height in points the renderer should aim for (0 = from the world's
    /// aspect and the width at hand).
    #[serde(default, skip_serializing_if = "is_default")]
    pub height: f32,
}

/// A view drawn by an engine of its own (the Light scene's path tracer, a
/// Bevy app). The renderer hosts it; its input goes straight to the engine.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewportProps {
    /// `"light_scene"`, `"bevy:tm25"`, `"bevy:skyglow"` …
    pub engine: String,
    /// Drawn over the engine's picture, in its pixel space.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlay: Vec<DrawOp>,
}

// ----------------------------------------------------------------- overlay

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Presentation {
    #[default]
    Sheet,
    Modal,
    Popover,
}

/// A dialog over the screen; its title is the node's `label`. Closing it
/// sends `dismiss`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DialogProps {
    #[serde(default, skip_serializing_if = "is_default")]
    pub presentation: Presentation,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub dismissable: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Action>,
}
