//! GFM Markdown parser built on `pulldown-cmark` with source line offset tracking.

use std::borrow::Cow;
use std::ops::Range;
use std::path::Path;

use memchr::memchr_iter;
use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
};

use crate::markdown::blocks::{
    AlertKind, MarkdownDoc, MdBlock, MdListItem, MdSpan, TableAlign, TocItem,
};
use crate::markdown::paths::resolve_markdown_image;

/// Nested blockquotes and lists stop descending here so a hostile document
/// cannot overflow the stack while the preview is parsed on a background thread.
const MAX_MARKDOWN_DEPTH: usize = 32;

/// Parses GFM Markdown text into flattened virtualizable blocks + TOC outline.
pub fn parse_markdown(text: &str, base_dir: Option<&Path>) -> MarkdownDoc {
    let expanded = expand_wiki_embeds(text);
    let text = expanded.as_ref();
    let frontmatter = detect_frontmatter(text);
    let parse_text = match &frontmatter {
        Some(fm) => Cow::Owned(mask_frontmatter(text, fm.end)),
        None => Cow::Borrowed(text),
    };
    let line_starts = build_line_starts(text);
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_MATH
        | Options::ENABLE_GFM;

    let mut parser = Parser::new_ext(parse_text.as_ref(), options).into_offset_iter();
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
            0,
        ) {
            blocks.push(block);
            if !extra_blocks.is_empty() {
                blocks.append(&mut extra_blocks);
            }
        }
    }

    if let Some(fm) = frontmatter
        && !fm.yaml.trim().is_empty()
    {
        for item in &mut toc {
            item.block_idx += 1;
        }
        blocks.insert(
            0,
            MdBlock::Frontmatter {
                entries: frontmatter_entries(fm.yaml).unwrap_or_default(),
                raw: fm.yaml.trim().to_string(),
                source_lines: 0..fm.lines,
            },
        );
    }

    MarkdownDoc { blocks, toc }
}

/// Frontmatter is only read at the very start of a document and up to this size, so a
/// stray `---` later in a file can never hide the document behind a property panel.
const MAX_FRONTMATTER_BYTES: usize = 64 * 1024;

struct Frontmatter<'a> {
    yaml: &'a str,
    /// Byte index just past the closing fence line.
    end: usize,
    /// Source lines occupied by the fences and their content.
    lines: usize,
}

fn detect_frontmatter(text: &str) -> Option<Frontmatter<'_>> {
    let bom = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let body = &text[bom..];
    let open_end = body.find('\n')?;
    if body[..open_end].trim_end_matches('\r') != "---" {
        return None;
    }
    let mut line_start = open_end + 1;
    while line_start <= body.len() {
        if line_start - open_end > MAX_FRONTMATTER_BYTES {
            return None;
        }
        let line_end = body[line_start..]
            .find('\n')
            .map_or(body.len(), |i| line_start + i);
        let line = body[line_start..line_end].trim_end_matches('\r');
        if line == "---" || line == "..." {
            let yaml = &text[bom + open_end + 1..bom + line_start];
            if !looks_like_yaml(yaml) {
                return None;
            }
            let end = bom
                + if line_end < body.len() {
                    line_end + 1
                } else {
                    line_end
                };
            let lines = text[..end].bytes().filter(|b| *b == b'\n').count()
                + usize::from(!text[..end].ends_with('\n'));
            return Some(Frontmatter { yaml, end, lines });
        }
        if line_end >= body.len() {
            return None;
        }
        line_start = line_end + 1;
    }
    None
}

/// Top-level `key: value` lines only; nested YAML is still accepted for the raw fallback.
fn looks_like_yaml(yaml: &str) -> bool {
    let mut keys = 0;
    for line in yaml.lines() {
        let line = line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if line.starts_with([' ', '\t']) || trimmed.starts_with('-') {
            continue;
        }
        let Some((key, _)) = line.split_once(':') else {
            return false;
        };
        let key = key.trim();
        if key.is_empty() || key.contains(char::is_whitespace) {
            return false;
        }
        keys += 1;
    }
    keys > 0
}

