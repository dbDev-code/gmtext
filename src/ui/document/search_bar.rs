//! Floating search overlay bar with 120 ms debounced streaming search,
//! Case / Regex toggles, live match counter, and prev/next match navigation.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled,
    Task, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_kit_assets::IconName as LucideIcon;

use crate::engine::{Document, SearchJob, SearchMatch, SearchOptions};
use crate::i18n::{Locale, strings};

/// Event emitted when user wants to jump to a match or search results update.
#[derive(Debug, Clone)]
pub enum SearchBarEvent {
    FocusMatch(SearchMatch),
    ResultsUpdated,
    Closed,
}

impl gpui::EventEmitter<SearchBarEvent> for SearchBar {}

/// Floating search bar state and view.
pub struct SearchBar {
    doc: Arc<Document>,
    input_state: Entity<InputState>,
    focus_handle: FocusHandle,
    visible: bool,
    case_sensitive: bool,
    use_regex: bool,
    job: SearchJob,
    current_idx: usize,
    search_generation: u64,
    locale: Locale,
    debounce_task: Option<Task<()>>,
    _subs: Vec<gpui::Subscription>,
}

impl Focusable for SearchBar {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input_state.read(cx).focus_handle(cx)
    }
}

impl SearchBar {
    pub fn new(
        doc: Arc<Document>,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let s = strings(locale);
        let input_state =
            cx.new(|cx| InputState::new(window, cx).placeholder(s.search_placeholder));
        let sub = cx.subscribe_in(&input_state, window, Self::on_input_event);

        Self {
            doc,
            input_state,
            focus_handle: cx.focus_handle(),
            visible: false,
            case_sensitive: false,
            use_regex: false,
            job: SearchJob::empty(),
            current_idx: 0,
            search_generation: 0,
            locale,
            debounce_task: None,
            _subs: vec![sub],
        }
    }

    pub fn set_document(&mut self, doc: Arc<Document>, cx: &mut Context<Self>) {
        self.search_generation = self.search_generation.wrapping_add(1);
        self.job.cancel();
        self.job = SearchJob::empty();
        self.doc = doc;
        self.current_idx = 0;
        let query = self.input_state.read(cx).value().to_string();
        if self.visible && !query.is_empty() {
            self.launch_search(query, cx);
        } else {
            cx.emit(SearchBarEvent::ResultsUpdated);
        }
        cx.notify();
    }

    pub fn set_locale(&mut self, locale: Locale, window: &mut Window, cx: &mut Context<Self>) {
        self.locale = locale;
        let placeholder = strings(locale).search_placeholder;
        self.input_state.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
        });
        cx.notify();
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn open(
        &mut self,
        initial_query: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.visible = true;
        if let Some(q) = initial_query.filter(|s| !s.is_empty()) {
            self.input_state.update(cx, |state, cx| {
                state.set_value(q.clone(), window, cx);
            });
            self.launch_search(q, cx);
        } else {
            let existing = self.input_state.read(cx).value().to_string();
            let (total, _, running, _) = self.job.summary();
            if !existing.is_empty() && total == 0 && !running {
                self.launch_search(existing, cx);
            }
        }
        let fh = self.input_state.read(cx).focus_handle(cx);
        fh.focus(window, cx);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.visible = false;
        self.search_generation = self.search_generation.wrapping_add(1);
        self.debounce_task = None;
        self.job.cancel();
        self.job = SearchJob::empty();
        self.current_idx = 0;
        cx.emit(SearchBarEvent::Closed);
        cx.notify();
    }

    pub fn job(&self) -> SearchJob {
        self.job.clone()
    }

    pub fn query(&self, cx: &App) -> String {
        self.input_state.read(cx).value().to_string()
    }

    pub fn case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    pub fn use_regex(&self) -> bool {
        self.use_regex
    }

    pub fn active_match_coords(&self) -> Option<(usize, std::ops::Range<usize>)> {
        let m = self.job.get_match(self.current_idx)?;
        Some((m.line_idx, m.col_byte_start..m.col_byte_end))
    }

    pub fn is_running(&self) -> bool {
        self.job.summary().2
    }

    pub fn next_match(&mut self, cx: &mut Context<Self>) {
        let len = self.job.stored_len();
        if len == 0 {
            return;
        }
        self.current_idx = (self.current_idx + 1) % len;
        if let Some(m) = self.job.get_match(self.current_idx) {
            cx.emit(SearchBarEvent::FocusMatch(m));
        }
        cx.notify();
    }

    pub fn prev_match(&mut self, cx: &mut Context<Self>) {
        let len = self.job.stored_len();
        if len == 0 {
            return;
        }
        self.current_idx = if self.current_idx == 0 {
            len - 1
        } else {
            self.current_idx - 1
        };
        if let Some(m) = self.job.get_match(self.current_idx) {
            cx.emit(SearchBarEvent::FocusMatch(m));
        }
        cx.notify();
    }

    fn on_input_event(
        &mut self,
        _state: &Entity<InputState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let query = self.input_state.read(cx).value().to_string();
                self.schedule_search(query, cx);
            }
            InputEvent::PressEnter { shift, .. } => {
                if *shift {
                    self.prev_match(cx);
                } else {
                    self.next_match(cx);
                }
            }
            _ => {}
        }
    }

    fn schedule_search(&mut self, query: String, cx: &mut Context<Self>) {
        self.debounce_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.launch_search(query, cx);
            });
        }));
    }

    fn launch_search(&mut self, query: String, cx: &mut Context<Self>) {
        self.search_generation = self.search_generation.wrapping_add(1);
        let expected_gen = self.search_generation;
        self.job.cancel();
        self.current_idx = 0;
        if query.is_empty() {
            self.job = SearchJob::empty();
            cx.emit(SearchBarEvent::ResultsUpdated);
            cx.notify();
            return;
        }

        let opts = SearchOptions {
            query,
            case_sensitive: self.case_sensitive,
            use_regex: self.use_regex,
        };
        self.job = SearchJob::start(Arc::clone(&self.doc), opts);
        cx.emit(SearchBarEvent::ResultsUpdated);
        cx.notify();

        // Jump to first match automatically once search produces a hit (if not superseded).
        let job = self.job.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let (total, _, running, _) = job.summary();
                if total > 0 {
                    let _ = this.update(cx, |this, cx| {
                        if this.search_generation != expected_gen || !this.visible {
                            return;
                        }
                        if let Some(first) = this.job.get_match(0) {
                            this.current_idx = 0;
                            cx.emit(SearchBarEvent::FocusMatch(first));
                        }
                        cx.emit(SearchBarEvent::ResultsUpdated);
                        cx.notify();
                    });
                    break;
                }
                if !running {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
            }
        })
        .detach();
    }
}

