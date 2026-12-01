//! Maps filenames and extensions to distinct Lucide icons and VSCode-inspired accent colors.

use std::path::Path;

use gpui::{Hsla, Rgba};
use gpui_kit_assets::IconName as LucideIcon;

fn hex(v: u32) -> Hsla {
    let r = ((v >> 16) & 0xFF) as f32 / 255.0;
    let g = ((v >> 8) & 0xFF) as f32 / 255.0;
    let b = (v & 0xFF) as f32 / 255.0;
    Hsla::from(Rgba { r, g, b, a: 1.0 })
}

/// Returns a file-type icon and accent color matching VSCode-style file recognition.
pub fn file_icon_and_color(path: &Path, is_dark: bool) -> (LucideIcon, Hsla) {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    // Special filenames without conventional extensions.
    match file_name.as_str() {
        "dockerfile" | "containerfile" | "makefile" | "gnumakefile" | "justfile" => {
            return (
                LucideIcon::FileTerminal,
                hex(if is_dark { 0x4ec9b0 } else { 0x0d9488 }),
            );
        }
        "cargo.toml" | "cargo.lock" | "package.json" | "tsconfig.json" => {
            return (
                LucideIcon::FileCog,
                hex(if is_dark { 0xe5c07b } else { 0xb45309 }),
            );
        }
        ".gitignore" | ".gitattributes" | ".editorconfig" | ".dockerignore" => {
            return (
                LucideIcon::FileCog,
                hex(if is_dark { 0x9ca3af } else { 0x6b7280 }),
            );
        }
        _ if file_name == ".env" || file_name.starts_with(".env.") => {
            return (
                LucideIcon::FileCog,
                hex(if is_dark { 0xfbbf24 } else { 0xd97706 }),
            );
        }
        _ => {}
    }

    match ext.as_str() {
        "md" | "markdown" | "mdx" => (
            LucideIcon::BookOpen,
            hex(if is_dark { 0x60a5fa } else { 0x2563eb }),
        ),
        "rs" => (
            LucideIcon::FileCode,
            hex(if is_dark { 0xf97316 } else { 0xc2410c }),
        ),
        "ts" | "mts" | "cts" | "tsx" => (
            LucideIcon::FileCode,
            hex(if is_dark { 0x38bdf8 } else { 0x0284c7 }),
        ),
        "js" | "mjs" | "cjs" | "jsx" => (
            LucideIcon::FileCode,
            hex(if is_dark { 0xfacc15 } else { 0xca8a04 }),
        ),
        "py" | "pyi" | "pyw" => (
            LucideIcon::FileCode,
            hex(if is_dark { 0x4ade80 } else { 0x15803d }),
        ),
        "go" => (
            LucideIcon::FileCode,
            hex(if is_dark { 0x22d3ee } else { 0x0891b2 }),
        ),
        "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hxx" | "cs" | "java" | "kt" | "kts"
        | "swift" | "zig" => (
            LucideIcon::FileCode,
            hex(if is_dark { 0x818cf8 } else { 0x4f46e5 }),
        ),
        "rb" | "lua" | "php" | "pl" | "r" | "scala" => (
            LucideIcon::FileCode,
            hex(if is_dark { 0xf472b6 } else { 0xdb2777 }),
        ),
        "json" | "jsonc" | "json5" | "jsonl" | "ndjson" => (
            LucideIcon::FileBraces,
            hex(if is_dark { 0xfbbf24 } else { 0xd97706 }),
        ),
        "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "properties" => (
            LucideIcon::FileCog,
            hex(if is_dark { 0xc084fc } else { 0x7e22ce }),
        ),
        "sh" | "bash" | "zsh" | "fish" | "ps1" | "psm1" | "bat" | "cmd" => (
            LucideIcon::FileTerminal,
            hex(if is_dark { 0x34d399 } else { 0x059669 }),
        ),
        "html" | "htm" | "xml" | "svg" | "css" | "scss" | "sass" | "less" | "vue" | "svelte" => (
            LucideIcon::CodeXml,
            hex(if is_dark { 0xfb7185 } else { 0xe11d48 }),
        ),
        "sql" | "sqlite" | "db" => (
            LucideIcon::Database,
            hex(if is_dark { 0x2dd4bf } else { 0x0d9488 }),
        ),
        "csv" | "tsv" => (
            LucideIcon::FileSpreadsheet,
            hex(if is_dark { 0x4ade80 } else { 0x16a34a }),
        ),
        "diff" | "patch" => (
            LucideIcon::FileDiff,
            hex(if is_dark { 0xfbbf24 } else { 0xd97706 }),
        ),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tiff" => (
            LucideIcon::FileImage,
            hex(if is_dark { 0xa78bfa } else { 0x7c3aed }),
        ),
        "log" => (
            LucideIcon::FileClock,
            hex(if is_dark { 0x38bdf8 } else { 0x0369a1 }),
        ),
        _ => (
            LucideIcon::FileText,
            hex(if is_dark { 0x8f96a6 } else { 0x616977 }),
        ),
    }
}
