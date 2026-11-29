//! End-to-end integration tests for Gmtext's core engine and Markdown parser.

use std::fs;
use std::sync::Arc;
use std::time::Instant;

use encoding_rs::{GB18030, SHIFT_JIS};
use gmtext::engine::{Document, MAX_DISPLAY_LINE_BYTES, SearchJob, SearchOptions, TextEncoding};
use gmtext::markdown::{
    HUGE_MD_PREVIEW_THRESHOLD, MdBlock, ResolvedImage, ScrollSyncGuard, SyncOrigin,
    block_to_source_line, parse_markdown, source_line_to_block,
};
use tempfile::tempdir;

#[test]
fn mmap_huge_file_indexing_and_random_line_access() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("multi_mb.log");

    // > 5 MB so Document uses BackingStore::Mapped (`memmap2::Mmap`) and exercises background chunks.
    let mut payload = Vec::with_capacity(6 * 1024 * 1024);
    let total_lines = 120_000usize;
    for i in 0..total_lines {
        use std::io::Write;
        writeln!(payload, "2026-11-28T20:00:00Z INFO line={i:06} msg=ok").unwrap();
    }
    fs::write(&file_path, &payload).unwrap();

    let doc = Document::open(&file_path).unwrap();
    assert!(doc.is_mapped());
    doc.wait_for_indexing();
    assert_eq!(doc.total_lines(), total_lines);

    for probe in [0, 63, 64, 65, 50_000, 119_999] {
        let line = doc.read_line(probe).unwrap();
        assert_eq!(
            line.text,
            format!("2026-11-28T20:00:00Z INFO line={probe:06} msg=ok")
        );
    }
}

#[test]
fn gbk_shift_jis_and_utf16le_disk_files_auto_detect_and_search() {
    let dir = tempdir().unwrap();

    // 1. GBK / GB18030 file
    let gbk_path = dir.path().join("gbk_notes.txt");
    let gbk_text = "第一行：你好 Gmtext\n第二行：超大文本性能测试\n第三行：编码切换\n";
    let (gbk_bytes, _, _) = GB18030.encode(gbk_text);
    fs::write(&gbk_path, gbk_bytes).unwrap();

    let doc_gbk = Document::open(&gbk_path).unwrap();
    doc_gbk.wait_for_indexing();
    assert_eq!(doc_gbk.encoding(), TextEncoding::Gb18030);
    assert_eq!(
        doc_gbk.read_line(1).unwrap().text,
        "第二行：超大文本性能测试"
    );

    let search = SearchJob::start(
        Arc::clone(&doc_gbk),
        SearchOptions {
            query: "性能测试".into(),
            case_sensitive: true,
            use_regex: false,
        },
    );
    search.wait();
    let snap = search.snapshot();
    assert_eq!(snap.total_count, 1);
    assert_eq!(snap.matches[0].line_idx, 1);

    // 2. Shift_JIS file
    let sjis_path = dir.path().join("jp_notes.txt");
    let sjis_text = "一行目：こんにちは\n二行目：高速ビューアー\n";
    let (sjis_bytes, _, _) = SHIFT_JIS.encode(sjis_text);
    fs::write(&sjis_path, sjis_bytes).unwrap();

    let doc_sjis = Document::open(&sjis_path).unwrap();
    doc_sjis.wait_for_indexing();
    assert_eq!(doc_sjis.encoding(), TextEncoding::ShiftJis);
    assert_eq!(
        doc_sjis.read_line(1).unwrap().text,
        "二行目：高速ビューアー"
    );

    // 3. UTF-16LE file
    let u16_path = dir.path().join("utf16.txt");
    let mut u16_bytes = vec![0xFF, 0xFE];
    for unit in "alpha\r\nbeta 测试\r\ngamma".encode_utf16() {
        u16_bytes.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(&u16_path, u16_bytes).unwrap();
    let doc_u16 = Document::open(&u16_path).unwrap();
    doc_u16.wait_for_indexing();
    assert_eq!(doc_u16.encoding(), TextEncoding::Utf16Le);
    assert_eq!(doc_u16.read_line(1).unwrap().text, "beta 测试");
}

#[test]
fn huge_single_line_json_protection() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("minified.json");

    let mut json = String::from("{\"items\":[");
    for i in 0..10_000 {
        if i > 0 {
            json.push(',');
        }
        json.push_str(&format!("{{\"id\":{i},\"label\":\"条目_{i}\"}}"));
    }
    json.push_str("]}");
    fs::write(&path, json.as_bytes()).unwrap();

    let doc = Document::open(&path).unwrap();
    doc.wait_for_indexing();
    assert!(doc.total_lines() > 1);

    let t0 = Instant::now();
    let mut joined = String::new();
    for idx in 0..doc.total_lines() {
        let line = doc.read_line(idx).unwrap();
        assert!(line.text.len() <= MAX_DISPLAY_LINE_BYTES);
        assert!(line.text.is_char_boundary(line.text.len()));
        joined.push_str(&line.text);
    }
    assert!(t0.elapsed().as_millis() < 200);
    assert_eq!(joined, json);
    assert!(joined.starts_with("{\"items\":["));
    assert!(joined.ends_with("]}"));
}

