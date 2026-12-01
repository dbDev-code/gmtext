//! Pure-Rust LaTeX math AST parser and Unicode inline math formatter.
//!
//! Supports:
//! - Fractions (`\frac`, `\dfrac`, `\tfrac`)
//! - Radicals (`\sqrt[n]{x}`, `\sqrt{x}`)
//! - Superscripts and subscripts (`^`, `_`, with stacked limits for `\sum`, `\prod`, `\lim`)
//! - Delimiters (`\left ... \right ...`)
//! - Matrices & cases (`pmatrix`, `bmatrix`, `Bmatrix`, `vmatrix`, `Vmatrix`, `matrix`, `cases`, `aligned`)
//! - Font styles (`\text`, `\mathrm`, `\mathbf`, `\mathbb`, `\mathcal`, `\texttt`)
//! - Full Greek alphabet & standard mathematical operators

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathStyle {
    Normal,
    Roman,
    Bold,
    Blackboard,
    Calligraphic,
    Monospace,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MathNode {
    Text(String),
    Ident(String),
    Op(String),
    Group(Vec<MathNode>),
    Frac {
        num: Vec<MathNode>,
        den: Vec<MathNode>,
    },
    Sqrt {
        index: Option<Vec<MathNode>>,
        body: Vec<MathNode>,
    },
    Script {
        base: Box<MathNode>,
        sub: Option<Vec<MathNode>>,
        sup: Option<Vec<MathNode>>,
        limits: bool,
    },
    Delimited {
        left: String,
        right: String,
        body: Vec<MathNode>,
    },
    Matrix {
        left: String,
        right: String,
        rows: Vec<Vec<Vec<MathNode>>>,
    },
    Styled {
        style: MathStyle,
        body: Vec<MathNode>,
    },
    Space(f32),
}

/// Parses a LaTeX math expression into a structured [`MathNode`] AST.
pub fn parse_math(tex: &str) -> Vec<MathNode> {
    let mut parser = MathParser::new(tex);
    parser.parse_sequence(StopCondition::Eof)
}

/// Maximum `{`/`\frac` nesting. Deeper input renders as literal text instead of
/// overflowing the stack: this runs on the UI thread while rendering.
const MAX_MATH_DEPTH: usize = 32;

/// Formats an inline LaTeX expression into clean Unicode math text for GPUI `StyledText`.
pub fn format_inline_math(tex: &str) -> String {
    let nodes = parse_math(tex);
    let mut out = String::new();
    render_inline_nodes(&nodes, &mut out);
    out.trim().to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopCondition {
    Eof,
    CloseBrace,
    RightCommand,
    EndEnv,
}

struct MathParser<'a> {
    src: &'a str,
    pos: usize,
    depth: usize,
}

impl<'a> MathParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            pos: 0,
            depth: 0,
        }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.src.len()
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn peek_char(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn next_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.peek_char() {
            if ch.is_whitespace() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    fn parse_sequence(&mut self, stop: StopCondition) -> Vec<MathNode> {
        if self.depth >= MAX_MATH_DEPTH {
            let literal = self.skip_past_stop(stop);
            return vec![MathNode::Text(literal.to_string())];
        }
        self.depth += 1;
        let mut nodes: Vec<MathNode> = Vec::new();
        loop {
            self.skip_ws();
            if self.is_eof() {
                break;
            }
            match self.peek_char().unwrap() {
                '}' if stop == StopCondition::CloseBrace => {
                    self.next_char();
                    break;
                }
                '^' => {
                    self.next_char();
                    let script_arg = self.parse_arg_nodes();
                    attach_script(&mut nodes, true, script_arg);
                }
                '_' => {
                    self.next_char();
                    let script_arg = self.parse_arg_nodes();
                    attach_script(&mut nodes, false, script_arg);
                }
                '\\' => {
                    if stop == StopCondition::RightCommand && self.rest().starts_with("\\right") {
                        break;
                    }
                    if stop == StopCondition::EndEnv && self.rest().starts_with("\\end") {
                        break;
                    }
                    if let Some(node) = self.parse_command() {
                        nodes.push(node);
                    }
                }
                '{' => {
                    self.next_char();
                    let inner = self.parse_sequence(StopCondition::CloseBrace);
                    nodes.push(MathNode::Group(inner));
                }
                ch => {
                    if let Some(node) = self.parse_plain_atom(ch) {
                        nodes.push(node);
                    }
                }
            }
        }
        self.depth -= 1;
        nodes
    }

    /// Consumes input up to `stop` without recursing, for input past [`MAX_MATH_DEPTH`].
    fn skip_past_stop(&mut self, stop: StopCondition) -> &'a str {
        let start = self.pos;
        let mut braces = 0usize;
        while let Some(ch) = self.next_char() {
            match ch {
                '{' => braces += 1,
                '}' if braces == 0 && stop == StopCondition::CloseBrace => {
                    return &self.src[start..self.pos - 1];
                }
                '}' => braces = braces.saturating_sub(1),
                _ => {}
            }
        }
        &self.src[start..self.pos]
    }

    fn parse_arg_nodes(&mut self) -> Vec<MathNode> {
        // `\frac\frac\frac...` recurses through commands without passing
        // `parse_sequence`, so both entries carry the depth guard.
        if self.depth >= MAX_MATH_DEPTH {
            return Vec::new();
        }
        self.depth += 1;
        let nodes = self.parse_arg_nodes_inner();
        self.depth -= 1;
        nodes
    }

    fn parse_arg_nodes_inner(&mut self) -> Vec<MathNode> {
        self.skip_ws();
        if self.is_eof() {
            return Vec::new();
        }
        match self.peek_char().unwrap() {
            '{' => {
                self.next_char();
                self.parse_sequence(StopCondition::CloseBrace)
            }
            '\\' => self.parse_command().into_iter().collect(),
            ch => {
                self.next_char();
                vec![atom_for_char(ch)]
            }
        }
    }

    fn parse_command(&mut self) -> Option<MathNode> {
        self.next_char(); // consume '\'
        let first = self.peek_char()?;

        if !first.is_ascii_alphabetic() {
            self.next_char();
            return match first {
                '\\' => Some(MathNode::Text("\n".into())),
                ',' => Some(MathNode::Space(2.5)),
                ':' => Some(MathNode::Space(3.5)),
                ';' => Some(MathNode::Space(5.0)),
                ' ' => Some(MathNode::Space(4.0)),
                '!' => Some(MathNode::Space(0.0)),
                '{' | '}' | '%' | '$' | '&' | '#' | '_' => Some(MathNode::Text(first.to_string())),
                '|' => Some(MathNode::Op("‖".into())),
                _ => Some(MathNode::Text(first.to_string())),
            };
        }

        let start = self.pos;
        while let Some(c) = self.peek_char() {
            if c.is_ascii_alphabetic() {
                self.next_char();
            } else {
                break;
            }
        }
        let cmd = &self.src[start..self.pos];
        match cmd {
            "frac" | "dfrac" | "tfrac" => {
                let num = self.parse_arg_nodes();
                let den = self.parse_arg_nodes();
                Some(MathNode::Frac { num, den })
            }
            "sqrt" => {
                self.skip_ws();
                let index = if self.peek_char() == Some('[') {
                    self.next_char();
                    let raw_idx = self.consume_until_char(']');
                    Some(parse_math(&raw_idx))
                } else {
                    None
                };
                let body = self.parse_arg_nodes();
                Some(MathNode::Sqrt { index, body })
            }
            "left" => {
                let left = self.parse_delimiter();
                let body = self.parse_sequence(StopCondition::RightCommand);
                let right = if self.rest().starts_with("\\right") {
                    self.pos += 6;
                    self.parse_delimiter()
                } else {
                    String::new()
                };
                Some(MathNode::Delimited { left, right, body })
            }
            "right" => {
                let d = self.parse_delimiter();
                (!d.is_empty()).then_some(MathNode::Text(d))
            }
            "begin" => Some(self.parse_environment()),
            "text" | "textrm" | "mbox" => {
                let raw = self.parse_raw_brace_text();
                Some(MathNode::Styled {
                    style: MathStyle::Roman,
                    body: vec![MathNode::Text(raw)],
                })
            }
            "mathrm" | "operatorname" => Some(MathNode::Styled {
                style: MathStyle::Roman,
                body: self.parse_arg_nodes(),
            }),
            "mathbf" | "boldsymbol" | "bm" => Some(MathNode::Styled {
                style: MathStyle::Bold,
                body: self.parse_arg_nodes(),
            }),
            "mathbb" => {
                let body = self.parse_arg_nodes();
                Some(MathNode::Styled {
                    style: MathStyle::Blackboard,
                    body: map_blackboard_nodes(body),
                })
            }
            "mathcal" | "mathscr" => Some(MathNode::Styled {
                style: MathStyle::Calligraphic,
                body: self.parse_arg_nodes(),
            }),
            "texttt" => Some(MathNode::Styled {
                style: MathStyle::Monospace,
                body: self.parse_arg_nodes(),
            }),
            "hat" | "bar" | "overline" | "vec" | "tilde" | "dot" => {
                let body = self.parse_arg_nodes();
                let combining = match cmd {
                    "hat" => "\u{0302}",
                    "bar" | "overline" => "\u{0304}",
                    "vec" => "\u{20D7}",
                    "tilde" => "\u{0303}",
                    "dot" => "\u{0307}",
                    _ => "",
                };
                if body.len() == 1
                    && let Some(MathNode::Ident(s) | MathNode::Text(s)) = body.first()
                {
                    return Some(MathNode::Ident(format!("{s}{combining}")));
                }
                Some(MathNode::Group(body))
            }
            "quad" => Some(MathNode::Space(12.0)),
            "qquad" => Some(MathNode::Space(24.0)),
            "displaystyle" | "textstyle" | "scriptstyle" | "nolimits" | "limits" => None,
            _ => {
                if let Some((sym, is_op)) = lookup_symbol(cmd) {
                    Some(if is_op {
                        MathNode::Op(sym.to_string())
                    } else {
                        MathNode::Ident(sym.to_string())
                    })
                } else {
                    Some(MathNode::Styled {
                        style: MathStyle::Roman,
                        body: vec![MathNode::Text(cmd.to_string())],
                    })
                }
            }
        }
    }

    fn parse_delimiter(&mut self) -> String {
        self.skip_ws();
        let Some(ch) = self.peek_char() else {
            return String::new();
        };
        if ch == '.' {
            self.next_char();
            return String::new();
        }
        if ch == '\\' {
            self.next_char();
            if self.peek_char() == Some('{') {
                self.next_char();
                return "{".into();
            }
            if self.peek_char() == Some('}') {
                self.next_char();
                return "}".into();
            }
            if self.peek_char() == Some('|') {
                self.next_char();
                return "‖".into();
            }
            let start = self.pos;
            while let Some(c) = self.peek_char() {
                if c.is_ascii_alphabetic() {
                    self.next_char();
                } else {
                    break;
                }
            }
            return match &self.src[start..self.pos] {
                "langle" => "⟨".into(),
                "rangle" => "⟩".into(),
                "lfloor" => "⌊".into(),
                "rfloor" => "⌋".into(),
                "lceil" => "⌈".into(),
                "rceil" => "⌉".into(),
                other => other.into(),
            };
        }
        self.next_char();
        ch.to_string()
    }

    fn parse_environment(&mut self) -> MathNode {
        let env = self.parse_raw_brace_text();
        let (left, right) = match env.as_str() {
            "pmatrix" => ("(".to_string(), ")".to_string()),
            "bmatrix" => ("[".to_string(), "]".to_string()),
            "Bmatrix" => ("{".to_string(), "}".to_string()),
            "vmatrix" => ("|".to_string(), "|".to_string()),
            "Vmatrix" => ("‖".to_string(), "‖".to_string()),
            "cases" => ("{".to_string(), String::new()),
            _ => (String::new(), String::new()),
        };

        let body_raw = self.consume_until_end_env(&env);
        let rows: Vec<Vec<Vec<MathNode>>> = split_matrix_rows(&body_raw)
            .into_iter()
            .map(|row_str| {
                split_matrix_cells(&row_str)
                    .into_iter()
                    .map(|cell| parse_math(cell.trim()))
                    .collect()
            })
            .collect();

        MathNode::Matrix { left, right, rows }
    }

    fn consume_until_end_env(&mut self, env: &str) -> String {
        let needle = format!("\\end{{{env}}}");
        if let Some(rel) = self.rest().find(&needle) {
            let chunk = self.rest()[..rel].to_string();
            self.pos += rel + needle.len();
            return chunk;
        }
        if let Some(rel) = self.rest().find("\\end{") {
            let chunk = self.rest()[..rel].to_string();
            self.pos += rel;
            if let Some(close) = self.rest().find('}') {
                self.pos += close + 1;
            }
            return chunk;
        }
        let chunk = self.rest().to_string();
        self.pos = self.src.len();
        chunk
    }

    fn parse_raw_brace_text(&mut self) -> String {
        self.skip_ws();
        if self.peek_char() != Some('{') {
            return self.next_char().map(|c| c.to_string()).unwrap_or_default();
        }
        self.next_char();
        let mut depth = 1usize;
        let mut out = String::new();
        while let Some(c) = self.next_char() {
            match c {
                '{' => {
                    depth += 1;
                    out.push(c);
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        out
    }

    fn consume_until_char(&mut self, stop: char) -> String {
        let mut out = String::new();
        while let Some(c) = self.next_char() {
            if c == stop {
                break;
            }
            out.push(c);
        }
        out
    }

    fn parse_plain_atom(&mut self, first: char) -> Option<MathNode> {
        if first.is_ascii_digit() || first == '.' {
            let start = self.pos;
            while let Some(c) = self.peek_char() {
                if c.is_ascii_digit() || c == '.' {
                    self.next_char();
                } else {
                    break;
                }
            }
            return Some(MathNode::Text(self.src[start..self.pos].to_string()));
        }
        self.next_char();
        Some(atom_for_char(first))
    }
}

fn atom_for_char(ch: char) -> MathNode {
    if ch.is_alphabetic() {
        MathNode::Ident(ch.to_string())
    } else if matches!(
        ch,
        '+' | '-' | '=' | '<' | '>' | '×' | '÷' | '±' | '≤' | '≥' | '≠' | '≈'
    ) {
        MathNode::Op(if ch == '-' {
            "−".to_string()
        } else {
            ch.to_string()
        })
    } else {
        MathNode::Text(ch.to_string())
    }
}

fn attach_script(nodes: &mut Vec<MathNode>, is_sup: bool, arg: Vec<MathNode>) {
    if let Some(MathNode::Script { sub, sup, .. }) = nodes.last_mut() {
        if is_sup {
            *sup = Some(arg);
        } else {
            *sub = Some(arg);
        }
        return;
    }

    let base = nodes.pop().unwrap_or_else(|| MathNode::Text(String::new()));
    let limits = matches!(
        &base,
        MathNode::Op(op)
            if matches!(
                op.as_str(),
                "∑" | "∏" | "∐" | "⋃" | "⋂" | "⋁" | "⋀" | "lim" | "max" | "min" | "sup" | "inf"
            )
    ) || matches!(
        &base,
        MathNode::Styled { body, .. }
            if matches!(
                body.first(),
                Some(MathNode::Text(t)) if matches!(t.as_str(), "lim" | "max" | "min" | "sup" | "inf")
            )
    );
    nodes.push(MathNode::Script {
        base: Box::new(base),
        sub: (!is_sup).then_some(arg.clone()),
        sup: is_sup.then_some(arg),
        limits,
    });
}

fn split_matrix_rows(raw: &str) -> Vec<String> {
    let mut rows = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b'\\' if depth == 0 && bytes.get(i + 1) == Some(&b'\\') => {
                rows.push(raw[start..i].to_string());
                i += 2;
                start = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    if start < raw.len() {
        let tail = raw[start..].trim();
        if !tail.is_empty() {
            rows.push(tail.to_string());
        }
    }
    rows
}

fn split_matrix_cells(row: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (idx, ch) in row.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '&' if depth == 0 => {
                cells.push(row[start..idx].to_string());
                start = idx + 1;
            }
            _ => {}
        }
    }
    cells.push(row[start..].to_string());
    cells
}

fn map_blackboard_nodes(nodes: Vec<MathNode>) -> Vec<MathNode> {
    nodes
        .into_iter()
        .map(|node| match node {
            MathNode::Ident(s) | MathNode::Text(s) => MathNode::Ident(
                s.chars()
                    .map(|c| match c {
                        'R' => 'ℝ',
                        'N' => 'ℕ',
                        'Z' => 'ℤ',
                        'Q' => 'ℚ',
                        'C' => 'ℂ',
                        'E' => '𝔼',
                        'P' => 'ℙ',
                        'H' => 'ℍ',
                        'F' => '𝔽',
                        _ => c,
                    })
                    .collect(),
            ),
            other => other,
        })
        .collect()
}

fn lookup_symbol(cmd: &str) -> Option<(&'static str, bool)> {
    let entry = match cmd {
        // Lowercase Greek
        "alpha" => ("α", false),
        "beta" => ("β", false),
        "gamma" => ("γ", false),
        "delta" => ("δ", false),
        "epsilon" => ("ϵ", false),
        "varepsilon" => ("ε", false),
        "zeta" => ("ζ", false),
        "eta" => ("η", false),
        "theta" => ("θ", false),
        "vartheta" => ("ϑ", false),
        "iota" => ("ι", false),
        "kappa" => ("κ", false),
        "lambda" => ("λ", false),
        "mu" => ("μ", false),
        "nu" => ("ν", false),
        "xi" => ("ξ", false),
        "pi" => ("π", false),
        "varpi" => ("ϖ", false),
        "rho" => ("ρ", false),
        "varrho" => ("ϱ", false),
        "sigma" => ("σ", false),
        "varsigma" => ("ς", false),
        "tau" => ("τ", false),
        "upsilon" => ("υ", false),
        "phi" => ("ϕ", false),
        "varphi" => ("φ", false),
        "chi" => ("χ", false),
        "psi" => ("ψ", false),
        "omega" => ("ω", false),
        // Uppercase Greek
        "Gamma" => ("Γ", false),
        "Delta" => ("Δ", false),
        "Theta" => ("Θ", false),
        "Lambda" => ("Λ", false),
        "Xi" => ("Ξ", false),
        "Pi" => ("Π", false),
        "Sigma" => ("Σ", false),
        "Upsilon" => ("Υ", false),
        "Phi" => ("Φ", false),
        "Psi" => ("Ψ", false),
        "Omega" => ("Ω", false),
        // Big operators & named limits
        "sum" => ("∑", true),
        "prod" => ("∏", true),
        "coprod" => ("∐", true),
        "int" => ("∫", true),
        "iint" => ("∬", true),
        "iiint" => ("∭", true),
        "oint" => ("∮", true),
        "bigcup" => ("⋃", true),
        "bigcap" => ("⋂", true),
        "bigvee" => ("⋁", true),
        "bigwedge" => ("⋀", true),
        "lim" => ("lim", true),
        "max" => ("max", true),
        "min" => ("min", true),
        "sup" => ("sup", true),
        "inf" => ("inf", true),
        "log" => ("log", false),
        "ln" => ("ln", false),
        "exp" => ("exp", false),
        "sin" => ("sin", false),
        "cos" => ("cos", false),
        "tan" => ("tan", false),
        "argmax" => ("argmax", true),
        "argmin" => ("argmin", true),
        // Binary / relational / arrow / logic operators
        "pm" => ("±", true),
        "mp" => ("∓", true),
        "times" => ("×", true),
        "div" => ("÷", true),
        "cdot" | "centerdot" => ("·", true),
        "ast" => ("∗", true),
        "star" => ("⋆", true),
        "circ" => ("∘", true),
        "bullet" => ("•", true),
        "oplus" => ("⊕", true),
        "otimes" => ("⊗", true),
        "le" | "leq" => ("≤", true),
        "ge" | "geq" => ("≥", true),
        "ne" | "neq" => ("≠", true),
        "approx" => ("≈", true),
        "equiv" => ("≡", true),
        "sim" => ("∼", true),
        "simeq" => ("≃", true),
        "cong" => ("≅", true),
        "propto" => ("∝", true),
        "in" => ("∈", true),
        "notin" => ("∉", true),
        "ni" => ("∋", true),
        "subset" => ("⊂", true),
        "subseteq" => ("⊆", true),
        "supset" => ("⊃", true),
        "supseteq" => ("⊇", true),
        "cup" => ("∪", true),
        "cap" => ("∩", true),
        "setminus" => ("∖", true),
        "to" | "rightarrow" => ("→", true),
        "leftarrow" | "gets" => ("←", true),
        "leftrightarrow" => ("↔", true),
        "Rightarrow" | "implies" => ("⇒", true),
        "Leftarrow" => ("⇐", true),
        "Leftrightarrow" | "iff" => ("⇔", true),
        "mapsto" => ("↦", true),
        "land" | "wedge" => ("∧", true),
        "lor" | "vee" => ("∨", true),
        // Misc symbols
        "infty" => ("∞", false),
        "partial" => ("∂", false),
        "nabla" => ("∇", false),
        "forall" => ("∀", false),
        "exists" => ("∃", false),
        "nexists" => ("∄", false),
        "neg" | "lnot" => ("¬", false),
        "emptyset" | "varnothing" => ("∅", false),
        "therefore" => ("∴", true),
        "because" => ("∵", true),
        "dots" | "ldots" => ("…", false),
        "cdots" => ("⋯", false),
        "vdots" => ("⋮", false),
        "ddots" => ("⋱", false),
        "angle" => ("∠", false),
        "degree" => ("°", false),
        "perp" => ("⊥", true),
        "parallel" => ("∥", true),
        "ell" => ("ℓ", false),
        "hbar" => ("ℏ", false),
        "prime" => ("′", false),
        "Re" => ("ℜ", false),
        "Im" => ("ℑ", false),
        "aleph" => ("ℵ", false),
        _ => return None,
    };
    Some(entry)
}

fn render_inline_nodes(nodes: &[MathNode], out: &mut String) {
    for (idx, node) in nodes.iter().enumerate() {
        let prev_is_comma =
            idx > 0 && matches!(nodes.get(idx - 1), Some(MathNode::Text(t)) if t == ",");
        if prev_is_comma && !out.ends_with(' ') {
            out.push(' ');
        }
        match node {
            MathNode::Text(t) | MathNode::Ident(t) => out.push_str(t),
            MathNode::Op(op) => {
                if !out.is_empty() && !out.ends_with([' ', '(']) {
                    out.push(' ');
                }
                out.push_str(op);
                out.push(' ');
            }
            MathNode::Group(inner) | MathNode::Styled { body: inner, .. } => {
                render_inline_nodes(inner, out);
            }
            MathNode::Frac { num, den } => {
                let mut n = String::new();
                let mut d = String::new();
                render_inline_nodes(num, &mut n);
                render_inline_nodes(den, &mut d);
                let n = n.trim();
                let d = d.trim();
                if n.chars().count() <= 2 && !n.contains(' ') {
                    out.push_str(n);
                } else {
                    out.push('(');
                    out.push_str(n);
                    out.push(')');
                }
                out.push('/');
                if d.chars().count() <= 2 && !d.contains(' ') {
                    out.push_str(d);
                } else {
                    out.push('(');
                    out.push_str(d);
                    out.push(')');
                }
            }
            MathNode::Sqrt { index, body } => {
                if let Some(idx) = index {
                    let mut idx_s = String::new();
                    render_inline_nodes(idx, &mut idx_s);
                    if let Some(sup) = to_unicode_superscript(idx_s.trim()) {
                        out.push_str(&sup);
                    }
                }
                let mut b = String::new();
                render_inline_nodes(body, &mut b);
                let b = b.trim();
                out.push('√');
                if b.chars().count() <= 1 {
                    out.push_str(b);
                } else {
                    out.push('(');
                    out.push_str(b);
                    out.push(')');
                }
            }
            MathNode::Script { base, sub, sup, .. } => {
                render_inline_nodes(std::slice::from_ref(base.as_ref()), out);
                if let Some(s) = sub {
                    let mut sub_s = String::new();
                    render_inline_nodes(s, &mut sub_s);
                    let trimmed = sub_s.trim();
                    if let Some(u) = to_unicode_subscript(trimmed) {
                        out.push_str(&u);
                    } else {
                        out.push('_');
                        out.push('(');
                        out.push_str(trimmed);
                        out.push(')');
                    }
                }
                if let Some(s) = sup {
                    let mut sup_s = String::new();
                    render_inline_nodes(s, &mut sup_s);
                    let trimmed = sup_s.trim();
                    if let Some(u) = to_unicode_superscript(trimmed) {
                        out.push_str(&u);
                    } else {
                        out.push('^');
                        out.push('(');
                        out.push_str(trimmed);
                        out.push(')');
                    }
                }
            }
            MathNode::Delimited { left, right, body } => {
                out.push_str(left);
                render_inline_nodes(body, out);
                out.push_str(right);
            }
            MathNode::Matrix { left, right, rows } => {
                out.push_str(left);
                for (ri, row) in rows.iter().enumerate() {
                    if ri > 0 {
                        out.push_str("; ");
                    }
                    for (ci, cell) in row.iter().enumerate() {
                        if ci > 0 {
                            out.push_str(", ");
                        }
                        render_inline_nodes(cell, out);
                    }
                }
                out.push_str(right);
            }
            MathNode::Space(_) => out.push(' '),
        }
    }
}

fn to_unicode_superscript(s: &str) -> Option<String> {
    if s.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let mapped = match ch {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            '+' => '⁺',
            '-' | '−' => '⁻',
            '=' => '⁼',
            '(' => '⁽',
            ')' => '⁾',
            'n' => 'ⁿ',
            'i' => 'ⁱ',
            ' ' => continue,
            _ => return None,
        };
        out.push(mapped);
    }
    Some(out)
}

fn to_unicode_subscript(s: &str) -> Option<String> {
    if s.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let mapped = match ch {
            '0' => '₀',
            '1' => '₁',
            '2' => '₂',
            '3' => '₃',
            '4' => '₄',
            '5' => '₅',
            '6' => '₆',
            '7' => '₇',
            '8' => '₈',
            '9' => '₉',
            '+' => '₊',
            '-' | '−' => '₋',
            '=' => '₌',
            '(' => '₍',
            ')' => '₎',
            'a' => 'ₐ',
            'e' => 'ₑ',
            'i' => 'ᵢ',
            'j' => 'ⱼ',
            'k' => 'ₖ',
            'n' => 'ₙ',
            'x' => 'ₓ',
            ' ' => continue,
            _ => return None,
        };
        out.push(mapped);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quadratic_and_sum_with_limits() {
        let ast = parse_math(r"\frac{-b \pm \sqrt{b^2 - 4ac}}{2a}");
        assert!(matches!(ast.as_slice(), [MathNode::Frac { .. }]));

        let sum = parse_math(r"\sum_{i=1}^{n} x_i^2");
        assert!(matches!(
            sum.first(),
            Some(MathNode::Script {
                limits: true,
                sub: Some(_),
                sup: Some(_),
                ..
            })
        ));
    }

    #[test]
    fn parses_matrices_cases_and_blackboard_bold() {
        let mat = parse_math(r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}");
        match mat.first() {
            Some(MathNode::Matrix { left, right, rows }) => {
                assert_eq!(left, "(");
                assert_eq!(right, ")");
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[0].len(), 2);
            }
            other => panic!("expected Matrix, got {other:?}"),
        }

        let cases =
            parse_math(r"f(x) = \begin{cases} 1 & x > 0 \\ 0 & \text{otherwise} \end{cases}");
        assert!(cases.iter().any(
            |n| matches!(n, MathNode::Matrix { left, rows, .. } if left == "{" && rows.len() == 2)
        ));

        assert_eq!(
            format_inline_math(r"\forall x \in \mathbb{R}, \alpha \le \beta"),
            "∀x ∈ ℝ, α ≤ β"
        );
    }

    #[test]
    fn formats_inline_math_with_unicode_scripts() {
        assert_eq!(format_inline_math("E = mc^2"), "E = mc²");
        assert_eq!(format_inline_math("x_i + y_0"), "xᵢ + y₀");
    }

    #[test]
    fn deep_nesting_does_not_overflow_the_stack() {
        let braces = format!("${}$", "{".repeat(100_000));
        let _ = parse_math(&braces);
        let fracs = format!("${}$", r"\frac".repeat(100_000));
        let _ = parse_math(&fracs);
    }
}
