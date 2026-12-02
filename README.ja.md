# Gmtext

[中文](README.md) · [English](README.en.md) · 日本語 · [한국어](README.ko.md) · [Español](README.es.md)

**巨大テキスト、ログ、構造化データ、Markdown、画像を扱う Rust + GPUI 製の高性能デスクトップ閲覧・編集ツール。最初の画面を即座に描画し、既定では元ファイルを変更しません。**

Gmtext はファイル I/O、索引生成、検索、構文強調の初期化、Markdown・CSV・JSON の解析、画像デコードをバックグラウンドスレッドへ分離し、UI スレッドを仮想化レイアウトと操作のみに集中させています。インターフェースは簡体字中国語・English・日本語に対応し、初回起動時に OS の言語を自動選択します。

| ![ウェルカム画面](assets/screenshots/welcome.png) | ![CSV テーブル](assets/screenshots/csv-table.png) |
| :---: | :---: |
| ウェルカム画面とクイック操作 | CSV・TSV 仮想化テーブルと切り詰め表示 |
| ![JSON 整形](assets/screenshots/json-pretty.png) | ![Gmtext Markdown プレビュー](assets/screenshots/markdown-preview.png) |
| 読み取り専用 JSON 整形と分割折り返し | Gmtext Markdown プレビュー（Frontmatter と LaTeX） |

## 主な機能

- **巨大テキストとログ。** 4 MiB 以下はメモリへ読み込み、それ以上は読み取り専用 `mmap` でマップします。先頭 4 MiB を同期索引化して最初の画面を先に描き、残りはキャンセル可能な 8 MiB 単位でバックグラウンド索引化します。自動折り返しはデフォルトでオン、16 KiB を超える長大行は UTF-8 文字境界で仮想行へ分割され、文字コード自動判定とキャンセル可能なバックグラウンド検索（通常・正規表現）に対応します。
- **構造化データ表示。** 5 MiB までの `.json` はヘッダーから読み取り専用の「原文 / 整形」を切り替えられ、長大 1 行でも分割折り返しで表示できます。1 MiB までの CSV・TSV は仮想化テーブルでプレビューでき（1,000 行・128 列超は切り詰め表示）、セル・範囲・行選択、表内の `Ctrl+F` 検索強調・ジャンプ、`Ctrl+C`（TSV コピー）・`Ctrl+A` に対応します。
- **Markdown と単体画像プレビュー。** 10 MiB までの Markdown でソース・プレビュー・分割表示と双方向スクロール同期、YAML frontmatter、Mermaid、LaTeX、GitHub スタイルの警告ブロックを利用できます。単体画像（ラスター各形式と SVG）はズーム・パンと `.svg` のソース切り替えに対応し、リモート `http`/`https` 画像はデフォルトでオフ（「設定 → Markdown」で有効化）です。
- **ワークスペースと OS 連携。** Chrome 風のドラッグ並べ替え可能な曲線タブ、ヘッダーのホーム切り替え、ファイルツリー、仮想化アウトライン、コマンドパレット、リアルタイム検索付き 6 セクション設定モーダル、ファイル単位の行ブックマーク・メモ（`bookmarks.json`）、行番号ドラッグ選択、セッション復元を搭載し、ヘッダーメニューとコマンドパレットからダーク・ライト・システム連動テーマおよび Notion / Vercel / Airbnb / SpaceX の 4 つの独立した UI スタイルを切り替えられます。Windows ではトレイ、`HKCU` ファイル関連付け、名前付きパイプによる単一インスタンス連携も提供します。
- **編集と下書き。** 10 MiB までのテキストと `.md` は GPU Rope エディタで開き、中国語・日本語 IME、元に戻す/やり直し、ブロックインデント、括弧の自動補完、検索と置換（`Ctrl+H`）、Markdown 分割ライブプレビュー、文字コードと CRLF を保つ保存に対応します。上限を超えるファイルは読み取り専用 `mmap` エンジンのままです。
- **ホットイグジットと競合保護。** ウィンドウを閉じると未保存の下書き（無題タブを含む）を静かに保持し、次回起動時に復元します。未保存タブを閉じる場合は「保存 / 保存しない / キャンセル」を確認します。外部でディスクが変更された場合は非ブロッキングの競合バーから Diff 表示、上書き保存、下書き破棄して再読み込みを選べます。
- **テキスト Diff。** 「保存済みと比較」は並列/統合表示、単語単位の行内強調、`F7` / `Shift+F7` 移動、変更ブロック単位の復元、すべての変更の破棄に対応します。独立した Diff タブでは 2 つのローカルファイル、クリップボード、または自由に貼り付けた 2 ペインを比較できます。

