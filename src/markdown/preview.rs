//! GPUI-free decisions the Markdown preview makes about images and anchors.
//!
//! The view draws these results; it does not decide them.

use std::path::{Path, PathBuf};

use crate::markdown::blocks::{MarkdownDoc, MdBlock};
use crate::markdown::parser::normalize_heading_slug;
use crate::markdown::paths::{ResolvedImage, percent_decode};
use crate::markdown::remote_image::RemoteImageState;

/// What the preview should draw for one `MdBlock::Image`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageDisplay {
    /// A local file: the document's own image, or a downloaded remote one.
    Local {
        path: PathBuf,
        title: String,
        /// Set for cached remote images so the lightbox can offer the source URL.
        external_url: Option<String>,
        caption: Option<String>,
        /// Shown when the image fails to decode: the URL for remote images.
        fallback_url: Option<String>,
    },
    /// A placeholder explaining why there is no image.
    Notice {
        kind: ImageNotice,
        detail: String,
        /// Clicking the notice opens this URL.
        clickable_url: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageNotice {
    RemoteDisabled,
    RemoteLoading,
    RemoteFailed,
    Missing,
    Unsupported,
    TooLarge,
}

/// Decides what to draw for an image block without touching GPUI.
pub fn plan_image(
    alt: &str,
    source: &ResolvedImage,
    load_remote_images: bool,
    remote_state: impl FnOnce(&str) -> Option<RemoteImageState>,
) -> ImageDisplay {
    match source {
        ResolvedImage::Local(path) => ImageDisplay::Local {
            path: path.clone(),
            title: if alt.is_empty() {
                file_name(path)
            } else {
                alt.to_string()
            },
            external_url: None,
            caption: caption(alt),
            fallback_url: None,
        },
        ResolvedImage::Remote(remote) => {
            if !load_remote_images {
                return notice(ImageNotice::RemoteDisabled, remote, true);
            }
            match remote_state(remote) {
                Some(RemoteImageState::Ready(path)) => ImageDisplay::Local {
                    path,
                    title: if alt.is_empty() {
                        remote.clone()
                    } else {
                        alt.to_string()
                    },
                    external_url: Some(remote.clone()),
                    caption: caption(alt),
                    fallback_url: Some(remote.clone()),
                },
                Some(RemoteImageState::Failed(_)) => {
                    notice(ImageNotice::RemoteFailed, remote, true)
                }
                Some(RemoteImageState::Loading) | None => {
                    notice(ImageNotice::RemoteLoading, remote, true)
                }
            }
        }
        ResolvedImage::Missing(detail) => notice(ImageNotice::Missing, detail, false),
        ResolvedImage::Unsupported(detail) => notice(ImageNotice::Unsupported, detail, false),
        ResolvedImage::TooLarge(detail) => notice(ImageNotice::TooLarge, detail, false),
    }
}

fn caption(alt: &str) -> Option<String> {
    (!alt.is_empty()).then(|| alt.to_string())
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image")
        .to_string()
}

fn notice(kind: ImageNotice, detail: &str, clickable: bool) -> ImageDisplay {
    ImageDisplay::Notice {
        kind,
        detail: detail.to_string(),
        clickable_url: clickable.then(|| detail.to_string()),
    }
}

/// Every `http`/`https` image URL in `doc`, in document order, without duplicates.
pub fn collect_remote_image_urls(doc: &MarkdownDoc) -> Vec<String> {
    let mut urls = Vec::new();
    for block in &doc.blocks {
        collect_block_urls(block, &mut urls);
    }
    urls
}

fn collect_block_urls(block: &MdBlock, out: &mut Vec<String>) {
    match block {
        MdBlock::Image {
            source: ResolvedImage::Remote(url),
            ..
        } => {
            if !out.contains(url) {
                out.push(url.clone());
            }
        }
        MdBlock::BlockQuote { blocks, .. } => {
            for b in blocks {
                collect_block_urls(b, out);
            }
        }
        MdBlock::List { items, .. } => {
            for item in items {
                for b in &item.children {
                    collect_block_urls(b, out);
                }
            }
        }
        _ => {}
    }
}

/// Block index of the heading whose anchor, title or slug matches `fragment`.
pub fn find_anchor_block(doc: &MarkdownDoc, fragment: &str) -> Option<usize> {
    let fragment = fragment.trim();
    if fragment.is_empty() {
        return None;
    }
    let decoded = percent_decode(fragment);
    let slug = normalize_heading_slug(&decoded);
    doc.toc.iter().find_map(|item| {
        let matches = item.anchor.eq_ignore_ascii_case(&decoded)
            || item.title.eq_ignore_ascii_case(&decoded)
            || (!slug.is_empty()
                && (normalize_heading_slug(&item.anchor) == slug
                    || normalize_heading_slug(&item.title) == slug
                    || item.anchor.eq_ignore_ascii_case(&slug)));
        matches.then_some(item.block_idx)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parser::parse_markdown;

    #[test]
    fn plan_image_covers_every_resolution() {
        let remote = ResolvedImage::Remote("https://example.com/a.png".into());
        assert_eq!(
            plan_image("", &remote, false, |_| None),
            ImageDisplay::Notice {
                kind: ImageNotice::RemoteDisabled,
                detail: "https://example.com/a.png".into(),
                clickable_url: Some("https://example.com/a.png".into()),
            }
        );
        assert!(matches!(
            plan_image("", &remote, true, |_| None),
            ImageDisplay::Notice {
                kind: ImageNotice::RemoteLoading,
                ..
            }
        ));
        assert!(matches!(
            plan_image("", &remote, true, |_| Some(RemoteImageState::Failed(
                "x".into()
            ))),
            ImageDisplay::Notice {
                kind: ImageNotice::RemoteFailed,
                ..
            }
        ));
        match plan_image("alt", &remote, true, |_| {
            Some(RemoteImageState::Ready(PathBuf::from("cache/a.png")))
        }) {
            ImageDisplay::Local {
                path,
                title,
                external_url,
                caption,
                fallback_url,
            } => {
                assert_eq!(path, PathBuf::from("cache/a.png"));
                assert_eq!(title, "alt");
                assert_eq!(external_url.as_deref(), Some("https://example.com/a.png"));
                assert_eq!(caption.as_deref(), Some("alt"));
                assert_eq!(fallback_url.as_deref(), Some("https://example.com/a.png"));
            }
            other => panic!("expected a local image, got {other:?}"),
        }
        let local = ResolvedImage::Local(PathBuf::from("docs/pic.png"));
        match plan_image("", &local, false, |_| None) {
            ImageDisplay::Local { title, .. } => assert_eq!(title, "pic.png"),
            other => panic!("expected a local image, got {other:?}"),
        }
        assert!(matches!(
            plan_image("", &ResolvedImage::TooLarge("x".into()), true, |_| None),
            ImageDisplay::Notice {
                kind: ImageNotice::TooLarge,
                clickable_url: None,
                ..
            }
        ));
    }

    #[test]
    fn collects_nested_remote_urls_once() {
        let doc = parse_markdown(
            "![a](https://example.com/a.png)\n\n- ![b](https://example.com/b.png)\n- ![a](https://example.com/a.png)\n\n> ![c](https://example.com/c.png)\n",
            None,
        );
        assert_eq!(
            collect_remote_image_urls(&doc),
            vec![
                "https://example.com/a.png",
                "https://example.com/b.png",
                "https://example.com/c.png",
            ]
        );
    }

    #[test]
    fn finds_anchors_by_title_and_slug() {
        let doc = parse_markdown("# Intro\n\n## Sub Section\n", None);
        let block = find_anchor_block(&doc, "Sub Section");
        assert!(block.is_some());
        assert_eq!(find_anchor_block(&doc, "sub-section"), block);
        assert_eq!(find_anchor_block(&doc, "  "), None);
    }
}
