//! GFM Markdown parser built on `pulldown-cmark` with source line offset tracking.

use std::ops::Range;
use std::path::{Path, PathBuf};

use memchr::memchr_iter;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::markdown::blocks::{MarkdownDoc, MdBlock, MdListItem, MdSpan, TableAlign, TocItem};

/// Parses GFM Markdown text into flattened virtualizable blocks + TOC outline.
pub fn parse_markdown(text: &str, base_dir: Option<&Path>) -> MarkdownDoc {
    let line_starts = build_line_starts(text);
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_HEADING_ATTRIBUTES;

    let mut parser = Parser::new_ext(text, options).into_offset_iter();
    let mut blocks = Vec::new();
    let mut toc = Vec::new();
    let mut extra_blocks = Vec::new();

    while let Some((event, range)) = parser.next() {
        if let Some(block) = parse_top_event(
            event,
            range,
            &mut parser,
            &line_starts,
            base_dir,
            blocks.len(),
            &mut toc,
            &mut extra_blocks,
        ) {
            blocks.push(block);
            if !extra_blocks.is_empty() {
                blocks.append(&mut extra_blocks);
            }
        }
    }

    MarkdownDoc { blocks, toc }
}

#[allow(clippy::too_many_arguments)]
fn parse_top_event<'a, I>(
    event: Event<'a>,
    range: Range<usize>,
    parser: &mut I,
    line_starts: &[usize],
    base_dir: Option<&Path>,
    current_block_idx: usize,
    toc: &mut Vec<TocItem>,
    extra_blocks: &mut Vec<MdBlock>,
) -> Option<MdBlock>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    match event {
        Event::Start(Tag::Heading { level, .. }) => {
            let start_line = byte_to_line(line_starts, range.start);
            let mut end_byte = range.end;
            let mut spans = Vec::new();
            let mut style = InlineStyle::default();

            for (ev, r) in parser.by_ref() {
                end_byte = end_byte.max(r.end);
                match ev {
                    Event::End(TagEnd::Heading(_)) => break,
                    other => collect_inline(other, &mut spans, &mut style),
                }
            }

            let plain_text: String = spans.iter().map(|s| s.text.as_str()).collect();
            let lvl = heading_level_u8(level);
            let toc_index = toc.len();
            toc.push(TocItem {
                level: lvl,
                title: plain_text.clone(),
                block_idx: current_block_idx,
                source_line: start_line,
            });
            let end_line = byte_to_line(line_starts, end_byte.saturating_sub(1)) + 1;
            Some(MdBlock::Heading {
                level: lvl,
                toc_index,
                spans,
                plain_text,
                source_lines: start_line..end_line.max(start_line + 1),
            })
        }

        Event::Start(Tag::Paragraph) => {
            let start_line = byte_to_line(line_starts, range.start);
            let mut end_byte = range.end;
            let mut spans = Vec::new();
            let mut style = InlineStyle::default();
            let mut images: Vec<(String, String)> = Vec::new();
            let mut saw_non_image_content = false;

            while let Some((ev, r)) = parser.next() {
                end_byte = end_byte.max(r.end);
                match ev {
                    Event::End(TagEnd::Paragraph) => break,
                    Event::Start(Tag::Image { dest_url, .. }) => {
                        let url = dest_url.to_string();
                        let mut alt = String::new();
                        for (iev, ir) in parser.by_ref() {
                            end_byte = end_byte.max(ir.end);
                            match iev {
                                Event::End(TagEnd::Image) => break,
                                Event::Text(t) | Event::Code(t) => alt.push_str(&t),
                                _ => {}
                            }
                        }
                        images.push((alt.clone(), url.clone()));
                        if resolve_local_image(&url, base_dir).is_none() {
                            // Keep external/missing inline images as clickable labels in mixed paragraphs.
                            if images.len() > 1 || saw_non_image_content {
                                push_span(
                                    &mut spans,
                                    if alt.is_empty() {
                                        url.clone()
                                    } else {
                                        format!("[Image: {alt}]")
                                    },
                                    &InlineStyle {
                                        link_url: Some(url),
                                        ..style.clone()
                                    },
                                );
                            }
                        }
                    }
                    other => {
                        let before = spans.len();
                        collect_inline(other, &mut spans, &mut style);
                        if spans.len() > before {
                            saw_non_image_content = true;
                        }
                    }
                }
            }

            let end_line = byte_to_line(line_starts, end_byte.saturating_sub(1)) + 1;
            let source_lines = start_line..end_line.max(start_line + 1);

            if !saw_non_image_content && images.len() == 1 {
                let (alt, url) = images.remove(0);
                let resolved_path = resolve_local_image(&url, base_dir);
                return Some(MdBlock::Image {
                    alt,
                    url,
                    resolved_path,
                    source_lines,
                });
            }

            // Mixed paragraph with local images (or multi-image gallery): append resolved images cleanly.
            for (alt, url) in images {
                if let Some(resolved) = resolve_local_image(&url, base_dir) {
                    extra_blocks.push(MdBlock::Image {
                        alt,
                        url,
                        resolved_path: Some(resolved),
                        source_lines: source_lines.clone(),
                    });
                } else if !saw_non_image_content || spans.is_empty() {
                    spans.push(MdSpan {
                        text: if alt.is_empty() {
                            "[Image] ".to_string()
                        } else {
                            format!("[Image: {alt}] ")
                        },
                        bold: false,
                        italic: false,
                        strikethrough: false,
                        code: false,
                        link_url: Some(url),
                    });
                }
            }

            Some(MdBlock::Paragraph {
                spans,
                source_lines,
            })
        }

        Event::Start(Tag::CodeBlock(kind)) => {
            let start_line = byte_to_line(line_starts, range.start);
            let lang = match kind {
                CodeBlockKind::Fenced(info) => {
                    let trimmed = info.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(
                            trimmed
                                .split_whitespace()
                                .next()
                                .unwrap_or(trimmed)
                                .to_string(),
                        )
                    }
                }
                CodeBlockKind::Indented => None,
            };
            let mut code = String::new();
            let mut end_byte = range.end;
            for (ev, r) in parser.by_ref() {
                end_byte = end_byte.max(r.end);
                match ev {
                    Event::End(TagEnd::CodeBlock) => break,
                    Event::Text(t) => code.push_str(&t),
                    _ => {}
                }
            }
            if code.ends_with('\n') {
                code.pop();
            }
            let end_line = byte_to_line(line_starts, end_byte.saturating_sub(1)) + 1;
            Some(MdBlock::CodeBlock {
                lang,
                code,
                source_lines: start_line..end_line.max(start_line + 1),
            })
        }

        Event::Start(Tag::BlockQuote(_)) => {
            let start_line = byte_to_line(line_starts, range.start);
            let mut end_byte = range.end;
            let mut inner_blocks = Vec::new();
            let mut dummy_toc = Vec::new();
            let mut dummy_extra = Vec::new();
            while let Some((ev, r)) = parser.next() {
                end_byte = end_byte.max(r.end);
                match ev {
                    Event::End(TagEnd::BlockQuote(_)) => break,
                    other => {
                        if let Some(b) = parse_top_event(
                            other,
                            r,
                            parser,
                            line_starts,
                            base_dir,
                            current_block_idx,
                            &mut dummy_toc,
                            &mut dummy_extra,
                        ) {
                            inner_blocks.push(b);
                            inner_blocks.append(&mut dummy_extra);
                        }
                    }
                }
            }
            let end_line = byte_to_line(line_starts, end_byte.saturating_sub(1)) + 1;
            Some(MdBlock::BlockQuote {
                blocks: inner_blocks,
                source_lines: start_line..end_line.max(start_line + 1),
            })
        }

        Event::Start(Tag::List(ordered_start)) => {
            let start_line = byte_to_line(line_starts, range.start);
            let mut end_byte = range.end;
            let items = parse_list_items(parser, line_starts, base_dir, &mut end_byte);
            let end_line = byte_to_line(line_starts, end_byte.saturating_sub(1)) + 1;
            Some(MdBlock::List {
                ordered_start,
                items,
                source_lines: start_line..end_line.max(start_line + 1),
            })
        }

        Event::Start(Tag::Table(alignments)) => {
            let start_line = byte_to_line(line_starts, range.start);
            let mut end_byte = range.end;
            let aligns = alignments
                .into_iter()
                .map(|a| match a {
                    Alignment::None => TableAlign::None,
                    Alignment::Left => TableAlign::Left,
                    Alignment::Center => TableAlign::Center,
                    Alignment::Right => TableAlign::Right,
                })
                .collect();

            let mut headers = Vec::new();
            let mut rows = Vec::new();
            let mut in_head = false;
            let mut current_row: Vec<Vec<MdSpan>> = Vec::new();
            let mut current_cell: Vec<MdSpan> = Vec::new();
            let mut style = InlineStyle::default();

            for (ev, r) in parser.by_ref() {
                end_byte = end_byte.max(r.end);
                match ev {
                    Event::End(TagEnd::Table) => break,
                    Event::Start(Tag::TableHead) => in_head = true,
                    Event::End(TagEnd::TableHead) => {
                        in_head = false;
                        if !current_row.is_empty() {
                            headers = std::mem::take(&mut current_row);
                        }
                    }
                    Event::Start(Tag::TableRow) => current_row.clear(),
                    Event::End(TagEnd::TableRow) => {
                        let row = std::mem::take(&mut current_row);
                        if in_head {
                            headers = row;
                        } else {
                            rows.push(row);
                        }
                    }
                    Event::Start(Tag::TableCell) => {
                        current_cell.clear();
                        style = InlineStyle::default();
                    }
                    Event::End(TagEnd::TableCell) => {
                        current_row.push(std::mem::take(&mut current_cell));
                    }
                    other => collect_inline(other, &mut current_cell, &mut style),
                }
            }

            let end_line = byte_to_line(line_starts, end_byte.saturating_sub(1)) + 1;
            Some(MdBlock::Table {
                alignments: aligns,
                headers,
                rows,
                source_lines: start_line..end_line.max(start_line + 1),
            })
        }

        Event::Rule => {
            let start_line = byte_to_line(line_starts, range.start);
            let end_line = byte_to_line(line_starts, range.end.saturating_sub(1)) + 1;
            Some(MdBlock::ThematicBreak {
                source_lines: start_line..end_line.max(start_line + 1),
            })
        }

        Event::Html(html) | Event::InlineHtml(html) => {
            let trimmed = html.trim();
            if trimmed.is_empty() {
                return None;
            }
            let start_line = byte_to_line(line_starts, range.start);
            let end_line = byte_to_line(line_starts, range.end.saturating_sub(1)) + 1;
            Some(MdBlock::Paragraph {
                spans: vec![MdSpan {
                    text: trimmed.to_string(),
                    bold: false,
                    italic: false,
                    strikethrough: false,
                    code: true,
                    link_url: None,
                }],
                source_lines: start_line..end_line.max(start_line + 1),
            })
        }

        _ => None,
    }
}

