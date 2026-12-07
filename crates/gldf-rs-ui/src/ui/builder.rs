//! How a screen's `view` is written. Containers take a closure for their
//! children; controls return a small handle for their options and their
//! handler:
//!
//! ```ignore
//! ui.section("placement", &t.step_placement, |ui| {
//!     ui.slider("height", &t.mounting_height, self.s.height as f64, 4.0..=14.0)
//!         .step(0.05)
//!         .unit("m")
//!         .live()
//!         .on_change(|m, v, _| m.s.height = v as f32);
//!     ui.toggle("figure", &t.person_for_scale, self.s.show_figure)
//!         .on_change(|m, v, _| m.s.show_figure = v);
//! });
//! ```
//!
//! Ids. A renderer keeps a control (its focus, its drag) as long as its id
//! lives, so ids must not depend on what else is shown:
//! - a named node's id is the ids of the named containers around it and
//!   its own, joined by `/`: `"placement/height"`;
//! - texts and dividers without a name are numbered inside their named
//!   container (`"placement/~2"`): they hold no state, a shifted number
//!   only rewrites a text;
//! - a row / column / grid without a name is known by its first child
//!   (`"placement/height~row"`), so content appearing before it does not
//!   rebuild what it holds. Give it a name (`.id("tools")`) when its first
//!   child comes and goes.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::Arc;

use eulumdat_i18n::Locale;

use super::event::{EventKind, PointerPhase, UiEvent};
use super::fmt;
use super::job::JobStatus;
use super::node::*;
use super::resource::{ResRef, Resource};
use super::session::{Cx, Env, Handler, ResMaker};

/// What one run of `view` produces.
pub struct Build<M> {
    pub nodes: Vec<Node>,
    /// The handlers of each node (a table has one for sorting, one for
    /// picking rows …).
    pub handlers: HashMap<NodeId, Vec<Handler<M>>>,
    /// Resource makers by resource id, with the key (revision) the nodes name.
    pub resources: HashMap<String, (u64, ResMaker<M>)>,
    /// Numbering of nameless nodes, per named container.
    autos: HashMap<String, u32>,
    /// The jobs that are running, by slot, as they stood when `view` began.
    pub(crate) jobs: Arc<HashMap<String, JobStatus>>,
}

impl<M> Build<M> {
    /// Start with the screen's root node.
    pub fn new(root: Node) -> Self {
        Self {
            nodes: vec![root],
            handlers: HashMap::new(),
            resources: HashMap::new(),
            autos: HashMap::new(),
            jobs: Arc::default(),
        }
    }
}

/// The place in the tree a `view` writes to.
pub struct Ui<'a, M> {
    build: &'a mut Build<M>,
    env: &'a Env,
    /// Prefix of the ids of named nodes made here (`"placement/"`).
    prefix: String,
    /// Index of the node the new nodes become children of.
    parent: usize,
}

/// One node while its options are set.
struct Slot<'u, M> {
    build: &'u mut Build<M>,
    prefix: &'u str,
    index: usize,
    parent: usize,
}

impl<M> Slot<'_, M> {
    fn node(&mut self) -> &mut Node {
        &mut self.build.nodes[self.index]
    }

    fn on(&mut self, handler: impl Fn(&mut M, &Node, &UiEvent, &mut Cx<'_, M>) + Send + 'static) {
        let id = self.build.nodes[self.index].id.clone();
        self.build
            .handlers
            .entry(id)
            .or_default()
            .push(Box::new(handler));
    }

    fn rename(&mut self, name: &str) {
        let new = format!("{}{}", self.prefix, name);
        let old = std::mem::replace(&mut self.build.nodes[self.index].id, new.clone());
        if let Some(child) = self.build.nodes[self.parent]
            .children
            .iter_mut()
            .rev()
            .find(|c| **c == old)
        {
            *child = new.clone();
        }
        if let Some(handlers) = self.build.handlers.remove(&old) {
            self.build.handlers.insert(new, handlers);
        }
    }
}

/// What every handle offers.
macro_rules! common {
    ($name:ident) => {
        impl<'u, M> $name<'u, M> {
            /// A longer explanation (tooltip, ⓘ, accessibility hint).
            pub fn help(mut self, text: impl Into<String>) -> Self {
                self.slot.node().help = text.into();
                self
            }

            /// Shown but not usable when false.
            pub fn enabled(mut self, on: bool) -> Self {
                self.slot.node().enabled = on;
                self
            }

            pub fn tone(mut self, tone: Tone) -> Self {
                self.slot.node().tone = tone;
                self
            }

            /// A fact for tests and automation (`data-<key>` on the web).
            pub fn fact(mut self, key: &str, value: impl ToString) -> Self {
                self.slot
                    .node()
                    .facts
                    .insert(key.to_string(), value.to_string());
                self
            }

            /// A class the web keeps so older browser checks find the node.
            pub fn hook(mut self, class: &str) -> Self {
                self.slot.node().hook = class.to_string();
                self
            }

            /// The node's full id.
            pub fn node_id(&self) -> &str {
                &self.slot.build.nodes[self.slot.index].id
            }
        }
    };
}