## アーキテクチャ

コアエンジン（`src/engine/`、`src/markdown/`）は GPUI に一切依存せずヘッドレスで単体テスト可能です。UI 層（`src/ui/`）は非同期ワーカーから渡されるスナップショットのみを描画します。詳細は [アーキテクチャ](docs/architecture.md) を参照してください。

```text
┌──────────────────────────────────────────────────────────────────────┐
│ GPUI UI Thread (src/ui/)                                             │
│   shell/          : GmtextApp, header, tabs, sidebar, palette, tray  │
│   document/       : text_viewport, markdown_view, table_view, image  │
│   settings_modal/ : 6-section settings dialog with live search       │
│   styles/         : Notion, Vercel, Airbnb, SpaceX (light & dark)    │
└───────────────────────────────┬──────────────────────────────────────┘
                                │ async jobs / cancellable workers
┌───────────────────────────────▼──────────────────────────────────────┐
│ Pure-Rust Core (no GPUI dependency, unit-tested headless)            │
│   src/engine/   : mmap/in-mem, index, search, highlight, JSON/CSV    │
│   src/markdown/ : pulldown-cmark, Mermaid, LaTeX, image safety gate  │
└──────────────────────────────────────────────────────────────────────┘
```

### 主な境界としきい値

| 仕組み | しきい値と保護境界 |
| --- | --- |
| ハイブリッドストレージと初回描画 | `<= 4 MiB` はメモリ保持、`> 4 MiB` は読み取り専用 `mmap`；先頭 4 MiB を同期索引化し残りを 8 MiB でバックグラウンド処理 |
| スパース行インデックス | `CHECKPOINT_STRIDE = 64` により 64 行ごとにオフセットを保持し、低メモリでランダム行移動に対応 |
| 長大行とクリップボード | `16 KiB` 超の単一行は UTF-8 境界で分割；コピー上限を `32 MiB` に制限して全選択時のメモリ急増を防止 |
| プレビューと整形上限 | Markdown プレビュー `10 MiB`、JSON 整形 `5 MiB`、CSV/TSV 表 `1 MiB`（`1,000` 行・`128` 列） |
| 画像セーフティゲート | GPUI へ渡す前にデコード検証：上限 `20 MiB`、長辺 `8192 px`、`16M` 画素、SVG `512 KiB`、超過時はプレースホルダーを表示 |
| 解析深度とパス防御 | Markdown・数式のネスト上限は 32 層（Windows メインスレッドは 8 MiB スタック確保）；UNC、`\\?\`、`file://host/` を遮断 |

## ビルド

安定版の Rust が必要です（`edition = "2024"`、1.99 以降で確認）。Windows では MSVC と Windows SDK、macOS では Xcode Command Line Tools が必要で、Linux の依存関係は [コントリビューション](CONTRIBUTING.md) にあります。

```bash
cargo build --release
cargo run --release -- path/to/file.md
```

チェックとベンチマークのコマンドは [コントリビューション](CONTRIBUTING.md) にあります。

## ショートカット

macOS では、この表の `Ctrl` は `Cmd` です。一覧は [キーボードショートカット](docs/shortcuts.md) にあります。

| ショートカット | 操作 |
| --- | --- |
| `Ctrl+O` | ファイルを開く |
| `Ctrl+N` | 無題の下書きを新規作成 |
| `Ctrl+S` / `Ctrl+Shift+S` | 保存 / 名前を付けて保存 |
| `Ctrl+H` / `Alt+D` | 検索と置換 / 保存済みと比較 |
| `F7` / `Shift+F7` | 次 / 前の Diff 変更 |
| `Ctrl+F` | 検索 |
| `Ctrl+P` / `Ctrl+Shift+P` | クイックオープン / コマンドパレット |
| `Alt+Z` | 自動折り返しを切り替える |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | ソース / プレビュー / 分割 |
| `Ctrl+,` | 設定 |
| `F2` / `Shift+F2` | 次 / 前のブックマーク |

## ドキュメント

- [アーキテクチャ](docs/architecture.md)
- [キーボードショートカット](docs/shortcuts.md)
- [コントリビューション](CONTRIBUTING.md)
- [変更履歴](CHANGELOG.md) · [中国語ログ](CHANGELOG.zh.md)

## ライセンス

[MIT](LICENSE)