fn parse_list_items<'a, I>(
    parser: &mut I,
    line_starts: &[usize],
    base_dir: Option<&Path>,
    end_byte: &mut usize,
) -> Vec<MdListItem>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    let mut items = Vec::new();

    while let Some((ev, r)) = parser.next() {
        *end_byte = (*end_byte).max(r.end);
        match ev {
            Event::End(TagEnd::List(_)) => break,
            Event::Start(Tag::Item) => {
                let mut checked: Option<bool> = None;
                let mut spans = Vec::new();
                let mut children = Vec::new();
                let mut style = InlineStyle::default();
                let mut dummy_toc = Vec::new();

                while let Some((iev, ir)) = parser.next() {
                    *end_byte = (*end_byte).max(ir.end);
                    match iev {
                        Event::End(TagEnd::Item) => break,
                        Event::TaskListMarker(done) => {
                            checked = Some(done);
                        }
                        Event::Start(Tag::List(sub_start)) => {
                            let sub_line = byte_to_line(line_starts, ir.start);
                            let mut sub_end = ir.end;
                            let sub_items =
                                parse_list_items(parser, line_starts, base_dir, &mut sub_end);
                            *end_byte = (*end_byte).max(sub_end);
                            let sub_end_line =
                                byte_to_line(line_starts, sub_end.saturating_sub(1)) + 1;
                            children.push(MdBlock::List {
                                ordered_start: sub_start,
                                items: sub_items,
                                source_lines: sub_line..sub_end_line.max(sub_line + 1),
                            });
                        }
                        Event::Start(Tag::CodeBlock(_))
                        | Event::Start(Tag::BlockQuote(_))
                        | Event::Start(Tag::Table(_)) => {
                            let mut child_extra = Vec::new();
                            if let Some(b) = parse_top_event(
                                iev,
                                ir,
                                parser,
                                line_starts,
                                base_dir,
                                0,
                                &mut dummy_toc,
                                &mut child_extra,
                            ) {
                                children.push(b);
                                children.append(&mut child_extra);
                            }
                        }
                        Event::Start(Tag::Paragraph) | Event::End(TagEnd::Paragraph) => {
                            if !spans.is_empty() && matches!(iev, Event::Start(Tag::Paragraph)) {
                                push_span(&mut spans, " ".into(), &style);
                            }
                        }
                        other => collect_inline(other, &mut spans, &mut style),
                    }
                }

                items.push(MdListItem {
                    checked,
                    spans,
                    children,
                });
            }
            _ => {}
        }
    }

    items
}