impl Render for SearchBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return div().into_any_element();
        }

        let s = strings(self.locale);
        let colors = cx.theme().colors;
        let (total, truncated, running, err) = self.job.summary();
        let query_empty = self.input_state.read(cx).value().is_empty();

        let progress_pct = (self.job.progress() * 100.0).round() as u32;
        let status_label: SharedString = if let Some(err_msg) = err {
            let _ = err_msg;
            s.search_invalid_regex.into()
        } else if query_empty {
            "".into()
        } else if running && total == 0 {
            format!("{} ({progress_pct}%)", s.search_searching).into()
        } else if total == 0 {
            s.search_no_matches.into()
        } else {
            let shown_cur = (self.current_idx + 1).min(self.job.stored_len().max(1));
            let suffix = if running {
                format!(" · {progress_pct}%")
            } else {
                String::new()
            };
            if truncated {
                format!("{shown_cur} / {total}+{suffix}").into()
            } else {
                format!("{shown_cur} / {total}{suffix}").into()
            }
        };

        div()
            .id("floating-search-bar")
            .role(gpui::Role::Search)
            .track_focus(&self.focus_handle)
            .px_2p5()
            .py_1p5()
            .rounded_lg()
            .border_1()
            .border_color(colors.border)
            .bg(colors.popover)
            .shadow_md()
            .flex()
            .items_center()
            .gap_1p5()
            .child(
                div()
                    .w(px(230.0))
                    .child(Input::new(&self.input_state).small()),
            )
            .child(
                Button::new("search-case")
                    .xsmall()
                    .cursor_pointer()
                    .with_variant(if self.case_sensitive {
                        gpui_component::button::ButtonVariant::Primary
                    } else {
                        gpui_component::button::ButtonVariant::Ghost
                    })
                    .label("Aa")
                    .tooltip(s.search_case_sensitive)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.case_sensitive = !this.case_sensitive;
                        let q = this.input_state.read(cx).value().to_string();
                        this.launch_search(q, cx);
                    })),
            )
            .child(
                Button::new("search-regex")
                    .xsmall()
                    .cursor_pointer()
                    .with_variant(if self.use_regex {
                        gpui_component::button::ButtonVariant::Primary
                    } else {
                        gpui_component::button::ButtonVariant::Ghost
                    })
                    .label(".*")
                    .tooltip(s.search_regex)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.use_regex = !this.use_regex;
                        let q = this.input_state.read(cx).value().to_string();
                        this.launch_search(q, cx);
                    })),
            )
            .when(!status_label.is_empty(), |d| {
                d.child(
                    div()
                        .min_w(px(64.0))
                        .px_1()
                        .text_size(px(11.5))
                        .text_color(if total == 0 && !running {
                            colors.danger
                        } else {
                            colors.muted_foreground
                        })
                        .child(status_label),
                )
            })
            .child(
                Button::new("search-prev")
                    .xsmall()
                    .ghost()
                    .cursor_pointer()
                    .icon(LucideIcon::ChevronUp)
                    .tooltip(s.search_prev)
                    .on_click(cx.listener(|this, _, _, cx| this.prev_match(cx))),
            )
            .child(
                Button::new("search-next")
                    .xsmall()
                    .ghost()
                    .cursor_pointer()
                    .icon(LucideIcon::ChevronDown)
                    .tooltip(s.search_next)
                    .on_click(cx.listener(|this, _, _, cx| this.next_match(cx))),
            )
            .child(
                Button::new("search-close")
                    .xsmall()
                    .ghost()
                    .cursor_pointer()
                    .icon(LucideIcon::Close)
                    .tooltip(s.search_close)
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            )
            .into_any_element()
    }
}
