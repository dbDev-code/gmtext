//! Rendering for the diff tab.

use std::sync::Arc;

use gpui::{
    AnyElement, Context, CursorStyle, DispatchPhase, HighlightStyle, InteractiveElement as _,
    IntoElement, ListHorizontalSizingBehavior, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, SharedString, Styled as _, StyledText, Window, div,
    prelude::FluentBuilder as _, px, relative, uniform_list,
};
use gpui_component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_component::input::Textarea;
use gpui_component::resizable::{h_resizable, resizable_panel};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{ActiveTheme as _, Sizable as _, ThemeColor};
use gpui_kit_assets::IconName as LucideIcon;

use super::*;
use crate::actions::{ZoomIn, ZoomOut};
use crate::engine::diff::{DiffHighlight, DiffLineKind, SideBySideRow, UnifiedRow};
use crate::ui::common::virtual_scrollbar::ProportionalListScrollHandle;
use crate::ui::styles::{DiffColors, UiStyleSpec, active_style_spec, card_shadows, diff_colors};

pub(super) fn render_diff_view(
    view: &mut DiffView,
    _window: &mut Window,
    cx: &mut Context<DiffView>,
) -> AnyElement {
    let s = strings(view.locale);
    let colors = cx.theme().colors;
    let spec = active_style_spec(cx);
    let diff_c = diff_colors(&spec, &colors);
    let mono_font = cx.theme().mono_font_family.clone();
    let (current_hunk, hunk_count) = view.current_hunk();
    let row_h = view.row_height();

    let mode_track_radius = if spec.pill_sidebar_tabs {
        9999.0
    } else {
        spec.control_radius
    };
    let mode_btn_radius = if spec.pill_sidebar_tabs {
        9999.0
    } else {
        (spec.control_radius - 1.0).max(2.0)
    };
    let mode_button = |id: &'static str, active: bool| {
        Button::new(id)
            .small()
            .rounded(px(mode_btn_radius))
            .cursor_pointer()
            .with_variant(if !active {
                ButtonVariant::Ghost
            } else if spec.restrained_chrome_accent {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Primary
            })
            .when(active && spec.restrained_chrome_accent, |b| {
                b.bg(colors.popover).border_1().border_color(colors.border)
            })
    };

    let toolbar = div()
        .w_full()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(colors.border)
        .bg(colors.popover)
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2p5()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(colors.foreground)
                        .truncate()
                        .child(view.title.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(colors.muted_foreground)
                        .truncate()
                        .child(format!("{} · {}", view.left_label, view.right_label)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_0p5()
                        .p_0p5()
                        .rounded(px(mode_track_radius))
                        .bg(colors.muted)
                        .border_1()
                        .border_color(colors.border)
                        .child(
                            mode_button("diff-side", view.layout == DiffLayoutMode::SideBySide)
                                .label(s.editor_diff_side_by_side)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_layout(DiffLayoutMode::SideBySide, cx);
                                })),
                        )
                        .child(
                            mode_button("diff-unified", view.layout == DiffLayoutMode::Unified)
                                .label(s.editor_diff_unified)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_layout(DiffLayoutMode::Unified, cx);
                                })),
                        ),
                )
                .child(
                    Button::new("diff-wrap")
                        .small()
                        .rounded(px(spec.control_radius))
                        .cursor_pointer()
                        .with_variant(if view.word_wrap {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .when(view.word_wrap && spec.secondary_outline_ink, |b| {
                            b.border_1().border_color(colors.foreground.opacity(0.75))
                        })
                        .icon(LucideIcon::TextWrap)
                        .tooltip(s.editor_diff_word_wrap)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_word_wrap(cx);
                        })),
                )
                .when_some(view.result.as_ref(), |d, result| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .px_2()
                            .py_0p5()
                            .rounded(px(spec.badge_radius))
                            .border_1()
                            .border_color(colors.border.opacity(0.8))
                            .when(!spec.wireframe_badges, |d| d.bg(colors.muted.opacity(0.45)))
                            .text_size(px(12.0))
                            .when(spec.mono_eyebrow, |d| d.font_family(mono_font.clone()))
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(diff_c.insert_fg)
                                    .child(format!("+{}", result.total_added)),
                            )
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(diff_c.delete_fg)
                                    .child(format!("-{}", result.total_deleted)),
                            )
                            .when(result.identical, |d| {
                                d.child(
                                    div()
                                        .text_color(colors.muted_foreground)
                                        .child(s.editor_diff_no_changes),
                                )
                            }),
                    )
                })
                .when(hunk_count > 0, |d| {
                    d.child(
                        Button::new("diff-prev-hunk")
                            .small()
                            .ghost()
                            .rounded(px(spec.control_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::ChevronUp)
                            .tooltip(s.editor_diff_previous)
                            .on_click(cx.listener(|this, _, _, cx| this.prev_hunk(cx))),
                    )
                    .child(
                        div()
                            .px_1p5()
                            .text_size(px(12.0))
                            .when(spec.mono_eyebrow, |d| d.font_family(mono_font.clone()))
                            .text_color(colors.muted_foreground)
                            .child(format!(
                                "{} {} / {}",
                                s.editor_diff_hunk,
                                current_hunk + 1,
                                hunk_count
                            )),
                    )
                    .child(
                        Button::new("diff-next-hunk")
                            .small()
                            .ghost()
                            .rounded(px(spec.control_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::ChevronDown)
                            .tooltip(s.editor_diff_next)
                            .on_click(cx.listener(|this, _, _, cx| this.next_hunk(cx))),
                    )
                })
                .when(view.source == DiffSourceKind::CompareWithSaved, |d| {
                    d.child(
                        Button::new("diff-refresh")
                            .small()
                            .ghost()
                            .rounded(px(spec.control_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::RefreshCw)
                            .tooltip(s.editor_diff_refresh)
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_compare(cx))),
                    )
                    .child(
                        Button::new("diff-discard-all")
                            .small()
                            .outline()
                            .rounded(px(spec.control_radius))
                            .border_color(colors.danger.opacity(0.65))
                            .text_color(diff_c.delete_fg)
                            .cursor_pointer()
                            .label(s.editor_discard_all)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.discard_all(window, cx);
                            })),
                    )
                })
                .when(view.is_scratch(), |d| {
                    d.child(
                        Button::new("diff-toggle-inputs")
                            .small()
                            .when(spec.cta_outlined, |b| {
                                b.outline()
                                    .bg(gpui::transparent_black())
                                    .border_color(colors.foreground)
                                    .text_color(colors.foreground)
                            })
                            .when(!spec.cta_outlined, |b| b.primary())
                            .rounded(px(spec.cta_radius))
                            .cursor_pointer()
                            .label(if view.editing_inputs {
                                s.editor_diff_view_result
                            } else {
                                s.editor_diff_edit_inputs
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_inputs(cx))),
                    )
                    .child(
                        Button::new("diff-swap")
                            .small()
                            .outline()
                            .rounded(px(spec.control_radius))
                            .when(spec.secondary_outline_ink, |b| {
                                b.border_color(colors.foreground.opacity(0.75))
                            })
                            .cursor_pointer()
                            .label(s.editor_diff_swap)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.swap_sides(window, cx);
                            })),
                    )
                    .child(
                        Button::new("diff-clear")
                            .small()
                            .ghost()
                            .rounded(px(spec.control_radius))
                            .text_color(colors.muted_foreground)
                            .cursor_pointer()
                            .label(s.editor_diff_clear)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.clear_scratch(window, cx);
                            })),
                    )
                }),
        );

    let body: AnyElement =
        if view.is_scratch() && view.editing_inputs {
            let scratch_pane = |label: &str, editor: &Entity<TextareaState>| {
                div()
                    .size_full()
                    .rounded(px(spec.card_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .when(spec.enable_shadow, |d| d.shadow(card_shadows(&spec)))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px_3()
                            .py_1p5()
                            .border_b_1()
                            .border_color(colors.border.opacity(0.65))
                            .bg(colors.muted.opacity(0.45))
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors.muted_foreground)
                            .child(label.to_owned()),
                    )
                    .child(
                        div().flex_1().min_h_0().bg(colors.background).p_2().child(
                            Textarea::new(editor)
                                .appearance(false)
                                .bordered(false)
                                .h(relative(1.0))
                                .font_family(mono_font.clone())
                                .text_size(px(view.font_size))
                                .line_height(px(row_h)),
                        ),
                    )
            };
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .p_3()
                .child(
                    h_resizable(("diff-scratch-split", cx.entity_id().as_u64()))
                        .child(resizable_panel().child(div().size_full().pr_1p5().child(
                            scratch_pane(&view.left_label, view.left_editor.as_ref().unwrap()),
                        )))
                        .child(resizable_panel().child(div().size_full().pl_1p5().child(
                            scratch_pane(&view.right_label, view.right_editor.as_ref().unwrap()),
                        ))),
                )
                .into_any_element()
        } else if let Some(error) = &view.error {
            div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .p_8()
                .text_size(px(13.0))
                .text_color(diff_c.delete_fg)
                .child(error.clone())
                .into_any_element()
        } else if view.loading {
            div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .p_8()
                .text_size(px(13.0))
                .text_color(colors.muted_foreground)
                .child(s.editor_diff_loading)
                .into_any_element()
        } else if let Some(result) = view.result.clone() {
            render_rows(view, &result, &diff_c, cx)
        } else {
            div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .p_8()
                .text_size(px(13.0))
                .text_color(colors.muted_foreground)
                .child(s.editor_diff_loading)
                .into_any_element()
        };

    div()
        .id("diff-view-root")
        .track_focus(&view.focus_handle)
        .size_full()
        .flex()
        .flex_col()
        .bg(colors.background)
        .text_color(colors.foreground)
        .key_context("DiffView")
        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
            let line_h = px(this.row_height());
            let delta = ev.delta.pixel_delta(line_h);
            if ev.modifiers.control || ev.modifiers.platform {
                if delta.y > px(0.) {
                    window.dispatch_action(Box::new(ZoomIn), cx);
                    cx.stop_propagation();
                } else if delta.y < px(0.) {
                    window.dispatch_action(Box::new(ZoomOut), cx);
                    cx.stop_propagation();
                }
                return;
            }
            if !this.word_wrap && this.layout == DiffLayoutMode::SideBySide {
                let horiz = if ev.modifiers.shift && delta.x == px(0.) {
                    delta.y
                } else {
                    delta.x
                };
                if horiz != px(0.) && (ev.modifiers.shift || delta.x.abs() > delta.y.abs()) {
                    let max_chars = this
                        .result
                        .as_ref()
                        .map(|r| r.max_side_line_chars)
                        .unwrap_or(0);
                    let approx_max = (max_chars as f32 * this.font_size * 0.62).max(0.0);
                    this.side_h_scroll =
                        (this.side_h_scroll - f32::from(horiz)).clamp(0.0, approx_max);
                    cx.notify();
                    cx.stop_propagation();
                }
            }
        }))
        .on_action(
            cx.listener(|this, _: &crate::actions::NextDiffHunk, _, cx| {
                this.next_hunk(cx);
            }),
        )
        .on_action(
            cx.listener(|this, _: &crate::actions::PrevDiffHunk, _, cx| {
                this.prev_hunk(cx);
            }),
        )
        .child(toolbar)
        .child(body)
        .into_any_element()
}

