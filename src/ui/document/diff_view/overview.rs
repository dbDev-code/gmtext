//! VS Code–style Diff Overview Ruler along the right edge of `DiffView`.
//!
//! Draws proportional red (delete) and green (insert) markers for every changed
//! hunk plus a translucent viewport indicator band, and supports click/drag
//! scrubbing across both wrapped (`ListState`) and un-wrapped (`UniformList`)
//! layouts.

use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Context, DispatchPhase, InteractiveElement as _, IntoElement, MouseButton,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Styled as _, div, point, px, size,
};
use gpui_component::ActiveTheme as _;
use gpui_component::scroll::ScrollbarHandle as _;

use super::{DiffLayoutMode, DiffView};
use crate::engine::diff::DiffResult;
use crate::ui::common::virtual_scrollbar::ProportionalListScrollHandle;
use crate::ui::styles::DiffColors;

pub(super) const OVERVIEW_RULER_WIDTH: f32 = 16.0;
const MIN_MARKER_HEIGHT: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct OverviewMarker {
    pub top_px: f32,
    pub height_px: f32,
    pub has_delete: bool,
    pub has_insert: bool,
    pub hunk_index: usize,
    pub is_active: bool,
}

pub(super) fn total_rows_for_layout(result: &DiffResult, layout: DiffLayoutMode) -> usize {
    match layout {
        DiffLayoutMode::SideBySide => result.side_by_side.len(),
        DiffLayoutMode::Unified => result.unified.len(),
    }
}

pub(super) fn compute_overview_markers(
    result: &DiffResult,
    layout: DiffLayoutMode,
    current_hunk: usize,
    track_height: f32,
) -> Vec<OverviewMarker> {
    let total_rows = total_rows_for_layout(result, layout);
    if total_rows == 0 || track_height <= 1.0 {
        return Vec::new();
    }

    let push_band = |out: &mut Vec<OverviewMarker>,
                     start_row: usize,
                     row_len: usize,
                     has_delete: bool,
                     has_insert: bool,
                     hunk_index: usize,
                     is_active: bool| {
        let len = row_len.max(1);
        let raw_top = (start_row as f32 / total_rows as f32) * track_height;
        let max_top = (track_height - MIN_MARKER_HEIGHT).max(0.0);
        let top_px = raw_top.clamp(0.0, max_top);
        let raw_h = (len as f32 / total_rows as f32) * track_height;
        let height_px = raw_h
            .max(MIN_MARKER_HEIGHT)
            .min((track_height - top_px).max(1.0));
        out.push(OverviewMarker {
            top_px,
            height_px,
            has_delete,
            has_insert,
            hunk_index,
            is_active,
        });
    };

    let mut markers = Vec::with_capacity(result.hunks.len() * 2);
    for hunk in &result.hunks {
        let is_active = hunk.index == current_hunk;
        match layout {
            DiffLayoutMode::SideBySide => {
                let len = hunk.added.max(hunk.deleted).max(1);
                push_band(
                    &mut markers,
                    hunk.first_side_row,
                    len,
                    hunk.deleted > 0,
                    hunk.added > 0,
                    hunk.index,
                    is_active,
                );
            }
            DiffLayoutMode::Unified => {
                if hunk.deleted > 0 {
                    push_band(
                        &mut markers,
                        hunk.first_unified_row,
                        hunk.deleted,
                        true,
                        false,
                        hunk.index,
                        is_active,
                    );
                }
                if hunk.added > 0 {
                    push_band(
                        &mut markers,
                        hunk.first_unified_row + hunk.deleted,
                        hunk.added,
                        false,
                        true,
                        hunk.index,
                        is_active,
                    );
                }
            }
        }
    }
    markers
}

pub(super) fn compute_viewport_band(
    scroll_y: f32,
    viewport_h: f32,
    content_h: f32,
    track_height: f32,
) -> (f32, f32) {
    if track_height <= 1.0 {
        return (0.0, 0.0);
    }
    if content_h <= viewport_h || content_h <= 0.0 || viewport_h <= 0.0 {
        return (0.0, track_height);
    }
    let height_px = ((viewport_h / content_h) * track_height).clamp(18.0, track_height);
    let max_scroll = (content_h - viewport_h).max(1.0);
    let ratio = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let top_px = ratio * (track_height - height_px).max(0.0);
    (top_px, height_px)
}

pub(super) fn row_for_ruler_y(local_y: f32, track_height: f32, total_rows: usize) -> usize {
    if total_rows <= 1 || track_height <= 1.0 {
        return 0;
    }
    let ratio = (local_y / track_height).clamp(0.0, 1.0);
    ((ratio * (total_rows - 1) as f32).round() as usize).min(total_rows - 1)
}