#[test]
fn tens_of_mb_with_a_very_long_line_round_trips_every_segment() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wide.log");

    let long_len = 24 * 1024 * 1024;
    let mut long = vec![b'x'; long_len];
    long[..6].copy_from_slice(b"START!");
    let mid = 2 * 1024 * 1024;
    long[mid..mid + 6].copy_from_slice(b"MIDDLE");
    long[long_len - 4..].copy_from_slice(b"END!");

    let mut file_bytes = Vec::with_capacity(long_len + 4096);
    for i in 0..40 {
        file_bytes.extend(format!("head-{i:02}\n").into_bytes());
    }
    file_bytes.extend_from_slice(&long);
    file_bytes.push(b'\n');
    for i in 0..40 {
        file_bytes.extend(format!("tail-{i:02}\n").into_bytes());
    }
    assert!(file_bytes.len() > 20 * 1024 * 1024);
    fs::write(&path, &file_bytes).unwrap();

    let doc = Document::open(&path).unwrap();
    assert!(doc.is_mapped());
    doc.wait_for_indexing();

    assert_eq!(doc.read_line(0).unwrap().text, "head-00");
    assert_eq!(doc.read_line(39).unwrap().text, "head-39");

    let mut joined = String::new();
    let mut idx = 40usize;
    let first_segment = doc.read_line(idx).unwrap();
    assert!(first_segment.text.starts_with("START!"));
    assert!(first_segment.text.len() <= MAX_DISPLAY_LINE_BYTES);
    assert!(first_segment.continues_to_next);
    loop {
        let line = doc.read_line(idx).unwrap();
        assert!(line.text.len() <= MAX_DISPLAY_LINE_BYTES);
        joined.push_str(&line.text);
        if !line.continues_to_next {
            break;
        }
        idx += 1;
    }
    assert_eq!(joined.len(), long_len);
    assert!(joined.starts_with("START!"));
    assert!(joined.contains("MIDDLE"));
    assert!(joined.ends_with("END!"));
    assert_eq!(joined.as_bytes(), long.as_slice());

    let tail = doc.read_line(idx + 1).unwrap();
    assert_eq!(tail.text, "tail-00");
    assert_eq!(
        doc.read_line(doc.total_lines() - 1).unwrap().text,
        "tail-39"
    );
    assert_eq!(doc.physical_line(40), 40);
    assert_eq!(doc.physical_line(idx), 40);
    assert_eq!(doc.physical_line(idx + 1), 41);
}

#[test]
fn markdown_end_to_end_parse_images_and_sync() {
    let dir = tempdir().unwrap();
    let img_file = dir.path().join("arch.png");
    image::RgbaImage::from_pixel(1, 1, image::Rgba([8, 8, 8, 255]))
        .save(&img_file)
        .unwrap();

    let md_path = dir.path().join("guide.md");
    let md_content = "\
# Overview

Intro paragraph with **strong** and `inline_code`.

## Architecture

| Component | Role |
| :--- | :--- |
| Engine | Huge file mmap |

- [x] Mmap
- [ ] Split sync

```rust
fn main() {
    println!(\"ok\");
}
```

![architecture](arch.png)
";
    fs::write(&md_path, md_content).unwrap();

    let doc = Document::open(&md_path).unwrap();
    doc.wait_for_indexing();
    assert!(doc.is_markdown());
    assert!(doc.file_size() < HUGE_MD_PREVIEW_THRESHOLD);

    let raw = doc
        .full_text_if_within(HUGE_MD_PREVIEW_THRESHOLD as usize)
        .unwrap();
    let parsed = parse_markdown(&raw, doc.path().parent());

    assert_eq!(parsed.toc.len(), 2);
    assert_eq!(parsed.toc[1].title, "Architecture");
    assert_eq!(parsed.toc[1].source_line, 4);

    let img_block = parsed
        .blocks
        .iter()
        .find(|b| matches!(b, MdBlock::Image { .. }))
        .expect("image block missing");
    if let MdBlock::Image { source, .. } = img_block {
        assert_eq!(source, &ResolvedImage::Local(img_file));
    }

    let code_block_idx = parsed
        .blocks
        .iter()
        .position(|b| matches!(b, MdBlock::CodeBlock { .. }))
        .unwrap();
    let code_line = block_to_source_line(&parsed.blocks, code_block_idx);
    assert_eq!(
        source_line_to_block(&parsed.blocks, code_line),
        code_block_idx
    );

    let mut guard = ScrollSyncGuard::default();
    assert!(guard.try_begin(SyncOrigin::Source));
    assert!(!guard.try_begin(SyncOrigin::Preview));
}