fn render_rows(
    view: &mut DiffView,
    result: &Arc<DiffResult>,
    diff_c: &DiffColors,
    cx: &mut Context<DiffView>,
) -> AnyElement {
    let spec = active_style_spec(cx);
    let mono_font = cx.theme().mono_font_family.clone();
    let font_size = view.font_size;
    let line_h = view.row_height();
    let gutter_w = (font_size * 3.4).max(46.0);
    let gutter_fs = (font_size * 0.85).clamp(11.0, 14.0);
    let layout = view.layout;
    let current_hunk = view.current_hunk;
    let can_revert = view.can_revert();
    let word_wrap = view.word_wrap;
    let side_h_scroll = view.side_h_scroll;
    let split_ratio = view.split_ratio;
    let diff_c = *diff_c;
    let entity = cx.entity().downgrade();
    let result = Arc::clone(result);

    let (row_count, side_by_side) = match layout {
        DiffLayoutMode::SideBySide => (result.side_by_side.len(), true),
        DiffLayoutMode::Unified => (result.unified.len(), false),
    };

    let render_one_row = {
        let result = Arc::clone(&result);
        let entity = entity.clone();
        let mono_font = mono_font.clone();
        move |index: usize, colors: &ThemeColor| -> AnyElement {
            let row_hunk = if side_by_side {
                result.side_by_side[index].hunk_index
            } else {
                result.unified[index].hunk_index
            };
            let is_hunk_start = can_revert
                && row_hunk.is_some_and(|hunk_index| {
                    if side_by_side {
                        result.hunks[hunk_index].first_side_row == index
                    } else {
                        result.hunks[hunk_index].first_unified_row == index
                    }
                });
            let active_hunk = row_hunk == Some(current_hunk);
            if side_by_side {
                render_side_row(
                    &result.side_by_side[index],
                    is_hunk_start,
                    active_hunk,
                    index,
                    &entity,
                    colors,
                    &spec,
                    &diff_c,
                    &mono_font,
                    font_size,
                    line_h,
                    gutter_w,
                    gutter_fs,
                    word_wrap,
                    side_h_scroll,
                    split_ratio,
                )
            } else {
                render_unified_row(
                    &result.unified[index],
                    is_hunk_start,
                    active_hunk,
                    index,
                    &entity,
                    colors,
                    &spec,
                    &diff_c,
                    &mono_font,
                    font_size,
                    line_h,
                    gutter_w,
                    gutter_fs,
                    word_wrap,
                )
            }
        }
    };

    let bounds_tracker = if side_by_side {
        Some(render_split_bounds_tracker(view, cx))
    } else {
        None
    };
    let split_sash = if side_by_side {
        Some(render_split_sash(view, cx))
    } else {
        None
    };

    if word_wrap {
        let list_state = view.wrap_list_state.clone();
        let sb_handle =
            ProportionalListScrollHandle::new(list_state.clone(), row_count.max(1), line_h);
        let ruler = super::overview::render_overview_ruler(view, &result, &diff_c, cx);
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .relative()
                    .when_some(bounds_tracker, |d, tracker| d.child(tracker))
                    .child(
                        gpui::list(list_state, move |index, _window, cx| {
                            let colors = cx.theme().colors;
                            render_one_row(index, &colors)
                        })
                        .size_full(),
                    )
                    .vertical_scrollbar(&sb_handle)
                    .when_some(split_sash, |d, sash| d.child(sash)),
            )
            .child(ruler)
            .into_any_element();
    }

    let list_view = uniform_list("diff-rows", row_count, move |range, _window, cx| {
        let colors = cx.theme().colors;
        let mut rows = Vec::with_capacity(range.len());
        for index in range {
            rows.push(render_one_row(index, &colors));
        }
        rows
    })
    .size_full()
    .when(!side_by_side, |u| {
        u.with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
    })
    .track_scroll(&view.scroll_handle);

    let ruler = super::overview::render_overview_ruler(view, &result, &diff_c, cx);
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .relative()
                .when_some(bounds_tracker, |d, tracker| d.child(tracker))
                .child(list_view)
                .vertical_scrollbar(&view.scroll_handle)
                .when(!side_by_side, |d| {
                    d.horizontal_scrollbar(&view.scroll_handle)
                })
                .when_some(split_sash, |d, sash| d.child(sash)),
        )
        .child(ruler)
        .into_any_element()
}