/// Blanks the frontmatter bytes while keeping every byte offset and line break intact, so
/// pulldown-cmark sees empty lines and all remaining source line numbers stay exact.
fn mask_frontmatter(text: &str, end: usize) -> String {
    let mut bytes = text.as_bytes().to_vec();
    for byte in &mut bytes[..end] {
        if *byte != b'\n' {
            *byte = b' ';
        }
    }
    String::from_utf8(bytes).expect("frontmatter mask keeps the text ASCII")
}

/// Simple top-level entries, or `None` for nested lists/maps and block scalars.
fn frontmatter_entries(yaml: &str) -> Option<Vec<(String, String)>> {
    let mut entries = Vec::new();
    for line in yaml.lines() {
        let line = line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if line.starts_with([' ', '\t', '-']) {
            return None;
        }
        let (key, value) = line.split_once(':')?;
        let key = key.trim();
        if key.is_empty() || key.chars().any(char::is_whitespace) {
            return None;
        }
        let value = value.trim();
        if value.starts_with(['|', '>']) {
            return None;
        }
        entries.push((key.to_string(), value.to_string()));
    }
    Some(entries)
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
    depth: usize,
) -> Option<MdBlock>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    if depth >= MAX_MARKDOWN_DEPTH && matches!(event, Event::Start(_)) {
        skip_container(parser);
        let start_line = byte_to_line(line_starts, range.start);
        return Some(MdBlock::Paragraph {
            spans: vec![MdSpan {
                text: "…".into(),
                bold: false,
                italic: false,
                strikethrough: false,
                code: false,
                math: false,
                link_url: None,
            }],
            source_lines: start_line..start_line + 1,
        });
    }

    match event {
        Event::Start(Tag::Heading { level, id, .. }) => {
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
            let anchor = id
                .as_ref()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| normalize_heading_slug(&plain_text));
            toc.push(TocItem {
                level: lvl,
                title: plain_text.clone(),
                anchor,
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
            let mut math_splits: Vec<(usize, String, Range<usize>)> = Vec::new();

            while let Some((ev, r)) = parser.next() {
                end_byte = end_byte.max(r.end);
                match ev {
                    Event::End(TagEnd::Paragraph) => break,
                    Event::Start(Tag::Image { dest_url, .. }) => {
                        let (alt, url) = consume_image(dest_url.to_string(), parser, &mut end_byte);
                        images.push((alt, url));
                    }
                    Event::DisplayMath(tex) => {
                        let m_start = byte_to_line(line_starts, r.start);
                        let m_end = byte_to_line(line_starts, r.end.saturating_sub(1)) + 1;
                        let normalized = normalize_line_endings(tex.trim());
                        if !normalized.is_empty() {
                            math_splits.push((
                                spans.len(),
                                normalized,
                                m_start..m_end.max(m_start + 1),
                            ));
                        }
                    }
                    Event::Html(html) | Event::InlineHtml(html) => {
                        images.extend(extract_html_images(&html));
                    }
                    other => collect_inline(other, &mut spans, &mut style),
                }
            }

            let end_line = byte_to_line(line_starts, end_byte.saturating_sub(1)) + 1;
            let source_lines = start_line..end_line.max(start_line + 1);
            if math_splits.is_empty() {
                finish_paragraph(spans, images, source_lines, base_dir, extra_blocks)
            } else {
                finish_paragraph_with_math(
                    spans,
                    images,
                    math_splits,
                    source_lines,
                    base_dir,
                    extra_blocks,
                )
            }
        }

        Event::DisplayMath(tex) => {
            let start_line = byte_to_line(line_starts, range.start);
            let end_line = byte_to_line(line_starts, range.end.saturating_sub(1)) + 1;
            let normalized = normalize_line_endings(tex.trim());
            if normalized.is_empty() {
                None
            } else {
                Some(MdBlock::MathBlock {
                    tex: normalized,
                    source_lines: start_line..end_line.max(start_line + 1),
                })
            }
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
            let mut code = normalize_line_endings(&code);
            if code.ends_with('\n') {
                code.pop();
            }
            let end_line = byte_to_line(line_starts, end_byte.saturating_sub(1)) + 1;
            let source_lines = start_line..end_line.max(start_line + 1);
            if matches!(
                lang.as_deref().map(|l| l.to_ascii_lowercase()).as_deref(),
                Some("math" | "latex" | "tex")
            ) {
                let tex = code.trim().to_string();
                return if tex.is_empty() {
                    None
                } else {
                    Some(MdBlock::MathBlock { tex, source_lines })
                };
            }
            Some(MdBlock::CodeBlock {
                lang,
                code,
                source_lines,
            })
        }

        Event::Start(Tag::BlockQuote(kind)) => {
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
                            depth + 1,
                        ) {
                            inner_blocks.push(b);
                            inner_blocks.append(&mut dummy_extra);
                        }
                    }
                }
            }
            let end_line = byte_to_line(line_starts, end_byte.saturating_sub(1)) + 1;
            let mut alert = kind.map(map_blockquote_kind);
            if alert.is_none() {
                alert = extract_fallback_alert_prefix(&mut inner_blocks);
            }
            Some(MdBlock::BlockQuote {
                alert,
                blocks: inner_blocks,
                source_lines: start_line..end_line.max(start_line + 1),
            })
        }

        Event::Start(Tag::List(ordered_start)) => {
            let start_line = byte_to_line(line_starts, range.start);
            let mut end_byte = range.end;
            let items = parse_list_items(parser, line_starts, base_dir, &mut end_byte, depth + 1);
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

            while let Some((ev, r)) = parser.next() {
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
                    Event::Start(Tag::Image { dest_url, .. }) => {
                        let (alt, url) = consume_image(dest_url.to_string(), parser, &mut end_byte);
                        let label = if alt.is_empty() { url.clone() } else { alt };
                        push_span(
                            &mut current_cell,
                            label,
                            &InlineStyle {
                                link_url: Some(url),
                                ..style.clone()
                            },
                        );
                    }
                    Event::Html(html) | Event::InlineHtml(html) => {
                        for (alt, url) in extract_html_images(&html) {
                            let label = if alt.is_empty() { url.clone() } else { alt };
                            push_span(
                                &mut current_cell,
                                label,
                                &InlineStyle {
                                    link_url: Some(url),
                                    ..style.clone()
                                },
                            );
                        }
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
            let source_lines = start_line..end_line.max(start_line + 1);
            let images = extract_html_images(trimmed);
            if images.is_empty() {
                return Some(MdBlock::Paragraph {
                    spans: vec![MdSpan {
                        text: trimmed.to_string(),
                        bold: false,
                        italic: false,
                        strikethrough: false,
                        code: true,
                        math: false,
                        link_url: None,
                    }],
                    source_lines,
                });
            }
            let text = strip_tags(trimmed);
            let mut image_blocks = images
                .into_iter()
                .map(|(alt, url)| make_image(alt, url, base_dir, source_lines.clone()))
                .collect::<Vec<_>>();
            if text.trim().is_empty() {
                let first = image_blocks.remove(0);
                extra_blocks.append(&mut image_blocks);
                Some(first)
            } else {
                extra_blocks.append(&mut image_blocks);
                Some(MdBlock::Paragraph {
                    spans: vec![MdSpan {
                        text,
                        bold: false,
                        italic: false,
                        strikethrough: false,
                        code: false,
                        math: false,
                        link_url: None,
                    }],
                    source_lines,
                })
            }
        }

        _ => None,
    }
}

