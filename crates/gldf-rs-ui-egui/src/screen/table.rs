//! The `table` node in egui. A table that only shows is a grid that sizes
//! itself; one with cells to edit has fixed columns, draws only the rows in
//! sight (an intensity table has 73 of 24 values) and a field per cell.

use egui::RichText;
use gldf_rs_ui::ui::node::*;
use gldf_rs_ui::ui::{EventKind, UiEvent, Value};

use super::{tone_color, Draft, Walk};

/// The id of a cell's field (focus is asked for by it).
fn field_id(node: &Node, row: &str, column: &str) -> egui::Id {
    egui::Id::unique(("cell", node.id.as_str(), row, column))
}

impl Walk<'_> {
    pub(super) fn table(&mut self, ui: &mut egui::Ui, node: &Node, p: &TableProps) {
        if p.columns.iter().any(|c| c.editable) && !p.rows.is_empty() {
            self.table_to_edit(ui, node, p);
        } else {
            self.table_to_read(ui, node, p);
        }
    }

    fn table_to_read(&mut self, ui: &mut egui::Ui, node: &Node, p: &TableProps) {
        let align = |i: usize| match p.columns.get(i).map(|c| c.align) {
            Some(Align::End) => egui::Layout::right_to_left(egui::Align::Center),
            Some(Align::Center) => {
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight)
            }
            _ => egui::Layout::left_to_right(egui::Align::Center),
        };
        // (columns without names: a list of pairs, no header row)
        let named = p.columns.iter().any(|c| !c.title.is_empty() || c.sortable);
        egui::Grid::new("table")
            .striped(true)
            .spacing(egui::vec2(14.0, 3.0))
            .show(ui, |ui| {
                for (i, column) in p.columns.iter().enumerate().filter(|_| named) {
                    ui.with_layout(align(i), |ui| {
                        let sorted = p.sort == column.key;
                        let mark = if !sorted {
                            ""
                        } else if p.descending {
                            " ▼"
                        } else {
                            " ▲"
                        };
                        let title = RichText::new(format!("{}{mark}", column.title))
                            .small()
                            .weak();
                        if column.sortable {
                            if ui.add(egui::Button::new(title).frame(false)).clicked() {
                                self.events.push(UiEvent::new(
                                    &node.id,
                                    EventKind::Sort {
                                        column: column.key.clone(),
                                        descending: sorted && !p.descending,
                                    },
                                ));
                            }
                        } else {
                            ui.label(title);
                        }
                    });
                }
                if named {
                    ui.end_row();
                }
                if p.rows.is_empty() && !p.empty.is_empty() {
                    ui.weak(&p.empty);
                    ui.end_row();
                }
                for row in &p.rows {
                    let picked = p.selection.contains(&row.key);
                    let color = tone_color(ui, row.tone);
                    for (i, cell) in row.cells.iter().enumerate() {
                        ui.with_layout(align(i), |ui| {
                            let mut text = RichText::new(cell);
                            if let Some(color) = color {
                                text = text.color(color);
                            }
                            if p.selectable {
                                if ui.add(egui::Button::selectable(picked, text)).clicked() {
                                    self.events.push(UiEvent::new(
                                        &node.id,
                                        EventKind::Select {
                                            keys: vec![row.key.clone()],
                                        },
                                    ));
                                }
                            } else {
                                ui.label(text);
                            }
                        });
                    }
                    ui.end_row();
                }
            });
    }

    fn table_to_edit(&mut self, ui: &mut egui::Ui, node: &Node, p: &TableProps) {
        let width = |c: &Column| {
            if !c.editable {
                76.0
            } else if c.numeric {
                58.0
            } else {
                150.0
            }
        };
        let row_height = ui.spacing().interact_size.y.max(20.0);
        let gap = 4.0;
        let total: f32 = p.columns.iter().map(|c| width(c) + gap).sum();
        // one line of the table: a cell of fixed width per column
        let line = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui, usize, &Column)| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (j, column) in p.columns.iter().enumerate() {
                    let layout = if column.align == Align::End {
                        egui::Layout::right_to_left(egui::Align::Center)
                    } else {
                        egui::Layout::left_to_right(egui::Align::Center)
                    };
                    ui.allocate_ui_with_layout(
                        egui::vec2(width(column), row_height),
                        layout,
                        |ui| {
                            ui.set_min_size(egui::vec2(width(column), row_height));
                            add(ui, j, column);
                        },
                    );
                }
            });
        };
        // many rows scroll in a box of their own, and only those in sight
        // are drawn; sideways the head goes with them
        let rows = p.rows.len();
        let mut area = egui::ScrollArea::both()
            .id_salt(("table", node.id.as_str()))
            .auto_shrink([true, true]);
        if rows > 12 {
            area = area.max_height(420.0);
        }
        area.show_rows(ui, row_height, rows + 1, |ui, range| {
            ui.set_min_width(total);
            for i in range {
                // the first line is the head
                let Some(row) = i.checked_sub(1).map(|r| &p.rows[r]) else {
                    line(ui, &mut |ui, _, column| {
                        ui.label(RichText::new(&column.title).small().strong());
                    });
                    continue;
                };
                let around = (i.checked_sub(2).map(|r| &p.rows[r]), p.rows.get(i));
                line(ui, &mut |ui, j, column| {
                    let text = row.cells.get(j).map_or("", String::as_str);
                    if column.editable {
                        self.cell(ui, node, row, around, column, text);
                    } else {
                        let mut label = RichText::new(text).strong();
                        if let Some(color) = tone_color(ui, row.tone) {
                            label = label.color(color);
                        }
                        ui.label(label);
                    }
                });
            }
        });
    }

    /// A cell's field: the node's text unless the user is typing in it; what
    /// was typed goes to the screen when the field is left (Enter and the
    /// arrows up / down leave it for the cell below / above).
    fn cell(
        &mut self,
        ui: &mut egui::Ui,
        node: &Node,
        row: &Row,
        (above, below): (Option<&Row>, Option<&Row>),
        column: &Column,
        text: &str,
    ) {
        let key = format!("{}\u{1f}{}\u{1f}{}", node.id, row.key, column.key);
        let mut draft = match self.drafts.get(&key) {
            Some(Draft::Text(typed)) => typed.clone(),
            _ => text.to_string(),
        };
        let align = if column.align == Align::End {
            egui::Align2::RIGHT_CENTER
        } else {
            egui::Align2::LEFT_CENTER
        };
        let response = ui.add(
            egui::TextEdit::singleline(&mut draft)
                .id(field_id(node, &row.key, &column.key))
                .desired_width(ui.available_width())
                .align(align),
        );
        // named by its column and its row (as the web names it)
        let name = format!(
            "{}, {}",
            column.title,
            row.cells.first().map_or("", String::as_str)
        );
        ui.ctx()
            .accesskit_node_builder(response.id, |n| n.set_label(name));
        if response.has_focus() {
            self.drafts.insert(key.clone(), Draft::Text(draft.clone()));
            // the arrows walk the column (the key is used up: the cell
            // that gets the focus must not walk on with it)
            let step = ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                    below
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                    above
                } else {
                    None
                }
            });
            if let Some(next) = step {
                ui.memory_mut(|m| m.request_focus(field_id(node, &next.key, &column.key)));
            }
        }
        if response.lost_focus() {
            self.drafts.remove(&key);
            if draft != text {
                self.events.push(UiEvent::new(
                    &node.id,
                    EventKind::Cell {
                        row: row.key.clone(),
                        column: column.key.clone(),
                        value: Value::Text(draft),
                    },
                ));
            }
            // Enter goes on to the cell below (and is used up with that)
            let enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            if let (true, Some(next)) = (enter, below) {
                ui.memory_mut(|m| m.request_focus(field_id(node, &next.key, &column.key)));
            }
        }
    }
}
