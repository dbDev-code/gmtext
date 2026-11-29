//! Pure-Rust Mermaid parser and layout engine for Gmtext Markdown preview.
//!
//! Supports:
//! - `flowchart` / `graph` (`LR`, `RL`, `TD`, `TB`, `BT`) with node shapes, subgraphs,
//!   edge labels, solid/dashed/thick arrows, and disconnected components
//! - `stateDiagram` / `stateDiagram-v2` (mapped onto the layered DAG engine)
//! - `sequenceDiagram` with participants/actors, solid/dashed messages, self-calls, and notes

use std::collections::{HashMap, HashSet, VecDeque};

use unicode_width::UnicodeWidthChar;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowDirection {
    Lr,
    Rl,
    Td,
    Bt,
}

impl FlowDirection {
    pub fn is_horizontal(self) -> bool {
        matches!(self, Self::Lr | Self::Rl)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeShape {
    Rect,
    Rounded,
    Stadium,
    Diamond,
    Cylinder,
    Circle,
    StateStart,
    StateEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeStyle {
    Solid,
    Dashed,
    Thick,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlowNodeLayout {
    pub id: String,
    pub label: String,
    pub shape: NodeShape,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlowEdgeLayout {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub style: EdgeStyle,
    pub has_arrow: bool,
    pub bidirectional: bool,
    pub points: Vec<(f32, f32)>,
    pub label_pos: Option<(f32, f32)>,
    pub label_w: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubgraphLayout {
    pub title: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlowchartLayout {
    pub direction: FlowDirection,
    pub nodes: Vec<FlowNodeLayout>,
    pub edges: Vec<FlowEdgeLayout>,
    pub subgraphs: Vec<SubgraphLayout>,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SequenceParticipantLayout {
    pub id: String,
    pub label: String,
    pub is_actor: bool,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub center_x: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SequenceItemLayout {
    Message {
        from_x: f32,
        to_x: f32,
        y: f32,
        label: String,
        dashed: bool,
        is_self: bool,
    },
    Note {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SequenceLayout {
    pub participants: Vec<SequenceParticipantLayout>,
    pub items: Vec<SequenceItemLayout>,
    pub lifeline_top: f32,
    pub lifeline_bottom: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MermaidDiagram {
    Flowchart(FlowchartLayout),
    Sequence(SequenceLayout),
}

impl MermaidDiagram {
    /// Returns the natural unscaled layout `(width, height)` in logical pixels.
    pub fn size(&self) -> (f32, f32) {
        match self {
            Self::Flowchart(fc) => (fc.width, fc.height),
            Self::Sequence(seq) => (seq.width, seq.height),
        }
    }
}

/// Parses and lays out a Mermaid diagram block. Returns `None` if unsupported or empty.
pub fn parse_mermaid(source: &str) -> Option<MermaidDiagram> {
    let lines = preprocess_mermaid_lines(source);
    let first = lines.first()?.trim();
    let header_lower = first.to_ascii_lowercase();

    if header_lower.starts_with("flowchart") || header_lower.starts_with("graph") {
        let dir = parse_flow_direction(first);
        parse_and_layout_flowchart(&lines[1..], dir).map(MermaidDiagram::Flowchart)
    } else if header_lower.starts_with("statediagram") {
        parse_and_layout_state_diagram(&lines[1..]).map(MermaidDiagram::Flowchart)
    } else if header_lower.starts_with("sequencediagram") {
        parse_and_layout_sequence(&lines[1..]).map(MermaidDiagram::Sequence)
    } else {
        None
    }
}

fn preprocess_mermaid_lines(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_init = false;
    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("%%{") {
            if !trimmed.contains("}%%") {
                in_init = true;
            }
            continue;
        }
        if in_init {
            if trimmed.contains("}%%") {
                in_init = false;
            }
            continue;
        }
        let cleaned = strip_line_comment_outside_quotes(trimmed);
        let cleaned = cleaned.trim();
        if !cleaned.is_empty() {
            out.push(cleaned.to_string());
        }
    }
    out
}

fn strip_line_comment_outside_quotes(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_double = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if in_double && b == b'\\' {
            escaped = true;
            i += 1;
            continue;
        }
        if b == b'"' {
            in_double = !in_double;
            i += 1;
            continue;
        }
        if !in_double && b == b'%' && bytes.get(i + 1) == Some(&b'%') {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn parse_flow_direction(header: &str) -> FlowDirection {
    for tok in header.split_whitespace().skip(1) {
        match tok.trim_end_matches(';').to_ascii_uppercase().as_str() {
            "LR" => return FlowDirection::Lr,
            "RL" => return FlowDirection::Rl,
            "TD" | "TB" => return FlowDirection::Td,
            "BT" => return FlowDirection::Bt,
            _ => {}
        }
    }
    FlowDirection::Td
}

#[derive(Debug, Clone)]
struct FlowNodeRaw {
    label: String,
    shape: NodeShape,
    has_explicit_label: bool,
}

#[derive(Debug, Clone)]
struct FlowEdgeRaw {
    from: String,
    to: String,
    label: Option<String>,
    style: EdgeStyle,
    has_arrow: bool,
    bidirectional: bool,
}

#[derive(Debug, Clone)]
struct SubgraphRaw {
    title: String,
    node_ids: Vec<String>,
}

struct FlowBuilder {
    nodes: HashMap<String, FlowNodeRaw>,
    order: Vec<String>,
    edges: Vec<FlowEdgeRaw>,
    subgraphs: Vec<SubgraphRaw>,
    active_subgraphs: Vec<usize>,
}

impl FlowBuilder {
    fn new() -> Self {
        Self {
            nodes: HashMap::new(),
            order: Vec::new(),
            edges: Vec::new(),
            subgraphs: Vec::new(),
            active_subgraphs: Vec::new(),
        }
    }

    fn ensure_node(&mut self, id: String, label: Option<String>, shape: Option<NodeShape>) {
        let entry = self.nodes.entry(id.clone()).or_insert_with(|| {
            self.order.push(id.clone());
            FlowNodeRaw {
                label: id.clone(),
                shape: NodeShape::Rect,
                has_explicit_label: false,
            }
        });
        if let Some(lbl) = label
            && (!entry.has_explicit_label || !lbl.is_empty())
        {
            entry.label = lbl;
            entry.has_explicit_label = true;
        }
        if let Some(sh) = shape
            && (entry.shape == NodeShape::Rect || sh != NodeShape::Rect)
        {
            entry.shape = sh;
        }
        for &sg_idx in &self.active_subgraphs {
            if let Some(sg) = self.subgraphs.get_mut(sg_idx)
                && !sg.node_ids.iter().any(|existing| existing == &id)
            {
                sg.node_ids.push(id.clone());
            }
        }
    }
}

#[derive(Debug, Clone)]
struct ParsedNodeRef {
    id: String,
    label: Option<String>,
    shape: Option<NodeShape>,
}

#[derive(Debug, Clone)]
struct ParsedArrow {
    style: EdgeStyle,
    has_arrow: bool,
    bidirectional: bool,
    label: Option<String>,
}

fn parse_and_layout_flowchart(
    lines: &[String],
    direction: FlowDirection,
) -> Option<FlowchartLayout> {
    let mut builder = FlowBuilder::new();
    let mut statements = Vec::new();
    for line in lines {
        split_statements_outside_quotes(line, &mut statements);
    }

    for stmt in statements {
        let s = stmt.trim();
        if s.is_empty() {
            continue;
        }
        let lower = s.to_ascii_lowercase();
        if lower.starts_with("classdef ")
            || lower.starts_with("class ")
            || lower.starts_with("style ")
            || lower.starts_with("linkstyle ")
            || lower.starts_with("click ")
            || lower.starts_with("direction ")
            || lower.starts_with("acctitle")
            || lower.starts_with("accdescr")
        {
            continue;
        }
        if let Some(rest) = strip_keyword_ci(s, "subgraph") {
            let title = parse_subgraph_title(rest);
            let idx = builder.subgraphs.len();
            builder.subgraphs.push(SubgraphRaw {
                title,
                node_ids: Vec::new(),
            });
            builder.active_subgraphs.push(idx);
            continue;
        }
        if lower == "end" {
            builder.active_subgraphs.pop();
            continue;
        }

        parse_flow_statement(s, &mut builder);
    }

    if builder.order.is_empty() {
        return None;
    }

    Some(layout_flowchart(builder, direction))
}

fn split_statements_outside_quotes(line: &str, out: &mut Vec<String>) {
    let mut start = 0;
    let mut in_double = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double && ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_double = !in_double;
            continue;
        }
        if !in_double && ch == ';' {
            out.push(line[start..idx].to_string());
            start = idx + 1;
        }
    }
    if start <= line.len() {
        out.push(line[start..].to_string());
    }
}

fn strip_keyword_ci<'a>(text: &'a str, kw: &str) -> Option<&'a str> {
    if text.len() < kw.len() || !text.is_char_boundary(kw.len()) {
        return None;
    }
    let head = &text[..kw.len()];
    if !head.eq_ignore_ascii_case(kw) {
        return None;
    }
    let rest = &text[kw.len()..];
    if rest.is_empty() || rest.starts_with(char::is_whitespace) {
        Some(rest.trim())
    } else {
        None
    }
}

fn parse_subgraph_title(rest: &str) -> String {
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        return "Group".to_string();
    }
    if let Some(bracket_start) = trimmed.find('[')
        && trimmed.ends_with(']')
    {
        let inner = &trimmed[bracket_start + 1..trimmed.len() - 1];
        return unescape_mermaid_label(strip_outer_quotes(inner.trim()));
    }
    unescape_mermaid_label(strip_outer_quotes(trimmed))
}

fn parse_flow_statement(stmt: &str, builder: &mut FlowBuilder) {
    let mut pos = skip_ws(stmt, 0);
    if pos >= stmt.len() {
        return;
    }

    let Some((first_group, next_pos)) = parse_node_group(stmt, pos) else {
        return;
    };
    pos = next_pos;
    for node in &first_group {
        builder.ensure_node(node.id.clone(), node.label.clone(), node.shape);
    }

    let mut prev_group = first_group;
    loop {
        pos = skip_ws(stmt, pos);
        if pos >= stmt.len() {
            break;
        }
        let Some((arrow, after_arrow)) = parse_edge_arrow(stmt, pos) else {
            break;
        };
        let after_arrow_ws = skip_ws(stmt, after_arrow);
        let Some((next_group, after_node)) = parse_node_group(stmt, after_arrow_ws) else {
            break;
        };
        for node in &next_group {
            builder.ensure_node(node.id.clone(), node.label.clone(), node.shape);
        }
        for from in &prev_group {
            for to in &next_group {
                builder.edges.push(FlowEdgeRaw {
                    from: from.id.clone(),
                    to: to.id.clone(),
                    label: arrow.label.clone(),
                    style: arrow.style,
                    has_arrow: arrow.has_arrow,
                    bidirectional: arrow.bidirectional,
                });
            }
        }
        prev_group = next_group;
        pos = after_node;
    }
}

fn parse_node_group(s: &str, mut pos: usize) -> Option<(Vec<ParsedNodeRef>, usize)> {
    let mut group = Vec::new();
    let (first, next) = parse_single_node(s, pos)?;
    group.push(first);
    pos = skip_ws(s, next);
    while s[pos..].starts_with('&') {
        pos = skip_ws(s, pos + 1);
        let (node, after) = parse_single_node(s, pos)?;
        group.push(node);
        pos = skip_ws(s, after);
    }
    Some((group, pos))
}

fn parse_single_node(s: &str, pos: usize) -> Option<(ParsedNodeRef, usize)> {
    let start = skip_ws(s, pos);
    if start >= s.len() {
        return None;
    }
    let mut end = start;
    while end < s.len() {
        let rest = &s[end..];
        let ch = rest.chars().next()?;
        if ch.is_whitespace() || matches!(ch, '[' | '(' | '{' | '-' | '=' | '<' | '&' | '|') {
            break;
        }
        if ch == '.' && rest.starts_with(".-") {
            break;
        }
        end += ch.len_utf8();
    }
    if end == start {
        return None;
    }
    let id = s[start..end].to_string();
    let after_id = skip_ws(s, end);
    let rest = &s[after_id..];

    let shape_delims: &[(&str, &str, NodeShape)] = &[
        ("([", "])", NodeShape::Stadium),
        ("[(", ")]", NodeShape::Cylinder),
        ("((", "))", NodeShape::Circle),
        ("[[", "]]", NodeShape::Rect),
        ("[", "]", NodeShape::Rect),
        ("(", ")", NodeShape::Rounded),
        ("{", "}", NodeShape::Diamond),
    ];

    for (open, close, shape) in shape_delims {
        if rest.starts_with(open)
            && let Some((raw_label, consumed)) = scan_delimited(rest, open, close)
        {
            let label = unescape_mermaid_label(strip_outer_quotes(raw_label.trim()));
            return Some((
                ParsedNodeRef {
                    id,
                    label: Some(label),
                    shape: Some(*shape),
                },
                after_id + consumed,
            ));
        }
    }

    Some((
        ParsedNodeRef {
            id,
            label: None,
            shape: None,
        },
        end,
    ))
}

fn scan_delimited<'a>(s: &'a str, open: &str, close: &str) -> Option<(&'a str, usize)> {
    let inner_start = open.len();
    let mut i = inner_start;
    let mut in_double = false;
    let mut escaped = false;
    while i < s.len() {
        if escaped {
            escaped = false;
            let ch = s[i..].chars().next()?;
            i += ch.len_utf8();
            continue;
        }
        let rem = &s[i..];
        if in_double {
            if rem.starts_with('\\') {
                escaped = true;
                i += 1;
                continue;
            }
            if rem.starts_with('"') {
                in_double = false;
                i += 1;
                continue;
            }
        } else {
            if rem.starts_with('"') {
                in_double = true;
                i += 1;
                continue;
            }
            if rem.starts_with(close) {
                return Some((&s[inner_start..i], i + close.len()));
            }
        }
        let ch = rem.chars().next()?;
        i += ch.len_utf8();
    }
    None
}

fn parse_edge_arrow(s: &str, pos: usize) -> Option<(ParsedArrow, usize)> {
    let rest = &s[pos..];

    let fixed_arrows: &[(&str, EdgeStyle, bool, bool)] = &[
        ("<-->", EdgeStyle::Solid, true, true),
        ("<-.->", EdgeStyle::Dashed, true, true),
        ("<==>", EdgeStyle::Thick, true, true),
        ("-.->", EdgeStyle::Dashed, true, false),
        ("-->", EdgeStyle::Solid, true, false),
        ("==>", EdgeStyle::Thick, true, false),
        ("-.-", EdgeStyle::Dashed, false, false),
        ("---", EdgeStyle::Solid, false, false),
        ("===", EdgeStyle::Thick, false, false),
    ];

    for (tok, style, has_arrow, bidir) in fixed_arrows {
        if rest.starts_with(tok) {
            let mut cursor = pos + tok.len();
            cursor = skip_ws(s, cursor);
            let mut label = None;
            if s[cursor..].starts_with('|')
                && let Some((raw, next_cursor)) = scan_pipe_label(s, cursor)
            {
                let lbl = unescape_mermaid_label(raw.trim());
                if !lbl.is_empty() {
                    label = Some(lbl);
                }
                cursor = next_cursor;
            }
            return Some((
                ParsedArrow {
                    style: *style,
                    has_arrow: *has_arrow,
                    bidirectional: *bidir,
                    label,
                },
                cursor,
            ));
        }
    }

    // Inline labeled arrows: `-- text -->`, `-. text .->`, `== text ==>`
    let inline_patterns: &[(&str, &str, EdgeStyle, bool)] = &[
        ("--", "-->", EdgeStyle::Solid, true),
        ("--", "---", EdgeStyle::Solid, false),
        ("-.", ".->", EdgeStyle::Dashed, true),
        ("-.", ".-", EdgeStyle::Dashed, false),
        ("==", "==>", EdgeStyle::Thick, true),
        ("==", "===", EdgeStyle::Thick, false),
    ];
    for (prefix, suffix, style, has_arrow) in inline_patterns {
        if let Some(after_prefix) = rest.strip_prefix(prefix)
            && after_prefix.starts_with(char::is_whitespace)
            && let Some(end_idx) = after_prefix.find(suffix)
        {
            let raw = after_prefix[..end_idx].trim();
            let lbl = unescape_mermaid_label(strip_outer_quotes(raw));
            return Some((
                ParsedArrow {
                    style: *style,
                    has_arrow: *has_arrow,
                    bidirectional: false,
                    label: (!lbl.is_empty()).then_some(lbl),
                },
                pos + prefix.len() + end_idx + suffix.len(),
            ));
        }
    }

    None
}

fn scan_pipe_label(s: &str, start: usize) -> Option<(&str, usize)> {
    let mut i = start + 1;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    while i < s.len() {
        let ch = s[i..].chars().next()?;
        if escaped {
            escaped = false;
            i += ch.len_utf8();
            continue;
        }
        if ch == '\\' {
            escaped = true;
            i += 1;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
        } else if ch == '\'' && !in_double {
            in_single = !in_single;
        } else if ch == '|' && !in_single && !in_double {
            return Some((&s[start + 1..i], i + 1));
        }
        i += ch.len_utf8();
    }
    None
}

fn strip_outer_quotes(s: &str) -> &str {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

fn unescape_mermaid_label(raw: &str) -> String {
    let pre = raw
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
        .replace("<BR/>", "\n")
        .replace("<BR>", "\n");
    let mut out = String::with_capacity(pre.len());
    let mut chars = pre.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.peek().copied() {
                Some('\\') => {
                    chars.next();
                    out.push('\\');
                }
                Some('"') => {
                    chars.next();
                    out.push('"');
                }
                Some('n') => {
                    chars.next();
                    out.push('\n');
                }
                _ => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn skip_ws(s: &str, mut pos: usize) -> usize {
    while pos < s.len() {
        let Some(ch) = s[pos..].chars().next() else {
            break;
        };
        if !ch.is_whitespace() {
            break;
        }
        pos += ch.len_utf8();
    }
    pos
}

fn parse_and_layout_state_diagram(lines: &[String]) -> Option<FlowchartLayout> {
    let mut builder = FlowBuilder::new();
    let mut start_counter = 0usize;
    let mut end_counter = 0usize;
    let mut direction = FlowDirection::Td;

    for raw in lines {
        let s = raw.trim();
        if s.is_empty() {
            continue;
        }
        let lower = s.to_ascii_lowercase();
        if lower == "{" || lower == "}" {
            continue;
        }
        if let Some(dir_rest) = strip_keyword_ci(s, "direction") {
            direction = match dir_rest.to_ascii_uppercase().as_str() {
                "LR" => FlowDirection::Lr,
                "RL" => FlowDirection::Rl,
                "BT" => FlowDirection::Bt,
                _ => FlowDirection::Td,
            };
            continue;
        }
        if let Some(rest) = strip_keyword_ci(s, "state")
            && !rest.contains("-->")
        {
            if let Some((desc, after_alias)) = rest.split_once(" as ") {
                let id = after_alias.trim().trim_end_matches('{').trim().to_string();
                let label = unescape_mermaid_label(strip_outer_quotes(desc.trim()));
                builder.ensure_node(id, Some(label), Some(NodeShape::Rounded));
            }
            continue;
        }

        if let Some((lhs, rhs_all)) = s.split_once("-->") {
            let from_raw = lhs.trim();
            let (to_raw, label) = match rhs_all.split_once(':') {
                Some((to_part, lbl_part)) => {
                    let lbl = unescape_mermaid_label(lbl_part.trim());
                    (to_part.trim(), (!lbl.is_empty()).then_some(lbl))
                }
                None => (rhs_all.trim(), None),
            };
            let from_id = if from_raw == "[*]" {
                start_counter += 1;
                let id = format!("__state_start_{start_counter}");
                builder.ensure_node(id.clone(), Some(String::new()), Some(NodeShape::StateStart));
                id
            } else {
                builder.ensure_node(
                    from_raw.to_string(),
                    Some(from_raw.to_string()),
                    Some(NodeShape::Rounded),
                );
                from_raw.to_string()
            };
            let to_id = if to_raw == "[*]" {
                end_counter += 1;
                let id = format!("__state_end_{end_counter}");
                builder.ensure_node(id.clone(), Some(String::new()), Some(NodeShape::StateEnd));
                id
            } else {
                builder.ensure_node(
                    to_raw.to_string(),
                    Some(to_raw.to_string()),
                    Some(NodeShape::Rounded),
                );
                to_raw.to_string()
            };
            builder.edges.push(FlowEdgeRaw {
                from: from_id,
                to: to_id,
                label,
                style: EdgeStyle::Solid,
                has_arrow: true,
                bidirectional: false,
            });
        }
    }

    if builder.order.is_empty() {
        return None;
    }
    Some(layout_flowchart(builder, direction))
}

fn layout_flowchart(builder: FlowBuilder, direction: FlowDirection) -> FlowchartLayout {
    let idx_map: HashMap<String, usize> = builder
        .order
        .iter()
        .enumerate()
        .map(|(i, id)| (id.clone(), i))
        .collect();
    let n = builder.order.len();

    // Measure wrapped labels and compute box dimensions per node.
    let mut wrapped_labels = Vec::with_capacity(n);
    let mut sizes = Vec::with_capacity(n);
    for id in &builder.order {
        let node = &builder.nodes[id];
        match node.shape {
            NodeShape::StateStart | NodeShape::StateEnd => {
                wrapped_labels.push(String::new());
                sizes.push((22.0f32, 22.0f32));
            }
            NodeShape::Circle => {
                let (wrapped, cols, lines) = wrap_label(&node.label, 18);
                let dim = ((cols as f32) * 8.2 + 26.0)
                    .max((lines as f32) * 18.0 + 22.0)
                    .clamp(44.0, 140.0);
                wrapped_labels.push(wrapped);
                sizes.push((dim, dim));
            }
            _ => {
                let (wrapped, cols, lines) = wrap_label(&node.label, 54);
                let pad_x = match node.shape {
                    NodeShape::Diamond => 38.0,
                    NodeShape::Stadium => 30.0,
                    _ => 22.0,
                };
                let pad_y = match node.shape {
                    NodeShape::Diamond => 24.0,
                    _ => 14.0,
                };
                let w = ((cols as f32) * 7.6 + pad_x).clamp(64.0, 460.0);
                let h = ((lines as f32) * 16.5 + pad_y).clamp(32.0, 180.0);
                wrapped_labels.push(wrapped);
                sizes.push((w, h));
            }
        }
    }

    // Build undirected adjacency for connected components & directed adjacency for layering.
    let mut undir = vec![Vec::<usize>::new(); n];
    let mut dir_edges: Vec<(usize, usize, usize)> = Vec::new();
    for (ei, edge) in builder.edges.iter().enumerate() {
        if let (Some(&u), Some(&v)) = (idx_map.get(&edge.from), idx_map.get(&edge.to)) {
            dir_edges.push((u, v, ei));
            undir[u].push(v);
            undir[v].push(u);
        }
    }

    let mut comp_id = vec![usize::MAX; n];
    let mut components: Vec<Vec<usize>> = Vec::new();
    for start in 0..n {
        if comp_id[start] != usize::MAX {
            continue;
        }
        let cid = components.len();
        let mut comp = Vec::new();
        let mut q = VecDeque::new();
        q.push_back(start);
        comp_id[start] = cid;
        while let Some(u) = q.pop_front() {
            comp.push(u);
            for &v in &undir[u] {
                if comp_id[v] == usize::MAX {
                    comp_id[v] = cid;
                    q.push_back(v);
                }
            }
        }
        comp.sort_unstable();
        components.push(comp);
    }

    let mut positions = vec![(0.0f32, 0.0f32); n];
    let pad_outer = 18.0f32;
    let comp_gap = 26.0f32;
    let mut stack_cursor = pad_outer;
    let mut max_span = pad_outer;

    for comp in &components {
        let (cw, ch, local_pos) =
            layout_component(comp, &dir_edges, &builder.edges, &sizes, direction);
        for (&node_idx, &(lx, ly)) in comp.iter().zip(local_pos.iter()) {
            if direction.is_horizontal() {
                positions[node_idx] = (pad_outer + lx, stack_cursor + ly);
            } else {
                positions[node_idx] = (stack_cursor + lx, pad_outer + ly);
            }
        }
        if direction.is_horizontal() {
            stack_cursor += ch + comp_gap;
            max_span = max_span.max(pad_outer + cw + pad_outer);
        } else {
            stack_cursor += cw + comp_gap;
            max_span = max_span.max(pad_outer + ch + pad_outer);
        }
    }

    // Build subgraph bounding boxes (enclosing their nodes, expanding diagram bounds if needed).
    let mut subgraphs = Vec::new();
    for sg in &builder.subgraphs {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for id in &sg.node_ids {
            if let Some(&idx) = idx_map.get(id) {
                let (x, y) = positions[idx];
                let (w, h) = sizes[idx];
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + w);
                max_y = max_y.max(y + h);
            }
        }
        if min_x.is_finite() {
            subgraphs.push(SubgraphLayout {
                title: sg.title.clone(),
                x: (min_x - 16.0).max(8.0),
                y: (min_y - 32.0).max(8.0),
                w: (max_x - min_x) + 32.0,
                h: (max_y - min_y) + 48.0,
            });
        }
    }

    // Compute final nodes + canvas width/height.
    let mut nodes = Vec::with_capacity(n);
    let mut total_w = if direction.is_horizontal() {
        max_span
    } else {
        (stack_cursor - comp_gap + pad_outer).max(160.0)
    };
    let mut total_h = if direction.is_horizontal() {
        (stack_cursor - comp_gap + pad_outer).max(120.0)
    } else {
        max_span
    };

    for (i, id) in builder.order.iter().enumerate() {
        let (x, y) = positions[i];
        let (w, h) = sizes[i];
        total_w = total_w.max(x + w + pad_outer);
        total_h = total_h.max(y + h + pad_outer);
        nodes.push(FlowNodeLayout {
            id: id.clone(),
            label: wrapped_labels[i].clone(),
            shape: builder.nodes[id].shape,
            x,
            y,
            w,
            h,
        });
    }
    for sg in &subgraphs {
        total_w = total_w.max(sg.x + sg.w + 14.0);
        total_h = total_h.max(sg.y + sg.h + 14.0);
    }

    // Build edge routes and non-overlapping edge label midpoints.
    let mut edges = Vec::with_capacity(builder.edges.len());
    for edge in &builder.edges {
        let (Some(&u), Some(&v)) = (idx_map.get(&edge.from), idx_map.get(&edge.to)) else {
            continue;
        };
        let (ux, uy) = positions[u];
        let (uw, uh) = sizes[u];
        let (vx, vy) = positions[v];
        let (vw, vh) = sizes[v];
        let is_back_edge = match direction {
            FlowDirection::Lr => vx + vw * 0.5 < ux + uw * 0.5,
            FlowDirection::Rl => vx + vw * 0.5 > ux + uw * 0.5,
            FlowDirection::Td => vy + vh * 0.5 < uy + uh * 0.5,
            FlowDirection::Bt => vy + vh * 0.5 > uy + uh * 0.5,
        };

        let points = route_flow_edge(
            (ux, uy, uw, uh),
            (vx, vy, vw, vh),
            direction,
            is_back_edge,
            u == v,
        );
        let label_w = edge
            .label
            .as_deref()
            .map(|lbl| (display_width(lbl) as f32 * 6.8 + 14.0).clamp(28.0, 260.0))
            .unwrap_or(0.0);
        let label_pos = edge.label.as_ref().map(|_| polyline_midpoint(&points));

        edges.push(FlowEdgeLayout {
            from: edge.from.clone(),
            to: edge.to.clone(),
            label: edge.label.clone(),
            style: edge.style,
            has_arrow: edge.has_arrow,
            bidirectional: edge.bidirectional,
            points,
            label_pos,
            label_w,
        });
    }

    FlowchartLayout {
        direction,
        nodes,
        edges,
        subgraphs,
        width: total_w,
        height: total_h,
    }
}

fn layout_component(
    comp: &[usize],
    all_dir_edges: &[(usize, usize, usize)],
    raw_edges: &[FlowEdgeRaw],
    sizes: &[(f32, f32)],
    direction: FlowDirection,
) -> (f32, f32, Vec<(f32, f32)>) {
    let k = comp.len();
    let mut local_idx = HashMap::with_capacity(k);
    for (li, &gi) in comp.iter().enumerate() {
        local_idx.insert(gi, li);
    }

    let mut adj = vec![Vec::<(usize, usize)>::new(); k];
    for &(u, v, ei) in all_dir_edges {
        if let (Some(&lu), Some(&lv)) = (local_idx.get(&u), local_idx.get(&v))
            && lu != lv
        {
            adj[lu].push((lv, ei));
        }
    }

    // Break cycles using DFS back-edge detection so topological ranking always terminates.
    let mut state = vec![0u8; k]; // 0 = unvisited, 1 = visiting, 2 = done
    let mut back_edges = HashSet::<(usize, usize)>::new();
    for start in 0..k {
        if state[start] == 0 {
            dfs_back_edges(start, &adj, &mut state, &mut back_edges);
        }
    }

    let mut dag_adj = vec![Vec::<usize>::new(); k];
    let mut dag_pred = vec![Vec::<usize>::new(); k];
    let mut indegree = vec![0usize; k];
    let mut layer_edge_has_label = HashMap::<(usize, usize), bool>::new();
    for u in 0..k {
        for &(v, ei) in &adj[u] {
            if back_edges.contains(&(u, v)) {
                continue;
            }
            dag_adj[u].push(v);
            dag_pred[v].push(u);
            indegree[v] += 1;
            let has_lbl = raw_edges.get(ei).is_some_and(|e| e.label.is_some());
            layer_edge_has_label
                .entry((u, v))
                .and_modify(|prev| *prev |= has_lbl)
                .or_insert(has_lbl);
        }
    }

    // Kahn topological longest-path layer assignment.
    let mut rank = vec![0usize; k];
    let mut q = VecDeque::new();
    for (u, &deg) in indegree.iter().enumerate() {
        if deg == 0 {
            q.push_back(u);
        }
    }
    while let Some(u) = q.pop_front() {
        for &v in &dag_adj[u] {
            rank[v] = rank[v].max(rank[u] + 1);
            indegree[v] -= 1;
            if indegree[v] == 0 {
                q.push_back(v);
            }
        }
    }

    let max_rank = rank.iter().copied().max().unwrap_or(0);
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); max_rank + 1];
    for (li, &r) in rank.iter().enumerate() {
        layers[r].push(li);
    }

    // 2-pass barycenter ordering within layers to reduce crossing edges.
    for _ in 0..2 {
        for r in 1..=max_rank {
            let mut order_in_prev = HashMap::new();
            for (pos, &node) in layers[r - 1].iter().enumerate() {
                order_in_prev.insert(node, pos as f32);
            }
            layers[r].sort_by(|&a, &b| {
                let avg_a = average_pos(&dag_pred[a], &order_in_prev, a as f32);
                let avg_b = average_pos(&dag_pred[b], &order_in_prev, b as f32);
                avg_a.total_cmp(&avg_b)
            });
        }
    }

    // Check which inter-layer gaps carry labeled edges so we leave extra breathing room for labels.
    let mut gap_extra = vec![0.0f32; max_rank + 1];
    for ((u, v), has_lbl) in &layer_edge_has_label {
        if *has_lbl && rank[*u] < max_rank {
            let max_lw = all_dir_edges
                .iter()
                .filter_map(|&(gu, gv, ei)| {
                    if local_idx.get(&gu) == Some(u) && local_idx.get(&gv) == Some(v) {
                        raw_edges[ei]
                            .label
                            .as_deref()
                            .map(|l| (display_width(l) as f32 * 7.2 + 28.0).clamp(48.0, 220.0))
                    } else {
                        None
                    }
                })
                .fold(0.0f32, f32::max);
            gap_extra[rank[*u]] = gap_extra[rank[*u]].max(if direction.is_horizontal() {
                (max_lw - 24.0).max(28.0)
            } else {
                22.0
            });
        }
    }

    let base_primary_gap = if direction.is_horizontal() {
        46.0f32
    } else {
        40.0f32
    };
    let secondary_gap = if direction.is_horizontal() {
        14.0f32
    } else {
        20.0f32
    };

    let mut primary_max = vec![0.0f32; max_rank + 1];
    let mut secondary_totals = vec![0.0f32; max_rank + 1];
    for (r, layer) in layers.iter().enumerate() {
        let mut sec_sum = 0.0f32;
        for (idx, &li) in layer.iter().enumerate() {
            let (w, h) = sizes[comp[li]];
            let (p_sz, s_sz) = if direction.is_horizontal() {
                (w, h)
            } else {
                (h, w)
            };
            primary_max[r] = primary_max[r].max(p_sz);
            if idx > 0 {
                sec_sum += secondary_gap;
            }
            sec_sum += s_sz;
        }
        secondary_totals[r] = sec_sum;
    }

    let max_secondary = secondary_totals.iter().copied().fold(0.0f32, f32::max);
    let mut primary_offsets = vec![0.0f32; max_rank + 1];
    let mut cursor = 0.0f32;
    for r in 0..=max_rank {
        primary_offsets[r] = cursor;
        cursor += primary_max[r];
        if r < max_rank {
            cursor += base_primary_gap + gap_extra[r];
        }
    }
    let total_primary = cursor;

    let mut local_positions = vec![(0.0f32, 0.0f32); k];
    for (r, layer) in layers.iter().enumerate() {
        let mut sec_cursor = (max_secondary - secondary_totals[r]) * 0.5;
        let prim_base = match direction {
            FlowDirection::Lr | FlowDirection::Td => primary_offsets[r],
            FlowDirection::Rl | FlowDirection::Bt => {
                total_primary - primary_offsets[r] - primary_max[r]
            }
        };
        for &li in layer {
            let (w, h) = sizes[comp[li]];
            if direction.is_horizontal() {
                let x = prim_base + (primary_max[r] - w) * 0.5;
                let y = sec_cursor;
                local_positions[li] = (x, y);
                sec_cursor += h + secondary_gap;
            } else {
                let x = sec_cursor;
                let y = prim_base + (primary_max[r] - h) * 0.5;
                local_positions[li] = (x, y);
                sec_cursor += w + secondary_gap;
            }
        }
    }

    if direction.is_horizontal() {
        (total_primary, max_secondary, local_positions)
    } else {
        (max_secondary, total_primary, local_positions)
    }
}

fn dfs_back_edges(
    u: usize,
    adj: &[Vec<(usize, usize)>],
    state: &mut [u8],
    back_edges: &mut HashSet<(usize, usize)>,
) {
    state[u] = 1;
    for &(v, _) in &adj[u] {
        if state[v] == 1 {
            back_edges.insert((u, v));
        } else if state[v] == 0 {
            dfs_back_edges(v, adj, state, back_edges);
        }
    }
    state[u] = 2;
}

fn average_pos(neighbors: &[usize], pos_map: &HashMap<usize, f32>, fallback: f32) -> f32 {
    if neighbors.is_empty() {
        return fallback;
    }
    let mut sum = 0.0f32;
    let mut cnt = 0usize;
    for n in neighbors {
        if let Some(&p) = pos_map.get(n) {
            sum += p;
            cnt += 1;
        }
    }
    if cnt == 0 { fallback } else { sum / cnt as f32 }
}

fn route_flow_edge(
    from: (f32, f32, f32, f32),
    to: (f32, f32, f32, f32),
    dir: FlowDirection,
    is_back_edge: bool,
    is_self: bool,
) -> Vec<(f32, f32)> {
    let (fx, fy, fw, fh) = from;
    let (tx, ty, tw, th) = to;
    if is_self {
        let sx = fx + fw;
        let sy = fy + fh * 0.35;
        let ey = fy + fh * 0.65;
        return vec![(sx, sy), (sx + 28.0, sy), (sx + 28.0, ey), (sx, ey)];
    }

    if is_back_edge {
        return match dir {
            FlowDirection::Lr | FlowDirection::Rl => {
                let top_y = fy.min(ty) - 22.0;
                vec![
                    (fx + fw * 0.5, fy),
                    (fx + fw * 0.5, top_y),
                    (tx + tw * 0.5, top_y),
                    (tx + tw * 0.5, ty),
                ]
            }
            FlowDirection::Td | FlowDirection::Bt => {
                let right_x = (fx + fw).max(tx + tw) + 26.0;
                vec![
                    (fx + fw, fy + fh * 0.5),
                    (right_x, fy + fh * 0.5),
                    (right_x, ty + th * 0.5),
                    (tx + tw, ty + th * 0.5),
                ]
            }
        };
    }

    match dir {
        FlowDirection::Lr => {
            let sx = fx + fw;
            let sy = fy + fh * 0.5;
            let ex = tx;
            let ey = ty + th * 0.5;
            if (sy - ey).abs() < 2.0 {
                vec![(sx, sy), (ex, ey)]
            } else {
                let mx = sx + (ex - sx) * 0.5;
                vec![(sx, sy), (mx, sy), (mx, ey), (ex, ey)]
            }
        }
        FlowDirection::Rl => {
            let sx = fx;
            let sy = fy + fh * 0.5;
            let ex = tx + tw;
            let ey = ty + th * 0.5;
            if (sy - ey).abs() < 2.0 {
                vec![(sx, sy), (ex, ey)]
            } else {
                let mx = sx + (ex - sx) * 0.5;
                vec![(sx, sy), (mx, sy), (mx, ey), (ex, ey)]
            }
        }
        FlowDirection::Td => {
            let sx = fx + fw * 0.5;
            let sy = fy + fh;
            let ex = tx + tw * 0.5;
            let ey = ty;
            if (sx - ex).abs() < 2.0 {
                vec![(sx, sy), (ex, ey)]
            } else {
                let my = sy + (ey - sy) * 0.5;
                vec![(sx, sy), (sx, my), (ex, my), (ex, ey)]
            }
        }
        FlowDirection::Bt => {
            let sx = fx + fw * 0.5;
            let sy = fy;
            let ex = tx + tw * 0.5;
            let ey = ty + th;
            if (sx - ex).abs() < 2.0 {
                vec![(sx, sy), (ex, ey)]
            } else {
                let my = sy + (ey - sy) * 0.5;
                vec![(sx, sy), (sx, my), (ex, my), (ex, ey)]
            }
        }
    }
}

fn polyline_midpoint(pts: &[(f32, f32)]) -> (f32, f32) {
    if pts.len() < 2 {
        return pts.first().copied().unwrap_or((0.0, 0.0));
    }
    let mut seg_lens = Vec::with_capacity(pts.len() - 1);
    let mut total = 0.0f32;
    for w in pts.windows(2) {
        let dx = w[1].0 - w[0].0;
        let dy = w[1].1 - w[0].1;
        let len = (dx * dx + dy * dy).sqrt();
        seg_lens.push(len);
        total += len;
    }
    let target = total * 0.5;
    let mut acc = 0.0f32;
    for (i, len) in seg_lens.iter().enumerate() {
        if acc + *len >= target && *len > 0.0 {
            let t = (target - acc) / *len;
            let a = pts[i];
            let b = pts[i + 1];
            return (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        }
        acc += *len;
    }
    pts[pts.len() / 2]
}

fn parse_and_layout_sequence(lines: &[String]) -> Option<SequenceLayout> {
    #[derive(Clone)]
    struct RawPart {
        id: String,
        label: String,
        is_actor: bool,
    }
    enum RawSeqItem {
        Msg {
            from: String,
            to: String,
            label: String,
            dashed: bool,
        },
        Note {
            targets: Vec<String>,
            side: i8, // -1 left, 0 over, 1 right
            text: String,
        },
    }

    let mut part_map: HashMap<String, usize> = HashMap::new();
    let mut parts: Vec<RawPart> = Vec::new();
    let mut items: Vec<RawSeqItem> = Vec::new();

    let ensure_part = |id: &str,
                       label: Option<String>,
                       is_actor: bool,
                       map: &mut HashMap<String, usize>,
                       list: &mut Vec<RawPart>| {
        if let Some(&idx) = map.get(id) {
            if let Some(l) = label {
                list[idx].label = l;
            }
            if is_actor {
                list[idx].is_actor = true;
            }
        } else {
            let idx = list.len();
            map.insert(id.to_string(), idx);
            list.push(RawPart {
                id: id.to_string(),
                label: label.unwrap_or_else(|| id.to_string()),
                is_actor,
            });
        }
    };

    for raw in lines {
        let s = raw.trim();
        let lower = s.to_ascii_lowercase();
        if s.is_empty()
            || lower.starts_with("autonumber")
            || lower.starts_with("activate ")
            || lower.starts_with("deactivate ")
            || lower.starts_with("loop ")
            || lower.starts_with("alt ")
            || lower.starts_with("else")
            || lower.starts_with("opt ")
            || lower == "end"
        {
            continue;
        }
        if let Some(rest) = strip_keyword_ci(s, "participant") {
            let (id, lbl) = split_alias(rest);
            ensure_part(id, lbl, false, &mut part_map, &mut parts);
            continue;
        }
        if let Some(rest) = strip_keyword_ci(s, "actor") {
            let (id, lbl) = split_alias(rest);
            ensure_part(id, lbl, true, &mut part_map, &mut parts);
            continue;
        }
        if let Some(rest) = strip_keyword_ci(s, "note")
            && let Some((pos_spec, text)) = rest.split_once(':')
        {
            let spec_lower = pos_spec.trim().to_ascii_lowercase();
            let (side, target_raw) = if spec_lower.starts_with("left of ") {
                (-1i8, &pos_spec.trim()[8..])
            } else if spec_lower.starts_with("right of ") {
                (1i8, &pos_spec.trim()[9..])
            } else if spec_lower.starts_with("over ") {
                (0i8, &pos_spec.trim()[5..])
            } else {
                (0i8, pos_spec.trim())
            };
            let targets: Vec<String> = target_raw
                .split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            for t in &targets {
                ensure_part(t, None, false, &mut part_map, &mut parts);
            }
            if !targets.is_empty() {
                items.push(RawSeqItem::Note {
                    targets,
                    side,
                    text: unescape_mermaid_label(text.trim()),
                });
            }
            continue;
        }

        if let Some((from, to, dashed, label)) = parse_seq_message(s) {
            ensure_part(&from, None, false, &mut part_map, &mut parts);
            ensure_part(&to, None, false, &mut part_map, &mut parts);
            items.push(RawSeqItem::Msg {
                from,
                to,
                label,
                dashed,
            });
        }
    }

    if parts.is_empty() {
        return None;
    }

    let box_h = 38.0f32;
    let top_y = 20.0f32;
    let mut part_layouts = Vec::with_capacity(parts.len());
    let mut cursor_x = 24.0f32;
    for p in &parts {
        let w = (display_width(&p.label) as f32 * 8.2 + 28.0).clamp(84.0, 210.0);
        let center_x = cursor_x + w * 0.5;
        part_layouts.push(SequenceParticipantLayout {
            id: p.id.clone(),
            label: p.label.clone(),
            is_actor: p.is_actor,
            x: cursor_x,
            y: top_y,
            w,
            h: box_h,
            center_x,
        });
        cursor_x += w + 64.0;
    }

    let mut row_y = top_y + box_h + 34.0;
    let mut out_items = Vec::with_capacity(items.len());
    let mut max_right = cursor_x - 40.0;

    for item in items {
        match item {
            RawSeqItem::Msg {
                from,
                to,
                label,
                dashed,
            } => {
                let fx = part_layouts[part_map[&from]].center_x;
                let tx = part_layouts[part_map[&to]].center_x;
                let is_self = from == to;
                if is_self {
                    max_right = max_right.max(fx + 140.0);
                }
                out_items.push(SequenceItemLayout::Message {
                    from_x: fx,
                    to_x: tx,
                    y: row_y,
                    label,
                    dashed,
                    is_self,
                });
                row_y += if is_self { 54.0 } else { 44.0 };
            }
            RawSeqItem::Note {
                targets,
                side,
                text,
            } => {
                let w = (display_width(&text) as f32 * 7.6 + 22.0).clamp(90.0, 240.0);
                let h = 30.0f32;
                let first_x = part_layouts[part_map[&targets[0]]].center_x;
                let last_x = part_layouts[part_map[targets.last().unwrap()]].center_x;
                let x = match side {
                    -1 => (first_x - w - 12.0).max(12.0),
                    1 => first_x + 12.0,
                    _ => (first_x + last_x) * 0.5 - w * 0.5,
                };
                max_right = max_right.max(x + w + 24.0);
                out_items.push(SequenceItemLayout::Note {
                    x,
                    y: row_y - 14.0,
                    w,
                    h,
                    text,
                });
                row_y += 44.0;
            }
        }
    }

    let lifeline_top = top_y + box_h;
    let lifeline_bottom = row_y + 12.0;
    let total_h = lifeline_bottom + 20.0;
    Some(SequenceLayout {
        participants: part_layouts,
        items: out_items,
        lifeline_top,
        lifeline_bottom,
        width: max_right.max(240.0),
        height: total_h,
    })
}

fn split_alias(rest: &str) -> (&str, Option<String>) {
    if let Some((id, lbl)) = rest.split_once(" as ") {
        (
            id.trim(),
            Some(unescape_mermaid_label(strip_outer_quotes(lbl.trim()))),
        )
    } else {
        (rest.trim(), None)
    }
}

fn parse_seq_message(line: &str) -> Option<(String, String, bool, String)> {
    let (left_right, raw_label) = line.split_once(':')?;
    let arrows = [
        ("-->>", true),
        ("->>", false),
        ("-->", true),
        ("->", false),
        ("--x", true),
        ("-x", false),
    ];
    for (arr, dashed) in arrows {
        if let Some((from, to)) = left_right.split_once(arr) {
            let from_clean = from.trim();
            let to_clean = to.trim().trim_start_matches(['+', '-']).trim();
            if !from_clean.is_empty() && !to_clean.is_empty() {
                return Some((
                    from_clean.to_string(),
                    to_clean.to_string(),
                    dashed,
                    unescape_mermaid_label(raw_label.trim()),
                ));
            }
        }
    }
    None
}

fn wrap_label(text: &str, max_cols: usize) -> (String, usize, usize) {
    if text.is_empty() {
        return (String::new(), 0, 1);
    }
    let hard_max = max_cols + 6;
    let mut out_lines: Vec<String> = Vec::new();
    let mut max_line_cols = 0usize;

    for raw_line in text.lines() {
        let mut cur = String::new();
        let mut cur_cols = 0usize;
        let words: Vec<&str> = raw_line.split_whitespace().collect();
        if words.is_empty() {
            out_lines.push(String::new());
            continue;
        }
        for word in words {
            let word_cols: usize = word.chars().map(|c| c.width().unwrap_or(1).max(1)).sum();
            let sep_cols = usize::from(!cur.is_empty());
            if cur_cols + sep_cols + word_cols <= max_cols
                || (cur.is_empty() && word_cols <= hard_max)
            {
                if !cur.is_empty() {
                    cur.push(' ');
                    cur_cols += 1;
                }
                cur.push_str(word);
                cur_cols += word_cols;
                continue;
            }
            if !cur.is_empty() {
                max_line_cols = max_line_cols.max(cur_cols);
                out_lines.push(cur);
                cur = String::new();
                cur_cols = 0;
            }
            if word_cols <= hard_max {
                cur.push_str(word);
                cur_cols = word_cols;
            } else {
                for ch in word.chars() {
                    let cw = ch.width().unwrap_or(1).max(1);
                    if cur_cols + cw > hard_max && !cur.is_empty() {
                        max_line_cols = max_line_cols.max(cur_cols);
                        out_lines.push(cur);
                        cur = String::new();
                        cur_cols = 0;
                    }
                    cur.push(ch);
                    cur_cols += cw;
                }
            }
        }
        if !cur.is_empty() {
            max_line_cols = max_line_cols.max(cur_cols);
            out_lines.push(cur);
        }
    }

    let line_count = out_lines.len().max(1);
    (out_lines.join("\n"), max_line_cols.max(1), line_count)
}

fn display_width(text: &str) -> usize {
    text.lines()
        .map(|l| l.chars().map(|c| c.width().unwrap_or(1)).sum::<usize>())
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_file_assoc_plan_flowchart_with_two_components_and_unescaped_paths() {
        let src = r#"
flowchart LR
    Explorer["资源管理器双击 .txt"] -->|'"gmtext.exe" "%1"'| Boot["main.rs 启动入口"]
    Boot -->|检测到 Named Pipe 已存在| Client["写入 JSON 请求到 \\\\.\\pipe\\Gmtext.SingleInstance.v1"]
    Client -->|Exit 0| Done["副实例退出"]
    Client -.->|IPC| PipeSrv["主实例 Named Pipe 监听线程"]
    PipeSrv --> Queue["Arc<Mutex<VecDeque<IpcOpenRequest>>>"]
    Queue --> Poller["AppShell 后台轮询 (80ms)"]
    Poller --> Wake["show_and_focus_window (托盘恢复并置前)"]
    Poller --> Tab["open_file_path / open_folder_path"]

    Settings["设置 -> 通用 -> 系统集成与默认应用"] --> Reg["file_assoc.rs (纯 HKCU 注册表)"]
    Reg --> Assoc["HKCU\\Software\\Classes + RegisteredApplications"]
    Reg --> Ctx["HKCU\\Software\\Classes\\*\\shell\\OpenWithGmtext"]
    Reg --> Shell["SHChangeNotify + ms-settings:defaultapps"]
    Reg --> Query["AssocQueryStringW (实时查询默认程序)"]
"#;
        let diagram = parse_mermaid(src).expect("should parse flowchart LR");
        let MermaidDiagram::Flowchart(fc) = diagram else {
            panic!("expected Flowchart");
        };
        assert_eq!(fc.direction, FlowDirection::Lr);
        assert_eq!(fc.nodes.len(), 15);
        assert_eq!(fc.edges.len(), 13);

        let client = fc.nodes.iter().find(|n| n.id == "Client").unwrap();
        assert!(client.label.contains(r"\\.\pipe\Gmtext.SingleInstance.v1"));

        let dashed_ipc = fc
            .edges
            .iter()
            .find(|e| e.from == "Client" && e.to == "PipeSrv")
            .unwrap();
        assert_eq!(dashed_ipc.style, EdgeStyle::Dashed);
        assert_eq!(dashed_ipc.label.as_deref(), Some("IPC"));

        // Verify disconnected components do not overlap vertically (Settings vs Explorer).
        let explorer = fc.nodes.iter().find(|n| n.id == "Explorer").unwrap();
        let settings = fc.nodes.iter().find(|n| n.id == "Settings").unwrap();
        assert!(settings.y > explorer.y + explorer.h);
        assert!(fc.width > 400.0 && fc.height > 200.0);
    }

    #[test]
    fn parses_subgraph_cycle_and_special_node_shapes() {
        let src = r#"
flowchart TD
    subgraph Core [核心循环]
        A([开始]) --> B{条件判断}
        B -->|是| C[(存储)]
        B -.->|重试| A
    end
"#;
        let MermaidDiagram::Flowchart(fc) = parse_mermaid(src).expect("should parse") else {
            panic!("expected Flowchart");
        };
        assert_eq!(fc.subgraphs.len(), 1);
        assert_eq!(fc.subgraphs[0].title, "核心循环");
        assert_eq!(
            fc.nodes.iter().find(|n| n.id == "A").unwrap().shape,
            NodeShape::Stadium
        );
        assert_eq!(
            fc.nodes.iter().find(|n| n.id == "B").unwrap().shape,
            NodeShape::Diamond
        );
        assert_eq!(
            fc.nodes.iter().find(|n| n.id == "C").unwrap().shape,
            NodeShape::Cylinder
        );
    }

    #[test]
    fn parses_sequence_and_state_diagrams_and_rejects_unsupported() {
        let seq = r#"
sequenceDiagram
    participant U as 用户
    participant App as Gmtext 主实例
    U->>App: 打开文件
    App-->>U: 返回成功
    Note over U,App: Named Pipe IPC
    App->>App: 激活窗口
"#;
        let MermaidDiagram::Sequence(layout) = parse_mermaid(seq).expect("seq") else {
            panic!("expected Sequence");
        };
        assert_eq!(layout.participants.len(), 2);
        assert_eq!(layout.items.len(), 4);

        let st = r#"
stateDiagram-v2
    [*] --> Idle
    Idle --> Loading : open
    Loading --> Ready : parsed
    Ready --> [*]
"#;
        let MermaidDiagram::Flowchart(fc) = parse_mermaid(st).expect("state") else {
            panic!("expected Flowchart for stateDiagram");
        };
        assert!(fc.nodes.iter().any(|n| n.shape == NodeShape::StateStart));
        assert!(fc.nodes.iter().any(|n| n.shape == NodeShape::StateEnd));

        assert!(parse_mermaid("pie title Pets\n \"Dogs\" : 386").is_none());
    }
}
