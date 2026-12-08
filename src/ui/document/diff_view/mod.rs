//! Text diff tab: compare with saved, two sources, or a scratch paste.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement,
    ListAlignment, ListOffset, ListState, Pixels, Render, ScrollStrategy, Task,
    UniformListScrollHandle, WeakEntity, Window, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::input::{InputEvent, TextareaState};

use crate::config::{AppConfig, DefaultDiffLayout};
use crate::engine::diff::{DiffError, DiffResult, MAX_DIFF_BYTES, compute_diff, revert_hunk};
use crate::engine::{Document, LineSpan, ViewportHighlighter, buffer::normalize_to_lf};
use crate::git::{GitChangeKind, GitDiffSection, GitFileDiffPayload};
use crate::i18n::{Locale, strings};
use crate::session::SessionStore;
use crate::ui::document::tab_session::TabSession;

mod overview;
mod render;

/// Presentation settings derived from `AppConfig`.
#[derive(Debug, Clone, Copy)]
pub struct DiffPrefs {
    pub font_size: f32,
    pub line_height: f32,
    pub word_wrap: bool,
    pub default_layout: DiffLayoutMode,
    pub locale: Locale,
}

impl DiffPrefs {
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            font_size: config.font_size,
            line_height: config.line_height,
            word_wrap: config.word_wrap,
            default_layout: match config.default_diff_layout {
                DefaultDiffLayout::SideBySide => DiffLayoutMode::SideBySide,
                DefaultDiffLayout::Unified => DiffLayoutMode::Unified,
            },
            locale: config.locale,
        }
    }
}

/// Snapshot of diff stats surfaced to the shell status bar.
#[derive(Debug, Clone, Copy)]
pub struct DiffSummary {
    pub added: usize,
    pub deleted: usize,
    pub current_hunk: usize,
    pub hunk_count: usize,
    pub layout: DiffLayoutMode,
    pub word_wrap: bool,
    pub loading: bool,
    pub editing_inputs: bool,
}

/// Which pair of texts produced this tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffSourceKind {
    CompareWithSaved,
    TwoSources,
    ScratchPaste,
    GitDiff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitDiffTarget {
    pub repo_root: PathBuf,
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub section: GitDiffSection,
    pub kind: GitChangeKind,
    pub orig_path: Option<String>,
    pub can_revert_hunk: bool,
}

#[derive(Debug, Clone)]
pub enum DiffViewEvent {
    OpenSourceFile { path: PathBuf, line: Option<usize> },
    PinRequested,
    RevertGitHunk { abs_path: PathBuf, new_text: String },
}

impl gpui::EventEmitter<DiffViewEvent> for DiffView {}

/// Presentation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffLayoutMode {
    #[default]
    SideBySide,
    Unified,
}

/// Which baseline a `CompareWithSaved` diff compares the live buffer against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompareBaseline {
    #[default]
    DiskSaved,
    SessionOpened,
}

pub(super) const DEFAULT_SPLIT_RATIO: f32 = 0.5;
pub(super) const MIN_SPLIT_RATIO: f32 = 0.20;
pub(super) const MAX_SPLIT_RATIO: f32 = 0.80;

pub(super) fn compute_split_ratio(pointer_x: f32, origin_x: f32, width: f32) -> f32 {
    if width <= 1.0 {
        return DEFAULT_SPLIT_RATIO;
    }
    ((pointer_x - origin_x) / width).clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO)
}

/// A standalone diff tab.
pub struct DiffView {
    tab_id: String,
    source: DiffSourceKind,
    compare_baseline: CompareBaseline,
    layout: DiffLayoutMode,
    title: String,
    left_label: String,
    right_label: String,
    target: Option<WeakEntity<TabSession>>,
    git_target: Option<GitDiffTarget>,
    is_preview: bool,
    file_path: Option<PathBuf>,
    highlighter: Option<Arc<ViewportHighlighter>>,
    left_syntax: Arc<Vec<Vec<LineSpan>>>,
    right_syntax: Arc<Vec<Vec<LineSpan>>>,
    syntax_dark: bool,
    saved_text: String,
    current_text: String,
    result: Option<Arc<DiffResult>>,
    loading: bool,
    error: Option<String>,
    current_hunk: usize,
    left_editor: Option<Entity<TextareaState>>,
    right_editor: Option<Entity<TextareaState>>,
    editing_inputs: bool,
    generation: u64,
    debounce_task: Option<Task<()>>,
    scroll_handle: UniformListScrollHandle,
    wrap_list_state: ListState,
    side_h_scroll: f32,
    split_ratio: f32,
    split_dragging: bool,
    rows_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    overview_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    overview_dragging: bool,
    focus_handle: FocusHandle,
    font_size: f32,
    line_height: f32,
    word_wrap: bool,
    locale: Locale,
    _subs: Vec<gpui::Subscription>,
}

