//! Find and replace overlay for the editable Rope buffer.
//!
//! Search runs on the background executor against a snapshot of the buffer.
//! Navigation and replacement operate on byte ranges in the live `EditorState`.

use std::ops::Range;
use std::time::Duration;

use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_component::input::{EditorState, Input, InputEvent, InputState};
use gpui_kit_assets::IconName as LucideIcon;
use regex::Regex;

use crate::i18n::{Locale, strings};
use crate::ui::styles::{active_style_spec, popover_shadows};

/// Maximum stored matches; counts beyond this still affect replacements.
pub const MAX_EDITOR_SEARCH_MATCHES: usize = 200_000;

#[derive(Debug, Clone, Copy)]
pub enum EditorSearchEvent {
    Closed,
    Edited,
}

impl gpui::EventEmitter<EditorSearchEvent> for EditorSearchBar {}

pub struct EditorSearchBar {
    state: Entity<EditorState>,
    query_input: Entity<InputState>,
    replace_input: Entity<InputState>,
    visible: bool,
    replace_mode: bool,
    case_sensitive: bool,
    use_regex: bool,
    matches: Vec<Range<usize>>,
    current: usize,
    error: Option<String>,
    searching: bool,
    generation: u64,
    debounce_task: Option<Task<()>>,
    locale: Locale,
    _subs: Vec<gpui::Subscription>,
}