/// A handle for one kind of node.
macro_rules! node_ref {
    ($(#[$doc:meta])* $name:ident, $variant:ident, $props:ty) => {
        $(#[$doc])*
        pub struct $name<'u, M> {
            slot: Slot<'u, M>,
        }

        impl<'u, M> $name<'u, M> {
            #[allow(dead_code)]
            fn props(&mut self) -> &mut $props {
                match &mut self.slot.node().kind {
                    Kind::$variant(p) => p,
                    _ => unreachable!("the handle is made for this kind"),
                }
            }
        }

        common!($name);
    };
}

/// A name of its own for a node that was numbered.
macro_rules! nameable {
    ($name:ident) => {
        impl<'u, M> $name<'u, M> {
            /// Give the node a name (see the module's notes on ids).
            pub fn id(mut self, name: &str) -> Self {
                self.slot.rename(name);
                self
            }
        }
    };
}

// ---------------------------------------------------------------- the Ui

impl<'a, M: 'static> Ui<'a, M> {
    /// The Ui of a screen's root (the build's first node).
    pub fn root(build: &'a mut Build<M>, env: &'a Env) -> Self {
        Self {
            build,
            env,
            prefix: String::new(),
            parent: 0,
        }
    }

    pub fn env(&self) -> &'a Env {
        self.env
    }

    /// The strings of the language shown.
    pub fn locale(&self) -> &'a Locale {
        &self.env.locale
    }

    /// A number as it reads in the language shown.
    pub fn num(&self, value: f64, decimals: usize) -> String {
        fmt::number(value, decimals, self.env.decimal_comma)
    }

    /// The job running in `slot` (`cx.spawn`): how far it is. `None` when
    /// none runs there.
    pub fn job(&self, slot: &str) -> Option<JobStatus> {
        self.build.jobs.get(slot).cloned()
    }

    fn named(&self, id: &str) -> NodeId {
        format!("{}{}", self.prefix, id)
    }

    fn numbered(&mut self) -> NodeId {
        let n = self.build.autos.entry(self.prefix.clone()).or_default();
        let id = format!("{}~{}", self.prefix, n);
        *n += 1;
        id
    }

    fn push(&mut self, id: NodeId, kind: Kind) -> Slot<'_, M> {
        let index = self.build.nodes.len();
        self.build.nodes[self.parent].children.push(id.clone());
        self.build.nodes.push(Node::new(id, kind));
        Slot {
            build: &mut *self.build,
            prefix: &self.prefix,
            index,
            parent: self.parent,
        }
    }

    /// A named container whose children's ids start with its own.
    fn container(
        &mut self,
        id: &str,
        kind: Kind,
        body: impl FnOnce(&mut Ui<'_, M>),
    ) -> Slot<'_, M> {
        let full = self.named(id);
        let index = self.push(full.clone(), kind).index;
        let mut inner = Ui {
            build: &mut *self.build,
            env: self.env,
            prefix: format!("{full}/"),
            parent: index,
        };
        body(&mut inner);
        Slot {
            build: &mut *self.build,
            prefix: &self.prefix,
            index,
            parent: self.parent,
        }
    }

    // ------------------------------------------------------------ layout

    /// The screen itself: its title, toolbar actions, dropped files.
    pub fn screen(&mut self) -> ScreenRef<'_, M> {
        ScreenRef {
            slot: Slot {
                build: &mut *self.build,
                prefix: "",
                index: 0,
                parent: 0,
            },
        }
    }

    /// A titled group.
    pub fn section(
        &mut self,
        id: &str,
        title: impl Into<String>,
        body: impl FnOnce(&mut Ui<'_, M>),
    ) -> SectionRef<'_, M> {
        let mut slot = self.container(
            id,
            Kind::Section(SectionProps {
                collapsible: false,
                open: None,
                start_open: true,
            }),
            body,
        );
        slot.node().label = title.into();
        SectionRef { slot }
    }

    fn stack(
        &mut self,
        axis: Axis,
        min_column: f32,
        body: impl FnOnce(&mut Ui<'_, M>),
    ) -> StackRef<'_, M> {
        // known by its first child: made first, named and hung in after
        let index = self.build.nodes.len();
        self.build.nodes.push(Node::new(
            String::new(),
            Kind::Stack(StackProps {
                axis,
                min_column,
                wrap: false,
                tight: false,
            }),
        ));
        {
            let mut inner = Ui {
                build: &mut *self.build,
                env: self.env,
                prefix: self.prefix.clone(),
                parent: index,
            };
            body(&mut inner);
        }
        let tag = match axis {
            Axis::Row => "row",
            Axis::Column => "col",
            Axis::Grid => "grid",
        };
        let id = match self.build.nodes[index].children.first() {
            Some(first) => format!("{first}~{tag}"),
            None => self.numbered(),
        };
        self.build.nodes[index].id = id.clone();
        self.build.nodes[self.parent].children.push(id);
        StackRef {
            slot: Slot {
                build: &mut *self.build,
                prefix: &self.prefix,
                index,
                parent: self.parent,
            },
        }
    }

    /// Children side by side.
    pub fn row(&mut self, body: impl FnOnce(&mut Ui<'_, M>)) -> StackRef<'_, M> {
        self.stack(Axis::Row, 0.0, body)
    }

    /// Children below each other.
    pub fn column(&mut self, body: impl FnOnce(&mut Ui<'_, M>)) -> StackRef<'_, M> {
        self.stack(Axis::Column, 0.0, body)
    }

    /// Children in as many columns of at least `min_column` points as fit.
    pub fn grid(&mut self, min_column: f32, body: impl FnOnce(&mut Ui<'_, M>)) -> StackRef<'_, M> {
        self.stack(Axis::Grid, min_column, body)
    }

    /// A part of a screen with a name of its own and no heading: its
    /// children stand below each other and their ids start with `id` (as a
    /// section's do), so they are the same whether the part has a heading
    /// or not.
    pub fn group(&mut self, id: &str, body: impl FnOnce(&mut Ui<'_, M>)) -> StackRef<'_, M> {
        let slot = self.container(
            id,
            Kind::Stack(StackProps {
                axis: Axis::Column,
                ..Default::default()
            }),
            body,
        );
        StackRef { slot }
    }

    /// One entry of a list (or any named row): its children's ids start
    /// with `key`, so they stay the same wherever the entry stands.
    pub fn item(&mut self, key: &str, body: impl FnOnce(&mut Ui<'_, M>)) -> StackRef<'_, M> {
        let slot = self.container(
            key,
            Kind::Stack(StackProps {
                axis: Axis::Row,
                ..Default::default()
            }),
            body,
        );
        StackRef { slot }
    }

    /// Sub-views with a bar to choose one. `body` builds the chosen one.
    pub fn tabs(
        &mut self,
        id: &str,
        value: &str,
        options: Vec<Opt>,
        body: impl FnOnce(&mut Ui<'_, M>),
    ) -> TabsRef<'_, M> {
        let slot = self.container(
            id,
            Kind::Tabs(TabsProps {
                value: value.to_string(),
                options,
            }),
            body,
        );
        TabsRef { slot }
    }

    /// A long list of entries (`item`).
    pub fn list(&mut self, id: &str, body: impl FnOnce(&mut Ui<'_, M>)) -> ListRef<'_, M> {
        let slot = self.container(id, Kind::List(ListProps::default()), body);
        ListRef { slot }
    }

    /// A side panel and the main area. On a narrow screen the main area
    /// fills the screen and the side panel becomes a sheet.
    pub fn split(
        &mut self,
        side: impl FnOnce(&mut Ui<'_, M>),
        main: impl FnOnce(&mut Ui<'_, M>),
    ) -> SplitRef<'_, M> {
        let full = self.named("split");
        let index = self.push(full, Kind::Split(SplitProps::default())).index;
        for (name, body) in [
            ("side", Box::new(side) as Box<dyn FnOnce(&mut Ui<'_, M>)>),
            ("main", Box::new(main)),
        ] {
            let mut inner = Ui {
                build: &mut *self.build,
                env: self.env,
                prefix: self.prefix.clone(),
                parent: index,
            };
            let id = inner.named(name);
            let part = inner.push(id, Kind::Stack(StackProps::default())).index;
            inner.parent = part;
            body(&mut inner);
        }
        SplitRef {
            slot: Slot {
                build: &mut *self.build,
                prefix: &self.prefix,
                index,
                parent: self.parent,
            },
        }
    }

    pub fn divider(&mut self) -> DividerRef<'_, M> {
        let id = self.numbered();
        DividerRef {
            slot: self.push(id, Kind::Divider),
        }
    }

    /// A dialog over the screen (shown while it is in the tree).
    pub fn dialog(
        &mut self,
        id: &str,
        title: impl Into<String>,
        body: impl FnOnce(&mut Ui<'_, M>),
    ) -> DialogRef<'_, M> {
        let mut slot = self.container(
            id,
            Kind::Dialog(DialogProps {
                presentation: Presentation::Sheet,
                dismissable: true,
                actions: Vec::new(),
            }),
            body,
        );
        slot.node().label = title.into();
        DialogRef { slot }
    }

    // ---------------------------------------------------------- controls

    fn number_node(
        &mut self,
        id: &str,
        label: impl Into<String>,
        value: f64,
        widget: NumberWidget,
    ) -> NumberRef<'_, M> {
        let comma = self.env.decimal_comma;
        let full = self.named(id);
        let mut slot = self.push(
            full,
            Kind::Number(NumberProps {
                value,
                text: fmt::number(value, shortest_places(value), comma),
                widget,
                ..Default::default()
            }),
        );
        slot.node().label = label.into();
        NumberRef {
            slot,
            places: None,
            comma,
        }
    }

    /// A number to type.
    pub fn number(&mut self, id: &str, label: impl Into<String>, value: f64) -> NumberRef<'_, M> {
        self.number_node(id, label, value, NumberWidget::Field)
    }

    /// A number on a slider.
    pub fn slider(
        &mut self,
        id: &str,
        label: impl Into<String>,
        value: f64,
        range: RangeInclusive<f64>,
    ) -> NumberRef<'_, M> {
        self.number_node(id, label, value, NumberWidget::Slider)
            .range(range)
    }

    /// A number with − / + buttons.
    pub fn stepper(
        &mut self,
        id: &str,
        label: impl Into<String>,
        value: f64,
        range: RangeInclusive<f64>,
    ) -> NumberRef<'_, M> {
        self.number_node(id, label, value, NumberWidget::Stepper)
            .range(range)
    }

    /// One of several options (a menu unless another form is asked for).
    pub fn choice(
        &mut self,
        id: &str,
        label: impl Into<String>,
        value: &str,
        options: Vec<Opt>,
    ) -> ChoiceRef<'_, M> {
        let full = self.named(id);
        let mut slot = self.push(
            full,
            Kind::Choice(ChoiceProps {
                value: value.to_string(),
                options,
                ..Default::default()
            }),
        );
        slot.node().label = label.into();
        ChoiceRef { slot }
    }

    /// Any number of several options.
    pub fn choice_multi(
        &mut self,
        id: &str,
        label: impl Into<String>,
        values: Vec<String>,
        options: Vec<Opt>,
    ) -> ChoiceRef<'_, M> {
        let full = self.named(id);
        let mut slot = self.push(
            full,
            Kind::Choice(ChoiceProps {
                values,
                options,
                multi: true,
                widget: ChoiceWidget::Chips,
                ..Default::default()
            }),
        );
        slot.node().label = label.into();
        ChoiceRef { slot }
    }

    pub fn toggle(&mut self, id: &str, label: impl Into<String>, value: bool) -> ToggleRef<'_, M> {
        let full = self.named(id);
        let mut slot = self.push(
            full,
            Kind::Toggle(ToggleProps {
                value,
                widget: ToggleWidget::Check,
            }),
        );
        slot.node().label = label.into();
        ToggleRef { slot }
    }

    /// One line of text to type.
    pub fn text(&mut self, id: &str, label: impl Into<String>, value: &str) -> TextRef<'_, M> {
        let full = self.named(id);
        let mut slot = self.push(
            full,
            Kind::Text(TextProps {
                value: value.to_string(),
                ..Default::default()
            }),
        );
        slot.node().label = label.into();
        TextRef { slot }
    }

    /// Several lines of text to type.
    pub fn text_area(
        &mut self,
        id: &str,
        label: impl Into<String>,
        text: &str,
    ) -> TextAreaRef<'_, M> {
        let full = self.named(id);
        let mut slot = self.push(
            full,
            Kind::TextArea(TextAreaProps {
                text: text.to_string(),
                ..Default::default()
            }),
        );
        slot.node().label = label.into();
        TextAreaRef { slot }
    }

    pub fn button(&mut self, id: &str, title: impl Into<String>) -> ButtonRef<'_, M> {
        let full = self.named(id);
        ButtonRef {
            slot: self.push(
                full,
                Kind::Button(ButtonProps {
                    title: title.into(),
                    ..Default::default()
                }),
            ),
        }
    }

    /// A button (and drop area) that takes files.
    pub fn file_pick(&mut self, id: &str, title: impl Into<String>) -> FilePickRef<'_, M> {
        let full = self.named(id);
        FilePickRef {
            slot: self.push(
                full,
                Kind::FilePick(FilePickProps {
                    title: title.into(),
                    ..Default::default()
                }),
            ),
        }
    }

    // ------------------------------------------------------------ output

    fn label_node(&mut self, text: impl Into<String>, style: LabelStyle) -> LabelRef<'_, M> {
        let id = self.numbered();
        LabelRef {
            slot: self.push(
                id,
                Kind::Label(LabelProps {
                    text: text.into(),
                    style,
                }),
            ),
        }
    }

    /// Text.
    pub fn label(&mut self, text: impl Into<String>) -> LabelRef<'_, M> {
        self.label_node(text, LabelStyle::Body)
    }

    /// Small secondary text: a description, a hint, a note.
    pub fn hint(&mut self, text: impl Into<String>) -> LabelRef<'_, M> {
        self.label_node(text, LabelStyle::Caption).tone(Tone::Muted)
    }

    pub fn title(&mut self, text: impl Into<String>) -> LabelRef<'_, M> {
        self.label_node(text, LabelStyle::Title)
    }

    pub fn heading(&mut self, text: impl Into<String>) -> LabelRef<'_, M> {
        self.label_node(text, LabelStyle::Heading)
    }

    /// Text in a fixed-width face (numbers in columns, codes).
    pub fn mono(&mut self, text: impl Into<String>) -> LabelRef<'_, M> {
        self.label_node(text, LabelStyle::Mono)
    }

    /// A named result: "Average · 512 lx".
    pub fn value(
        &mut self,
        id: &str,
        label: impl Into<String>,
        text: impl Into<String>,
    ) -> ValueRef<'_, M> {
        let full = self.named(id);
        let mut slot = self.push(
            full,
            Kind::Value(ValueProps {
                text: text.into(),
                ..Default::default()
            }),
        );
        slot.node().label = label.into();
        ValueRef { slot }
    }

    /// A boxed remark; `.tone(..)` says how serious.
    pub fn notice(&mut self, id: &str, text: impl Into<String>) -> NoticeRef<'_, M> {
        let full = self.named(id);
        NoticeRef {
            slot: self.push(
                full,
                Kind::Notice(NoticeProps {
                    text: text.into(),
                    actions: Vec::new(),
                }),
            ),
        }
    }

    /// Work under way (busy until `.fraction(..)` is given).
    pub fn progress(&mut self, id: &str, text: impl Into<String>) -> ProgressRef<'_, M> {
        let full = self.named(id);
        ProgressRef {
            slot: self.push(
                full,
                Kind::Progress(ProgressProps {
                    fraction: None,
                    text: text.into(),
                    cancellable: false,
                }),
            ),
        }
    }

    /// Rows and columns carried in the tree (small tables).
    pub fn table(&mut self, id: &str, columns: Vec<Column>, rows: Vec<Row>) -> TableRef<'_, M> {
        let full = self.named(id);
        TableRef {
            slot: self.push(
                full,
                Kind::Table(TableProps {
                    columns,
                    rows,
                    ..Default::default()
                }),
            ),
        }
    }

    /// A tile to press.
    pub fn card(&mut self, id: &str, title: impl Into<String>) -> CardRef<'_, M> {
        let full = self.named(id);
        CardRef {
            slot: self.push(
                full,
                Kind::Card(CardProps {
                    title: title.into(),
                    ..Default::default()
                }),
            ),
        }
    }

    /// A file to preview, save or share.
    pub fn document(
        &mut self,
        id: &str,
        name: impl Into<String>,
        mime: impl Into<String>,
        resource: ResRef,
    ) -> DocumentRef<'_, M> {
        let full = self.named(id);
        DocumentRef {
            slot: self.push(
                full,
                Kind::Document(DocumentProps {
                    name: name.into(),
                    mime: mime.into(),
                    resource,
                }),
            ),
        }
    }

    // ---------------------------------------------------------- graphics

    /// Something big a node names instead of carrying it: made by `make`
    /// when a renderer fetches it. `key` must change when the content does
    /// (`key_of(&(what, it, depends, on))`).
    pub fn resource(
        &mut self,
        id: &str,
        key: u64,
        make: impl Fn(&M, &Env) -> Resource + Send + 'static,
    ) -> ResRef {
        let full = self.named(id);
        self.build
            .resources
            .insert(full.clone(), (key, Box::new(make)));
        ResRef { id: full, rev: key }
    }

    /// A picture in a world of its own (`[x, y, width, height]`, y down),
    /// with an optional overlay of things to draw and to grab.
    pub fn graphic(&mut self, id: &str, world: [f64; 4]) -> GraphicRef<'_, M> {
        let full = self.named(id);
        GraphicRef {
            slot: self.push(
                full,
                Kind::Graphic(GraphicProps {
                    world,
                    ..Default::default()
                }),
            ),
        }
    }

    /// An SVG `size` wide and high, made by `make` when it is shown.
    pub fn svg(
        &mut self,
        id: &str,
        size: (f64, f64),
        key: u64,
        make: impl Fn(&M, &Env) -> Resource + Send + 'static,
    ) -> GraphicRef<'_, M> {
        let base = self.resource(id, key, make);
        self.graphic(id, [0.0, 0.0, size.0, size.1]).base(base)
    }

    /// A view an engine of its own draws (`"light_scene"`, `"bevy:tm25"`).
    pub fn viewport(&mut self, id: &str, engine: &str) -> ViewportRef<'_, M> {
        let full = self.named(id);
        ViewportRef {
            slot: self.push(
                full,
                Kind::Viewport(ViewportProps {
                    engine: engine.to_string(),
                    ..Default::default()
                }),
            ),
        }
    }

    // --------------------------------------------------------- sub-models

    /// A part of the screen written for a part of the model (reused by
    /// several screens): `body` gets a Ui whose handlers take `S`; ids
    /// start with `id`.
    ///
    /// ```ignore
    /// ui.scope("moon", |m: &Self| &m.moon, |m: &mut Self| &mut m.moon, |ui| self.moon.view(ui));
    /// ```
    pub fn scope<S: 'static>(
        &mut self,
        id: &str,
        get: impl Fn(&M) -> &S + Send + Sync + 'static,
        get_mut: impl Fn(&mut M) -> &mut S + Send + Sync + 'static,
        body: impl FnOnce(&mut Ui<'_, S>),
    ) {
        let mut sub = Build::<S> {
            nodes: std::mem::take(&mut self.build.nodes),
            handlers: HashMap::new(),
            resources: HashMap::new(),
            autos: std::mem::take(&mut self.build.autos),
            jobs: self.build.jobs.clone(),
        };
        {
            let mut inner = Ui {
                build: &mut sub,
                env: self.env,
                prefix: format!("{}{}/", self.prefix, id),
                parent: self.parent,
            };
            body(&mut inner);
        }
        self.build.nodes = sub.nodes;
        self.build.autos = sub.autos;
        let get = Arc::new(get);
        let get_mut = Arc::new(get_mut);
        for (node, handlers) in sub.handlers {
            let wrapped = self.build.handlers.entry(node).or_default();
            for handler in handlers {
                let get_mut = get_mut.clone();
                wrapped.push(Box::new(
                    move |m: &mut M, node: &Node, event: &UiEvent, cx: &mut Cx<'_, M>| {
                        // jobs the part starts become jobs of the whole
                        let (spawned, cancelled) = {
                            let mut sub = cx.scoped();
                            handler(get_mut(m), node, event, &mut sub);
                            sub.take_jobs()
                        };
                        cx.lift(spawned, cancelled, get_mut.clone());
                    },
                ));
            }
        }
        for (res, (key, make)) in sub.resources {
            let get = get.clone();
            self.build.resources.insert(
                res,
                (key, Box::new(move |m: &M, env: &Env| make(get(m), env))),
            );
        }
    }
}

