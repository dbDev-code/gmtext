//! Read-only CSV / TSV table preview, virtualized by row.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, ClipboardItem, Context, FocusHandle, Focusable, Hsla, InteractiveElement as _,
    IntoElement, ListAlignment, ListOffset, ListState, MouseButton, ParentElement, Render, Rgba,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::ThemeColor;
use gpui_component::scroll::ScrollableElement as _;
use unicode_width::UnicodeWidthStr;

use crate::actions::{CopySelection, SelectAll};
use crate::engine::{SearchOptions, TableData};
use crate::i18n::{Locale, strings};
use crate::ui::common::virtual_scrollbar::ProportionalListScrollHandle;
use crate::ui::styles::{UiStyleSpec, active_style_spec, eyebrow_label};

const ROW_H: f32 = 26.0;
const MIN_COL_CHARS: usize = 8;
const MAX_COL_CHARS: usize = 40;

#[derive(Debug, Clone, Copy)]
pub enum TableViewEvent {
    Copied(usize),
}

impl gpui::EventEmitter<TableViewEvent> for TableView {}

/// Zero-based `(row, col)` coordinate in a parsed CSV/TSV table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableCellCoord {
    pub row: usize,
    pub col: usize,
}

/// Rectangular anchor/head cell selection in [`TableView`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableSelection {
    pub anchor: TableCellCoord,
    pub head: TableCellCoord,
}

impl TableSelection {
    pub fn normalized(&self) -> (usize, usize, usize, usize) {
        (
            self.anchor.row.min(self.head.row),
            self.anchor.col.min(self.head.col),
            self.anchor.row.max(self.head.row),
            self.anchor.col.max(self.head.col),
        )
    }

    pub fn contains(&self, row: usize, col: usize) -> bool {
        let (r0, c0, r1, c1) = self.normalized();
        row >= r0 && row <= r1 && col >= c0 && col <= c1
    }

    pub fn contains_row(&self, row: usize) -> bool {
        let (r0, _, r1, _) = self.normalized();
        row >= r0 && row <= r1
    }
}

/// Formats `sel` as raw text for a single cell or tab/newline-separated TSV for a range.
pub fn format_selection_tsv(data: &TableData, sel: TableSelection) -> String {
    if data.rows.is_empty() || data.columns == 0 {
        return String::new();
    }
    let (r0, c0, r1, c1) = sel.normalized();
    if r0 >= data.rows.len() || c0 >= data.columns {
        return String::new();
    }
    let r1 = r1.min(data.rows.len() - 1);
    let c1 = c1.min(data.columns - 1);
    if r0 == r1 && c0 == c1 {
        return data.rows[r0].get(c0).cloned().unwrap_or_default();
    }

    let mut out = String::new();
    for (offset, row) in data.rows[r0..=r1].iter().enumerate() {
        if offset > 0 {
            out.push('\n');
        }
        for c in c0..=c1 {
            if c > c0 {
                out.push('\t');
            }
            let cell = row.get(c).map(String::as_str).unwrap_or_default();
            if cell.contains(['\n', '\r', '\t', '"']) {
                out.push('"');
                for ch in cell.chars() {
                    if ch == '"' {
                        out.push('"');
                    }
                    out.push(ch);
                }
                out.push('"');
            } else {
                out.push_str(cell);
            }
        }
    }
    out
}

/// Virtualized table for `.csv` and `.tsv` files within [`crate::engine::MAX_TABLE_BYTES`].
pub struct TableView {
    data: Arc<TableData>,
    list_state: ListState,
    focus_handle: FocusHandle,
    font_size: f32,
    locale: Locale,
    widths: Rc<[f32]>,
    selection: Option<TableSelection>,
    dragging: bool,
    dragging_rows: bool,
    search_regex: Option<regex::Regex>,
    active_search_row: Option<usize>,
}

