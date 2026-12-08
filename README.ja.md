<div align="center">
  <img src="assets/icons/gmtext.png" alt="Gmtext" width="72" height="72" />
  <h1>Gmtext</h1>
  <p><strong>高速ネイティブテキストエディター &amp; 大容量ファイルビューアー</strong><br>Rust と GPUI によるネイティブ描画 —— 瞬時編集、自動下書き保存、Diff 比較に加え、GB 級のログや Markdown も軽快に閲覧できます。</p>
  <p>
    <img src="https://img.shields.io/badge/Platform-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-242424?style=flat-square&labelColor=161616" alt="Platform: Windows, macOS, Linux" height="20">
    <img src="https://img.shields.io/badge/License-MIT-242424?style=flat-square&labelColor=161616" alt="License: MIT" height="20">
  </p>

[中文](README.md) · [English](README.en.md) · 日本語 · [한국어](README.ko.md) · [Español](README.es.md)

</div>

<p align="center">
  <img src="assets/screenshots/welcome.png" alt="ウェルカム画面とクイック操作" width="100%">
</p>

## 主な機能

<p align="center">
  <img src="assets/screenshots/settings.png" alt="6 セクション設定モーダルとリアルタイム検索" width="49%">
  <img src="assets/screenshots/diff-view.jpg" alt="並排テキスト Diff 比較とオーバービュールーラー" width="49%">
</p>
<p align="center">
  <img src="assets/screenshots/markdown-preview.png" alt="Gmtext Markdown プレビュー" width="49%">
  <img src="assets/screenshots/csv-table.png" alt="仮想化 CSV / TSV テーブルプレビュー" width="49%">
</p>

- **瞬時編集 & Hot Exit**：10 MiB 以下のテキストと `.md` はネイティブ GPU Rope エディターで開き、日中韓 IME、元に戻す/やり直し、自動ペア補完、検索・置換（`Ctrl+H`）、文字コードと CRLF/LF を保持したアトミック保存に対応。終了時は未保存タブや無題下書きを自動退避し、外部変更時は非ブロッキングの競合バーを表示します。
- **内蔵テキスト & Git Diff**：自動更新付き Git 変更パネル（ステージ/アンステージ・破棄・ハンク単位リバート）、ファイルツリーのステータスバッジ、エディター行番号の差分バーを統合。シンタックスハイライト付き Diff ビューは並排/インライン切替、単語ハイライト、オーバービュールーラー、スプリッター、`F7` / `Shift+F7` 移動、元ファイルへのジャンプに対応。
- **GB 級ファイル瞬時表示**：4 MiB 超のファイルは読み取り専用 `mmap` ゼロコピーに自動切替。先頭 4 MiB 同期インデックス + 8 MiB バックグラウンド分割構築、16 KiB 超長単一行の UTF-8 安全分割、文字コード自動判定、通常・正規表現検索を備えています。
- **Markdown・表・画像**：10 MiB 以下の `.md` はソース / プレビュー / 分割をリアルタイム同期（YAML frontmatter・Mermaid・LaTeX 対応）。JSON 整形表示、仮想化 CSV/TSV テーブルの選択・検索、ラスター画像および SVG の独立ズームプレビューに対応します。
- **ネイティブ体験 & 4 つのテーマ**：Chrome 風ドラッグタブ、コマンドパレット、ブックマーク、ファイルツリー、アウトラインを搭載し、Notion / Vercel / Airbnb / SpaceX の 4 テーマ（ライト・ダーク）と日中英 UI、さらに GitHub Release の更新確認および SHA-256 検証付きアプリ内更新に対応。Windows ではトレイ常駐・`HKCU` 関連付け・単一インスタンス連携も行えます。

## ソースからビルド

Rust 安定版（`edition = "2024"`、1.99 以上で検証済み）が必要です。各 OS の依存パッケージと検証コマンドは [CONTRIBUTING.md](CONTRIBUTING.md) を参照してください。

```bash
cargo build --release
cargo run --release -- path/to/file.md
```

## 主なショートカット

macOS では `Ctrl` を `Cmd` に読み替えます。全一覧は [docs/shortcuts.md](docs/shortcuts.md) をご覧ください。

| ショートカット | 機能 |
| --- | --- |
| `Ctrl+O` | ファイルを開く |
| `Ctrl+N` | 新規無題タブ |
| `Ctrl+S` / `Ctrl+Shift+S` | 保存 / 名前を付けて保存 |
| `Ctrl+F` / `Ctrl+H` | 検索 / 置換 |
| `Alt+D` / `Ctrl+Shift+D` | 保存済みと比較 / 新規 Diff タブ |
| `F7` / `Shift+F7` | 次 / 前の変更箇所 |
| `Ctrl+P` / `Ctrl+Shift+P` | クイックオープン / コマンドパレット |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | ソース / プレビュー / 分割 |
| `Alt+Z` / `Ctrl+,` | 折り返し切替 / 設定 |

## ドキュメント & ライセンス

- [アーキテクチャ設計](docs/architecture.md) — レイヤー構成図、コア不変条件、安全上限
- [ショートカット一覧](docs/shortcuts.md) — 全ショートカットと折り返し仕様
- [コントリビュートガイド](CONTRIBUTING.md) — ビルド要件、テスト、Git Hooks
- [変更履歴](CHANGELOG.md) · [中文ログ](CHANGELOG.zh.md)
- [MIT License](LICENSE)