/// Decimal places for a value nobody gave a step or places for: up to 3,
/// without trailing zeros.
fn shortest_places(value: f64) -> usize {
    (0..=3)
        .find(|p| {
            let scale = 10f64.powi(*p as i32);
            ((value * scale).round() / scale - value).abs() < 1e-9
        })
        .unwrap_or(3)
}

// ------------------------------------------------------------ the handles

node_ref!(
    /// The screen's own node.
    ScreenRef,
    Screen,
    ScreenProps
);

impl<M: 'static> ScreenRef<'_, M> {
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.props().title = title.into();
        self
    }

    /// A toolbar action; presses arrive at `on_action` with its id.
    pub fn action(mut self, action: Action) -> Self {
        self.props().actions.push(action);
        self
    }

    /// File kinds the screen takes when dropped on it.
    pub fn accept(mut self, kinds: &[&str]) -> Self {
        self.props().accept = kinds.iter().map(|k| k.to_string()).collect();
        self
    }

    pub fn on_action(mut self, f: impl Fn(&mut M, &str, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Press { item } = &event.kind {
                f(m, item, cx);
            }
        });
        self
    }

    pub fn on_file(
        mut self,
        f: impl Fn(&mut M, &PickedFile<'_>, &mut Cx<'_, M>) + Send + 'static,
    ) -> Self {
        self.slot.on(file_handler(f));
        self
    }
}

