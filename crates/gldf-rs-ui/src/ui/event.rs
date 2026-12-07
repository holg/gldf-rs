//! What a renderer tells the screen: a control changed, a button was
//! pressed, a pointer moved over a graphic.

use serde::{Deserialize, Serialize};

use super::node::NodeId;

/// A control's value on the wire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Bool(bool),
    Num(f64),
    Text(String),
    List(Vec<String>),
}

impl Value {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// A number, also from what was typed (`"3,5"` and `"3.5"` both read).
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Num(v) => Some(*v),
            Value::Text(s) => parse_number(s),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }
}

/// A number as people type it: decimal comma or point, spaces and a
/// trailing unit ignored.
pub fn parse_number(text: &str) -> Option<f64> {
    let t: String = text
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{a0}' && *c != '\u{202f}')
        .collect();
    // the number at the start ("3,5m" → 3.5)
    let end = t
        .char_indices()
        .find(|(i, c)| {
            !(c.is_ascii_digit()
                || matches!(c, '.' | ',' | 'e' | 'E')
                || ((*c == '-' || *c == '+') && (*i == 0 || t[..*i].ends_with(['e', 'E']))))
        })
        .map_or(t.len(), |(i, _)| i);
    let num = &t[..end];
    if num.is_empty() {
        return None;
    }
    let normal = if num.contains(',') && num.contains('.') {
        // "1.234,5" or "1,234.5": the last sign is the decimal one
        let dec = num.rfind([',', '.']).unwrap();
        let (int, frac) = num.split_at(dec);
        format!("{}.{}", int.replace([',', '.'], ""), &frac[1..])
    } else {
        num.replace(',', ".")
    };
    normal.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// While the user is still at it, or done.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Typing, dragging a slider: more will follow.
    Live,
    #[default]
    Commit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerPhase {
    Down,
    Move,
    Up,
    #[default]
    Tap,
    DoubleTap,
    Cancel,
}

/// One event, addressed to a node. `seq` counts the renderer's events;
/// every patch says which it has seen (`ack`), so a control knows when the
/// tree has caught up with what the user did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UiEvent {
    #[serde(default)]
    pub seq: u64,
    pub node: NodeId,
    #[serde(flatten)]
    pub kind: EventKind,
}

impl UiEvent {
    pub fn new(node: impl Into<NodeId>, kind: EventKind) -> Self {
        Self {
            seq: 0,
            node: node.into(),
            kind,
        }
    }

    pub fn change(node: impl Into<NodeId>, value: Value) -> Self {
        Self::new(
            node,
            EventKind::Change {
                value,
                phase: Phase::Commit,
            },
        )
    }

    pub fn press(node: impl Into<NodeId>) -> Self {
        Self::new(
            node,
            EventKind::Press {
                item: String::new(),
            },
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "e", rename_all = "snake_case")]
pub enum EventKind {
    /// A control's new value.
    Change {
        value: Value,
        #[serde(default)]
        phase: Phase,
    },
    /// A button, a card, a toolbar action or a menu item (`item` = its key).
    Press {
        #[serde(default)]
        item: String,
    },
    /// A section the screen owns was folded or unfolded.
    Open { open: bool },
    /// Table rows picked.
    Select { keys: Vec<String> },
    /// A table header was pressed.
    Sort { column: String, descending: bool },
    /// A table cell was edited.
    Cell {
        row: String,
        column: String,
        value: Value,
    },
    /// A pointer on a graphic's empty space, in world coordinates.
    Pointer {
        #[serde(default)]
        phase: PointerPhase,
        x: f64,
        y: f64,
        /// Pixels per world unit at that moment ("within 14 px" tests).
        #[serde(default)]
        px_per_unit: f64,
        #[serde(default)]
        button: u8,
        /// Bit 0 shift, 1 ctrl / cmd, 2 alt.
        #[serde(default)]
        mods: u8,
    },
    /// A handle of a graphic was grabbed, moved, let go or tapped.
    Handle {
        handle: String,
        #[serde(default)]
        phase: PointerPhase,
        x: f64,
        y: f64,
    },
    /// A graphic's camera after a pan or zoom: the visible world rect.
    Camera { world: [f64; 4], px_per_unit: f64 },
    /// A file was picked or dropped; the shell resolves `token` to bytes.
    File {
        token: String,
        name: String,
        #[serde(default)]
        size: u64,
    },
    /// A dialog was closed by the user.
    Dismiss,
    /// Data from the host for the screen itself: a viewport's status, the
    /// answer to an effect (`name` says what).
    Data {
        name: String,
        #[serde(default)]
        data: serde_json::Value,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_typed() {
        assert_eq!(parse_number("3.5"), Some(3.5));
        assert_eq!(parse_number("3,5"), Some(3.5));
        assert_eq!(parse_number(" 2,80 m"), Some(2.8));
        assert_eq!(parse_number("1.234,5"), Some(1234.5));
        assert_eq!(parse_number("1,234.5"), Some(1234.5));
        assert_eq!(parse_number("-0,5"), Some(-0.5));
        assert_eq!(parse_number("1e3"), Some(1000.0));
        assert_eq!(parse_number("m"), None);
        assert_eq!(parse_number(""), None);
    }

    #[test]
    fn events_on_the_wire() {
        let e: UiEvent = serde_json::from_str(
            r#"{"seq":7,"node":"a/b","e":"change","value":3.5,"phase":"live"}"#,
        )
        .unwrap();
        assert_eq!(e.seq, 7);
        assert!(
            matches!(e.kind, EventKind::Change { value: Value::Num(v), phase: Phase::Live } if v == 3.5)
        );
        let e: UiEvent = serde_json::from_str(r#"{"node":"go","e":"press"}"#).unwrap();
        assert!(matches!(e.kind, EventKind::Press { ref item } if item.is_empty()));
        let e: UiEvent =
            serde_json::from_str(r#"{"node":"t","e":"change","value":"3,5"}"#).unwrap();
        assert!(matches!(&e.kind, EventKind::Change { value, .. } if value.as_f64() == Some(3.5)));
        let back = serde_json::to_string(&UiEvent::change("x", Value::Bool(true))).unwrap();
        assert_eq!(
            back,
            r#"{"seq":0,"node":"x","e":"change","value":true,"phase":"commit"}"#
        );
    }
}
