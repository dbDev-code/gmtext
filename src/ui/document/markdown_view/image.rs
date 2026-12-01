//! Image blocks and the placeholders shown when there is no image.

use super::*;

pub(super) fn fit_image_display_size(
    intrinsic: Option<(u32, u32)>,
    max_w: f32,
    max_h: f32,
) -> (f32, f32) {
    let max_w = max_w.max(120.0);
    let max_h = max_h.max(120.0);
    match intrinsic {
        Some((iw, ih)) if iw > 0 && ih > 0 => {
            let scale = (max_w / iw as f32).min(max_h / ih as f32).min(1.0);
            (
                (iw as f32 * scale).round().max(1.0),
                (ih as f32 * scale).round().max(1.0),
            )
        }
        _ => (max_w.min(480.0), max_h.min(320.0)),
    }
}

fn render_local_image_element(
    id_prefix: &str,
    path: PathBuf,
    title: String,
    external_url: Option<String>,
    caption: Option<&str>,
    fallback_url: Option<String>,
    ctx: &MdRenderCtx,
) -> AnyElement {
    let s = strings(ctx.locale);
    let fallback_detail = path.display().to_string();
    let fallback_label = s.image_unsupported.to_string();
    let muted = ctx.colors.muted_foreground;
    let border = ctx.colors.border;
    let bg = ctx.colors.muted;
    let notice_radius = ctx.style.card_radius;
    let view_entity = ctx.view_entity.clone();
    let click_path = path.clone();
    let click_title = title;
    let click_ext = external_url;
    let dims = crate::markdown::cached_image_dimensions(&path);
    let (disp_w, disp_h) =
        fit_image_display_size(dims, ctx.available_diagram_width.min(760.0), 520.0);

    div()
        .w_full()
        .my_2()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .id(ElementId::Name(format!("{id_prefix}-img-wrap").into()))
                .w(px(disp_w))
                .h(px(disp_h))
                .flex()
                .flex_shrink_0()
                .overflow_hidden()
                .rounded(px(ctx.style.card_radius))
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    let p = click_path.clone();
                    let t = click_title.clone();
                    let ext = click_ext.clone();
                    view_entity.update(cx, |_, cx| {
                        cx.emit(MarkdownViewEvent::OpenImageLightbox {
                            path: p,
                            title: t,
                            external_url: ext,
                        });
                    });
                })
                .child(
                    img(path)
                        .id(ElementId::Name(format!("{id_prefix}-img").into()))
                        .size_full()
                        .object_fit(gpui::ObjectFit::Contain)
                        .with_fallback(move || {
                            let label = fallback_label.clone();
                            let detail = fallback_url
                                .clone()
                                .unwrap_or_else(|| fallback_detail.clone());
                            image_notice(label, detail, muted, border, bg, notice_radius)
                        }),
                ),
        )
        .when_some(caption, |d, alt| {
            d.child(
                div()
                    .text_size(px(12.0))
                    .text_color(ctx.colors.muted_foreground)
                    .child(alt.to_string()),
            )
        })
        .into_any_element()
}

pub(super) fn render_image(
    id_prefix: &str,
    alt: &str,
    source: &ResolvedImage,
    ctx: &MdRenderCtx,
) -> AnyElement {
    let s = strings(ctx.locale);
    let muted = ctx.colors.muted_foreground;
    match plan_image(
        alt,
        source,
        ctx.load_remote_images,
        lookup_remote_image_in_memory,
    ) {
        ImageDisplay::Local {
            path,
            title,
            external_url,
            caption,
            fallback_url,
        } => render_local_image_element(
            id_prefix,
            path,
            title,
            external_url,
            caption.as_deref(),
            fallback_url.map(|url| truncate_middle(&url, 180)),
            ctx,
        ),
        ImageDisplay::Notice {
            kind,
            detail,
            clickable_url,
        } => {
            let (message, fg) = match kind {
                ImageNotice::RemoteDisabled => (s.image_remote_disabled, ctx.colors.link),
                ImageNotice::RemoteLoading => (s.image_loading, muted),
                ImageNotice::RemoteFailed => (s.image_remote_failed, ctx.colors.link),
                ImageNotice::Missing => (s.image_missing, muted),
                ImageNotice::Unsupported => (s.image_unsupported, muted),
                ImageNotice::TooLarge => (s.image_too_large, muted),
            };
            match clickable_url {
                Some(url) => clickable_remote_notice(
                    id_prefix,
                    message,
                    &url,
                    fg,
                    ctx.colors.border,
                    ctx.colors.muted,
                    ctx.style.card_radius,
                ),
                None => image_notice(
                    message.to_string(),
                    truncate_middle(&detail, 180),
                    fg,
                    ctx.colors.border,
                    ctx.colors.muted,
                    ctx.style.card_radius,
                ),
            }
        }
    }
}

fn clickable_remote_notice(
    id_prefix: &str,
    message: &str,
    remote: &str,
    fg: Hsla,
    border: Hsla,
    bg: Hsla,
    radius: f32,
) -> AnyElement {
    let remote_url = remote.to_string();
    let detail = truncate_middle(remote, 180);
    div()
        .id(ElementId::Name(format!("{id_prefix}-remote").into()))
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            let _ = open::that(&remote_url);
        })
        .child(image_notice(
            message.to_string(),
            detail,
            fg,
            border,
            bg,
            radius,
        ))
        .into_any_element()
}

fn image_notice(
    message: String,
    detail: String,
    fg: Hsla,
    border: Hsla,
    bg: Hsla,
    radius: f32,
) -> AnyElement {
    div()
        .w_full()
        .my_1p5()
        .px_3()
        .py_2()
        .rounded(px(radius))
        .border_1()
        .border_color(border)
        .bg(bg.opacity(0.35))
        .flex()
        .flex_col()
        .gap_1()
        .text_size(px(12.5))
        .text_color(fg)
        .child(message)
        .child(detail)
        .into_any_element()
}

fn truncate_middle(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(1) / 2;
    let start: String = text.chars().take(keep).collect();
    let end: String = text
        .chars()
        .rev()
        .take(keep)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("{start}…{end}")
}

#[cfg(test)]
mod tests {
    use super::fit_image_display_size;

    #[test]
    fn fit_image_display_size_clamps_by_column_and_height_without_upscaling() {
        assert_eq!(
            fit_image_display_size(Some((1024, 1024)), 760.0, 520.0),
            (520.0, 520.0)
        );
        assert_eq!(
            fit_image_display_size(Some((480, 160)), 760.0, 520.0),
            (480.0, 160.0)
        );
        assert_eq!(
            fit_image_display_size(Some((2000, 400)), 760.0, 520.0),
            (760.0, 152.0)
        );
        assert_eq!(fit_image_display_size(None, 760.0, 520.0), (480.0, 320.0));
    }
}