impl EditorSearchBar {
    pub fn new(
        state: Entity<EditorState>,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let s = strings(locale);
        let query_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(s.search_placeholder));
        let replace_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(s.editor_replace_placeholder));
        let query_sub = cx.subscribe_in(&query_input, window, Self::on_query_event);
        let replace_sub = cx.subscribe_in(&replace_input, window, Self::on_replace_event);

        Self {
            state,
            query_input,
            replace_input,
            visible: false,
            replace_mode: false,
            case_sensitive: false,
            use_regex: false,
            matches: Vec::new(),
            current: 0,
            error: None,
            searching: false,
            generation: 0,
            debounce_task: None,
            locale,
            _subs: vec![query_sub, replace_sub],
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_locale(&mut self, locale: Locale, window: &mut Window, cx: &mut Context<Self>) {
        self.locale = locale;
        let s = strings(locale);
        self.query_input.update(cx, |input, cx| {
            input.set_placeholder(s.search_placeholder, window, cx);
        });
        self.replace_input.update(cx, |input, cx| {
            input.set_placeholder(s.editor_replace_placeholder, window, cx);
        });
        cx.notify();
    }

    pub fn open(
        &mut self,
        initial_query: Option<String>,
        replace_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.visible = true;
        self.replace_mode = replace_mode;
        if let Some(query) = initial_query.filter(|query| !query.is_empty()) {
            self.query_input.update(cx, |input, cx| {
                input.set_value(query, window, cx);
            });
            self.launch_search(cx);
        }
        if replace_mode {
            self.replace_input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        } else {
            self.query_input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
            let query = self.query_input.read(cx).value().to_string();
            if !query.is_empty() && self.matches.is_empty() {
                self.launch_search(cx);
            }
        }
        let focus_replace = replace_mode;
        let replace_input = self.replace_input.clone();
        let query_input = self.query_input.clone();
        window.defer(cx, move |window, cx| {
            let input = if focus_replace {
                &replace_input
            } else {
                &query_input
            };
            input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        });
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visible = false;
        self.generation = self.generation.wrapping_add(1);
        self.debounce_task = None;
        self.searching = false;
        self.state.update(cx, |state, cx| state.focus(window, cx));
        cx.emit(EditorSearchEvent::Closed);
        cx.notify();
    }

    pub fn toggle_replace_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visible = true;
        self.replace_mode = !self.replace_mode;
        if self.replace_mode {
            self.replace_input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        } else {
            self.query_input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        }
        let focus_replace = self.replace_mode;
        let replace_input = self.replace_input.clone();
        let query_input = self.query_input.clone();
        window.defer(cx, move |window, cx| {
            let input = if focus_replace {
                &replace_input
            } else {
                &query_input
            };
            input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        });
        cx.notify();
    }

    pub fn next_match(&mut self, cx: &mut Context<Self>) {
        if self.matches.is_empty() {
            return;
        }
        self.current = (self.current + 1) % self.matches.len();
        self.select_current(cx);
    }

    pub fn prev_match(&mut self, cx: &mut Context<Self>) {
        if self.matches.is_empty() {
            return;
        }
        self.current = if self.current == 0 {
            self.matches.len() - 1
        } else {
            self.current - 1
        };
        self.select_current(cx);
    }

    fn select_current(&mut self, cx: &mut Context<Self>) {
        let Some(range) = self.matches.get(self.current).cloned() else {
            return;
        };
        self.state.update(cx, |state, cx| {
            state.set_selected_range(range, cx);
        });
        cx.notify();
    }

    fn on_query_event(
        &mut self,
        _input: &Entity<InputState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.debounce_task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(120))
                        .await;
                    let _ = this.update(cx, |this, cx| this.launch_search(cx));
                }));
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

    fn on_replace_event(
        &mut self,
        _input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::PressEnter { .. }) {
            self.replace_current(window, cx);
        }
    }

    fn launch_search(&mut self, cx: &mut Context<Self>) {
        self.launch_search_at(None, cx);
    }

    fn launch_search_at(&mut self, preferred_offset: Option<usize>, cx: &mut Context<Self>) {
        self.debounce_task = None;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let query = self.query_input.read(cx).value().to_string();
        self.current = 0;
        self.error = None;
        if query.is_empty() {
            self.matches.clear();
            self.searching = false;
            cx.notify();
            return;
        }

        self.searching = true;
        let text = self.state.read(cx).value().to_string();
        let case_sensitive = self.case_sensitive;
        let use_regex = self.use_regex;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { find_matches(&text, &query, case_sensitive, use_regex) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.searching = false;
                match result {
                    Ok(matches) => {
                        this.matches = matches;
                        this.current = if let Some(target_offset) = preferred_offset {
                            this.matches
                                .iter()
                                .position(|r| r.start >= target_offset)
                                .unwrap_or(0)
                        } else {
                            0
                        };
                        this.error = None;
                        if let Some(range) = this.matches.get(this.current).cloned() {
                            this.state.update(cx, |state, cx| {
                                state.set_selected_range(range, cx);
                            });
                        }
                    }
                    Err(err) => {
                        this.matches.clear();
                        this.error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Replaces the active match. Returns `true` when an edit happened.
    pub fn replace_current(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let query = self.query_input.read(cx).value().to_string();
        let replacement = self.replace_input.read(cx).value().to_string();
        if query.is_empty() {
            return false;
        }
        let text = self.state.read(cx).value().to_string();
        let regex = match build_regex(&query, self.case_sensitive, self.use_regex) {
            Ok(regex) => regex,
            Err(err) => {
                self.error = Some(err);
                cx.notify();
                return false;
            }
        };

        let range = self
            .matches
            .get(self.current)
            .cloned()
            .or_else(|| regex.find(&text).map(|found| found.range()));
        let Some(range) = range else {
            return false;
        };

        let expanded = if self.use_regex {
            match regex.captures_at(&text, range.start) {
                Some(captures) if captures.get(0).map(|m| m.range()) == Some(range.clone()) => {
                    let mut output = String::new();
                    captures.expand(&replacement, &mut output);
                    output
                }
                _ => replacement,
            }
        } else {
            replacement
        };

        let next_offset = range.start.saturating_add(expanded.len());
        self.state.update(cx, |state, cx| {
            state.set_selected_range(range, cx);
            state.replace(expanded, window, cx);
        });
        cx.emit(EditorSearchEvent::Edited);
        self.launch_search_at(Some(next_offset), cx);
        true
    }

    /// Starts a background single-pass replacement across the entire buffer.
    pub fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.query_input.read(cx).value().to_string();
        if query.is_empty() {
            return;
        }
        let replacement = self.replace_input.read(cx).value().to_string();
        let regex = match build_regex(&query, self.case_sensitive, self.use_regex) {
            Ok(regex) => regex,
            Err(err) => {
                self.error = Some(err);
                cx.notify();
                return;
            }
        };

        self.debounce_task = None;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.searching = true;
        self.error = None;
        let text = self.state.read(cx).value().to_string();
        let use_regex = self.use_regex;
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let mut replaced = String::with_capacity(text.len());
                    let mut last_end = 0usize;
                    let mut count = 0usize;
                    if use_regex {
                        for captures in regex.captures_iter(&text) {
                            let Some(m) = captures.get(0) else {
                                continue;
                            };
                            if m.is_empty() {
                                continue;
                            }
                            replaced.push_str(&text[last_end..m.start()]);
                            captures.expand(&replacement, &mut replaced);
                            last_end = m.end();
                            count += 1;
                        }
                    } else {
                        for m in regex.find_iter(&text) {
                            if m.is_empty() {
                                continue;
                            }
                            replaced.push_str(&text[last_end..m.start()]);
                            replaced.push_str(&replacement);
                            last_end = m.end();
                            count += 1;
                        }
                    }
                    if count == 0 {
                        return None;
                    }
                    replaced.push_str(&text[last_end..]);
                    Some(replaced)
                })
                .await;

            let _ = this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                this.searching = false;
                if let Some(replaced) = outcome {
                    this.state.update(cx, |state, cx| {
                        state.replace_all(replaced, window, cx);
                    });
                    cx.emit(EditorSearchEvent::Edited);
                    this.launch_search_at(None, cx);
                } else {
                    this.matches.clear();
                    this.current = 0;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

/// Compiles the user query into a bounded regex.
pub fn build_regex(query: &str, case_sensitive: bool, use_regex: bool) -> Result<Regex, String> {
    let pattern = if use_regex {
        query.to_owned()
    } else {
        regex::escape(query)
    };
    regex::RegexBuilder::new(&pattern)
        .case_insensitive(!case_sensitive)
        .size_limit(4 * 1024 * 1024)
        .build()
        .map_err(|err| err.to_string())
}

/// Finds non-empty byte ranges in `text`.
pub fn find_matches(
    text: &str,
    query: &str,
    case_sensitive: bool,
    use_regex: bool,
) -> Result<Vec<Range<usize>>, String> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let regex = build_regex(query, case_sensitive, use_regex)?;
    let mut matches = Vec::new();
    for found in regex.find_iter(text) {
        if found.is_empty() {
            continue;
        }
        matches.push(found.range());
        if matches.len() >= MAX_EDITOR_SEARCH_MATCHES {
            break;
        }
    }
    Ok(matches)
}

impl Render for EditorSearchBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return div().into_any_element();
        }
        let s = strings(self.locale);
        let colors = cx.theme().colors;
        let spec = active_style_spec(cx);
        let query_empty = self.query_input.read(cx).value().is_empty();
        let status: SharedString = if let Some(error) = &self.error {
            let _ = error;
            s.search_invalid_regex.into()
        } else if query_empty {
            "".into()
        } else if self.searching {
            s.search_searching.into()
        } else if self.matches.is_empty() {
            s.search_no_matches.into()
        } else {
            format!("{} / {}", self.current + 1, self.matches.len()).into()
        };
        let use_pill = spec.pill_search_bar && !self.replace_mode;
        let bar_radius = if use_pill { 9999.0 } else { spec.panel_radius };
        let btn_radius = if use_pill {
            9999.0
        } else {
            spec.control_radius
        };

        div()
            .id("editor-search-bar")
            .role(gpui::Role::Search)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .when(use_pill, |d| d.px_3p5())
            .when(!use_pill, |d| d.px_3())
            .py_2()
            .rounded(px(bar_radius))
            .border_1()
            .border_color(colors.border)
            .bg(colors.popover)
            .when(spec.enable_shadow, |d| d.shadow(popover_shadows(&spec)))
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .id("editor-search-query-box")
                            .w(px(250.0))
                            .child(Input::new(&self.query_input).small()),
                    )
                    .child(
                        Button::new("editor-search-case")
                            .small()
                            .rounded(px(btn_radius))
                            .cursor_pointer()
                            .with_variant(if self.case_sensitive {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .when(self.case_sensitive && spec.cta_outlined, |b| {
                                b.outline()
                                    .bg(gpui::transparent_black())
                                    .border_color(colors.foreground)
                                    .text_color(colors.foreground)
                            })
                            .when(
                                self.case_sensitive
                                    && !spec.cta_outlined
                                    && spec.restrained_chrome_accent,
                                |b| {
                                    b.secondary()
                                        .border_1()
                                        .border_color(colors.input)
                                        .text_color(colors.foreground)
                                },
                            )
                            .label("Aa")
                            .tooltip(s.search_case_sensitive)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.case_sensitive = !this.case_sensitive;
                                this.launch_search(cx);
                            })),
                    )
                    .child(
                        Button::new("editor-search-regex")
                            .small()
                            .rounded(px(btn_radius))
                            .cursor_pointer()
                            .with_variant(if self.use_regex {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .when(self.use_regex && spec.cta_outlined, |b| {
                                b.outline()
                                    .bg(gpui::transparent_black())
                                    .border_color(colors.foreground)
                                    .text_color(colors.foreground)
                            })
                            .when(
                                self.use_regex
                                    && !spec.cta_outlined
                                    && spec.restrained_chrome_accent,
                                |b| {
                                    b.secondary()
                                        .border_1()
                                        .border_color(colors.input)
                                        .text_color(colors.foreground)
                                },
                            )
                            .label(".*")
                            .tooltip(s.search_regex)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.use_regex = !this.use_regex;
                                this.launch_search(cx);
                            })),
                    )
                    .child(
                        Button::new("editor-search-replace-toggle")
                            .small()
                            .rounded(px(btn_radius))
                            .cursor_pointer()
                            .with_variant(if self.replace_mode {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .when(self.replace_mode && spec.secondary_outline_ink, |b| {
                                b.border_1().border_color(colors.foreground.opacity(0.75))
                            })
                            .icon(LucideIcon::Replace)
                            .tooltip(s.editor_replace_toggle)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_replace_mode(window, cx);
                            })),
                    )
                    .when(!status.is_empty(), |d| {
                        d.child(
                            div()
                                .min_w(px(64.0))
                                .px_1()
                                .text_size(px(12.0))
                                .when(spec.mono_eyebrow, |d| {
                                    d.font_family(cx.theme().mono_font_family.clone())
                                })
                                .text_color(if self.matches.is_empty() && !self.searching {
                                    colors.danger
                                } else {
                                    colors.muted_foreground
                                })
                                .child(status),
                        )
                    })
                    .child(
                        Button::new("editor-search-prev")
                            .small()
                            .ghost()
                            .rounded(px(btn_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::ChevronUp)
                            .tooltip(s.search_prev)
                            .on_click(cx.listener(|this, _, _, cx| this.prev_match(cx))),
                    )
                    .child(
                        Button::new("editor-search-next")
                            .small()
                            .ghost()
                            .rounded(px(btn_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::ChevronDown)
                            .tooltip(s.search_next)
                            .on_click(cx.listener(|this, _, _, cx| this.next_match(cx))),
                    )
                    .child(
                        Button::new("editor-search-close")
                            .small()
                            .ghost()
                            .rounded(px(btn_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::Close)
                            .tooltip(s.search_close)
                            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                    ),
            )
            .when(self.replace_mode, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .id("editor-search-replace-box")
                                .w(px(250.0))
                                .child(Input::new(&self.replace_input).small()),
                        )
                        .child(
                            Button::new("editor-replace-current")
                                .small()
                                .outline()
                                .rounded(px(spec.control_radius))
                                .when(spec.secondary_outline_ink, |b| {
                                    b.border_color(colors.foreground.opacity(0.75))
                                })
                                .cursor_pointer()
                                .label(s.editor_replace)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.replace_current(window, cx);
                                })),
                        )
                        .child(
                            Button::new("editor-replace-all")
                                .small()
                                .outline()
                                .rounded(px(spec.control_radius))
                                .when(spec.secondary_outline_ink, |b| {
                                    b.border_color(colors.foreground.opacity(0.75))
                                })
                                .cursor_pointer()
                                .label(s.editor_replace_all)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.replace_all(window, cx);
                                })),
                        ),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_plain_case_sensitive_and_regex_matches() {
        let text = "Alpha alpha 你好 世界";
        assert_eq!(find_matches(text, "alpha", false, false).unwrap().len(), 2);
        assert_eq!(find_matches(text, "alpha", true, false).unwrap().len(), 1);
        assert_eq!(find_matches(text, "你.", false, true).unwrap().len(), 1);
        assert!(find_matches(text, "(", false, true).is_err());
        assert!(find_matches(text, "", false, false).unwrap().is_empty());
    }
}
