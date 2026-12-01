//! Resizable Split View pairing `TextViewport` (left) and `MarkdownView` (right).

use gpui::{AnyElement, App, Entity, IntoElement, ParentElement as _, Styled as _, Window, div};
use gpui_component::resizable::{h_resizable, resizable_panel};

use crate::ui::document::markdown_view::MarkdownView;
use crate::ui::document::text_viewport::TextViewport;

/// Renders a horizontally resizable split view for Source + Preview Markdown modes.
pub fn render_split_view(
    id: impl Into<gpui::ElementId>,
    text_viewport: &Entity<TextViewport>,
    markdown_view: &Entity<MarkdownView>,
    _window: &mut Window,
    _cx: &mut App,
) -> AnyElement {
    div()
        .size_full()
        .child(
            h_resizable(id)
                .child(resizable_panel().child(text_viewport.clone()))
                .child(resizable_panel().child(markdown_view.clone())),
        )
        .into_any_element()
}