node_ref!(
    /// A titled group.
    SectionRef,
    Section,
    SectionProps
);

impl<M: 'static> SectionRef<'_, M> {
    /// Can be folded; the renderer keeps whether it is.
    pub fn collapsible(mut self) -> Self {
        self.props().collapsible = true;
        self
    }

    /// Can be folded and starts folded.
    pub fn closed(mut self) -> Self {
        let p = self.props();
        p.collapsible = true;
        p.start_open = false;
        self
    }

    /// Can be folded and the screen keeps whether it is (`on_open`).
    pub fn open(mut self, open: bool) -> Self {
        let p = self.props();
        p.collapsible = true;
        p.open = Some(open);
        self
    }

    pub fn on_open(mut self, f: impl Fn(&mut M, bool, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Open { open } = &event.kind {
                f(m, *open, cx);
            }
        });
        self
    }
}

node_ref!(
    /// A row, column or grid.
    StackRef,
    Stack,
    StackProps
);
nameable!(StackRef);

impl<M> StackRef<'_, M> {
    /// A row may wrap onto more lines.
    pub fn wrap(mut self) -> Self {
        self.props().wrap = true;
        self
    }

    /// Less space between the children.
    pub fn tight(mut self) -> Self {
        self.props().tight = true;
        self
    }

    /// The children one under the other (an entry of a list made of
    /// several lines: an `item` is a row otherwise).
    pub fn vertical(mut self) -> Self {
        self.props().axis = Axis::Column;
        self
    }
}

