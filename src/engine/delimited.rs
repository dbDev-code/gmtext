//! Read-only CSV / TSV preview data.
//!
//! The preview is intentionally capped: files above [`MAX_TABLE_BYTES`] stay in the
//! virtualized source view. Within the cap, rows and columns are limited so a hostile
//! single-line file cannot allocate millions of cells.

use std::path::Path;

/// Files above this size open in the source view instead of a table.
pub const MAX_TABLE_BYTES: usize = 1024 * 1024;
/// Header plus data rows.
pub const MAX_TABLE_ROWS: usize = 1000;
pub const MAX_TABLE_COLUMNS: usize = 128;

/// Parsed table, first row promoted to headers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableData {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub columns: usize,
    pub truncated_rows: bool,
    pub truncated_columns: bool,
}

/// The delimiter for a `.csv` / `.tsv` path, case-insensitive.
pub fn delimiter_for_path(path: &Path) -> Option<u8> {
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case("csv") {
        Some(b',')
    } else if ext.eq_ignore_ascii_case("tsv") {
        Some(b'\t')
    } else {
        None
    }
}

/// Parses CSV / TSV text. Quoted fields may contain the delimiter, newlines, and `""`.
pub fn parse_delimited(src: &str, delimiter: u8) -> TableData {
    let bytes = src.as_bytes();
    let mut raw_rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut at_field_start = true;
    let mut truncated_rows = false;
    let mut truncated_columns = false;
    let mut i = 0;

    while i < bytes.len() {
        let byte = bytes[i];
        if quoted {
            if byte == b'"' {
                if bytes.get(i + 1) == Some(&b'"') {
                    field.push('"');
                    i += 2;
                } else {
                    quoted = false;
                    i += 1;
                }
            } else if byte == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                // Keep CRLF inside a quoted field as a plain newline.
                field.push('\n');
                i += 2;
            } else {
                let ch = src[i..].chars().next().unwrap_or('\u{fffd}');
                field.push(ch);
                i += ch.len_utf8();
            }
            continue;
        }

        if byte == b'"' && at_field_start {
            quoted = true;
            at_field_start = false;
            i += 1;
            continue;
        }

        let at_delimiter = byte == delimiter;
        if at_delimiter || byte == b'\n' || byte == b'\r' {
            if row.len() < MAX_TABLE_COLUMNS {
                row.push(std::mem::take(&mut field));
            } else {
                truncated_columns = true;
                field.clear();
            }
            at_field_start = true;
            if at_delimiter {
                i += 1;
                continue;
            }
            if byte == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
            i += 1;
            if row.len() == 1 && row[0].is_empty() {
                row.clear();
                continue;
            }
            if raw_rows.len() >= MAX_TABLE_ROWS {
                truncated_rows = true;
                break;
            }
            raw_rows.push(std::mem::take(&mut row));
            continue;
        }

        let ch = src[i..].chars().next().unwrap_or('\u{fffd}');
        field.push(ch);
        at_field_start = false;
        i += ch.len_utf8();
    }

    if !field.is_empty() || !row.is_empty() {
        if row.len() < MAX_TABLE_COLUMNS {
            row.push(field);
        } else {
            truncated_columns = true;
        }
        if raw_rows.len() < MAX_TABLE_ROWS {
            raw_rows.push(row);
        } else {
            truncated_rows = true;
        }
    }

    let headers = if raw_rows.is_empty() {
        Vec::new()
    } else {
        raw_rows.remove(0)
    };
    let columns = raw_rows
        .iter()
        .map(Vec::len)
        .chain(std::iter::once(headers.len()))
        .max()
        .unwrap_or(0)
        .min(MAX_TABLE_COLUMNS);

    TableData {
        headers,
        rows: raw_rows,
        columns,
        truncated_rows,
        truncated_columns,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn detects_delimiters_by_extension() {
        assert_eq!(delimiter_for_path(&PathBuf::from("a.CSV")), Some(b','));
        assert_eq!(delimiter_for_path(&PathBuf::from("a.tsv")), Some(b'\t'));
        assert_eq!(delimiter_for_path(&PathBuf::from("a.txt")), None);
    }

    #[test]
    fn parses_quotes_crlf_and_multiline_cells() {
        let src = "name,note\r\n\"Doe, Jane\",\"line 1\r\nline 2\"\r\n\"He said \"\"hi\"\"\",\r\n";
        let table = parse_delimited(src, b',');
        assert_eq!(table.headers, ["name", "note"]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0], ["Doe, Jane", "line 1\nline 2"]);
        assert_eq!(table.rows[1], ["He said \"hi\"", ""]);
        assert_eq!(table.columns, 2);
    }

    #[test]
    fn skips_empty_lines_and_caps_rows_and_columns() {
        let src = "\n\n".to_string() + &"a,b\n".repeat(MAX_TABLE_ROWS + 5);
        let table = parse_delimited(&src, b',');
        assert_eq!(table.headers, ["a", "b"]);
        assert_eq!(table.rows.len(), MAX_TABLE_ROWS - 1);
        assert!(table.truncated_rows);

        let wide = format!("{}\n", vec!["x"; MAX_TABLE_COLUMNS + 5].join(","));
        let table = parse_delimited(&wide, b',');
        assert_eq!(table.headers.len(), MAX_TABLE_COLUMNS);
        assert!(table.truncated_columns);
    }
}
