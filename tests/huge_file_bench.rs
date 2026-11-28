//! Huge-file performance benchmark (200 MB log + 15 MB Markdown).
//!
//! Run explicitly in release mode:
//! `cargo test --release --test huge_file_bench -- --ignored --nocapture`

use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::Arc;
use std::time::Instant;

use gmtext::engine::{Document, SearchJob, SearchOptions};
use gmtext::markdown::{HUGE_MD_PREVIEW_THRESHOLD, parse_markdown};
use tempfile::tempdir;

#[test]
#[ignore]
fn benchmark_200mb_text_and_15mb_markdown() {
    let dir = tempdir().unwrap();

    // 1. Synthesize ~200 MB log file (~2.6M lines)
    let log_path = dir.path().join("huge_200mb.log");
    let target_bytes: usize = 200 * 1024 * 1024;
    let mut expected_lines = 0usize;
    {
        let f = File::create(&log_path).unwrap();
        let mut w = BufWriter::with_capacity(1024 * 1024, f);
        let mut written = 0usize;
        while written < target_bytes {
            let line = if expected_lines.is_multiple_of(10_000) {
                format!(
                    "2026-11-28T20:00:00Z WARN idx={expected_lines:08} NEEDLE_TOKEN payload=abcdefghij0123456789\n"
                )
            } else {
                format!(
                    "2026-11-28T20:00:00Z INFO idx={expected_lines:08} status=ok payload=abcdefghij0123456789\n"
                )
            };
            w.write_all(line.as_bytes()).unwrap();
            written += line.len();
            expected_lines += 1;
        }
        w.flush().unwrap();
    }

    // Measure instant first-screen open latency
    let t_open = Instant::now();
    let doc = Document::open(&log_path).unwrap();
    let first_line = doc.read_line(0).unwrap();
    let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;
    assert!(first_line.text.contains("idx=00000000"));

    // Measure full background sparse indexing latency & memory footprint
    let t_idx = Instant::now();
    doc.wait_for_indexing();
    let full_index_ms = t_idx.elapsed().as_secs_f64() * 1000.0;
    let index_mem = doc.index_memory_bytes();
    assert_eq!(doc.total_lines(), expected_lines);

    // Measure random access near line 2,000,000
    let target_line = 2_000_000usize.min(doc.total_lines() - 1);
    let t_rand = Instant::now();
    let rand_line = doc.read_line(target_line).unwrap();
    let rand_us = t_rand.elapsed().as_secs_f64() * 1_000_000.0;
    assert!(rand_line.text.contains(&format!("idx={target_line:08}")));

    // Measure streaming full-file search over 200 MB
    let t_search = Instant::now();
    let job = SearchJob::start(
        Arc::clone(&doc),
        SearchOptions {
            query: "NEEDLE_TOKEN".into(),
            case_sensitive: true,
            use_regex: false,
        },
    );
    job.wait();
    let search_ms = t_search.elapsed().as_secs_f64() * 1000.0;
    let snap = job.snapshot();
    assert!(snap.total_count > 200);

    // 2. Synthesize 15 MB Markdown file (> 10 MB threshold)
    let md_path = dir.path().join("huge_15mb.md");
    {
        let f = File::create(&md_path).unwrap();
        let mut w = BufWriter::with_capacity(1024 * 1024, f);
        let mut written = 0usize;
        let mut section = 0usize;
        while written < 15 * 1024 * 1024 {
            let chunk = format!(
                "## Section {section}\n\nParagraph with **bold** and `code` and [link](https://example.com).\n\n- [x] Item A\n- [ ] Item B\n\n"
            );
            w.write_all(chunk.as_bytes()).unwrap();
            written += chunk.len();
            section += 1;
        }
        w.flush().unwrap();
    }

    let md_doc = Document::open(&md_path).unwrap();
    md_doc.wait_for_indexing();
    assert!(md_doc.file_size() > HUGE_MD_PREVIEW_THRESHOLD);
    let t_md = Instant::now();
    let md_raw = md_doc.full_text_if_within(32 * 1024 * 1024).unwrap();
    let parsed = parse_markdown(&md_raw, None);
    let md_ms = t_md.elapsed().as_secs_f64() * 1000.0;

    println!("=== Gmtext 200 MB + 15 MB Benchmark ===");
    println!(
        "File size        : {:.2} MB ({} lines)",
        doc.file_size() as f64 / (1024.0 * 1024.0),
        doc.total_lines()
    );
    println!("First screen open: {:.2} ms", open_ms);
    println!(
        "Full sparse index: {:.2} ms (mem: {:.2} KB)",
        full_index_ms,
        index_mem as f64 / 1024.0
    );
    println!("Random line #2M  : {:.2} us", rand_us);
    println!(
        "200MB search     : {:.2} ms ({} hits)",
        search_ms, snap.total_count
    );
    println!(
        "15MB MD parse    : {:.2} ms ({} blocks, {} toc)",
        md_ms,
        parsed.blocks.len(),
        parsed.toc.len()
    );
}
