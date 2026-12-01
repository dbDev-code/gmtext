//! Standalone image file viewer with wheel zoom, drag pan, fit-to-window, and safe error cards.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, CursorStyle, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render,
    ScrollEvent, Styled, StyledImage as _, Window, div, img, point, prelude::FluentBuilder as _,
    px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_kit_assets::IconName as LucideIcon;

use crate::i18n::{Locale, strings};
use crate::markdown::StandaloneImageStatus;
use crate::ui::shell::welcome::format_file_size;
use crate::ui::styles::{UiStyleSpec, active_style_spec, card_shadows};

#[derive(Debug, Clone, Copy)]
pub enum ImageViewEvent {
    OpenAsText,
}

impl gpui::EventEmitter<ImageViewEvent> for ImagePreviewView {}

/// Viewport for viewing standalone image files (`.png`, `.jpg`, `.gif`, `.webp`, `.bmp`, `.ico`, `.tiff`, `.svg`).
pub struct ImagePreviewView {
    path: PathBuf,
    status: StandaloneImageStatus,
    locale: Locale,
    zoom: f32,
    pan: Point<Pixels>,
    auto_fit_pending: bool,
    dragging: bool,
    drag_start: Point<Pixels>,
    pan_start: Point<Pixels>,
    frame_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl ImagePreviewView {
    pub fn new(path: PathBuf, locale: Locale, _cx: &mut Context<Self>) -> Self {
        Self {
            path,
            status: StandaloneImageStatus::Loading,
            locale,
            zoom: 1.0,
            pan: Point::default(),
            auto_fit_pending: true,
            dragging: false,
            drag_start: Point::default(),
            pan_start: Point::default(),
            frame_bounds: Rc::new(Cell::new(None)),
        }
    }

    pub fn set_status(&mut self, status: StandaloneImageStatus, cx: &mut Context<Self>) {
        self.status = status;
        self.auto_fit_pending = true;
        self.dragging = false;
        cx.notify();
    }

    pub fn set_locale(&mut self, locale: Locale, cx: &mut Context<Self>) {
        self.locale = locale;
        cx.notify();
    }

    pub fn dimensions(&self) -> Option<(u32, u32)> {
        match &self.status {
            StandaloneImageStatus::Ready { dimensions, .. } => *dimensions,
            _ => None,
        }
    }

    fn base_size(&self) -> (f32, f32) {
        match self.dimensions() {
            Some((w, h)) if w > 0 && h > 0 => (w as f32, h as f32),
            _ => (480.0, 360.0),
        }
    }

    fn frame_dims(&self, window: &Window) -> (f32, f32) {
        match self.frame_bounds.get() {
            Some(b) if f32::from(b.size.width) > 80.0 && f32::from(b.size.height) > 80.0 => {
                (f32::from(b.size.width), f32::from(b.size.height))
            }
            _ => {
                let vp = window.viewport_size();
                (
                    (f32::from(vp.width) - 260.0).max(320.0),
                    (f32::from(vp.height) - 120.0).max(240.0),
                )
            }
        }
    }

    fn fit_to_viewport(&mut self, window: &Window) {
        let (bw, bh) = self.frame_dims(window);
        let (iw, ih) = self.base_size();
        let fit = ((bw - 48.0) / iw.max(1.0))
            .min((bh - 48.0) / ih.max(1.0))
            .min(1.0)
            .clamp(0.1, 8.0);
        self.zoom = fit;
        self.pan = point(px((bw - iw * fit) * 0.5), px((bh - ih * fit) * 0.5));
        self.auto_fit_pending = false;
    }

    fn center_at_zoom(&mut self, zoom: f32, window: &Window) {
        let (bw, bh) = self.frame_dims(window);
        let (iw, ih) = self.base_size();
        self.zoom = zoom.clamp(0.1, 8.0);
        self.pan = point(
            px((bw - iw * self.zoom) * 0.5),
            px((bh - ih * self.zoom) * 0.5),
        );
        self.auto_fit_pending = false;
    }

    fn zoom_around_center(&mut self, new_zoom: f32) {
        let old_zoom = self.zoom;
        let new_zoom = new_zoom.clamp(0.1, 8.0);
        if (new_zoom - old_zoom).abs() <= 0.001 {
            return;
        }
        let ratio = new_zoom / old_zoom;
        let (cx, cy) = match self.frame_bounds.get() {
            Some(b) => (
                f32::from(b.size.width) * 0.5,
                f32::from(b.size.height) * 0.5,
            ),
            None => (420.0, 280.0),
        };
        let nx = cx - (cx - f32::from(self.pan.x)) * ratio;
        let ny = cy - (cy - f32::from(self.pan.y)) * ratio;
        self.zoom = new_zoom;
        self.pan = point(px(nx), px(ny));
        self.auto_fit_pending = false;
    }
}

impl Render for ImagePreviewView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = strings(self.locale);
        let colors = cx.theme().colors;
        let style = active_style_spec(cx);