fn parse_list_items<'a, I>(
    parser: &mut I,
    line_starts: &[usize],
    base_dir: Option<&Path>,
    end_byte: &mut usize,
    depth: usize,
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
                            let sub_items = parse_list_items(
                                parser,
                                line_starts,
                                base_dir,
                                &mut sub_end,
                                depth + 1,
                            );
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
                                depth + 1,
                            ) {
                                children.push(b);
                                children.append(&mut child_extra);
                            }
                        }
                        Event::DisplayMath(tex) => {
                            let m_start = byte_to_line(line_starts, ir.start);
                            let m_end = byte_to_line(line_starts, ir.end.saturating_sub(1)) + 1;
                            let normalized = normalize_line_endings(tex.trim());
                            if !normalized.is_empty() {
                                children.push(MdBlock::MathBlock {
                                    tex: normalized,
                                    source_lines: m_start..m_end.max(m_start + 1),
                                });
                            }
                        }
                        Event::Start(Tag::Paragraph) | Event::End(TagEnd::Paragraph) => {
                            if !spans.is_empty() && matches!(iev, Event::Start(Tag::Paragraph)) {
                                push_span(&mut spans, " ".into(), &style);
                            }
                        }
                        Event::Start(Tag::Image { dest_url, .. }) => {
                            let start_line = byte_to_line(line_starts, ir.start);
                            let (alt, url) = consume_image(dest_url.to_string(), parser, end_byte);
                            let end_line =
                                byte_to_line(line_starts, end_byte.saturating_sub(1)) + 1;
                            children.push(make_image(
                                alt,
                                url,
                                base_dir,
                                start_line..end_line.max(start_line + 1),
                            ));
                        }
                        Event::Html(html) | Event::InlineHtml(html) => {
                            let start_line = byte_to_line(line_starts, ir.start);
                            let end_line = byte_to_line(line_starts, ir.end.saturating_sub(1)) + 1;
                            for (alt, url) in extract_html_images(&html) {
                                children.push(make_image(
                                    alt,
                                    url,
                                    base_dir,
                                    start_line..end_line.max(start_line + 1),
                                ));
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
        Event::InlineMath(tex) => {
            let trimmed = tex.trim();
            if !trimmed.is_empty() {
                spans.push(MdSpan {
                    text: trimmed.to_string(),
                    bold: style.bold > 0,
                    italic: style.italic > 0,
                    strikethrough: style.strikethrough > 0,
                    code: false,
                    math: true,
                    link_url: style.link_url.clone(),
                });
            }
        }
        Event::Code(c) => {
            spans.push(MdSpan {
                text: c.to_string(),
                bold: style.bold > 0,
                italic: style.italic > 0,
                strikethrough: style.strikethrough > 0,
                code: true,
                math: false,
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
        && !last.math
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
        math: false,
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

fn make_image(
    alt: String,
    url: String,
    base_dir: Option<&Path>,
    source_lines: Range<usize>,
) -> MdBlock {
    let source = resolve_markdown_image(&url, base_dir);
    MdBlock::Image {
        alt,
        url,
        source,
        source_lines,
    }
}

fn finish_paragraph(
    spans: Vec<MdSpan>,
    images: Vec<(String, String)>,
    source_lines: Range<usize>,
    base_dir: Option<&Path>,
    extra_blocks: &mut Vec<MdBlock>,
) -> Option<MdBlock> {
    let has_text = spans.iter().any(|span| !span.text.trim().is_empty());
    if !has_text && images.len() == 1 {
        let (alt, url) = images.into_iter().next().unwrap();
        return Some(make_image(alt, url, base_dir, source_lines));
    }
    if !has_text && images.len() > 1 {
        let mut blocks = images
            .into_iter()
            .map(|(alt, url)| make_image(alt, url, base_dir, source_lines.clone()));
        let first = blocks.next()?;
        extra_blocks.extend(blocks);
        return Some(first);
    }
    for (alt, url) in images {
        extra_blocks.push(make_image(alt, url, base_dir, source_lines.clone()));
    }
    if !has_text {
        return None;
    }
    if !spans.iter().any(|s| s.code || s.link_url.is_some()) {
        let combined: String = spans.iter().map(|s| s.text.as_str()).collect();
        let trimmed = combined.trim();
        if let Some(inner) = trimmed
            .strip_prefix("\\[")
            .and_then(|s| s.strip_suffix("\\]"))
        {
            let tex = normalize_line_endings(inner.trim());
            if !tex.is_empty() {
                return Some(MdBlock::MathBlock { tex, source_lines });
            }
        }
    }
    Some(MdBlock::Paragraph {
        spans,
        source_lines,
    })
}

fn finish_paragraph_with_math(
    spans: Vec<MdSpan>,
    images: Vec<(String, String)>,
    math_splits: Vec<(usize, String, Range<usize>)>,
    source_lines: Range<usize>,
    base_dir: Option<&Path>,
    extra_blocks: &mut Vec<MdBlock>,
) -> Option<MdBlock> {
    let mut produced = Vec::new();
    let mut cursor = 0usize;

    for (split_idx, tex, m_lines) in math_splits {
        let slice = spans.get(cursor..split_idx).unwrap_or(&[]).to_vec();
        if slice.iter().any(|s| !s.text.trim().is_empty()) {
            produced.push(MdBlock::Paragraph {
                spans: slice,
                source_lines: source_lines.clone(),
            });
        }
        produced.push(MdBlock::MathBlock {
            tex,
            source_lines: m_lines,
        });
        cursor = split_idx;
    }

    let tail = spans.get(cursor..).unwrap_or(&[]).to_vec();
    if tail.iter().any(|s| !s.text.trim().is_empty()) {
        produced.push(MdBlock::Paragraph {
            spans: tail,
            source_lines: source_lines.clone(),
        });
    }

    for (alt, url) in images {
        produced.push(make_image(alt, url, base_dir, source_lines.clone()));
    }

    let mut iter = produced.into_iter();
    let first = iter.next()?;
    extra_blocks.extend(iter);
    Some(first)
}

fn normalize_line_endings(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn map_blockquote_kind(kind: BlockQuoteKind) -> AlertKind {
    match kind {
        BlockQuoteKind::Note => AlertKind::Note,
        BlockQuoteKind::Tip => AlertKind::Tip,
        BlockQuoteKind::Important => AlertKind::Important,
        BlockQuoteKind::Warning => AlertKind::Warning,
        BlockQuoteKind::Caution => AlertKind::Caution,
    }
}

fn extract_fallback_alert_prefix(blocks: &mut Vec<MdBlock>) -> Option<AlertKind> {
    let first_para = match blocks.first_mut() {
        Some(MdBlock::Paragraph { spans, .. }) if !spans.is_empty() => spans,
        _ => return None,
    };
    let first_text = first_para[0].text.trim_start();
    let candidates = [
        ("[!NOTE]", AlertKind::Note),
        ("[!TIP]", AlertKind::Tip),
        ("[!IMPORTANT]", AlertKind::Important),
        ("[!WARNING]", AlertKind::Warning),
        ("[!CAUTION]", AlertKind::Caution),
    ];
    for (tag, kind) in candidates {
        if let Some(rest) = first_text.strip_prefix(tag)
            && (rest.is_empty() || rest.starts_with('\n') || rest.starts_with(' '))
        {
            let cleaned = rest.trim_start_matches([' ', '\n']).to_string();
            if cleaned.is_empty() {
                first_para.remove(0);
                if first_para.is_empty() {
                    blocks.remove(0);
                }
            } else {
                first_para[0].text = cleaned;
            }
            return Some(kind);
        }
    }
    None
}

fn consume_image<'a, I>(url: String, parser: &mut I, end_byte: &mut usize) -> (String, String)
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    let mut alt = String::new();
    for (event, range) in parser.by_ref() {
        *end_byte = (*end_byte).max(range.end);
        match event {
            Event::End(TagEnd::Image) => break,
            Event::Text(text) | Event::Code(text) => alt.push_str(&text),
            _ => {}
        }
    }
    (alt, url)
}

fn skip_container<'a, I>(parser: &mut I)
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    let mut depth = 1u32;
    for (event, _) in parser.by_ref() {
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
    }
}

fn expand_wiki_embeds(text: &str) -> Cow<'_, str> {
    if !text.contains("![") {
        return Cow::Borrowed(text);
    }
    let mut out = String::new();
    let mut changed = false;
    let mut in_fence = false;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            out.push_str(line);
            continue;
        }
        if in_fence {
            out.push_str(line);
            continue;
        }
        let replaced = replace_wiki_images(line);
        if replaced != line {
            changed = true;
            out.push_str(&replaced);
        } else {
            out.push_str(line);
        }
    }
    if changed {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(text)
    }
}

fn replace_wiki_images(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    let mut changed = false;
    while i < line.len() {
        if bytes[i..].starts_with(b"![[")
            && let Some((len, target, alt)) = parse_wiki_embed(&line[i..])
        {
            changed = true;
            let alt = if alt.is_empty() { target.clone() } else { alt };
            let target = target.replace('>', "%3E");
            out.push_str(&format!("![{}](<{target}>)", alt.replace(']', "\\]")));
            i += len;
            continue;
        }
        let ch = line[i..].chars().next().unwrap_or('\u{FFFD}');
        out.push(ch);
        i += ch.len_utf8();
    }
    if changed { out } else { line.to_string() }
}

fn parse_wiki_embed(text: &str) -> Option<(usize, String, String)> {
    let rest = text.strip_prefix("![[")?;
    let end = rest.find("]]")?;
    let body = &rest[..end];
    if body.contains('\n') || body.is_empty() {
        return None;
    }
    let (target, alt) = body
        .split_once('|')
        .map(|(target, alt)| (target.trim(), alt.trim()))
        .unwrap_or((body.trim(), ""));
    if target.is_empty() {
        return None;
    }
    Some((end + 5, target.to_string(), alt.to_string()))
}

fn extract_html_images(html: &str) -> Vec<(String, String)> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find("<img") {
        let start = search_from + rel;
        let after = start + 4;
        let boundary_ok = lower
            .as_bytes()
            .get(after)
            .is_none_or(|byte| !byte.is_ascii_alphanumeric());
        if !boundary_ok {
            search_from = after;
            continue;
        }
        let end = lower[after..]
            .find('>')
            .map(|offset| after + offset)
            .unwrap_or(html.len().saturating_sub(1));
        let tag_end = (end + 1).min(html.len());
        let tag = &html[start..tag_end];
        if let Some(src) = html_attr(tag, "src")
            && !src.is_empty()
        {
            let alt = html_attr(tag, "alt").unwrap_or_default();
            out.push((alt, src));
        }
        search_from = tag_end;
        if search_from >= html.len() {
            break;
        }
    }
    out
}