pub(super) fn nearest_hunk_for_ruler_y(
    markers: &[OverviewMarker],
    local_y: f32,
    tolerance_px: f32,
) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for m in markers {
        if local_y >= m.top_px - tolerance_px && local_y <= m.top_px + m.height_px + tolerance_px {
            let center = m.top_px + m.height_px * 0.5;
            let dist = (local_y - center).abs();
            if best.is_none_or(|(_, best_dist)| dist < best_dist) {
                best = Some((m.hunk_index, dist));
            }
        }
    }
    best.map(|(ix, _)| ix)
}

pub(super) fn render_overview_ruler(
    view: &DiffView,
    result: &Arc<DiffResult>,
    diff_c: &DiffColors,
    cx: &mut Context<DiffView>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let is_dark = cx.theme().is_dark();
    let bounds_cell = view.overview_bounds.clone();
    let entity = cx.entity().clone();
    let result = Arc::clone(result);
    let layout = view.layout;
    let current_hunk = view.current_hunk;
    let word_wrap = view.word_wrap;
    let row_count = total_rows_for_layout(&result, layout).max(1);
    let est_row_h = view.row_height();
    let wrap_list = view.wrap_list_state.clone();
    let scroll_handle = view.scroll_handle.clone();
    let is_dragging = view.overview_dragging;
    let diff_c = *diff_c;

    div()
        .id("diff-overview-ruler")
        .w(px(OVERVIEW_RULER_WIDTH))
        .h_full()
        .flex_shrink_0()
        .border_l_1()
        .border_color(colors.border)
        .bg(colors.background)
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                this.overview_dragging = true;
                this.jump_from_overview_y(ev.position.y, cx);
                cx.stop_propagation();
            }),
        )
        .child(
            gpui::canvas(
                move |bounds, _, _| {
                    bounds_cell.set(Some(bounds));
                },
                move |bounds, _, window, cx| {
                    let track_h = f32::from(bounds.size.height);
                    if track_h <= 1.0 {
                        return;
                    }
                    let x0 = f32::from(bounds.origin.x);
                    let y0 = f32::from(bounds.origin.y);

                    let (scroll_y, viewport_h, content_h) = if word_wrap {
                        let h = ProportionalListScrollHandle::new(
                            wrap_list.clone(),
                            row_count,
                            est_row_h,
                        );
                        (
                            (-f32::from(h.offset().y)).max(0.0),
                            f32::from(h.viewport_bounds().size.height).max(0.0),
                            f32::from(h.content_size().height).max(0.0),
                        )
                    } else {
                        (
                            (-f32::from(scroll_handle.offset().y)).max(0.0),
                            f32::from(scroll_handle.viewport_bounds().size.height).max(0.0),
                            f32::from(scroll_handle.content_size().height).max(0.0),
                        )
                    };

                    let (band_top, band_h) =
                        compute_viewport_band(scroll_y, viewport_h, content_h, track_h);
                    let band_color = colors.foreground.opacity(if is_dark { 0.14 } else { 0.09 });
                    window.paint_quad(gpui::fill(
                        Bounds::new(
                            point(px(x0 + 1.0), px(y0 + band_top)),
                            size(px(OVERVIEW_RULER_WIDTH - 2.0), px(band_h)),
                        ),
                        band_color,
                    ));

                    let cap_color = colors.foreground.opacity(if is_dark { 0.28 } else { 0.20 });
                    window.paint_quad(gpui::fill(
                        Bounds::new(
                            point(px(x0 + 1.0), px(y0 + band_top)),
                            size(px(OVERVIEW_RULER_WIDTH - 2.0), px(1.0)),
                        ),
                        cap_color,
                    ));
                    window.paint_quad(gpui::fill(
                        Bounds::new(
                            point(px(x0 + 1.0), px(y0 + band_top + band_h - 1.0)),
                            size(px(OVERVIEW_RULER_WIDTH - 2.0), px(1.0)),
                        ),
                        cap_color,
                    ));

                    let markers = compute_overview_markers(&result, layout, current_hunk, track_h);
                    for m in markers {
                        let alpha = if m.is_active { 1.0 } else { 0.82 };
                        if m.has_delete {
                            window.paint_quad(gpui::fill(
                                Bounds::new(
                                    point(px(x0 + 2.0), px(y0 + m.top_px)),
                                    size(px(5.5), px(m.height_px)),
                                ),
                                diff_c.delete_fg.opacity(alpha),
                            ));
                        }
                        if m.has_insert {
                            window.paint_quad(gpui::fill(
                                Bounds::new(
                                    point(px(x0 + 8.5), px(y0 + m.top_px)),
                                    size(px(5.5), px(m.height_px)),
                                ),
                                diff_c.insert_fg.opacity(alpha),
                            ));
                        }
                        if m.is_active {
                            window.paint_quad(gpui::fill(
                                Bounds::new(
                                    point(px(x0), px(y0 + m.top_px)),
                                    size(px(2.0), px(m.height_px)),
                                ),
                                diff_c.active_hunk_border,
                            ));
                        }
                    }

                    if is_dragging {
                        let move_entity = entity.clone();
                        window.on_mouse_event::<MouseMoveEvent>(move |ev, phase, _window, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            let pos_y = ev.position.y;
                            let dragging = ev.dragging();
                            move_entity.update(cx, |view, cx| {
                                if !dragging {
                                    view.stop_overview_drag(cx);
                                } else if view.overview_dragging {
                                    view.jump_from_overview_y(pos_y, cx);
                                }
                            });
                        });
                        let up_entity = entity.clone();
                        window.on_mouse_event::<MouseUpEvent>(move |ev, phase, _window, cx| {
                            if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left {
                                up_entity.update(cx, |view, cx| {
                                    if view.overview_dragging {
                                        view.stop_overview_drag(cx);
                                    }
                                });
                            }
                        });
                    }
                    let _ = cx;
                },
            )
            .size_full(),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::diff::compute_diff;

    #[test]
    fn markers_cover_side_by_side_and_unified_hunks_with_min_height() {
        let mut old_lines = Vec::new();
        let mut new_lines = Vec::new();
        for i in 0..200 {
            old_lines.push(format!("line {i}"));
            new_lines.push(format!("line {i}"));
        }
        old_lines[10] = "old line ten".to_owned();
        new_lines[10] = "new line ten".to_owned();
        new_lines.insert(150, "inserted line".to_owned());

        let diff = compute_diff(&old_lines.join("\n"), &new_lines.join("\n")).unwrap();

        let side_markers = compute_overview_markers(&diff, DiffLayoutMode::SideBySide, 0, 400.0);
        assert_eq!(side_markers.len(), 2);
        assert!(side_markers[0].has_delete && side_markers[0].has_insert);
        assert!(side_markers[0].is_active);
        assert!(!side_markers[1].has_delete && side_markers[1].has_insert);
        assert!(side_markers[0].height_px >= MIN_MARKER_HEIGHT);
        assert!(side_markers[1].height_px >= MIN_MARKER_HEIGHT);

        let unified_markers = compute_overview_markers(&diff, DiffLayoutMode::Unified, 1, 400.0);
        // First hunk (replace) emits 1 delete marker + 1 insert marker; second hunk emits 1 insert.
        assert_eq!(unified_markers.len(), 3);
        assert!(unified_markers[0].has_delete && !unified_markers[0].has_insert);
        assert!(!unified_markers[1].has_delete && unified_markers[1].has_insert);
        assert!(unified_markers[2].is_active);
    }

    #[test]
    fn viewport_band_tracks_scroll_ratio_and_clamps_bounds() {
        assert_eq!(
            compute_viewport_band(0.0, 800.0, 400.0, 500.0),
            (0.0, 500.0)
        );

        let (top, h) = compute_viewport_band(1000.0, 400.0, 2400.0, 600.0);
        assert!((h - 100.0).abs() < 0.01);
        assert!((top - 250.0).abs() < 0.01);

        let (bottom_top, bottom_h) = compute_viewport_band(9999.0, 400.0, 2400.0, 600.0);
        assert!((bottom_top + bottom_h - 600.0).abs() < 0.01);
    }

    #[test]
    fn ruler_click_maps_to_row_and_hits_nearest_hunk() {
        assert_eq!(row_for_ruler_y(0.0, 400.0, 100), 0);
        assert_eq!(row_for_ruler_y(400.0, 400.0, 100), 99);
        assert_eq!(row_for_ruler_y(200.0, 400.0, 101), 50);

        let markers = vec![
            OverviewMarker {
                top_px: 20.0,
                height_px: 4.0,
                has_delete: true,
                has_insert: true,
                hunk_index: 0,
                is_active: true,
            },
            OverviewMarker {
                top_px: 300.0,
                height_px: 8.0,
                has_delete: false,
                has_insert: true,
                hunk_index: 1,
                is_active: false,
            },
        ];
        assert_eq!(nearest_hunk_for_ruler_y(&markers, 22.0, 4.0), Some(0));
        assert_eq!(nearest_hunk_for_ruler_y(&markers, 304.0, 4.0), Some(1));
        assert_eq!(nearest_hunk_for_ruler_y(&markers, 150.0, 4.0), None);
    }
}
