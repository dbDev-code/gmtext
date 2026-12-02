//! Resizable Split View pairing `TextViewport` (left) and `MarkdownView` (right).

use gpui::{AnyElement, App, Entity, IntoElement, ParentElement as _, Styled as _, Window, div};
use gpui_component::resizable::{h_resizable, resizable_panel};

use crate::ui::document::markdown_view::MarkdownView;

/// Split view with any left-hand source view (read-only or editable).
pub fn render_split_view_with(
    id: impl Into<gpui::ElementId>,
    source: AnyElement,
    markdown_view: &Entity<MarkdownView>,
    _window: &mut Window,
    _cx: &mut App,
) -> AnyElement {
    div()
        .size_full()
        .child(
            h_resizable(id)
                .child(resizable_panel().child(source))
                .child(resizable_panel().child(markdown_view.clone())),
        )
        .into_any_element()
}
