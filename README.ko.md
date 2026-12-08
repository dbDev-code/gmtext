<div align="center">
  <img src="assets/icons/gmtext.png" alt="Gmtext" width="72" height="72" />
  <h1>Gmtext</h1>
  <p><strong>초경량 고속 네이티브 텍스트 편집기 및 대용량 파일 뷰어</strong><br>Rust와 GPUI로 네이티브 렌더링 — 즉시 편집, Hot Exit 임시 저장, 내장 Diff, GB급 로그 및 Markdown 열람까지 한 번에 지원합니다.</p>
  <p>
    <img src="https://img.shields.io/badge/Platform-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-242424?style=flat-square&labelColor=161616" alt="Platform: Windows, macOS, Linux" height="20">
    <img src="https://img.shields.io/badge/License-MIT-242424?style=flat-square&labelColor=161616" alt="License: MIT" height="20">
  </p>

[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · 한국어 · [Español](README.es.md)

</div>

<p align="center">
  <img src="assets/screenshots/welcome.png" alt="환영 화면 및 빠른 실행" width="100%">
</p>

## 주요 기능

<p align="center">
  <img src="assets/screenshots/settings.png" alt="6개 섹션 설정 모달 및 실시간 검색" width="49%">
  <img src="assets/screenshots/diff-view.jpg" alt="나란히 텍스트 Diff 비교 및 오버뷰 눈금자" width="49%">
</p>
<p align="center">
  <img src="assets/screenshots/markdown-preview.png" alt="Gmtext Markdown 미리보기" width="49%">
  <img src="assets/screenshots/csv-table.png" alt="가상화 CSV / TSV 테이블 미리보기" width="49%">
</p>

- **즉시 편집 & Hot Exit**: 10 MiB 이하 일반 텍스트와 `.md` 파일은 네이티브 GPU Rope 편집기로 열리며 한/중/일 IME, 실행 취소/다시 실행, 자동 괄호 짝맞춤, 찾기 및 바꾸기(`Ctrl+H`), 인코딩·CRLF/LF 보존 원자적 저장을 지원합니다. 창을 닫을 때 미저장 초안과 제목 없는 탭을 자동 보관하며 외부 변경 시 비차단 충돌 바를 표시합니다.
- **내장 텍스트 & Git Diff**: 자동 새로고침되는 Git 변경 패널(스테이지/언스테이지·폐기·블록 단위 되돌리기), 파일 트리 상태 배지 및 편집기 여백 변경 막대를 제공합니다. 구문 강조 Diff 뷰는 나란히/인라인 전환, 단어 단위 강조, 오버뷰 눈금자, 분할선 드래그, `F7` / `Shift+F7` 이동 및 원본 파일 열기를 지원합니다.
- **GB급 대용량 파일 즉시 열람**: 4 MiB 초과 파일은 읽기 전용 제로 카피 `mmap`으로 자동 전환되며 첫 화면 4 MiB 동기 인덱싱 + 8 MiB 백그라운드 분할 인덱싱, 16 KiB 초과 긴 줄 UTF-8 분할, 인코딩 자동 감지, 백그라운드 일반/정규식 검색을 지원합니다.
- **Markdown · 표 · 이미지**: 10 MiB 이하 `.md` 소스/미리보기/분할 실시간 동기화(YAML frontmatter, Mermaid, LaTeX), JSON 포맷 전환, 가상화 CSV/TSV 선택 및 검색, 래스터/SVG 독립 확대 미리보기를 제공합니다.
- **네이티브 데스크톱 & 4가지 테마**: Chrome 스타일 드래그 탭, 명령 팔레트, 북마크, 파일 트리, 아웃라인과 함께 Notion / Vercel / Airbnb / SpaceX 라이트·다크 테마 및 한/중/일/영 다국어 UI를 지원하며, GitHub Release 업데이트 확인 및 SHA-256 검증 기반 앱 내 자동 업데이트를 제공합니다. Windows에서는 트레이, `HKCU` 연결, 단일 인스턴스 IPC를 제공합니다.

## 소스에서 빌드

안정판 Rust(`edition = "2024"`, 1.99 이상 검증)가 필요합니다. OS별 의존성과 전체 테스트 명령은 [CONTRIBUTING.md](CONTRIBUTING.md)를 참고하세요.

```bash
cargo build --release
cargo run --release -- path/to/file.md
```

## 주요 단축키

macOS에서는 `Ctrl` 대신 `Cmd`를 사용합니다. 전체 목록은 [docs/shortcuts.md](docs/shortcuts.md)를 확인하세요.

| 단축키 | 기능 |
| --- | --- |
| `Ctrl+O` | 파일 열기 |
| `Ctrl+N` | 새 제목 없는 초안 |
| `Ctrl+S` / `Ctrl+Shift+S` | 저장 / 다른 이름으로 저장 |
| `Ctrl+F` / `Ctrl+H` | 찾기 / 바꾸기 |
| `Alt+D` / `Ctrl+Shift+D` | 저장본과 비교 / 새 Diff 탭 |
| `F7` / `Shift+F7` | 다음 / 이전 변경 블록 |
| `Ctrl+P` / `Ctrl+Shift+P` | 빠른 열기 / 명령 팔레트 |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | 소스 / 미리보기 / 분할 |
| `Alt+Z` / `Ctrl+,` | 줄바꿈 전환 / 설정 |

## 문서 및 라이선스

- [아키텍처 설계](docs/architecture.md) — 계층 구조도, 핵심 불변 조건, 안전 한계치
- [단축키 모음](docs/shortcuts.md) — 전체 단축키 및 줄바꿈 동작 설명
- [기여 가이드](CONTRIBUTING.md) — 빌드 요구 사항, 로컬 검사, Git Hooks
- [변경 이력](CHANGELOG.md) · [中文日志](CHANGELOG.zh.md)
- [MIT License](LICENSE)
