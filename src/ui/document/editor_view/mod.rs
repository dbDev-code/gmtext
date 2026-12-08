//! Native editable text view backed by the `gpui-component` Rope editor.
//!
//! The view owns only presentation preferences and cursor polling. All text
//! mutations stay inside `EditorState`, so IME, undo, selection and clipboard
//! behaviour remain the component's responsibility.

use std::path::Path;
use std::time::Duration;

use gpui::{
    App, AppContext as _, Context, DispatchPhase, Entity, IntoElement, ParentElement as _, Render,
    ScrollEvent, SharedString, Styled as _, Subscription, Task, Window, div, px, relative,
};
use gpui_component::ActiveTheme as _;
use gpui_component::input::{
    Editor, EditorState, GutterDecoration, GutterDecorationCollection, InputEvent,
    OverviewRulerDecoration, OverviewRulerDecorationCollection, OverviewRulerLane, RopeExt as _,
    TabSize,
};

use crate::actions::{ZoomIn, ZoomOut};
use crate::git::{GutterDiffKind, GutterDiffMark};
use crate::ui::styles::{active_style_spec, diff_colors};

pub mod search;

pub use search::{EditorSearchBar, EditorSearchEvent};

/// Events emitted to the containing `TabSession`.
#[derive(Debug, Clone, Copy)]
pub enum EditorViewEvent {
    ContentChanged,
    CursorMoved { line: usize },
}

impl gpui::EventEmitter<EditorViewEvent> for EditorView {}

/// Editable text view preferences.
#[derive(Debug, Clone, Copy)]
pub struct EditorPrefs {
    pub font_size: f32,
    pub line_height: f32,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    pub auto_close_brackets: bool,
    pub tab_size: u8,
    pub insert_spaces: bool,
}

/// One editable buffer.
pub struct EditorView {
    state: Entity<EditorState>,
    prefs: EditorPrefs,
    last_cursor: (usize, usize),
    suppress_change_event: bool,
    cursor_poll_task: Option<Task<()>>,
    git_marks: Vec<GutterDiffMark>,
    git_gutter: Option<GutterDecorationCollection>,
    git_ruler: Option<OverviewRulerDecorationCollection>,
    _subs: Vec<Subscription>,
}