fn render_split_bounds_tracker(view: &DiffView, cx: &mut Context<DiffView>) -> AnyElement {
    let bounds_cell = view.rows_bounds.clone();
    let entity = cx.entity().clone();
    let is_dragging = view.split_dragging;
    div()
        .absolute()
        .inset_0()
        .child(
            gpui::canvas(
                move |bounds, _, _| {
                    bounds_cell.set(Some(bounds));
                },
                move |_bounds, _, window, _cx| {
                    if !is_dragging {
                        return;
                    }
                    let move_entity = entity.clone();
                    window.on_mouse_event::<MouseMoveEvent>(move |ev, phase, _window, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        let pos_x = ev.position.x;
                        let dragging = ev.dragging();
                        move_entity.update(cx, |view, cx| {
                            if !dragging {
                                view.stop_split_drag(cx);
                            } else if view.split_dragging {
                                view.update_split_from_x(pos_x, cx);
                            }
                        });
                    });
                    let up_entity = entity.clone();
                    window.on_mouse_event::<MouseUpEvent>(move |ev, phase, _window, cx| {
                        if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left {
                            up_entity.update(cx, |view, cx| {
                                if view.split_dragging {
                                    view.stop_split_drag(cx);
                                }
                            });
                        }
                    });
                },
            )
            .size_full(),
        )
        .into_any_element()
}