impl Focusable for TableView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TableView {
    pub fn new(
        data: Arc<TableData>,
        font_size: f32,
        locale: Locale,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            data: Arc::new(TableData::default()),
            list_state: ListState::new(1, ListAlignment::Top, px(ROW_H)),
            focus_handle: cx.focus_handle(),
            font_size,
            locale,
            widths: Rc::from([]),
            selection: None,
            dragging: false,
            dragging_rows: false,
            search_regex: None,
            active_search_row: None,
        };
        view.set_data(data, cx);
        view
    }

    pub fn set_data(&mut self, data: Arc<TableData>, cx: &mut Context<Self>) {
        self.widths = column_widths(&data, self.font_size).into();
        self.list_state = ListState::new(data.rows.len().max(1), ListAlignment::Top, px(ROW_H));
        self.data = data;
        self.selection = None;
        self.dragging = false;
        self.dragging_rows = false;
        self.active_search_row = None;
        cx.notify();
    }

    /// Maps a 0-based physical document line to a 0-based CSV data row index.
    pub fn source_line_to_data_row(physical_line: usize, has_headers: bool) -> usize {
        if has_headers {
            physical_line.saturating_sub(1)
        } else {
            physical_line
        }
    }

    pub fn set_search_highlight(
        &mut self,
        query: &str,
        case_sensitive: bool,
        use_regex: bool,
        active_row: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.active_search_row = active_row;
        self.search_regex = if query.is_empty() {
            None
        } else {
            SearchOptions {
                query: query.to_string(),
                case_sensitive,
                use_regex,
            }
            .compile_line_regex()
            .ok()
            .flatten()
        };
        cx.notify();
    }

    pub fn scroll_to_row(&mut self, row_ix: usize, cx: &mut Context<Self>) {
        if self.data.rows.is_empty() {
            return;
        }
        let clamped = row_ix.min(self.data.rows.len() - 1);
        let vp_h = f32::from(self.list_state.viewport_bounds().size.height);
        let lead = if vp_h > ROW_H * 2.0 {
            ((vp_h * 0.35) / ROW_H).floor() as usize
        } else {
            4
        };
        self.list_state.scroll_to(ListOffset {
            item_ix: clamped.saturating_sub(lead),
            offset_in_item: px(0.),
        });
        cx.notify();
    }

    pub fn set_locale(&mut self, locale: Locale, cx: &mut Context<Self>) {
        self.locale = locale;
        cx.notify();
    }

    pub fn set_font_size(&mut self, font_size: f32, cx: &mut Context<Self>) {
        self.font_size = font_size;
        self.widths = column_widths(&self.data, font_size).into();
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        if self.data.rows.is_empty() || self.data.columns == 0 {
            return;
        }
        self.selection = Some(TableSelection {
            anchor: TableCellCoord { row: 0, col: 0 },
            head: TableCellCoord {
                row: self.data.rows.len() - 1,
                col: self.data.columns - 1,
            },
        });
        cx.notify();
    }

    pub fn copy_selection(&mut self, cx: &mut Context<Self>) {
        let Some(sel) = self.selection else {
            return;
        };
        let text = format_selection_tsv(&self.data, sel);
        if text.is_empty() {
            return;
        }
        let chars = text.chars().count();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        cx.emit(TableViewEvent::Copied(chars));
    }

    fn begin_cell_selection(
        &mut self,
        row: usize,
        col: usize,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        let coord = TableCellCoord { row, col };
        self.selection = Some(if shift {
            let anchor = self.selection.map_or(coord, |s| s.anchor);
            TableSelection {
                anchor,
                head: coord,
            }
        } else {
            TableSelection {
                anchor: coord,
                head: coord,
            }
        });
        self.dragging = true;
        self.dragging_rows = false;
        cx.notify();
    }

    fn extend_drag_to(&mut self, row: usize, col: usize, cx: &mut Context<Self>) {
        if !self.dragging {
            return;
        }
        let last_col = self.data.columns.saturating_sub(1);
        let target_col = if self.dragging_rows { last_col } else { col };
        if let Some(ref mut sel) = self.selection {
            let next_head = TableCellCoord {
                row,
                col: target_col,
            };
            if sel.head != next_head {
                sel.head = next_head;
                cx.notify();
            }
        }
    }

    fn begin_row_selection(
        &mut self,
        row: usize,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        let last_col = self.data.columns.saturating_sub(1);
        self.selection = Some(if shift {
            let anchor_row = self.selection.map_or(row, |s| s.anchor.row);
            let (a_col, h_col) = if row >= anchor_row {
                (0, last_col)
            } else {
                (last_col, 0)
            };
            TableSelection {
                anchor: TableCellCoord {
                    row: anchor_row,
                    col: a_col,
                },
                head: TableCellCoord { row, col: h_col },
            }
        } else {
            TableSelection {
                anchor: TableCellCoord { row, col: 0 },
                head: TableCellCoord { row, col: last_col },
            }
        });
        self.dragging = true;
        self.dragging_rows = true;
        cx.notify();
    }

    fn stop_dragging(&mut self) {
        self.dragging = false;
        self.dragging_rows = false;
    }
}