        if matches!(self.status, StandaloneImageStatus::Ready { .. })
            && self.auto_fit_pending
            && let Some(b) = self.frame_bounds.get()
            && f32::from(b.size.width) > 80.0
            && f32::from(b.size.height) > 80.0
        {
            self.fit_to_viewport(window);
        }

        match &self.status {
            StandaloneImageStatus::Loading => div()
                .size_full()
                .bg(colors.background)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .text_color(colors.muted_foreground)
                .child(s.image_loading)
                .into_any_element(),

            StandaloneImageStatus::Ready {
                path,
                dimensions,
                file_size,
            } => {
                let (iw, ih) = self.base_size();
                let disp_w = (iw * self.zoom).round().max(1.0);
                let disp_h = (ih * self.zoom).round().max(1.0);
                let zoom_pct = format!("{}%", (self.zoom * 100.0).round() as i32);
                let meta_text = match dimensions {
                    Some((w, h)) => format!("{w} × {h} · {}", format_file_size(*file_size)),
                    None => format_file_size(*file_size),
                };

                let bounds_writer = Rc::clone(&self.frame_bounds);
                let view_entity = cx.entity().clone();
                let open_path = path.display().to_string();
                let fallback_msg = s.image_unsupported.to_string();
                let fallback_detail = path.display().to_string();

                div()
                    .id("standalone-image-view")
                    .size_full()
                    .bg(colors.background)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("standalone-image-stage")
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .relative()
                            .overflow_hidden()
                            .cursor(if self.dragging {
                                CursorStyle::ClosedHand
                            } else {
                                CursorStyle::OpenHand
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                    this.dragging = true;
                                    this.drag_start = ev.position;
                                    this.pan_start = this.pan;
                                    this.auto_fit_pending = false;
                                    cx.notify();
                                }),
                            )
                            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                                if this.dragging && ev.dragging() {
                                    this.pan = point(
                                        this.pan_start.x + (ev.position.x - this.drag_start.x),
                                        this.pan_start.y + (ev.position.y - this.drag_start.y),
                                    );
                                    cx.notify();
                                }
                            }))
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                                    if this.dragging {
                                        this.dragging = false;
                                        cx.notify();
                                    }
                                }),
                            )
                            .on_mouse_up_out(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                                    if this.dragging {
                                        this.dragging = false;
                                        cx.notify();
                                    }
                                }),
                            )
                            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                                let delta = ev.delta.pixel_delta(px(24.0));
                                if delta.y == px(0.0) {
                                    return;
                                }
                                let factor = if delta.y > px(0.0) {
                                    1.15f32
                                } else {
                                    1.0 / 1.15f32
                                };
                                let old_zoom = this.zoom;
                                let new_zoom = (old_zoom * factor).clamp(0.1, 8.0);
                                if (new_zoom - old_zoom).abs() <= 0.001 {
                                    return;
                                }
                                let ratio = new_zoom / old_zoom;
                                let (ax, ay) = match this.frame_bounds.get() {
                                    Some(b) => (
                                        f32::from(ev.position.x - b.origin.x),
                                        f32::from(ev.position.y - b.origin.y),
                                    ),
                                    None => (420.0, 280.0),
                                };
                                this.pan = point(
                                    px(ax - (ax - f32::from(this.pan.x)) * ratio),
                                    px(ay - (ay - f32::from(this.pan.y)) * ratio),
                                );
                                this.zoom = new_zoom;
                                this.auto_fit_pending = false;
                                cx.notify();
                            }))
                            .child(
                                gpui::canvas(
                                    move |bounds, window, cx| {
                                        let prev = bounds_writer.get();
                                        bounds_writer.set(Some(bounds));
                                        let sized = f32::from(bounds.size.width) > 80.0
                                            && f32::from(bounds.size.height) > 80.0;
                                        if sized && prev.is_none() {
                                            let ent = view_entity.clone();
                                            window.defer(cx, move |window, cx| {
                                                ent.update(cx, |this, cx| {
                                                    if this.auto_fit_pending {
                                                        this.fit_to_viewport(window);
                                                        cx.notify();
                                                    }
                                                });
                                            });
                                        }
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .size_full(),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(self.pan.x)
                                    .top(self.pan.y)
                                    .w(px(disp_w))
                                    .h(px(disp_h))
                                    .rounded(px(style.card_radius))
                                    .overflow_hidden()
                                    .when(style.enable_shadow, |d| d.shadow(card_shadows(&style)))
                                    .child(
                                        img(path.clone())
                                            .id("standalone-image-img")
                                            .size_full()
                                            .object_fit(gpui::ObjectFit::Contain)
                                            .with_fallback(move || {
                                                render_error_card_inline(
                                                    &fallback_msg,
                                                    &fallback_detail,
                                                    colors.muted_foreground,
                                                    colors.border,
                                                    colors.popover,
                                                    style.card_radius,
                                                )
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .px_4()
                            .py_2()
                            .border_t_1()
                            .border_color(colors.border)
                            .bg(colors.background)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .text_size(px(12.0))
                                    .text_color(colors.muted_foreground)
                                    .child(meta_text)
                                    .child("·")
                                    .child(s.image_view_hint),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        Button::new("img-view-zoom-out")
                                            .xsmall()
                                            .ghost()
                                            .rounded(px(style.control_radius))
                                            .cursor_pointer()
                                            .icon(LucideIcon::ZoomOut)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.zoom_around_center(this.zoom / 1.2);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("img-view-zoom-100")
                                            .xsmall()
                                            .outline()
                                            .rounded(px(style.control_radius))
                                            .cursor_pointer()
                                            .label(zoom_pct)
                                            .tooltip(s.image_view_actual)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.center_at_zoom(1.0, window);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("img-view-zoom-in")
                                            .xsmall()
                                            .ghost()
                                            .rounded(px(style.control_radius))
                                            .cursor_pointer()
                                            .icon(LucideIcon::ZoomIn)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.zoom_around_center(this.zoom * 1.2);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("img-view-fit")
                                            .xsmall()
                                            .outline()
                                            .rounded(px(style.control_radius))
                                            .cursor_pointer()
                                            .icon(LucideIcon::Maximize2)
                                            .label(s.image_view_fit)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.fit_to_viewport(window);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("img-view-open-ext")
                                            .xsmall()
                                            .outline()
                                            .rounded(px(style.control_radius))
                                            .cursor_pointer()
                                            .icon(LucideIcon::ExternalLink)
                                            .label(s.lightbox_open_external)
                                            .on_click(move |_, _, _| {
                                                let _ = open::that(&open_path);
                                            }),
                                    ),
                            ),
                    )
                    .into_any_element()
            }

            StandaloneImageStatus::TooLarge { file_size } => self.render_guard_card(
                s.image_too_large,
                Some(*file_size),
                s.image_open_as_text,
                &colors,
                &style,
                cx,
            ),
            StandaloneImageStatus::Unsupported => self.render_guard_card(
                s.image_unsupported,
                None,
                s.image_open_as_text,
                &colors,
                &style,
                cx,
            ),
            StandaloneImageStatus::Missing => self.render_guard_card(
                s.image_missing,
                None,
                s.image_open_as_text,
                &colors,
                &style,
                cx,
            ),
        }
    }
}