node_ref!(
    /// Sub-views with their bar.
    TabsRef,
    Tabs,
    TabsProps
);

impl<M: 'static> TabsRef<'_, M> {
    pub fn on_change(mut self, f: impl Fn(&mut M, &str, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, node, event, cx| {
            let (EventKind::Change { value, .. }, Kind::Tabs(p)) = (&event.kind, &node.kind) else {
                return;
            };
            if let Some(key) = value
                .as_str()
                .filter(|k| p.options.iter().any(|o| o.key == *k && o.enabled))
            {
                f(m, key, cx);
            }
        });
        self
    }
}

node_ref!(
    /// A list of entries.
    ListRef,
    List,
    ListProps
);

impl<M> ListRef<'_, M> {
    /// Shown while the list has no entries.
    pub fn empty(mut self, text: impl Into<String>) -> Self {
        self.props().empty = text.into();
        self
    }
}

node_ref!(
    /// Side panel and main area.
    SplitRef,
    Split,
    SplitProps
);

/// A dividing line.
pub struct DividerRef<'u, M> {
    slot: Slot<'u, M>,
}
common!(DividerRef);
nameable!(DividerRef);

/// A number: field, slider or stepper.
pub struct NumberRef<'u, M> {
    slot: Slot<'u, M>,
    /// Decimal places asked for by name (else from the step).
    places: Option<usize>,
    comma: bool,
}
common!(NumberRef);

impl<M: 'static> NumberRef<'_, M> {
    fn props(&mut self) -> &mut NumberProps {
        match &mut self.slot.node().kind {
            Kind::Number(p) => p,
            _ => unreachable!("the handle is made for this kind"),
        }
    }

    fn retext(&mut self) {
        let comma = self.comma;
        let places = self.places;
        let p = self.props();
        let places = places
            .or(p.step.map(fmt::decimals_of))
            .unwrap_or_else(|| shortest_places(p.value));
        p.text = fmt::number(p.value, places, comma);
    }

    pub fn range(mut self, range: RangeInclusive<f64>) -> Self {
        let p = self.props();
        p.min = Some(*range.start());
        p.max = Some(*range.end());
        self
    }

    pub fn min(mut self, min: f64) -> Self {
        self.props().min = Some(min);
        self
    }

    pub fn max(mut self, max: f64) -> Self {
        self.props().max = Some(max);
        self
    }

    /// The step of a slider / stepper (their values snap to it) and the
    /// arrow-key step of a field; also sets the decimal places shown.
    pub fn step(mut self, step: f64) -> Self {
        self.props().step = Some(step);
        self.retext();
        self
    }

    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.props().unit = unit.into();
        self
    }

    /// Decimal places shown.
    pub fn decimals(mut self, places: usize) -> Self {
        self.places = Some(places);
        self.retext();
        self
    }

    /// The value as it reads, when it is not just the number ("off",
    /// "12 of 40").
    pub fn shown_as(mut self, text: impl Into<String>) -> Self {
        self.props().text = text.into();
        self
    }

    /// Tell the screen while the user drags or types, not only at the end.
    pub fn live(mut self) -> Self {
        self.props().live = true;
        self
    }

    /// The new value: parsed from what was typed, held to the range, a
    /// slider's / stepper's snapped to the step. Text that is no number is
    /// kept in the field with a mark and does not arrive here.
    pub fn on_change(mut self, f: impl Fn(&mut M, f64, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, node, event, cx| {
            let (EventKind::Change { value, .. }, Kind::Number(p)) = (&event.kind, &node.kind)
            else {
                return;
            };
            match value.as_f64() {
                Some(v) => f(m, settle(v, p), cx),
                None => cx.reject(cx.env.locale.ui.validation_panel.invalid.clone()),
            }
        });
        self
    }
}