impl Focusable for DiffView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl DiffView {
    pub fn new_compare(
        target: WeakEntity<TabSession>,
        title: String,
        saved_text: String,
        current_text: String,
        prefs: DiffPrefs,
        cx: &mut Context<Self>,
    ) -> Self {
        let s = strings(prefs.locale);
        Self::new_compare_with_baseline(
            target,
            title,
            s.editor_compare_saved.to_owned(),
            s.editor_status_editable.to_owned(),
            saved_text,
            current_text,
            CompareBaseline::DiskSaved,
            prefs,
            cx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_compare_with_baseline(
        target: WeakEntity<TabSession>,
        title: String,
        left_label: String,
        right_label: String,
        baseline_text: String,
        current_text: String,
        baseline_kind: CompareBaseline,
        prefs: DiffPrefs,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::empty(title, DiffSourceKind::CompareWithSaved, prefs, cx);
        view.compare_baseline = baseline_kind;
        view.target = Some(target);
        view.left_label = left_label;
        view.right_label = right_label;
        view.saved_text = normalize_to_lf(&baseline_text);
        view.current_text = normalize_to_lf(&current_text);
        view.recompute(false, cx);
        view
    }

    pub fn new_two_sources(
        title: String,
        left_label: String,
        right_label: String,
        left_text: String,
        right_text: String,
        prefs: DiffPrefs,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::empty(title, DiffSourceKind::TwoSources, prefs, cx);
        view.left_label = left_label;
        view.right_label = right_label;
        view.saved_text = normalize_to_lf(&left_text);
        view.current_text = normalize_to_lf(&right_text);
        view.recompute(false, cx);
        view
    }

    pub fn new_git_diff(
        git_target: GitDiffTarget,
        payload: GitFileDiffPayload,
        is_preview: bool,
        prefs: DiffPrefs,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = git_target.rel_path.clone();
        let mut view = Self::empty(title, DiffSourceKind::GitDiff, prefs, cx);
        view.set_git_diff(git_target, payload, is_preview, false, cx);
        view
    }

    pub fn new_scratch(
        title: String,
        prefs: DiffPrefs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_scratch_with_texts(title, String::new(), String::new(), prefs, window, cx)
    }

    pub fn new_scratch_with_texts(
        title: String,
        left_text: String,
        right_text: String,
        prefs: DiffPrefs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::empty(title, DiffSourceKind::ScratchPaste, prefs, cx);
        let s = strings(prefs.locale);
        view.left_label = s.editor_diff_scratch_left.to_owned();
        view.right_label = s.editor_diff_scratch_right.to_owned();
        let left_val = normalize_to_lf(&left_text);
        let right_val = normalize_to_lf(&right_text);
        let has_texts = !left_val.is_empty() || !right_val.is_empty();
        let left = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(s.editor_diff_scratch_left_placeholder)
                .default_value(left_val.clone())
        });
        let right = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(s.editor_diff_scratch_right_placeholder)
                .default_value(right_val.clone())
        });
        let left_sub = cx.subscribe_in(&left, window, Self::on_scratch_event);
        let right_sub = cx.subscribe_in(&right, window, Self::on_scratch_event);
        view.left_editor = Some(left);
        view.right_editor = Some(right);
        view.saved_text = left_val;
        view.current_text = right_val;
        view.editing_inputs = !has_texts;
        view._subs = vec![left_sub, right_sub];
        if has_texts {
            view.recompute(false, cx);
        }
        view
    }

    fn empty(
        title: String,
        source: DiffSourceKind,
        prefs: DiffPrefs,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            tab_id: crate::session::new_tab_id(),
            source,
            compare_baseline: CompareBaseline::DiskSaved,
            layout: prefs.default_layout,
            title,
            left_label: String::new(),
            right_label: String::new(),
            target: None,
            git_target: None,
            is_preview: false,
            file_path: None,
            highlighter: None,
            left_syntax: Arc::new(Vec::new()),
            right_syntax: Arc::new(Vec::new()),
            syntax_dark: cx.theme().is_dark(),
            saved_text: String::new(),
            current_text: String::new(),
            result: None,
            loading: false,
            error: None,
            current_hunk: 0,
            left_editor: None,
            right_editor: None,
            editing_inputs: false,
            generation: 0,
            debounce_task: None,
            scroll_handle: UniformListScrollHandle::new(),
            wrap_list_state: ListState::new(0, ListAlignment::Top, px(240.0)),
            side_h_scroll: 0.0,
            split_ratio: DEFAULT_SPLIT_RATIO,
            split_dragging: false,
            rows_bounds: Rc::new(Cell::new(None)),
            overview_bounds: Rc::new(Cell::new(None)),
            overview_dragging: false,
            focus_handle: cx.focus_handle(),
            font_size: prefs.font_size,
            line_height: prefs.line_height,
            word_wrap: prefs.word_wrap,
            locale: prefs.locale,
            _subs: Vec::new(),
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
    }

    pub fn targets_session(&self, session: &Entity<TabSession>) -> bool {
        self.target
            .as_ref()
            .is_some_and(|weak| weak.entity_id() == session.entity_id())
    }

    pub fn draft_bodies(&self) -> (String, String, String, String) {
        (
            self.left_draft_id(),
            self.saved_text.clone(),
            self.right_draft_id(),
            self.current_text.clone(),
        )
    }

    pub fn tab_id(&self) -> &str {
        &self.tab_id
    }

    pub fn adopt_tab_id(&mut self, tab_id: String) {
        self.tab_id = tab_id;
    }

    pub fn left_draft_id(&self) -> String {
        format!("{}-left", self.tab_id)
    }

    pub fn right_draft_id(&self) -> String {
        format!("{}-right", self.tab_id)
    }

    pub fn persisted_tab(&self) -> crate::session::PersistedTab {
        use crate::engine::buffer::LineEnding;
        use crate::engine::encoding::TextEncoding;
        use crate::session::{PersistedTab, PersistedTabKind};

        PersistedTab {
            id: self.tab_id.clone(),
            kind: PersistedTabKind::Diff {
                title: self.title.clone(),
                left_label: self.left_label.clone(),
                right_label: self.right_label.clone(),
                left_path: None,
                right_path: None,
                left_draft_id: Some(self.left_draft_id()),
                right_draft_id: Some(self.right_draft_id()),
                is_scratch: self.is_scratch(),
            },
            dirty: false,
            encoding: TextEncoding::Utf8,
            line_ending: LineEnding::Lf,
            active_line: 0,
            active_col: 0,
            view_mode: None,
        }
    }

    pub fn write_drafts(&self, store: &SessionStore) {
        let _ = store.write_draft(&self.left_draft_id(), &self.saved_text);
        let _ = store.write_draft(&self.right_draft_id(), &self.current_text);
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn is_scratch(&self) -> bool {
        self.source == DiffSourceKind::ScratchPaste
    }

    pub fn is_git_diff(&self) -> bool {
        self.source == DiffSourceKind::GitDiff
    }

    pub fn is_preview(&self) -> bool {
        self.is_preview
    }

    pub fn pin(&mut self, cx: &mut Context<Self>) {
        if self.is_preview {
            self.is_preview = false;
            cx.emit(DiffViewEvent::PinRequested);
            cx.notify();
        }
    }

    pub fn git_target(&self) -> Option<&GitDiffTarget> {
        self.git_target.as_ref()
    }

    pub fn matches_git_target(
        &self,
        repo_root: &Path,
        rel_path: &str,
        section: GitDiffSection,
    ) -> bool {
        self.git_target.as_ref().is_some_and(|t| {
            t.repo_root == repo_root && t.rel_path == rel_path && t.section == section
        })
    }

    pub fn set_file_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.file_path = Some(path.clone());
        self.highlighter = Some(Arc::new(ViewportHighlighter::for_path(&path)));
        self.recompute(true, cx);
    }

    pub fn set_git_diff(
        &mut self,
        git_target: GitDiffTarget,
        payload: GitFileDiffPayload,
        is_preview: bool,
        preserve_scroll: bool,
        cx: &mut Context<Self>,
    ) {
        let same_target = self.git_target.as_ref() == Some(&git_target);
        let new_error = if payload.is_binary {
            Some(strings(self.locale).git_binary_file.to_owned())
        } else if payload.too_large {
            Some(strings(self.locale).editor_diff_too_large.to_owned())
        } else {
            None
        };
        if same_target
            && self.saved_text == payload.left_text
            && self.current_text == payload.right_text
            && self.left_label == payload.left_label
            && self.right_label == payload.right_label
            && self.error == new_error
        {
            if !is_preview && self.is_preview {
                self.is_preview = false;
                cx.emit(DiffViewEvent::PinRequested);
                cx.notify();
            }
            return;
        }

        self.source = DiffSourceKind::GitDiff;
        self.title = git_target.rel_path.clone();
        self.file_path = Some(git_target.abs_path.clone());
        self.highlighter = Some(Arc::new(ViewportHighlighter::for_path(
            &git_target.abs_path,
        )));
        self.git_target = Some(git_target);
        self.is_preview = is_preview;
        self.left_label = payload.left_label;
        self.right_label = payload.right_label;
        self.saved_text = payload.left_text;
        self.current_text = payload.right_text;
        if let Some(err) = new_error {
            self.generation = self.generation.wrapping_add(1);
            self.loading = false;
            self.result = None;
            self.left_syntax = Arc::new(Vec::new());
            self.right_syntax = Arc::new(Vec::new());
            self.error = Some(err);
            self.reset_scroll_states();
            cx.notify();
            return;
        }
        self.recompute(preserve_scroll, cx);
    }

    pub fn set_layout(&mut self, layout: DiffLayoutMode, cx: &mut Context<Self>) {
        self.layout = layout;
        self.side_h_scroll = 0.0;
        self.reset_scroll_states();
        self.scroll_handle.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    pub fn toggle_word_wrap(&mut self, cx: &mut Context<Self>) {
        self.word_wrap = !self.word_wrap;
        self.side_h_scroll = 0.0;
        self.reset_scroll_states();
        self.scroll_handle.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    pub fn set_preferences(
        &mut self,
        prefs: DiffPrefs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale_changed = self.locale != prefs.locale;
        self.font_size = prefs.font_size;
        self.line_height = prefs.line_height;
        self.word_wrap = prefs.word_wrap;
        self.locale = prefs.locale;
        if locale_changed {
            let s = strings(prefs.locale);
            if let Some(left) = &self.left_editor {
                left.update(cx, |inp, cx| {
                    inp.set_placeholder(s.editor_diff_scratch_left_placeholder, window, cx);
                });
            }
            if let Some(right) = &self.right_editor {
                right.update(cx, |inp, cx| {
                    inp.set_placeholder(s.editor_diff_scratch_right_placeholder, window, cx);
                });
            }
        }
        self.reset_scroll_states();
        cx.notify();
    }

    pub fn summary(&self) -> DiffSummary {
        let (added, deleted, hunk_count) = self
            .result
            .as_ref()
            .map(|r| (r.total_added, r.total_deleted, r.hunks.len()))
            .unwrap_or((0, 0, 0));
        DiffSummary {
            added,
            deleted,
            current_hunk: hunk_count.min(self.current_hunk),
            hunk_count,
            layout: self.layout,
            word_wrap: self.word_wrap,
            loading: self.loading,
            editing_inputs: self.is_scratch() && self.editing_inputs,
        }
    }

    fn reset_scroll_states(&mut self) {
        let count = self
            .result
            .as_ref()
            .map(|r| match self.layout {
                DiffLayoutMode::SideBySide => r.side_by_side.len(),
                DiffLayoutMode::Unified => r.unified.len(),
            })
            .unwrap_or(0);
        self.wrap_list_state.reset(count);
    }

    fn row_height(&self) -> f32 {
        (self.font_size * self.line_height).round().max(26.0)
    }

    pub(super) fn can_revert(&self) -> bool {
        (self.source == DiffSourceKind::CompareWithSaved && self.target.is_some())
            || (self.source == DiffSourceKind::GitDiff
                && self.git_target.as_ref().is_some_and(|t| t.can_revert_hunk))
    }

    pub(super) fn stop_overview_drag(&mut self, cx: &mut Context<Self>) {
        if self.overview_dragging {
            self.overview_dragging = false;
            cx.notify();
        }
    }

    pub(super) fn set_split_ratio(&mut self, ratio: f32, cx: &mut Context<Self>) {
        let clamped = ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO);
        if (self.split_ratio - clamped).abs() < 0.0005 {
            return;
        }
        self.split_ratio = clamped;
        if self.word_wrap && self.layout == DiffLayoutMode::SideBySide {
            let top = self.wrap_list_state.logical_scroll_top();
            self.reset_scroll_states();
            self.wrap_list_state.scroll_to(top);
        }
        cx.notify();
    }

    pub(super) fn update_split_from_x(&mut self, window_x: Pixels, cx: &mut Context<Self>) {
        let Some(bounds) = self.rows_bounds.get() else {
            return;
        };
        let ratio = compute_split_ratio(
            f32::from(window_x),
            f32::from(bounds.origin.x),
            f32::from(bounds.size.width),
        );
        self.set_split_ratio(ratio, cx);
    }

    pub(super) fn reset_split_ratio(&mut self, cx: &mut Context<Self>) {
        let was_dragging = self.split_dragging;
        let prev_ratio = self.split_ratio;
        self.split_dragging = false;
        self.set_split_ratio(DEFAULT_SPLIT_RATIO, cx);
        if was_dragging && (prev_ratio - self.split_ratio).abs() < 0.0005 {
            cx.notify();
        }
    }

    pub(super) fn stop_split_drag(&mut self, cx: &mut Context<Self>) {
        if self.split_dragging {
            self.split_dragging = false;
            cx.notify();
        }
    }

    pub(super) fn jump_from_overview_y(&mut self, window_y: Pixels, cx: &mut Context<Self>) {
        let Some(bounds) = self.overview_bounds.get() else {
            return;
        };
        let Some(result) = &self.result else {
            return;
        };
        let track_h = f32::from(bounds.size.height);
        let total_rows = overview::total_rows_for_layout(result, self.layout);
        if total_rows == 0 || track_h <= 1.0 {
            return;
        }
        let local_y = f32::from(window_y - bounds.origin.y).clamp(0.0, track_h);
        let markers =
            overview::compute_overview_markers(result, self.layout, self.current_hunk, track_h);
        if let Some(hunk_idx) = overview::nearest_hunk_for_ruler_y(&markers, local_y, 4.0) {
            self.current_hunk = hunk_idx;
        }
        let target_row = overview::row_for_ruler_y(local_y, track_h, total_rows);
        if self.word_wrap {
            let half_rows = ((track_h / self.row_height().max(1.0)) * 0.5).floor() as usize;
            let top_row = target_row.saturating_sub(half_rows);
            self.wrap_list_state.scroll_to(ListOffset {
                item_ix: top_row,
                offset_in_item: px(0.0),
            });
        } else {
            self.scroll_handle
                .scroll_to_item(target_row, ScrollStrategy::Center);
        }
        cx.notify();
    }

    pub fn current_hunk(&self) -> (usize, usize) {
        (
            self.result
                .as_ref()
                .map(|result| result.hunks.len())
                .unwrap_or(0)
                .min(self.current_hunk),
            self.result
                .as_ref()
                .map(|result| result.hunks.len())
                .unwrap_or(0),
        )
    }

    pub fn next_hunk(&mut self, cx: &mut Context<Self>) {
        let Some(result) = &self.result else {
            return;
        };
        if result.hunks.is_empty() {
            return;
        }
        self.current_hunk = (self.current_hunk + 1) % result.hunks.len();
        self.scroll_to_current_hunk();
        cx.notify();
    }

    pub fn prev_hunk(&mut self, cx: &mut Context<Self>) {
        let Some(result) = &self.result else {
            return;
        };
        if result.hunks.is_empty() {
            return;
        }
        self.current_hunk = if self.current_hunk == 0 {
            result.hunks.len() - 1
        } else {
            self.current_hunk - 1
        };
        self.scroll_to_current_hunk();
        cx.notify();
    }

    fn scroll_to_current_hunk(&self) {
        let Some(result) = &self.result else {
            return;
        };
        let Some(hunk) = result.hunks.get(self.current_hunk) else {
            return;
        };
        let row = match self.layout {
            DiffLayoutMode::SideBySide => hunk.first_side_row,
            DiffLayoutMode::Unified => hunk.first_unified_row,
        };
        if self.word_wrap {
            self.wrap_list_state.scroll_to_reveal_item(row);
        } else {
            self.scroll_handle
                .scroll_to_item(row, ScrollStrategy::Center);
        }
    }

    fn recompute(&mut self, preserve_scroll: bool, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.loading = !preserve_scroll;
        self.error = None;
        let left = self.saved_text.clone();
        let right = self.current_text.clone();
        let highlighter = self.highlighter.clone();
        let is_dark = cx.theme().is_dark();
        self.syntax_dark = is_dark;
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let res = compute_diff(&left, &right);
                    let (left_hl, right_hl) = if res.is_ok()
                        && let Some(hl) = highlighter.filter(|h| h.is_active())
                    {
                        let l_lines: Vec<&str> = left.lines().collect();
                        let r_lines: Vec<&str> = right.lines().collect();
                        (
                            hl.highlight_lines(&l_lines, is_dark),
                            hl.highlight_lines(&r_lines, is_dark),
                        )
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    (res, left_hl, right_hl)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.loading = false;
                let (result, left_hl, right_hl) = outcome;
                match result {
                    Ok(result) => {
                        let prev_scroll = this.wrap_list_state.logical_scroll_top();
                        let max_hunk = result.hunks.len().saturating_sub(1);
                        this.result = Some(Arc::new(result));
                        this.left_syntax = Arc::new(left_hl);
                        this.right_syntax = Arc::new(right_hl);
                        this.error = None;
                        this.reset_scroll_states();
                        if preserve_scroll {
                            this.current_hunk = this.current_hunk.min(max_hunk);
                            if this.word_wrap {
                                this.wrap_list_state.scroll_to(prev_scroll);
                            }
                        } else {
                            this.current_hunk = 0;
                            this.side_h_scroll = 0.0;
                            this.scroll_handle.scroll_to_item(0, ScrollStrategy::Top);
                        }
                    }
                    Err(DiffError::TooLarge { .. }) => {
                        this.result = None;
                        this.left_syntax = Arc::new(Vec::new());
                        this.right_syntax = Arc::new(Vec::new());
                        this.reset_scroll_states();
                        this.error = Some(strings(this.locale).editor_diff_too_large.to_owned());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn refresh_syntax_for_theme(&mut self, is_dark: bool, cx: &mut Context<Self>) {
        if self.syntax_dark == is_dark {
            return;
        }
        self.syntax_dark = is_dark;
        if self.highlighter.as_ref().is_some_and(|h| h.is_active()) && self.result.is_some() {
            self.recompute(true, cx);
        }
    }

    /// Reloads the target buffer and baseline text.
    pub fn refresh_compare(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.target.as_ref().and_then(|target| target.upgrade()) else {
            return;
        };
        let (path, current, is_dirty, opened_text) = {
            let session = target.read(cx);
            (
                session.document().path().to_path_buf(),
                session.editor_text(cx).unwrap_or_default(),
                session.is_dirty(),
                session.opened_text(),
            )
        };
        self.current_text = normalize_to_lf(&current);
        let s = strings(self.locale);
        if (self.compare_baseline == CompareBaseline::SessionOpened
            || (!is_dirty
                && opened_text
                    .as_ref()
                    .is_some_and(|orig| orig.as_ref() != self.current_text)))
            && let Some(opened) = opened_text
        {
            self.compare_baseline = CompareBaseline::SessionOpened;
            self.left_label = s.editor_opened_version.to_owned();
            self.right_label = if is_dirty {
                s.editor_status_editable.to_owned()
            } else {
                s.editor_saved.to_owned()
            };
            self.saved_text = opened.as_ref().to_owned();
            self.recompute(false, cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_executor()
                .spawn(async move {
                    Document::open(&path)
                        .ok()
                        .and_then(|doc| doc.full_text_if_within(MAX_DIFF_BYTES))
                        .map(|text| normalize_to_lf(&text))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(saved) = saved {
                    this.saved_text = saved;
                    this.recompute(false, cx);
                } else {
                    this.loading = false;
                    this.error = Some(strings(this.locale).editor_diff_error.to_owned());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Restores one hunk into the source tab or working-tree file, preserving undo where possible.
    pub fn revert_hunk(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(result) = &self.result else {
            return;
        };
        let Some(hunk) = result.hunks.get(index).cloned() else {
            return;
        };
        let restored = revert_hunk(&self.saved_text, &self.current_text, &hunk);
        if let Some(git_target) = &self.git_target {
            if !git_target.can_revert_hunk {
                return;
            }
            cx.emit(DiffViewEvent::RevertGitHunk {
                abs_path: git_target.abs_path.clone(),
                new_text: restored,
            });
            return;
        }
        let Some(target) = self.target.as_ref().and_then(|target| target.upgrade()) else {
            return;
        };
        target.update(cx, |session, cx| {
            session.apply_diff_revert(restored, window, cx);
        });
        self.refresh_compare(cx);
    }

    pub fn discard_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.target.as_ref().and_then(|target| target.upgrade()) else {
            return;
        };
        let saved = self.saved_text.clone();
        target.update(cx, |session, cx| {
            session.reset_to_saved(saved, window, cx);
        });
        self.refresh_compare(cx);
    }

    fn on_scratch_event(
        &mut self,
        _state: &Entity<TextareaState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, InputEvent::Change) {
            return;
        }
        self.debounce_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let _ = this.update(cx, |this, cx| this.recompute_scratch(cx));
        }));
    }

    fn recompute_scratch(&mut self, cx: &mut Context<Self>) {
        let (Some(left), Some(right)) = (&self.left_editor, &self.right_editor) else {
            return;
        };
        self.saved_text = normalize_to_lf(left.read(cx).value().as_ref());
        self.current_text = normalize_to_lf(right.read(cx).value().as_ref());
        self.recompute(false, cx);
    }

    pub fn toggle_inputs(&mut self, cx: &mut Context<Self>) {
        if !self.is_scratch() {
            return;
        }
        self.editing_inputs = !self.editing_inputs;
        if !self.editing_inputs {
            self.recompute_scratch(cx);
        }
        cx.notify();
    }

    pub fn swap_sides(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_scratch() {
            if let (Some(left), Some(right)) = (&self.left_editor, &self.right_editor) {
                let left_value = left.read(cx).value().to_string();
                let right_value = right.read(cx).value().to_string();
                left.update(cx, |state, cx| {
                    state.set_value(right_value, window, cx);
                });
                right.update(cx, |state, cx| {
                    state.set_value(left_value, window, cx);
                });
                self.recompute_scratch(cx);
            }
            return;
        }
        std::mem::swap(&mut self.saved_text, &mut self.current_text);
        std::mem::swap(&mut self.left_label, &mut self.right_label);
        self.recompute(false, cx);
    }

    pub fn clear_scratch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_scratch() {
            return;
        }
        let (Some(left), Some(right)) = (&self.left_editor, &self.right_editor) else {
            return;
        };
        left.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        right.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.saved_text.clear();
        self.current_text.clear();
        self.recompute(false, cx);
    }
}

impl Render for DiffView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        render::render_diff_view(self, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_ratio_clamps_to_safe_bounds() {
        assert!((compute_split_ratio(500.0, 0.0, 1000.0) - 0.50).abs() < 1e-6);
        assert!((compute_split_ratio(50.0, 0.0, 1000.0) - MIN_SPLIT_RATIO).abs() < 1e-6);
        assert!((compute_split_ratio(950.0, 0.0, 1000.0) - MAX_SPLIT_RATIO).abs() < 1e-6);
        assert!((compute_split_ratio(400.0, 100.0, 1000.0) - 0.30).abs() < 1e-6);
        assert!((compute_split_ratio(250.0, 0.0, 0.0) - DEFAULT_SPLIT_RATIO).abs() < 1e-6);
    }
}