impl ImagePreviewView {
    fn render_guard_card(
        &self,
        title: &'static str,
        size_bytes: Option<u64>,
        action_label: &'static str,
        colors: &gpui_component::ThemeColor,
        style: &UiStyleSpec,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = self
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image");
        let detail = match size_bytes {
            Some(sz) => format!("{name} ({})", format_file_size(sz)),
            None => self.path.display().to_string(),
        };

        div()
            .size_full()
            .bg(colors.background)
            .flex()
            .items_center()
            .justify_center()
            .p_8()
            .child(
                div()
                    .w(px(440.0))
                    .p_6()
                    .rounded(px(style.card_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .when(style.enable_shadow, |d| d.shadow(card_shadows(style)))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .text_center()
                    .child(
                        div()
                            .p_3()
                            .rounded_full()
                            .bg(colors.warning.opacity(0.16))
                            .text_color(colors.warning)
                            .child(gpui_component::Icon::new(LucideIcon::TriangleAlert).large()),
                    )
                    .child(
                        div()
                            .text_size(px(15.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors.foreground)
                            .child(title),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(px(12.5))
                            .text_color(colors.muted_foreground)
                            .truncate()
                            .child(detail),
                    )
                    .child(
                        div().pt_2().child(
                            Button::new("image-open-as-text")
                                .small()
                                .outline()
                                .rounded(px(style.control_radius))
                                .cursor_pointer()
                                .label(action_label)
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.emit(ImageViewEvent::OpenAsText);
                                })),
                        ),
                    ),
            )
            .into_any_element()
    }
}

fn render_error_card_inline(
    title: &str,
    detail: &str,
    fg: gpui::Hsla,
    border: gpui::Hsla,
    bg: gpui::Hsla,
    radius: f32,
) -> AnyElement {
    div()
        .size_full()
        .p_4()
        .rounded(px(radius))
        .border_1()
        .border_color(border)
        .bg(bg)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .text_size(px(12.5))
        .text_color(fg)
        .child(title.to_string())
        .child(detail.to_string())
        .into_any_element()
}