/// A value held to a number control's range and step.
fn settle(value: f64, p: &NumberProps) -> f64 {
    let mut v = value;
    if p.widget != NumberWidget::Field {
        if let Some(step) = p.step.filter(|s| *s > 0.0) {
            let origin = p.min.unwrap_or(0.0);
            v = origin + ((v - origin) / step).round() * step;
        }
    }
    if let Some(min) = p.min {
        v = v.max(min);
    }
    if let Some(max) = p.max {
        v = v.min(max);
    }
    v
}

node_ref!(
    /// A choice among options.
    ChoiceRef,
    Choice,
    ChoiceProps
);

impl<M: 'static> ChoiceRef<'_, M> {
    /// Buttons side by side.
    pub fn segmented(mut self) -> Self {
        self.props().widget = ChoiceWidget::Segmented;
        self
    }

    pub fn radio(mut self) -> Self {
        self.props().widget = ChoiceWidget::Radio;
        self
    }

    /// Buttons that wrap onto more lines.
    pub fn chips(mut self) -> Self {
        self.props().widget = ChoiceWidget::Chips;
        self
    }

    pub fn menu(mut self) -> Self {
        self.props().widget = ChoiceWidget::Menu;
        self
    }

    /// The chosen key (only keys of options that can be chosen arrive).
    pub fn on_change(mut self, f: impl Fn(&mut M, &str, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, node, event, cx| {
            let (EventKind::Change { value, .. }, Kind::Choice(p)) = (&event.kind, &node.kind)
            else {
                return;
            };
            if let Some(key) = value
                .as_str()
                .filter(|k| p.options.iter().any(|o| o.key == *k && o.enabled))
            {
                f(m, key, cx);
            }
        });
        self
    }

    /// The chosen keys of a multiple choice.
    pub fn on_change_multi(
        mut self,
        f: impl Fn(&mut M, &[String], &mut Cx<'_, M>) + Send + 'static,
    ) -> Self {
        self.slot.on(move |m, node, event, cx| {
            let (EventKind::Change { value, .. }, Kind::Choice(p)) = (&event.kind, &node.kind)
            else {
                return;
            };
            if let super::event::Value::List(keys) = value {
                let known: Vec<String> = keys
                    .iter()
                    .filter(|k| p.options.iter().any(|o| o.key == **k && o.enabled))
                    .cloned()
                    .collect();
                f(m, &known, cx);
            }
        });
        self
    }
}

node_ref!(
    /// On / off.
    ToggleRef,
    Toggle,
    ToggleProps
);

impl<M: 'static> ToggleRef<'_, M> {
    /// Drawn as a switch.
    pub fn switch(mut self) -> Self {
        self.props().widget = ToggleWidget::Switch;
        self
    }

    pub fn on_change(mut self, f: impl Fn(&mut M, bool, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Change { value, .. } = &event.kind {
                if let Some(on) = value.as_bool() {
                    f(m, on, cx);
                }
            }
        });
        self
    }
}

node_ref!(
    /// One line of text.
    TextRef,
    Text,
    TextProps
);

impl<M: 'static> TextRef<'_, M> {
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.props().placeholder = text.into();
        self
    }

    pub fn search(mut self) -> Self {
        self.props().input = TextInput::Search;
        self
    }

    /// A date, `"YYYY-MM-DD"`.
    pub fn date(mut self) -> Self {
        self.props().input = TextInput::Date;
        self
    }

    /// Tell the screen while the user types (after `debounce` ms of rest).
    pub fn live(mut self) -> Self {
        self.props().live = true;
        self
    }

    pub fn debounce(mut self, ms: u32) -> Self {
        self.props().debounce_ms = ms;
        self
    }

    pub fn on_change(mut self, f: impl Fn(&mut M, &str, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Change { value, .. } = &event.kind {
                if let Some(text) = value.as_str() {
                    f(m, text, cx);
                }
            }
        });
        self
    }
}

node_ref!(
    /// Several lines of text.
    TextAreaRef,
    TextArea,
    TextAreaProps
);

impl<M: 'static> TextAreaRef<'_, M> {
    /// A fixed-width face with a line gutter (data, code).
    pub fn mono(mut self) -> Self {
        self.props().mono = true;
        self
    }

    pub fn rows(mut self, rows: u32) -> Self {
        self.props().rows = rows;
        self
    }

    /// Remarks on lines (1-based).
    pub fn diagnostics(mut self, diagnostics: Vec<Diagnostic>) -> Self {
        self.props().diagnostics = diagnostics;
        self
    }

    /// Tell the screen after this many ms without typing (and when the
    /// field is left).
    pub fn debounce(mut self, ms: u32) -> Self {
        self.props().debounce_ms = ms;
        self
    }

    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.props().placeholder = text.into();
        self
    }

    pub fn on_change(mut self, f: impl Fn(&mut M, &str, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Change { value, .. } = &event.kind {
                if let Some(text) = value.as_str() {
                    f(m, text, cx);
                }
            }
        });
        self
    }
}

node_ref!(
    /// A button.
    ButtonRef,
    Button,
    ButtonProps
);

impl<M: 'static> ButtonRef<'_, M> {
    /// The main action of its group.
    pub fn primary(mut self) -> Self {
        self.props().style = ButtonStyle::Primary;
        self
    }

    /// Deletes or discards something.
    pub fn danger(mut self) -> Self {
        self.props().style = ButtonStyle::Danger;
        self
    }

    pub fn link(mut self) -> Self {
        self.props().style = ButtonStyle::Link;
        self
    }

    /// Without a frame.
    pub fn plain(mut self) -> Self {
        self.props().style = ButtonStyle::Plain;
        self
    }

    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.props().icon = icon.into();
        self
    }

    /// Ask this before the press counts.
    pub fn confirm(mut self, question: impl Into<String>) -> Self {
        self.props().confirm = question.into();
        self
    }

    /// A menu button: presses arrive at `on_item`.
    pub fn menu(mut self, items: Vec<Opt>) -> Self {
        self.props().menu = items;
        self
    }

    pub fn on_press(mut self, f: impl Fn(&mut M, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, node, event, cx| {
            if matches!(&event.kind, EventKind::Press { item } if item.is_empty()) && node.enabled {
                f(m, cx);
            }
        });
        self
    }

    pub fn on_item(mut self, f: impl Fn(&mut M, &str, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, node, event, cx| {
            let (EventKind::Press { item }, Kind::Button(p)) = (&event.kind, &node.kind) else {
                return;
            };
            // (only an item that is offered, of a menu that can be used)
            if node.enabled && p.menu.iter().any(|o| o.key == *item && o.enabled) {
                f(m, item, cx);
            }
        });
        self
    }
}