#[derive(Debug, Clone, Default)]
struct InlineStyle {
    bold: u32,
    italic: u32,
    strikethrough: u32,
    link_url: Option<String>,
}

fn collect_inline<'a>(event: Event<'a>, spans: &mut Vec<MdSpan>, style: &mut InlineStyle) {
    match event {
        Event::Start(Tag::Strong) => style.bold += 1,
        Event::End(TagEnd::Strong) => style.bold = style.bold.saturating_sub(1),
        Event::Start(Tag::Emphasis) => style.italic += 1,
        Event::End(TagEnd::Emphasis) => style.italic = style.italic.saturating_sub(1),
        Event::Start(Tag::Strikethrough) => style.strikethrough += 1,
        Event::End(TagEnd::Strikethrough) => {
            style.strikethrough = style.strikethrough.saturating_sub(1)
        }
        Event::Start(Tag::Link { dest_url, .. }) => {
            style.link_url = Some(dest_url.to_string());
        }
        Event::End(TagEnd::Link) => {
            style.link_url = None;
        }
        Event::Text(t) => push_span(spans, t.to_string(), style),
        Event::Code(c) => {
            spans.push(MdSpan {
                text: c.to_string(),
                bold: style.bold > 0,
                italic: style.italic > 0,
                strikethrough: style.strikethrough > 0,
                code: true,
                link_url: style.link_url.clone(),
            });
        }
        Event::SoftBreak => push_span(spans, " ".into(), style),
        Event::HardBreak => push_span(spans, "\n".into(), style),
        Event::FootnoteReference(name) => {
            push_span(spans, format!("[^{name}]"), style);
        }
        _ => {}
    }
}