fn render_split_sash(view: &DiffView, cx: &mut Context<DiffView>) -> AnyElement {
    let colors = cx.theme().colors;
    let split_ratio = view.split_ratio;
    let is_dragging = view.split_dragging;
    div()
        .id("diff-split-sash")
        .group("diff-split-sash")
        .absolute()
        .top_0()
        .bottom_0()
        .left(relative(split_ratio))
        .ml(px(-4.0))
        .w(px(9.0))
        .flex()
        .justify_center()
        .cursor(CursorStyle::ResizeLeftRight)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                if ev.click_count >= 2 {
                    this.reset_split_ratio(cx);
                } else {
                    this.split_dragging = true;
                    this.update_split_from_x(ev.position.x, cx);
                    cx.notify();
                }
                cx.stop_propagation();
            }),
        )
        .child(
            div()
                .h_full()
                .w(px(2.0))
                .bg(if is_dragging {
                    colors.primary.opacity(0.75)
                } else {
                    gpui::transparent_black()
                })
                .group_hover("diff-split-sash", |s| {
                    s.bg(if is_dragging {
                        colors.primary.opacity(0.75)
                    } else {
                        colors.primary.opacity(0.45)
                    })
                }),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_side_row(
    row: &SideBySideRow,
    is_hunk_start: bool,
    active_hunk: bool,
    index: usize,
    entity: &WeakEntity<DiffView>,
    colors: &ThemeColor,
    spec: &UiStyleSpec,
    diff_c: &DiffColors,
    mono_font: &SharedString,
    font_size: f32,
    line_h: f32,
    gutter_w: f32,
    gutter_fs: f32,
    word_wrap: bool,
    side_h_scroll: f32,
    split_ratio: f32,
) -> AnyElement {
    let both_equal = row.left.kind == DiffLineKind::Equal && row.right.kind == DiffLineKind::Equal;
    let zebra_bg = if both_equal && index % 2 == 1 {
        diff_c.zebra_bg
    } else {
        gpui::transparent_black()
    };

    div()
        .id(("diff-row", index))
        .when(!word_wrap, |d| d.h(px(line_h)))
        .when(word_wrap, |d| d.min_h(px(line_h)))
        .w_full()
        .flex()
        .items_stretch()
        .font_family(mono_font.clone())
        .bg(zebra_bg)
        .when(active_hunk, |d| {
            d.border_l_2().border_color(diff_c.active_hunk_border)
        })
        .child(render_cell(
            &row.left,
            false,
            None,
            entity,
            colors,
            spec,
            diff_c,
            font_size,
            line_h,
            gutter_w,
            gutter_fs,
            word_wrap,
            side_h_scroll,
            split_ratio,
        ))
        .child(div().w(px(1.0)).flex_shrink_0().bg(colors.border))
        .child(render_cell(
            &row.right,
            true,
            if is_hunk_start { row.hunk_index } else { None },
            entity,
            colors,
            spec,
            diff_c,
            font_size,
            line_h,
            gutter_w,
            gutter_fs,
            word_wrap,
            side_h_scroll,
            split_ratio,
        ))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_unified_row(
    row: &UnifiedRow,
    is_hunk_start: bool,
    active_hunk: bool,
    index: usize,
    entity: &WeakEntity<DiffView>,
    colors: &ThemeColor,
    spec: &UiStyleSpec,
    diff_c: &DiffColors,
    mono_font: &SharedString,
    font_size: f32,
    line_h: f32,
    gutter_w: f32,
    gutter_fs: f32,
    word_wrap: bool,
) -> AnyElement {
    let background = match row.kind {
        DiffLineKind::Delete => diff_c.delete_row_bg,
        DiffLineKind::Insert => diff_c.insert_row_bg,
        DiffLineKind::EmptyPadding => diff_c.padding_bg,
        DiffLineKind::Equal => {
            if index % 2 == 1 {
                diff_c.zebra_bg
            } else {
                gpui::transparent_black()
            }
        }
    };
    let marker = match row.kind {
        DiffLineKind::Delete => "-",
        DiffLineKind::Insert => "+",
        DiffLineKind::Equal | DiffLineKind::EmptyPadding => " ",
    };
    let text_color = match row.kind {
        DiffLineKind::Delete => diff_c.delete_fg,
        DiffLineKind::Insert => diff_c.insert_fg,
        _ => colors.foreground,
    };
    let inline_bg = match row.kind {
        DiffLineKind::Delete => Some(diff_c.delete_inline_bg),
        DiffLineKind::Insert => Some(diff_c.insert_inline_bg),
        _ => None,
    };

    div()
        .id(("diff-unified-row", index))
        .when(!word_wrap, |d| d.h(px(line_h)).min_w_full())
        .when(word_wrap, |d| d.min_h(px(line_h)).w_full())
        .flex()
        .items_center()
        .font_family(mono_font.clone())
        .bg(background)
        .when(row.kind == DiffLineKind::Delete, |d| {
            d.border_l_2().border_color(diff_c.delete_fg.opacity(0.75))
        })
        .when(row.kind == DiffLineKind::Insert, |d| {
            d.border_l_2().border_color(diff_c.insert_fg.opacity(0.75))
        })
        .when(active_hunk, |d| {
            d.border_l_2().border_color(diff_c.active_hunk_border)
        })
        .child(
            div()
                .w(px(gutter_w))
                .pr_2()
                .flex_shrink_0()
                .text_size(px(gutter_fs))
                .line_height(px(line_h))
                .text_color(colors.muted_foreground)
                .text_right()
                .child(
                    row.old_line
                        .map(|line| line.to_string())
                        .unwrap_or_default(),
                ),
        )
        .child(
            div()
                .w(px(gutter_w))
                .pr_2()
                .flex_shrink_0()
                .text_size(px(gutter_fs))
                .line_height(px(line_h))
                .text_color(colors.muted_foreground)
                .text_right()
                .child(
                    row.new_line
                        .map(|line| line.to_string())
                        .unwrap_or_default(),
                ),
        )
        .child(
            div()
                .w(px(18.0))
                .flex_shrink_0()
                .text_size(px(font_size))
                .line_height(px(line_h))
                .text_color(text_color)
                .child(marker),
        )
        .child(
            div()
                .when(word_wrap, |d| d.flex_1().min_w_0())
                .when(!word_wrap, |d| d.flex_1().whitespace_nowrap())
                .pr_3()
                .text_size(px(font_size))
                .line_height(px(line_h))
                .text_color(text_color)
                .child(render_highlighted(&row.text, &row.highlights, inline_bg)),
        )
        .when_some(
            if is_hunk_start { row.hunk_index } else { None },
            |d, hunk_index| d.child(revert_button(hunk_index, entity, colors, spec)),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_cell(
    line: &crate::engine::diff::DiffLine,
    right: bool,
    hunk_index: Option<usize>,
    entity: &WeakEntity<DiffView>,
    colors: &ThemeColor,
    spec: &UiStyleSpec,
    diff_c: &DiffColors,
    font_size: f32,
    line_h: f32,
    gutter_w: f32,
    gutter_fs: f32,
    word_wrap: bool,
    side_h_scroll: f32,
    split_ratio: f32,
) -> AnyElement {
    let padding = line.kind == DiffLineKind::EmptyPadding;
    let background = match line.kind {
        DiffLineKind::Delete => diff_c.delete_row_bg,
        DiffLineKind::Insert => diff_c.insert_row_bg,
        DiffLineKind::EmptyPadding => diff_c.padding_bg,
        DiffLineKind::Equal => gpui::transparent_black(),
    };
    let text_color = if padding {
        colors.muted_foreground
    } else {
        colors.foreground
    };
    let inline_bg = match line.kind {
        DiffLineKind::Delete => Some(diff_c.delete_inline_bg),
        DiffLineKind::Insert => Some(diff_c.insert_inline_bg),
        _ => None,
    };

    let code_container = div()
        .flex_1()
        .min_w_0()
        .pr_2()
        .text_size(px(font_size))
        .line_height(px(line_h))
        .text_color(text_color)
        .when(!word_wrap, |d| d.overflow_hidden().whitespace_nowrap())
        .child(
            div()
                .when(!word_wrap, |d| d.whitespace_nowrap())
                .when(!word_wrap && side_h_scroll > 0.0, |d| {
                    d.ml(px(-side_h_scroll))
                })
                .child(render_highlighted(&line.text, &line.highlights, inline_bg)),
        );

    div()
        .when(!right, |d| d.w(relative(split_ratio)).flex_shrink_0())
        .when(right, |d| d.flex_1())
        .min_w_0()
        .flex()
        .items_start()
        .bg(background)
        .when(line.kind == DiffLineKind::Delete, |d| {
            d.border_l_2().border_color(diff_c.delete_fg.opacity(0.75))
        })
        .when(line.kind == DiffLineKind::Insert, |d| {
            d.border_l_2().border_color(diff_c.insert_fg.opacity(0.75))
        })
        .when(right, |d| {
            d.border_r_1().border_color(colors.border.opacity(0.5))
        })
        .child(
            div()
                .w(px(gutter_w))
                .pr_2()
                .flex_shrink_0()
                .text_size(px(gutter_fs))
                .line_height(px(line_h))
                .text_color(colors.muted_foreground)
                .text_right()
                .child(line.line_no.map(|no| no.to_string()).unwrap_or_default()),
        )
        .child(code_container)
        .when_some(hunk_index, |d, hunk_index| {
            d.child(revert_button(hunk_index, entity, colors, spec))
        })
        .into_any_element()
}

fn revert_button(
    hunk_index: usize,
    entity: &WeakEntity<DiffView>,
    colors: &ThemeColor,
    spec: &UiStyleSpec,
) -> AnyElement {
    let entity = entity.clone();
    div()
        .flex_shrink_0()
        .pr_3()
        .flex()
        .items_center()
        .child(
            Button::new(("diff-revert", hunk_index))
                .xsmall()
                .ghost()
                .rounded(px(spec.control_radius))
                .cursor_pointer()
                .text_color(colors.primary)
                .label("↺")
                .on_click(move |_, window, cx| {
                    let _ = entity.update(cx, |view, cx| {
                        view.revert_hunk(hunk_index, window, cx);
                    });
                }),
        )
        .into_any_element()
}

fn render_highlighted(
    text: &Arc<str>,
    highlights: &[DiffHighlight],
    inline_bg: Option<gpui::Hsla>,
) -> AnyElement {
    let shared = SharedString::from(text.as_ref().to_owned());
    let Some(bg) = inline_bg.filter(|_| !highlights.is_empty()) else {
        return div().child(shared).into_any_element();
    };
    let len = text.len();
    let style = HighlightStyle {
        background_color: Some(bg),
        ..Default::default()
    };
    let runs: Vec<_> = highlights
        .iter()
        .filter_map(|hl| {
            let start = hl.byte_range.start.min(len);
            let end = hl.byte_range.end.min(len);
            (start < end).then_some((start..end, style))
        })
        .collect();
    if runs.is_empty() {
        div().child(shared).into_any_element()
    } else {
        StyledText::new(shared)
            .with_highlights(runs)
            .into_any_element()
    }
}