/// A file as it arrives: a token the shell resolves to the bytes.
#[derive(Clone, Copy, Debug)]
pub struct PickedFile<'e> {
    pub token: &'e str,
    pub name: &'e str,
    pub size: u64,
}

fn file_handler<M>(
    f: impl Fn(&mut M, &PickedFile<'_>, &mut Cx<'_, M>) + Send + 'static,
) -> impl Fn(&mut M, &Node, &UiEvent, &mut Cx<'_, M>) + Send + 'static {
    move |m, _, event, cx| {
        if let EventKind::File { token, name, size } = &event.kind {
            f(
                m,
                &PickedFile {
                    token,
                    name,
                    size: *size,
                },
                cx,
            );
        }
    }
}

node_ref!(
    /// A button that takes files.
    FilePickRef,
    FilePick,
    FilePickProps
);

impl<M: 'static> FilePickRef<'_, M> {
    /// File kinds taken (`".ldt"`, `"image/*"`).
    pub fn accept(mut self, kinds: &[&str]) -> Self {
        self.props().accept = kinds.iter().map(|k| k.to_string()).collect();
        self
    }

    pub fn multiple(mut self) -> Self {
        self.props().multiple = true;
        self
    }

    pub fn photos(mut self) -> Self {
        self.props().source = FileSource::Photos;
        self
    }

    pub fn camera(mut self) -> Self {
        self.props().source = FileSource::Camera;
        self
    }

    pub fn on_file(
        mut self,
        f: impl Fn(&mut M, &PickedFile<'_>, &mut Cx<'_, M>) + Send + 'static,
    ) -> Self {
        self.slot.on(file_handler(f));
        self
    }
}

node_ref!(
    /// Text.
    LabelRef,
    Label,
    LabelProps
);
nameable!(LabelRef);

node_ref!(
    /// A named result.
    ValueRef,
    Value,
    ValueProps
);

impl<M> ValueRef<'_, M> {
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.props().unit = unit.into();
        self
    }

    /// A line under the value.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.props().detail = detail.into();
        self
    }

    /// As a tile.
    pub fn card(mut self) -> Self {
        self.props().style = ValueStyle::Card;
        self
    }

    /// As a headline number.
    pub fn big(mut self) -> Self {
        self.props().style = ValueStyle::Big;
        self
    }
}

node_ref!(
    /// A boxed remark.
    NoticeRef,
    Notice,
    NoticeProps
);

impl<M: 'static> NoticeRef<'_, M> {
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.slot.node().label = title.into();
        self
    }

    /// A button in the notice; presses arrive at `on_action` with its id.
    pub fn action(mut self, action: Action) -> Self {
        self.props().actions.push(action);
        self
    }

    pub fn on_action(mut self, f: impl Fn(&mut M, &str, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Press { item } = &event.kind {
                f(m, item, cx);
            }
        });
        self
    }
}

node_ref!(
    /// Work under way.
    ProgressRef,
    Progress,
    ProgressProps
);

impl<M: 'static> ProgressRef<'_, M> {
    /// How far (0–1).
    pub fn fraction(mut self, fraction: f32) -> Self {
        self.props().fraction = Some(fraction.clamp(0.0, 1.0));
        self
    }

    /// With a way to stop it (`on_cancel`).
    pub fn on_cancel(mut self, f: impl Fn(&mut M, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.props().cancellable = true;
        self.slot.on(move |m, _, event, cx| {
            if matches!(event.kind, EventKind::Press { .. }) {
                f(m, cx);
            }
        });
        self
    }
}

node_ref!(
    /// Rows and columns.
    TableRef,
    Table,
    TableProps
);

impl<M: 'static> TableRef<'_, M> {
    /// Shown while there are no rows.
    pub fn empty(mut self, text: impl Into<String>) -> Self {
        self.props().empty = text.into();
        self
    }

    /// Sorted by this column (the screen sorts; `on_sort` asks for it).
    pub fn sorted(mut self, column: &str, descending: bool) -> Self {
        let p = self.props();
        p.sort = column.to_string();
        p.descending = descending;
        self
    }

    /// Rows can be picked; `selection` = the picked rows' keys.
    pub fn selection(mut self, selection: Vec<String>) -> Self {
        let p = self.props();
        p.selectable = true;
        p.selection = selection;
        self
    }

    pub fn on_select(
        mut self,
        f: impl Fn(&mut M, &[String], &mut Cx<'_, M>) + Send + 'static,
    ) -> Self {
        self.props().selectable = true;
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Select { keys } = &event.kind {
                f(m, keys, cx);
            }
        });
        self
    }

    /// A header was pressed: column key, descending.
    pub fn on_sort(
        mut self,
        f: impl Fn(&mut M, &str, bool, &mut Cx<'_, M>) + Send + 'static,
    ) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Sort { column, descending } = &event.kind {
                f(m, column, *descending, cx);
            }
        });
        self
    }

    /// A cell of an editable column was changed: row key, column key, what
    /// was typed.
    pub fn on_cell(
        mut self,
        f: impl Fn(&mut M, &str, &str, &super::event::Value, &mut Cx<'_, M>) + Send + 'static,
    ) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Cell { row, column, value } = &event.kind {
                f(m, row, column, value, cx);
            }
        });
        self
    }
}

node_ref!(
    /// A tile to press.
    CardRef,
    Card,
    CardProps
);

impl<M: 'static> CardRef<'_, M> {
    /// A picture over the text: an SVG resource (made with `ui.resource`).
    pub fn picture(mut self, svg: ResRef) -> Self {
        self.props().picture = Some(svg);
        self.props().picture_kind = BaseKind::Svg;
        self
    }

    /// A picture over the text: a PNG / JPEG resource.
    pub fn photo(mut self, file: ResRef) -> Self {
        self.props().picture = Some(file);
        self.props().picture_kind = BaseKind::Image;
        self
    }

