//! Read-only CSV / TSV table preview, virtualized by row.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ListAlignment, ListState,
    ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::ThemeColor;
use gpui_component::scroll::ScrollableElement as _;
use unicode_width::UnicodeWidthStr;

use crate::engine::TableData;
use crate::i18n::{Locale, strings};
use crate::ui::common::virtual_scrollbar::ProportionalListScrollHandle;

const ROW_H: f32 = 26.0;
const MIN_COL_CHARS: usize = 8;
const MAX_COL_CHARS: usize = 40;

/// Virtualized table for `.csv` and `.tsv` files within [`crate::engine::MAX_TABLE_BYTES`].
pub struct TableView {
    data: Arc<TableData>,
    list_state: ListState,
    font_size: f32,
    locale: Locale,
    widths: Vec<f32>,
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
            font_size,
            locale,
            widths: Vec::new(),
        };
        view.set_data(data, cx);
        view
    }

    pub fn set_data(&mut self, data: Arc<TableData>, cx: &mut Context<Self>) {
        self.widths = column_widths(&data, self.font_size);
        self.list_state = ListState::new(data.rows.len().max(1), ListAlignment::Top, px(ROW_H));
        self.data = data;
        cx.notify();
    }

    pub fn set_locale(&mut self, locale: Locale, cx: &mut Context<Self>) {
        self.locale = locale;
        cx.notify();
    }

    pub fn set_font_size(&mut self, font_size: f32, cx: &mut Context<Self>) {
        self.font_size = font_size;
        self.widths = column_widths(&self.data, font_size);
        cx.notify();
    }
}

impl Render for TableView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = strings(self.locale);
        let colors = cx.theme().colors;
        let data = Arc::clone(&self.data);
        let widths = Rc::new(self.widths.clone());
        let total_width: f32 = widths.iter().sum::<f32>().max(1.0);
        let cell_font = (self.font_size - 0.5).max(11.0);
        let truncated = data.truncated_rows || data.truncated_columns;

        let header = {
            let mut row = div()
                .w_full()
                .h(px(ROW_H))
                .flex_shrink_0()
                .flex()
                .bg(colors.muted.opacity(0.6))
                .border_b_1()
                .border_color(colors.border);
            for (col, width) in widths.iter().enumerate() {
                let label = data
                    .headers
                    .get(col)
                    .map(String::as_str)
                    .unwrap_or_default();
                row = row.child(cell(label, *width, true, &colors, cell_font));
            }
            row
        };

        let list = gpui::list(self.list_state.clone(), move |row_ix, _window, cx| {
            let colors = cx.theme().colors;
            let Some(row) = data.rows.get(row_ix) else {
                return div().into_any_element();
            };
            let mut line = div()
                .w_full()
                .h(px(ROW_H))
                .flex()
                .when(row_ix % 2 == 1, |d| d.bg(colors.muted.opacity(0.18)));
            for (col, width) in widths.iter().enumerate() {
                let text = row.get(col).map(String::as_str).unwrap_or_default();
                line = line.child(cell(text, *width, false, &colors, cell_font));
            }
            line.into_any_element()
        });

        div()
            .id("csv-table")
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.background)
            .child(
                div()
                    .id("csv-table-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_x_scroll()
                    .child(
                        div()
                            .min_w(px(total_width))
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(header)
                            .child(
                                div().flex_1().min_h_0().child(
                                    div()
                                        .size_full()
                                        .child(list.size_full())
                                        .vertical_scrollbar(&ProportionalListScrollHandle::new(
                                            self.list_state.clone(),
                                            self.data.rows.len(),
                                            ROW_H,
                                        )),
                                ),
                            ),
                    ),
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
    }
}

fn cell(text: &str, width: f32, header: bool, colors: &ThemeColor, font_size: f32) -> AnyElement {
    div()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .px_2()
        .flex()
        .items_center()
        .border_r_1()
        .border_color(colors.border.opacity(0.35))
        .text_size(px(font_size))
        .when(header, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
        .child(div().w_full().truncate().child(text.to_string()))
        .into_any_element()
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