impl EditorView {
    pub fn new(
        text: &str,
        language: impl Into<SharedString>,
        prefs: EditorPrefs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let language = language.into();
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language.clone())
                .soft_wrap(prefs.word_wrap)
                .line_number(prefs.show_line_numbers)
                .auto_close(prefs.auto_close_brackets)
                .tab_size(TabSize {
                    tab_size: usize::from(prefs.tab_size),
                    hard_tabs: !prefs.insert_spaces,
                })
                .active_line_only_when_focused(false)
                .searchable(false)
                .default_value(text)
        });
        let sub = cx.subscribe_in(&state, window, Self::on_state_event);
        let mut view = Self {
            state,
            prefs,
            last_cursor: (0, 0),
            suppress_change_event: false,
            cursor_poll_task: None,
            git_marks: Vec::new(),
            git_gutter: None,
            git_ruler: None,
            _subs: vec![sub],
        };
        view.last_cursor = view.cursor_position(cx);
        view
    }

    /// Starts the focus-scoped cursor polling loop while the editor holds focus.
    fn start_cursor_poll(&mut self, cx: &mut Context<Self>) {
        if self.cursor_poll_task.is_some() {
            return;
        }
        self.cursor_poll_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let alive = this
                    .update(cx, |this, cx| {
                        let position = this.cursor_position(cx);
                        if position != this.last_cursor {
                            this.last_cursor = position;
                            cx.emit(EditorViewEvent::CursorMoved { line: position.0 });
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        }));
    }

    fn stop_cursor_poll(&mut self) {
        self.cursor_poll_task = None;
    }

    fn on_state_event(
        &mut self,
        _state: &Entity<EditorState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.last_cursor = self.cursor_position(cx);
                if !self.suppress_change_event {
                    cx.emit(EditorViewEvent::ContentChanged);
                }
            }
            InputEvent::Focus => {
                self.last_cursor = self.cursor_position(cx);
                cx.emit(EditorViewEvent::CursorMoved {
                    line: self.last_cursor.0,
                });
                self.start_cursor_poll(cx);
            }
            InputEvent::Blur => {
                self.stop_cursor_poll();
            }
            _ => {}
        }
    }

    pub fn state(&self) -> &Entity<EditorState> {
        &self.state
    }

    pub fn current_text(&self, cx: &App) -> String {
        self.state.read(cx).value().to_string()
    }

    pub fn matches_str(&self, expected: &str, cx: &App) -> bool {
        let state = self.state.read(cx);
        state.text().len() == expected.len() && state.value().as_ref() == expected
    }

    pub fn cursor_position(&self, cx: &App) -> (usize, usize) {
        let state = self.state.read(cx);
        let text = state.text();
        let cursor = state.cursor().min(text.len());
        let position = text.offset_to_position(cursor);
        (position.line as usize, position.character as usize)
    }

    pub fn line_count(&self, cx: &App) -> usize {
        self.state.read(cx).text().lines_len().max(1)
    }

    pub fn selected_text(&self, cx: &App) -> Option<String> {
        let state = self.state.read(cx);
        let range = state.selected_range();
        if range.is_empty() {
            return None;
        }
        let text = state.text();
        let start = range.start.min(text.len());
        let end = range.end.min(text.len());
        Some(text.slice(start..end).to_string())
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| state.focus(window, cx));
        self.start_cursor_poll(cx);
    }

    /// Replaces the buffer without emitting `ContentChanged` or keeping undo
    /// history. Used when discarding a draft and reloading the disk version.
    pub fn set_text_silent(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.suppress_change_event = true;
        self.state.update(cx, |state, cx| {
            state.set_value(text, window, cx);
        });
        self.suppress_change_event = false;
        self.last_cursor = self.cursor_position(cx);
        cx.notify();
    }

    /// Replaces the buffer silently (no `ContentChanged` event / undo history)
    /// while preserving the clamped byte offset of the caret.
    pub fn set_text_silent_preserving_cursor(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prev_cursor = self.state.read(cx).cursor();
        self.set_text_silent(text, window, cx);
        self.state.update(cx, |state, cx| {
            let clamped = prev_cursor.min(state.text().len());
            state.set_selected_range(clamped..clamped, cx);
        });
        self.last_cursor = self.cursor_position(cx);
    }

    /// Replaces the whole buffer as one undoable edit.
    pub fn replace_text_undoable(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.update(cx, |state, cx| {
            state.replace_all(text, window, cx);
        });
        self.last_cursor = self.cursor_position(cx);
        cx.notify();
    }

    /// Moves the caret without changing window focus.
    pub fn move_to_line(&mut self, zero_based_line: usize, cx: &mut Context<Self>) {
        let offset = {
            let state = self.state.read(cx);
            let last_line = state.text().lines_len().saturating_sub(1);
            let line = zero_based_line.min(last_line);
            state.text().line_start_offset(line)
        };
        self.state.update(cx, |state, cx| {
            state.set_selected_range(offset..offset, cx);
        });
    }

    pub fn jump_to_line(
        &mut self,
        zero_based_line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = {
            let state = self.state.read(cx);
            let last_line = state.text().lines_len().saturating_sub(1);
            let line = zero_based_line.min(last_line);
            state.text().line_start_offset(line)
        };
        self.state.update(cx, |state, cx| {
            state.set_selected_range(offset..offset, cx);
            state.focus(window, cx);
        });
    }

    pub fn set_preferences(
        &mut self,
        prefs: EditorPrefs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prefs = prefs;
        self.state.update(cx, |state, cx| {
            state.set_soft_wrap(prefs.word_wrap, window, cx);
            state.set_line_number(prefs.show_line_numbers, window, cx);
            state.set_auto_close(prefs.auto_close_brackets, window, cx);
            state.set_tab_size(
                TabSize {
                    tab_size: usize::from(prefs.tab_size),
                    hard_tabs: !prefs.insert_spaces,
                },
                cx,
            );
        });
        cx.notify();
    }

    pub fn set_language(&mut self, language: &str, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| {
            state.set_highlighter(language, cx);
        });
        cx.notify();
    }

    pub fn set_git_gutter_marks(&mut self, marks: Vec<GutterDiffMark>, cx: &mut Context<Self>) {
        if self.git_marks == marks {
            return;
        }
        self.git_marks = marks;
        self.reapply_git_gutter_colors(cx);
    }

    pub fn reapply_git_gutter_colors(&mut self, cx: &mut Context<Self>) {
        if self.git_marks.is_empty() {
            if let Some(col) = self.git_gutter.take() {
                col.dispose(cx);
            }
            if let Some(col) = self.git_ruler.take() {
                col.dispose(cx);
            }
            return;
        }

        let colors = cx.theme().colors;
        let spec = active_style_spec(cx);
        let diff_c = diff_colors(&spec, &colors);

        let (gutter_decs, ruler_decs) = {
            let state = self.state.read(cx);
            let text = state.text();
            let total_len = text.len();
            let last_line = text.lines_len().saturating_sub(1);
            let mut gutters = Vec::with_capacity(self.git_marks.len());
            let mut rulers = Vec::with_capacity(self.git_marks.len());

            for mark in &self.git_marks {
                let color = match mark.kind {
                    GutterDiffKind::Added => diff_c.insert_fg,
                    GutterDiffKind::Modified => colors.primary,
                    GutterDiffKind::Deleted => diff_c.delete_fg,
                };
                let range = match mark.kind {
                    GutterDiffKind::Deleted => {
                        let off = if mark.start_line > last_line {
                            total_len
                        } else {
                            text.line_start_offset(mark.start_line).min(total_len)
                        };
                        off..off
                    }
                    GutterDiffKind::Added | GutterDiffKind::Modified => {
                        let start_line = mark.start_line.min(last_line);
                        let end_line = mark
                            .end_line
                            .saturating_sub(1)
                            .max(start_line)
                            .min(last_line);
                        let start_off = text.line_start_offset(start_line).min(total_len);
                        let mut end_off =
                            text.line_end_offset(end_line).max(start_off).min(total_len);
                        if end_off == start_off && start_off < total_len {
                            // Blank inserted lines have start == end before `\n`; cover the newline byte
                            // so `GutterDecoration` paints a full-line bar instead of a deletion tick.
                            end_off = (start_off + 1).min(total_len);
                        }
                        start_off..end_off
                    }
                };
                gutters.push(GutterDecoration::new(range.clone()).with_color(color));
                rulers.push(
                    OverviewRulerDecoration::new(range)
                        .with_lane(OverviewRulerLane::Left)
                        .with_color(color.opacity(0.85)),
                );
            }
            (gutters, rulers)
        };

        if let Some(col) = &self.git_gutter {
            col.set(gutter_decs, cx);
        } else {
            let col = self.state.update(cx, |state, cx| {
                state.create_gutter_decorations_collection(gutter_decs, cx)
            });
            self.git_gutter = Some(col);
        }

        if let Some(col) = &self.git_ruler {
            col.set(ruler_decs, cx);
        } else {
            let col = self.state.update(cx, |state, cx| {
                state.create_overview_ruler_decorations_collection(ruler_decs, cx)
            });
            self.git_ruler = Some(col);
        }
    }
}