impl Render for TableView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = strings(self.locale);
        let colors = cx.theme().colors;
        let style = active_style_spec(cx);
        let mono_font = cx.theme().mono_font_family.clone();
        let data = Arc::clone(&self.data);
        if data.headers.is_empty() && data.rows.is_empty() {
            return div()
                .id("csv-table")
                .track_focus(&self.focus_handle)
                .key_context("TableView")
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(colors.background)
                .text_size(px(13.0))
                .text_color(colors.muted_foreground)
                .child(s.table_empty)
                .into_any_element();
        }

        let widths = Rc::clone(&self.widths);
        let selection = self.selection;
        let search_regex = self.search_regex.clone();
        let active_search_row = self.active_search_row;
        let cell_font = (self.font_size - 0.5).max(11.0);
        let row_num_digits = data.rows.len().max(1).ilog10() as usize + 1;
        let row_num_w = (16.0 + row_num_digits.max(3) as f32 * (cell_font * 0.62)).max(44.0);
        let total_width: f32 = (widths.iter().sum::<f32>() + row_num_w).max(1.0);
        let truncated = data.truncated_rows || data.truncated_columns;
        let view_entity = cx.entity().clone();

        let header = {
            let mut row = div()
                .w_full()
                .h(px(ROW_H))
                .flex_shrink_0()
                .flex()
                .bg(colors.muted.opacity(0.6))
                .border_b_1()
                .border_color(colors.border)
                .child(row_num_header_cell("#", row_num_w, &colors, cell_font));
            for (col, width) in widths.iter().enumerate() {
                let label = data
                    .headers
                    .get(col)
                    .map(String::as_str)
                    .unwrap_or_default();
                row = row.child(header_cell(
                    label, *width, &colors, cell_font, &style, &mono_font,
                ));
            }
            row
        };

        let list = gpui::list(self.list_state.clone(), move |row_ix, _window, cx| {
            let colors = cx.theme().colors;
            let is_dark = cx.theme().is_dark();
            let Some(row) = data.rows.get(row_ix) else {
                return div().into_any_element();
            };
            let row_selected = selection.is_some_and(|sel| sel.contains_row(row_ix));
            let mut line = div()
                .w_full()
                .h(px(ROW_H))
                .flex()
                .when(row_ix % 2 == 1, |d| d.bg(colors.muted.opacity(0.18)))
                .child(row_num_data_cell(
                    row_ix,
                    row_num_w,
                    row_selected,
                    &colors,
                    cell_font,
                    &view_entity,
                ));
            for (col, width) in widths.iter().enumerate() {
                let raw = row.get(col).map(String::as_str).unwrap_or_default();
                let is_selected = selection.is_some_and(|sel| sel.contains(row_ix, col));
                let is_head =
                    selection.is_some_and(|sel| sel.head.row == row_ix && sel.head.col == col);
                let is_match = search_regex.as_ref().is_some_and(|re| re.is_match(raw));
                let is_active_match = is_match && active_search_row == Some(row_ix);
                line = line.child(data_cell(
                    row_ix,
                    col,
                    raw,
                    *width,
                    is_selected,
                    is_head,
                    is_match,
                    is_active_match,
                    is_dark,
                    &colors,
                    cell_font,
                    &view_entity,
                ));
            }
            line.into_any_element()
        });

        div()
            .id("csv-table")
            .track_focus(&self.focus_handle)
            .key_context("TableView")
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.background)
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.stop_dragging()),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.stop_dragging()),
            )
            .on_action(cx.listener(|this, _: &CopySelection, _, cx| {
                this.copy_selection(cx);
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.select_all(cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        div()
                            .id("csv-table-scroll")
                            .size_full()
                            .overflow_x_scroll()
                            .child(
                                div()
                                    .min_w(px(total_width))
                                    .h_full()
                                    .flex()
                                    .flex_col()
                                    .child(header)
                                    .child(div().flex_1().min_h_0().child(list.size_full())),
                            ),
                    )
                    .vertical_scrollbar(&ProportionalListScrollHandle::new(
                        self.list_state.clone(),
                        self.data.rows.len(),
                        ROW_H,
                    )),
            )
            .when(truncated, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .px_3()
                        .py_1()
                        .text_size(px(11.5))
                        .text_color(colors.muted_foreground)
                        .border_t_1()
                        .border_color(colors.border)
                        .child(SharedString::from(s.table_truncated)),
                )
            })
            .into_any_element()
    }
}

