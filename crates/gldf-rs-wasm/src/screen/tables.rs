//! The `table` node on the web.
//!
//! The table's elements are made when its shape is another (columns, the
//! rows' keys); what the cells say is then written into them in place. So a
//! cell that is being typed in stays the same element whatever the screen
//! answers, and a large table (an intensity table of 73 × 24 cells) is not
//! built anew for every number. Cells of an editable column are fields: what
//! is typed goes to the screen when the field is left or Enter is pressed.

use std::fmt::Write as _;

use gldf_rs_app::ui::node::*;
use gldf_rs_app::ui::{EventKind, Value};
use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

use super::graphics::esc;
use super::{Cell, Renderer};

fn align_class(a: Align) -> &'static str {
    match a {
        Align::Start => "",
        Align::Center => "ui-center",
        Align::End => "ui-end",
    }
}

fn tone_class(t: Tone) -> &'static str {
    match t {
        Tone::Normal => "",
        Tone::Muted => "ui-tone-muted",
        Tone::Accent => "ui-tone-accent",
        Tone::Good => "ui-tone-good",
        Tone::Warning => "ui-tone-warning",
        Tone::Error => "ui-tone-error",
    }
}

fn row_class(t: &TableProps, row: &Row) -> String {
    let mut class = tone_class(row.tone).to_string();
    if t.selection.contains(&row.key) {
        class.push_str(" on");
    }
    class
}

fn sort_mark(t: &TableProps, column: &Column) -> &'static str {
    if t.sort != column.key {
        ""
    } else if t.descending {
        " ▼"
    } else {
        " ▲"
    }
}

/// `aria-sort` of a column's head.
fn sort_word(t: &TableProps, column: &Column) -> &'static str {
    if t.sort != column.key {
        "none"
    } else if t.descending {
        "descending"
    } else {
        "ascending"
    }
}