impl Render for EditorView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mono_font = cx.theme().mono_font_family.clone();
        let line_h = (self.prefs.font_size * self.prefs.line_height)
            .round()
            .max(18.0);
        div()
            .size_full()
            .relative()
            .bg(colors.background)
            .child(
                Editor::new(&self.state)
                    .appearance(false)
                    .bordered(false)
                    .w_full()
                    .h(relative(1.0))
                    .font_family(mono_font)
                    .text_size(px(self.prefs.font_size))
                    .line_height(px(line_h)),
            )
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        window.on_mouse_event(move |ev: &ScrollEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture
                                && bounds.contains(&ev.position)
                                && (ev.modifiers.control || ev.modifiers.platform)
                            {
                                let delta = ev.delta.pixel_delta(px(line_h));
                                if delta.y > px(0.) {
                                    window.dispatch_action(Box::new(ZoomIn), cx);
                                    cx.stop_propagation();
                                } else if delta.y < px(0.) {
                                    window.dispatch_action(Box::new(ZoomOut), cx);
                                    cx.stop_propagation();
                                }
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}

/// Maps a file path to the editor's language token.
pub fn language_for_path(path: &Path) -> &'static str {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return "plaintext";
    };
    match ext.to_ascii_lowercase().as_str() {
        "rs" => "rust",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "mts" | "cts" | "tsx" => "typescript",
        "json" | "jsonc" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "md" | "markdown" | "mdx" => "markdown",
        "py" => "python",
        "sh" | "bash" | "zsh" | "fish" => "shell",
        "html" | "htm" => "html",
        "css" | "scss" | "less" => "css",
        "go" => "go",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" => "cpp",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "lua" => "lua",
        "php" => "php",
        "sql" => "sql",
        "xml" => "xml",
        "dockerfile" => "dockerfile",
        "ini" | "cfg" | "conf" => "ini",
        _ => "plaintext",
    }
}