fn row_num_header_cell(text: &str, width: f32, colors: &ThemeColor, font_size: f32) -> AnyElement {
    div()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .px_2()
        .flex()
        .items_center()
        .justify_end()
        .border_r_1()
        .border_color(colors.border.opacity(0.45))
        .text_size(px((font_size - 1.0).max(10.5)))
        .text_color(colors.muted_foreground)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(text.to_string())
        .into_any_element()
}

fn row_num_data_cell(
    row_ix: usize,
    width: f32,
    selected: bool,
    colors: &ThemeColor,
    font_size: f32,
    view_entity: &gpui::Entity<TableView>,
) -> AnyElement {
    let entity_down = view_entity.clone();
    let entity_move = view_entity.clone();
    let hover_bg = colors.list_hover.opacity(0.45);
    div()
        .id(("tbl-row-num", row_ix))
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .px_2()
        .flex()
        .items_center()
        .justify_end()
        .border_r_1()
        .border_color(colors.border.opacity(0.45))
        .text_size(px((font_size - 1.0).max(10.5)))
        .text_color(if selected {
            colors.foreground
        } else {
            colors.muted_foreground
        })
        .when(selected, |d| d.bg(colors.list_active.opacity(0.65)))
        .hover(move |st| st.bg(hover_bg))
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            cx.stop_propagation();
            entity_down.update(cx, |tv, cx| {
                tv.begin_row_selection(row_ix, ev.modifiers.shift, window, cx);
            });
        })
        .on_mouse_move(move |ev, _, cx| {
            if ev.dragging() {
                entity_move.update(cx, |tv, cx| {
                    tv.extend_drag_to(row_ix, 0, cx);
                });
            }
        })
        .child((row_ix + 1).to_string())
        .into_any_element()
}

fn header_cell(
    text: &str,
    width: f32,
    colors: &ThemeColor,
    font_size: f32,
    style: &UiStyleSpec,
    mono_font: &SharedString,
) -> AnyElement {
    let display = eyebrow_label(&normalize_cell_display(text), style);
    div()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .px_2()
        .flex()
        .items_center()
        .border_r_1()
        .border_color(colors.border.opacity(0.35))
        .text_size(px(if style.mono_eyebrow {
            (font_size - 1.5).max(10.5)
        } else {
            font_size
        }))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .when(style.mono_eyebrow, |d| d.font_family(mono_font.clone()))
        .child(div().w_full().truncate().child(display))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn data_cell(
    row_ix: usize,
    col: usize,
    raw: &str,
    width: f32,
    selected: bool,
    is_head: bool,
    is_match: bool,
    is_active_match: bool,
    is_dark: bool,
    colors: &ThemeColor,
    font_size: f32,
    view_entity: &gpui::Entity<TableView>,
) -> AnyElement {
    let display = normalize_cell_display(raw);
    let entity_down = view_entity.clone();
    let entity_move = view_entity.clone();
    let match_bg = if is_active_match {
        if is_dark {
            Hsla::from(Rgba {
                r: 0.98,
                g: 0.52,
                b: 0.14,
                a: 0.50,
            })
        } else {
            Hsla::from(Rgba {
                r: 0.96,
                g: 0.48,
                b: 0.12,
                a: 0.44,
            })
        }
    } else if is_dark {
        Hsla::from(Rgba {
            r: 0.92,
            g: 0.68,
            b: 0.16,
            a: 0.24,
        })
    } else {
        Hsla::from(Rgba {
            r: 0.98,
            g: 0.78,
            b: 0.18,
            a: 0.30,
        })
    };
    let hover_bg = if selected {
        colors.selection.opacity(0.72)
    } else {
        colors.list_hover.opacity(0.45)
    };
    div()
        .id(("tbl-cell", row_ix.saturating_mul(256).saturating_add(col)))
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .px_2()
        .flex()
        .items_center()
        .border_r_1()
        .border_color(colors.border.opacity(0.35))
        .when(selected, |d| d.bg(colors.selection.opacity(0.65)))
        .when(!selected && is_match, |d| d.bg(match_bg))
        .when(is_head, |d| d.border_1().border_color(colors.primary))
        .text_size(px(font_size))
        .hover(move |st| st.bg(hover_bg))
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            cx.stop_propagation();
            entity_down.update(cx, |tv, cx| {
                tv.begin_cell_selection(row_ix, col, ev.modifiers.shift, window, cx);
            });
        })
        .on_mouse_move(move |ev, _, cx| {
            if ev.dragging() {
                entity_move.update(cx, |tv, cx| {
                    tv.extend_drag_to(row_ix, col, cx);
                });
            }
        })
        .child(div().w_full().truncate().child(display))
        .into_any_element()
}