fn push_span(spans: &mut Vec<MdSpan>, text: String, style: &InlineStyle) {
    if text.is_empty() {
        return;
    }
    let bold = style.bold > 0;
    let italic = style.italic > 0;
    let strikethrough = style.strikethrough > 0;
    if let Some(last) = spans.last_mut()
        && !last.code
        && last.bold == bold
        && last.italic == italic
        && last.strikethrough == strikethrough
        && last.link_url == style.link_url
    {
        last.text.push_str(&text);
        return;
    }
    spans.push(MdSpan {
        text,
        bold,
        italic,
        strikethrough,
        code: false,
        link_url: style.link_url.clone(),
    });
}

fn heading_level_u8(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn build_line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for pos in memchr_iter(b'\n', text.as_bytes()) {
        if pos + 1 < text.len() {
            starts.push(pos + 1);
        }
    }
    starts
}

fn byte_to_line(line_starts: &[usize], byte_offset: usize) -> usize {
    match line_starts.binary_search(&byte_offset) {
        Ok(exact) => exact,
        Err(ins) => ins.saturating_sub(1),
    }
}

/// Normalized GitHub-style heading anchor slug (used for `#section` in-document links).
pub fn normalize_heading_slug(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut prev_dash = false;
    for ch in title.trim().chars() {
        let lower = ch.to_lowercase();
        for lc in lower {
            if lc.is_alphanumeric() || lc == '_' {
                out.push(lc);
                prev_dash = false;
            } else if (lc.is_whitespace() || lc == '-') && !out.is_empty() && !prev_dash {
                out.push('-');
                prev_dash = true;
            }
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Decodes `%XX` UTF-8 percent-escapes in local Markdown links or image paths.
pub fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

#[inline]
fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Resolves a Markdown image URL to an existing local file path if applicable.
pub fn resolve_local_image(url: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("data:")
    {
        return None;
    }

    let decoded = percent_decode(trimmed);
    let stripped = decoded
        .strip_prefix("file:///")
        .or_else(|| decoded.strip_prefix("file://"));
    let candidate = if let Some(rest) = stripped {
        PathBuf::from(rest)
    } else {
        let p = Path::new(&decoded);
        if p.is_absolute() {
            p.to_path_buf()
        } else if let Some(dir) = base_dir {
            dir.join(p)
        } else {
            p.to_path_buf()
        }
    };

    candidate.exists().then_some(candidate)
}

/// Resolves a relative or local `.md`/text file link against `base_dir`.
pub fn resolve_local_file_link(url: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('#')
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("mailto:")
    {
        return None;
    }
    // Strip optional `#fragment` anchor before checking local file path.
    let path_part = trimmed.split('#').next().unwrap_or(trimmed);
    if path_part.is_empty() {
        return None;
    }
    let decoded = percent_decode(path_part);
    let stripped = decoded
        .strip_prefix("file:///")
        .or_else(|| decoded.strip_prefix("file://"));
    let candidate = if let Some(rest) = stripped {
        PathBuf::from(rest)
    } else {
        let p = Path::new(&decoded);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            let dir = base_dir?;
            dir.join(p)
        }
    };
    candidate.is_file().then_some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parses_gfm_elements_toc_and_source_lines() {
        let dir = tempdir().unwrap();
        let img_path = dir.path().join("diagram.png");
        std::fs::write(&img_path, b"fake-png").unwrap();

        let md = "\
# Main Title

Hello **bold** *italic* ~~del~~ `code` [link](https://example.com).

## Tasks & Table

- [x] Done item
- [ ] Todo item

| Name | Score |
| :--- | ---: |
| Alice | 100 |

> Quoted line

```rust
fn hi() {}
```

![pic](./diagram.png)

---
";
        let doc = parse_markdown(md, Some(dir.path()));
        assert_eq!(doc.toc.len(), 2);
        assert_eq!(doc.toc[0].level, 1);
        assert_eq!(doc.toc[0].title, "Main Title");
        assert_eq!(doc.toc[0].source_line, 0);
        assert_eq!(doc.toc[1].level, 2);
        assert_eq!(doc.toc[1].source_line, 4);

        assert!(matches!(doc.blocks[0], MdBlock::Heading { level: 1, .. }));
        assert!(matches!(doc.blocks[1], MdBlock::Paragraph { .. }));
        assert!(matches!(doc.blocks[3], MdBlock::List { .. }));
        assert!(matches!(doc.blocks[4], MdBlock::Table { .. }));
        assert!(matches!(doc.blocks[5], MdBlock::BlockQuote { .. }));
        assert!(matches!(
            doc.blocks[6],
            MdBlock::CodeBlock {
                lang: Some(ref l),
                ..
            } if l == "rust"
        ));
        match &doc.blocks[7] {
            MdBlock::Image {
                alt, resolved_path, ..
            } => {
                assert_eq!(alt, "pic");
                assert_eq!(resolved_path.as_deref(), Some(img_path.as_path()));
            }
            other => panic!("expected Image block, got {:?}", other),
        }
        assert!(matches!(doc.blocks[8], MdBlock::ThematicBreak { .. }));
    }

    #[test]
    fn percent_decodes_local_images_and_normalizes_slugs() {
        let dir = tempdir().unwrap();
        let img = dir.path().join("my diagram 1.png");
        std::fs::write(&img, b"png").unwrap();

        assert_eq!(
            resolve_local_image("./my%20diagram%201.png", Some(dir.path())),
            Some(img)
        );
        assert_eq!(
            normalize_heading_slug("Hello, World! 2.0"),
            "hello-world-20"
        );
        assert_eq!(normalize_heading_slug("一、快速开始"), "一快速开始");
    }
}