fn html_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let pattern = format!("{name}=");
    let idx = lower.find(&pattern)?;
    let rest = tag[idx + pattern.len()..].trim_start();
    let bytes = rest.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    if bytes[0] == b'"' || bytes[0] == b'\'' {
        let quote = bytes[0] as char;
        let body = &rest[1..];
        let end = body.find(quote)?;
        Some(decode_html_basic(&body[..end]))
    } else {
        let end = rest
            .find(|ch: char| ch.is_whitespace() || ch == '>')
            .unwrap_or(rest.len());
        Some(decode_html_basic(&rest[..end]))
    }
}

fn decode_html_basic(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::paths::ResolvedImage;
    use tempfile::tempdir;

    #[test]
    fn parses_gfm_elements_toc_and_source_lines() {
        let dir = tempdir().unwrap();
        let img_path = dir.path().join("diagram.png");
        image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 255]))
            .save(&img_path)
            .unwrap();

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
            MdBlock::Image { alt, source, .. } => {
                assert_eq!(alt, "pic");
                assert_eq!(
                    source,
                    &crate::markdown::paths::ResolvedImage::Local(img_path)
                );
            }
            other => panic!("expected Image block, got {:?}", other),
        }
        assert!(matches!(doc.blocks[8], MdBlock::ThematicBreak { .. }));
    }

    #[test]
    fn frontmatter_becomes_a_property_block_and_keeps_line_numbers() {
        let md = "---\ntitle: Demo\ntags: [a, b]\n---\n# Heading\n\nBody\n";
        let doc = parse_markdown(md, None);

        match &doc.blocks[0] {
            MdBlock::Frontmatter {
                entries,
                source_lines,
                ..
            } => {
                assert_eq!(entries.len(), 2);
                assert_eq!(entries[0], ("title".to_string(), "Demo".to_string()));
                assert_eq!(source_lines.clone(), 0usize..4);
            }
            other => panic!("expected frontmatter block, got {other:?}"),
        }
        match &doc.blocks[1] {
            MdBlock::Heading {
                level,
                source_lines,
                ..
            } => {
                assert_eq!(*level, 1);
                assert_eq!(source_lines.clone(), 4usize..5);
            }
            other => panic!("expected heading after frontmatter, got {other:?}"),
        }
        assert_eq!(doc.toc.len(), 1);
        assert_eq!(doc.toc[0].block_idx, 1);
        assert_eq!(doc.toc[0].source_line, 4);

        let crlf = parse_markdown("---\r\ntitle: X\r\n---\r\n# H\r\n", None);
        assert!(matches!(crlf.blocks[0], MdBlock::Frontmatter { .. }));
        assert!(matches!(crlf.blocks[1], MdBlock::Heading { level: 1, .. }));
    }

    #[test]
    fn nested_frontmatter_falls_back_to_raw_yaml() {
        let md = "---\ntitle: Demo\nauthors:\n  - Ada\n---\n# H\n";
        let doc = parse_markdown(md, None);
        match &doc.blocks[0] {
            MdBlock::Frontmatter { entries, raw, .. } => {
                assert!(entries.is_empty());
                assert!(raw.contains("authors:"));
            }
            other => panic!("expected frontmatter block, got {other:?}"),
        }
    }

    #[test]
    fn leading_rule_without_yaml_is_not_frontmatter() {
        let doc = parse_markdown("---\nNot metadata\n---\n", None);
        assert!(matches!(doc.blocks[0], MdBlock::ThematicBreak { .. }));
    }

    #[test]
    fn percent_decodes_local_images_and_normalizes_slugs() {
        let dir = tempdir().unwrap();
        let img = dir.path().join("my diagram 1.png");
        image::RgbaImage::from_pixel(1, 1, image::Rgba([9, 9, 9, 255]))
            .save(&img)
            .unwrap();

        assert_eq!(
            crate::markdown::paths::resolve_markdown_image(
                "./my%20diagram%201.png",
                Some(dir.path())
            ),
            crate::markdown::paths::ResolvedImage::Local(img)
        );
        assert_eq!(
            normalize_heading_slug("Hello, World! 2.0"),
            "hello-world-20"
        );
        assert_eq!(normalize_heading_slug("一、快速开始"), "一快速开始");
    }

    #[test]
    fn images_in_lists_html_and_wiki_embeds_resolve() {
        let dir = tempdir().unwrap();
        let img = dir.path().join("shot.png");
        image::RgbaImage::from_pixel(1, 1, image::Rgba([4, 5, 6, 255]))
            .save(&img)
            .unwrap();
        let md = "\
- item ![inline](shot.png)

<img src=\"./shot.png\" alt=\"html pic\">

![[shot.png|wiki]]

![remote](https://example.com/a.png)

[missing](no-such.md)
";
        let doc = parse_markdown(md, Some(dir.path()));
        let images: Vec<_> = doc.blocks.iter().flat_map(image_sources).collect();
        assert!(
            images
                .iter()
                .filter(|source| matches!(source, ResolvedImage::Local(path) if path == &img))
                .count()
                >= 3,
            "list, html, and wiki images should all resolve, got {images:?}"
        );
        assert!(
            images
                .iter()
                .any(|source| matches!(source, ResolvedImage::Remote(_)))
        );
        let list_has_image = doc.blocks.iter().any(|block| {
            matches!(block, MdBlock::List { items, .. } if items.iter().any(|item| {
                item.children.iter().any(|child| {
                    matches!(child, MdBlock::Image { source: ResolvedImage::Local(path), .. } if path == &img)
                })
            }))
        });
        assert!(list_has_image, "image inside a list item was dropped");
    }

    #[test]
    fn deeply_nested_blockquote_does_not_overflow() {
        let md = format!("{}hi\n", "> ".repeat(80));
        let doc = parse_markdown(&md, None);
        assert!(!doc.blocks.is_empty());
    }

    #[test]
    fn parses_math_alerts_and_normalizes_crlf_code_blocks() {
        let md = "Inline $E = mc^2$ here.\r\n\r\n$$\r\n\\frac{a}{b}\r\n$$\r\n\r\n```math\r\n\\sum_{i=1}^n i\r\n```\r\n\r\n```toml\r\n[package]\r\nname = \"gmtext\"\r\n```\r\n\r\n> [!NOTE]\r\n> Callout body\r\n\r\n> [!WARNING]\r\n> Care required\r\n";
        let doc = parse_markdown(md, None);

        let para = doc
            .blocks
            .iter()
            .find_map(|b| match b {
                MdBlock::Paragraph { spans, .. } => Some(spans),
                _ => None,
            })
            .expect("missing paragraph");
        assert!(para.iter().any(|s| s.math && s.text == "E = mc^2"));

        let math_blocks: Vec<&str> = doc
            .blocks
            .iter()
            .filter_map(|b| match b {
                MdBlock::MathBlock { tex, .. } => Some(tex.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(math_blocks, vec!["\\frac{a}{b}", "\\sum_{i=1}^n i"]);

        let code = doc
            .blocks
            .iter()
            .find_map(|b| match b {
                MdBlock::CodeBlock { code, .. } => Some(code.as_str()),
                _ => None,
            })
            .expect("missing toml code block");
        assert!(!code.contains('\r'));
        assert_eq!(code, "[package]\nname = \"gmtext\"");

        let alerts: Vec<Option<AlertKind>> = doc
            .blocks
            .iter()
            .filter_map(|b| match b {
                MdBlock::BlockQuote { alert, .. } => Some(*alert),
                _ => None,
            })
            .collect();
        assert_eq!(
            alerts,
            vec![Some(AlertKind::Note), Some(AlertKind::Warning)]
        );
    }

    fn image_sources(block: &MdBlock) -> Vec<&ResolvedImage> {
        let mut out = Vec::new();
        collect_images(block, &mut out);
        out
    }

    fn collect_images<'a>(block: &'a MdBlock, out: &mut Vec<&'a ResolvedImage>) {
        match block {
            MdBlock::Image { source, .. } => out.push(source),
            MdBlock::BlockQuote { blocks, .. } => {
                for child in blocks {
                    collect_images(child, out);
                }
            }
            MdBlock::List { items, .. } => {
                for item in items {
                    for child in &item.children {
                        collect_images(child, out);
                    }
                }
            }
            _ => {}
        }
    }
}