    pub fn subtitle(mut self, text: impl Into<String>) -> Self {
        self.props().subtitle = text.into();
        self
    }

    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.props().icon = icon.into();
        self
    }

    pub fn badge(mut self, badge: impl Into<String>) -> Self {
        self.props().badge = badge.into();
        self
    }

    /// A menu on the card; presses arrive at `on_item`.
    pub fn menu(mut self, items: Vec<Opt>) -> Self {
        self.props().menu = items;
        self
    }

    pub fn on_press(mut self, f: impl Fn(&mut M, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if matches!(&event.kind, EventKind::Press { item } if item.is_empty()) {
                f(m, cx);
            }
        });
        self
    }

    pub fn on_item(mut self, f: impl Fn(&mut M, &str, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Press { item } = &event.kind {
                if !item.is_empty() {
                    f(m, item, cx);
                }
            }
        });
        self
    }
}

node_ref!(
    /// A file to preview, save or share.
    DocumentRef,
    Document,
    DocumentProps
);

/// A pointer on a graphic's empty space, in world coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    pub phase: PointerPhase,
    pub x: f64,
    pub y: f64,
    /// Pixels per world unit at that moment.
    pub px_per_unit: f64,
    pub button: u8,
    /// Bit 0 shift, 1 ctrl / cmd, 2 alt.
    pub mods: u8,
}

/// A handle of a graphic grabbed, moved, let go or tapped.
#[derive(Clone, Copy, Debug)]
pub struct Grab<'e> {
    pub handle: &'e str,
    pub phase: PointerPhase,
    pub x: f64,
    pub y: f64,
}

node_ref!(
    /// A picture with an overlay.
    GraphicRef,
    Graphic,
    GraphicProps
);

impl<M: 'static> GraphicRef<'_, M> {
    /// The SVG that fills the world.
    pub fn base(mut self, svg: ResRef) -> Self {
        let p = self.props();
        p.base = Some(svg);
        p.base_kind = BaseKind::Svg;
        self
    }

    /// The picture (PNG, JPEG, RGBA) that fills the world.
    pub fn image(mut self, picture: ResRef) -> Self {
        let p = self.props();
        p.base = Some(picture);
        p.base_kind = BaseKind::Image;
        self
    }

    /// What is drawn over the base, in order.
    pub fn overlay(mut self, ops: Vec<DrawOp>) -> Self {
        self.props().overlay = ops;
        self
    }

    /// Wheel / pinch zooms, a drag pans.
    pub fn zoom(mut self) -> Self {
        self.props().camera = Camera::Zoom;
        self
    }

    /// The plain wheel zooms too (for a diagram that is the main thing of
    /// its page; else the wheel scrolls the page).
    pub fn wheel_zoom(mut self) -> Self {
        let p = self.props();
        if p.camera == Camera::None {
            p.camera = Camera::Zoom;
        }
        p.wheel = true;
        self
    }

    /// As `zoom`, and the screen is told where the camera stands
    /// (`on_camera`).
    pub fn pan_zoom(mut self) -> Self {
        self.props().camera = Camera::PanZoom;
        self
    }

    /// Which pointer input on empty space goes to the screen
    /// (`on_pointer`) and not to the camera.
    pub fn claims(mut self, claims: Claims) -> Self {
        self.props().claims = claims;
        self
    }

    pub fn cursor(mut self, cursor: &str) -> Self {
        self.props().cursor = cursor.to_string();
        self
    }

    /// What the picture shows, for screen readers.
    pub fn alt(mut self, text: impl Into<String>) -> Self {
        self.props().alt = text.into();
        self
    }

    /// Height in points to aim for.
    pub fn height(mut self, points: f32) -> Self {
        self.props().height = points;
        self
    }

    pub fn on_pointer(
        mut self,
        f: impl Fn(&mut M, &Pointer, &mut Cx<'_, M>) + Send + 'static,
    ) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Pointer {
                phase,
                x,
                y,
                px_per_unit,
                button,
                mods,
            } = &event.kind
            {
                f(
                    m,
                    &Pointer {
                        phase: *phase,
                        x: *x,
                        y: *y,
                        px_per_unit: *px_per_unit,
                        button: *button,
                        mods: *mods,
                    },
                    cx,
                );
            }
        });
        self
    }

    pub fn on_handle(
        mut self,
        f: impl Fn(&mut M, &Grab<'_>, &mut Cx<'_, M>) + Send + 'static,
    ) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Handle {
                handle,
                phase,
                x,
                y,
            } = &event.kind
            {
                f(
                    m,
                    &Grab {
                        handle,
                        phase: *phase,
                        x: *x,
                        y: *y,
                    },
                    cx,
                );
            }
        });
        self
    }

    /// The visible world rect and pixels per unit after a pan or zoom.
    pub fn on_camera(
        mut self,
        f: impl Fn(&mut M, [f64; 4], f64, &mut Cx<'_, M>) + Send + 'static,
    ) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Camera { world, px_per_unit } = &event.kind {
                f(m, *world, *px_per_unit, cx);
            }
        });
        self
    }
}

node_ref!(
    /// A view drawn by its own engine.
    ViewportRef,
    Viewport,
    ViewportProps
);

impl<M> ViewportRef<'_, M> {
    /// Drawn over the engine's picture, in its pixel space.
    pub fn overlay(mut self, ops: Vec<DrawOp>) -> Self {
        self.props().overlay = ops;
        self
    }
}

node_ref!(
    /// A dialog over the screen.
    DialogRef,
    Dialog,
    DialogProps
);

impl<M: 'static> DialogRef<'_, M> {
    /// In the middle of the screen, the rest dimmed.
    pub fn modal(mut self) -> Self {
        self.props().presentation = Presentation::Modal;
        self
    }

    /// A small panel next to what opened it.
    pub fn popover(mut self) -> Self {
        self.props().presentation = Presentation::Popover;
        self
    }

    /// Cannot be closed by tapping outside or Escape.
    pub fn pinned(mut self) -> Self {
        self.props().dismissable = false;
        self
    }

    /// A button at the dialog's foot; presses arrive at `on_action`.
    pub fn action(mut self, action: Action) -> Self {
        self.props().actions.push(action);
        self
    }

    pub fn on_action(mut self, f: impl Fn(&mut M, &str, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if let EventKind::Press { item } = &event.kind {
                f(m, item, cx);
            }
        });
        self
    }

    /// The user closed it: take it out of the tree.
    pub fn on_dismiss(mut self, f: impl Fn(&mut M, &mut Cx<'_, M>) + Send + 'static) -> Self {
        self.slot.on(move |m, _, event, cx| {
            if matches!(event.kind, EventKind::Dismiss) {
                f(m, cx);
            }
        });
        self
    }
}