fn normalize_cell_display(text: &str) -> String {
    if text.contains(['\r', '\n']) {
        text.replace("\r\n", " ↵ ").replace(['\r', '\n'], " ↵ ")
    } else {
        text.to_string()
    }
}

fn column_widths(data: &TableData, font_size: f32) -> Vec<f32> {
    let char_w = (font_size * 0.62).max(6.0);
    (0..data.columns)
        .map(|col| {
            let chars = data
                .headers
                .get(col)
                .map(String::as_str)
                .into_iter()
                .chain(
                    data.rows
                        .iter()
                        .take(200)
                        .filter_map(|row| row.get(col).map(String::as_str)),
                )
                .map(UnicodeWidthStr::width)
                .max()
                .unwrap_or(MIN_COL_CHARS)
                .clamp(MIN_COL_CHARS, MAX_COL_CHARS);
            16.0 + chars as f32 * char_w
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_data() -> TableData {
        TableData {
            headers: vec!["a".into(), "b".into(), "c".into()],
            rows: vec![
                vec!["r0c0".into(), "r0c1".into(), "r0c2".into()],
                vec!["r1c0".into(), "line1\nline2".into(), "a\tb".into()],
                vec!["r2c0".into(), "has\"quote".into(), "ok".into()],
            ],
            columns: 3,
            truncated_rows: false,
            truncated_columns: false,
        }
    }

    #[test]
    fn selection_normalized_and_contains_handle_reverse_drag() {
        let sel = TableSelection {
            anchor: TableCellCoord { row: 2, col: 2 },
            head: TableCellCoord { row: 0, col: 1 },
        };
        assert_eq!(sel.normalized(), (0, 1, 2, 2));
        assert!(sel.contains(1, 2));
        assert!(!sel.contains(1, 0));
        assert!(sel.contains_row(2));
        assert!(!sel.contains_row(3));
    }

    #[test]
    fn format_selection_tsv_handles_single_cell_and_multiline_range() {
        let data = sample_data();
        let single = TableSelection {
            anchor: TableCellCoord { row: 1, col: 1 },
            head: TableCellCoord { row: 1, col: 1 },
        };
        assert_eq!(format_selection_tsv(&data, single), "line1\nline2");

        let range = TableSelection {
            anchor: TableCellCoord { row: 1, col: 1 },
            head: TableCellCoord { row: 2, col: 2 },
        };
        assert_eq!(
            format_selection_tsv(&data, range),
            "\"line1\nline2\"\t\"a\tb\"\n\"has\"\"quote\"\tok"
        );
    }

    #[test]
    fn source_line_to_data_row_offsets_header_line() {
        assert_eq!(TableView::source_line_to_data_row(0, true), 0);
        assert_eq!(TableView::source_line_to_data_row(1, true), 0);
        assert_eq!(TableView::source_line_to_data_row(5, true), 4);
        assert_eq!(TableView::source_line_to_data_row(5, false), 5);
    }
}