/// The table's elements with what the node says now.
fn markup(t: &TableProps) -> String {
    // (columns without names: a list of pairs, no header row)
    let named = t.columns.iter().any(|c| !c.title.is_empty() || c.sortable);
    let mut out = String::from(if named {
        "<thead><tr>"
    } else {
        "<thead hidden><tr>"
    });
    for c in &t.columns {
        let _ = write!(out, "<th class=\"{}\"", align_class(c.align));
        if c.sortable {
            let _ = write!(
                out,
                " data-part=\"sort\" data-key=\"{}\" aria-sort=\"{}\"",
                esc(&c.key),
                sort_word(t, c)
            );
        }
        let _ = write!(
            out,
            ">{}<span class=\"ui-sort-mark\">{}</span></th>",
            esc(&c.title),
            sort_mark(t, c)
        );
    }
    out.push_str("</tr></thead><tbody>");
    if t.rows.is_empty() {
        let _ = write!(
            out,
            "<tr class=\"ui-empty-row\"><td colspan=\"{}\">{}</td></tr>",
            t.columns.len().max(1),
            esc(&t.empty)
        );
    }
    for row in &t.rows {
        let _ = write!(
            out,
            "<tr class=\"{}\" data-key=\"{}\"",
            row_class(t, row),
            esc(&row.key)
        );
        if t.selectable {
            out.push_str(" data-part=\"row\"");
        }
        out.push('>');
        // what a row is called: its first cell (for the fields' names)
        let name = row.cells.first().map(String::as_str).unwrap_or_default();
        for (i, text) in row.cells.iter().enumerate() {
            let column = t.columns.get(i);
            let align = align_class(column.map(|c| c.align).unwrap_or_default());
            match column.filter(|c| c.editable) {
                Some(c) => {
                    let _ = write!(
                        out,
                        "<td class=\"{align} ui-cell-edit\"><input class=\"ui-cell\" type=\"text\" data-part=\"cell\" data-key=\"{}\" value=\"{}\" inputmode=\"{}\" autocomplete=\"off\" spellcheck=\"false\" aria-label=\"{}, {}\"></td>",
                        esc(&c.key),
                        esc(text),
                        if c.numeric { "decimal" } else { "text" },
                        esc(&c.title),
                        esc(name)
                    );
                }
                None => {
                    let _ = write!(out, "<td class=\"{align}\">{}</td>", esc(text));
                }
            }
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody>");
    out
}

/// Write what the node says into the elements that are there (the shape is
/// the same): cells, the rows' looks, the sort marks. The field the user is
/// in is left alone.
fn patch(table: &web_sys::Element, t: &TableProps) {
    let active = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.active_element());
    if let Ok(marks) = table.query_selector_all("thead .ui-sort-mark") {
        for (i, c) in t.columns.iter().enumerate() {
            if let Some(mark) = marks.item(i as u32) {
                let text = sort_mark(t, c);
                if mark.text_content().as_deref() != Some(text) {
                    mark.set_text_content(Some(text));
                    if let (true, Some(head)) = (c.sortable, mark.parent_element()) {
                        let _ = head.set_attribute("aria-sort", sort_word(t, c));
                    }
                }
            }
        }
    }
    let Ok(Some(body)) = table.query_selector("tbody") else {
        return;
    };
    let rows = body.children();
    for (i, row) in t.rows.iter().enumerate() {
        let Some(tr) = rows.item(i as u32) else {
            return;
        };
        // (another shape is on its way: the elements are made anew then)
        if tr.get_attribute("data-key").as_deref() != Some(row.key.as_str()) {
            return;
        }
        let class = row_class(t, row);
        if tr.class_name() != class {
            tr.set_class_name(&class);
        }
        let cells = tr.children();
        for (j, text) in row.cells.iter().enumerate() {
            let Some(td) = cells.item(j as u32) else {
                break;
            };
            match td.first_element_child() {
                Some(field) if field.class_list().contains("ui-cell") => {
                    if active.as_ref() == Some(&field) {
                        continue;
                    }
                    if let Some(input) = field.dyn_ref::<web_sys::HtmlInputElement>() {
                        if input.value() != *text {
                            input.set_value(text);
                        }
                    }
                }
                _ => {
                    if td.text_content().as_deref() != Some(text.as_str()) {
                        td.set_text_content(Some(text));
                    }
                }
            }
        }
    }
}

/// The node's view.
pub(crate) fn view(_r: &Renderer, cell: &Cell) -> AnyView {
    let node = cell.node.clone();
    let table = NodeRef::<html::Table>::new();
    // what the elements are made for
    let shape = Memo::new({
        let node = node.clone();
        move |_| {
            node.with(|n| match &n.kind {
                Kind::Table(t) => (
                    t.columns.clone(),
                    t.rows.iter().map(|r| r.key.clone()).collect::<Vec<_>>(),
                    t.selectable,
                    t.empty.clone(),
                ),
                _ => Default::default(),
            })
        }
    });
    let elements = {
        let node = node.clone();
        move || {
            shape.track();
            node.with_untracked(|n| match &n.kind {
                Kind::Table(t) => markup(t),
                _ => String::new(),
            })
        }
    };
    Effect::new({
        let node = node.clone();
        move |_| {
            let Some(el) = table.get() else {
                return;
            };
            node.with(|n| {
                if let Kind::Table(t) = &n.kind {
                    patch(&el, t);
                }
            });
        }
    });
    let class = move || {
        let (columns, _, selectable, _) = shape.get();
        let mut class = String::from("ui-grid-table");
        if selectable {
            class.push_str(" ui-pick");
        }
        if columns.iter().any(|c| c.editable) {
            class.push_str(" ui-edit");
        }
        class
    };
    view! { <table node_ref=table class=class inner_html=elements></table> }.into_any()
}

/// The row and column of a cell's field.
fn place(field: &web_sys::Element) -> Option<(String, String)> {
    let row = field
        .closest("tr")
        .ok()
        .flatten()?
        .get_attribute("data-key")?;
    Some((row, field.get_attribute("data-key")?))
}

/// What the node says the cell holds.
fn said(node: &Node, row: &str, column: &str) -> Option<String> {
    let Kind::Table(t) = &node.kind else {
        return None;
    };
    let j = t.columns.iter().position(|c| c.key == column)?;
    t.rows.iter().find(|r| r.key == row)?.cells.get(j).cloned()
}

/// A cell's field was left (or Enter was pressed) with another text in it:
/// the screen is told, and the field then shows what the screen made of it
/// (its own way of writing the number, or what was there when it took
/// nothing).
pub(crate) fn committed(r: &Renderer, id: &str, field: &web_sys::Element) {
    let (Some((row, column)), Some(input)) =
        (place(field), field.dyn_ref::<web_sys::HtmlInputElement>())
    else {
        return;
    };
    r.send(
        id,
        EventKind::Cell {
            row: row.clone(),
            column: column.clone(),
            value: Value::Text(input.value()),
        },
    );
    if let Some(text) = r.node(id).and_then(|n| said(&n, &row, &column)) {
        input.set_value(&text);
    }
}

/// A cell's field was entered: its text is selected, typing replaces it.
pub(crate) fn entered(field: &web_sys::Element) {
    if let Some(input) = field.dyn_ref::<web_sys::HtmlInputElement>() {
        input.select();
    }
}

/// A key in a cell's field: Enter and the arrows up / down go to the cell
/// below / above (what was typed is taken as the field is left), Escape
/// puts back what the screen said. True when the key was the table's.
pub(crate) fn key(
    r: &Renderer,
    id: &str,
    field: &web_sys::Element,
    key: &str,
    shift: bool,
) -> bool {
    let step: i32 = match key {
        "Enter" if shift => -1,
        "Enter" | "ArrowDown" => 1,
        "ArrowUp" => -1,
        "Escape" => {
            if let (Some((row, column)), Some(input)) =
                (place(field), field.dyn_ref::<web_sys::HtmlInputElement>())
            {
                if let Some(text) = r.node(id).and_then(|n| said(&n, &row, &column)) {
                    input.set_value(&text);
                }
                let _ = input.blur();
            }
            return true;
        }
        _ => return false,
    };
    let Some((_, column)) = place(field) else {
        return false;
    };
    let Ok(Some(tr)) = field.closest("tr") else {
        return false;
    };
    let next = if step > 0 {
        tr.next_element_sibling()
    } else {
        tr.previous_element_sibling()
    };
    let target = next.and_then(|tr| {
        // the same column's field in that row
        let fields = tr.query_selector_all("input.ui-cell").ok()?;
        (0..fields.length())
            .filter_map(|i| fields.item(i))
            .filter_map(|n| n.dyn_into::<web_sys::HtmlElement>().ok())
            .find(|f| f.get_attribute("data-key").as_deref() == Some(column.as_str()))
    });
    match target {
        // (leaving the field tells the screen: the browser's `change`)
        Some(next) => {
            let _ = next.focus();
        }
        // the last row: Enter takes what was typed and stays
        None if key == "Enter" => {
            if let Some(input) = field.dyn_ref::<web_sys::HtmlInputElement>() {
                let _ = input.blur();
                let _ = input.focus();
            }
        }
        None => {}
    }
    true
}
