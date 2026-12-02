# Gmtext

[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · 한국어 · [Español](README.es.md)

**Rust와 GPUI로 만든 초대형 텍스트, 로그, 구조화 데이터, Markdown, 이미지용 고성능 데스크톱 읽기·편집 도구. 첫 화면을 즉시 렌더링하며 기본적으로 원본 파일을 수정하지 않습니다.**

Gmtext는 파일 I/O, 인덱싱, 검색, 구문 강조 초기화, Markdown/CSV/JSON 파싱, 이미지 디코딩을 백그라운드 스레드로 격리하고 UI 스레드는 가상화 레이아웃과 상호작용만 담당합니다. 인터페이스는 간체 중국어, English, 日本語를 지원하며 첫 실행 시 OS 언어를 자동으로 감지합니다.

| ![시작 화면](assets/screenshots/welcome.png) | ![CSV 테이블](assets/screenshots/csv-table.png) |
| :---: | :---: |
| 시작 화면 및 빠른 작업 | CSV/TSV 가상화 테이블 및 잘림 안내 |
| ![JSON 포맷팅](assets/screenshots/json-pretty.png) | ![Gmtext Markdown 미리보기](assets/screenshots/markdown-preview.png) |
| 읽기 전용 JSON 포맷팅 및 청크 줄 바꿈 | Gmtext Markdown 미리보기(Frontmatter 및 LaTeX) |

## 주요 기능

- **초대형 파일과 로그.** 4 MiB 이하는 메모리에 적재하고 그 이상은 읽기 전용 `mmap`으로 매핑합니다. 처음 4 MiB만 동기 인덱싱해 첫 화면을 먼저 그리고 나머지는 취소 가능한 8 MiB 백그라운드 청크로 처리합니다. 자동 줄 바꿈은 기본으로 켜져 있으며, 16 KiB를 넘는 긴 한 줄은 UTF-8 문자 경계에서 가상 줄로 분할되고, 인코딩 자동 감지와 취소 가능한 백그라운드 일반/정규식 검색을 지원합니다.
- **구조화 데이터 탐색.** 최대 5 MiB `.json` 파일은 상단 바에서 읽기 전용 `Raw` / `Pretty` 전환을 제공하며 긴 한 줄도 청크 줄 바꿈으로 표시합니다. 최대 1 MiB CSV/TSV 파일은 가상화 테이블로 미리보며(1,000행 또는 128열 초과 시 잘림 안내), 셀/영역/행 선택, 표 내부 `Ctrl+F` 검색 강조 및 이동, `Ctrl+C`(TSV 복사), `Ctrl+A` 전체 선택을 지원합니다.
- **Markdown과 독립 이미지 미리보기.** 최대 10 MiB Markdown은 소스, 미리보기, 분할 보기와 양방향 스크롤 동기화, YAML frontmatter, Mermaid, LaTeX, GitHub 스타일 알림 블록을 렌더링합니다. 독립 이미지(래스터 포맷 및 SVG)는 확대/축소, 팬 이동, `.svg` 소스 전환을 지원합니다. 원격 `http`/`https` 이미지는 기본으로 꺼져 있으며 설정 → Markdown에서 켤 수 있습니다.
- **작업 공간과 플랫폼 통합.** Chrome 스타일 드래그 정렬 곡선 탭, 상단 바 홈 전환, 파일 트리, 가상화 개요, 명령 팔레트, 실시간 검색을 갖춘 6섹션 설정 창, 파일별 줄 북마크 및 인라인 메모(`bookmarks.json`), 줄 번호 드래그 선택, 세션 복원을 제공하며 상단 메뉴와 명령 팔레트에서 어두운/밝은/시스템 테마와 Notion / Vercel / Airbnb / SpaceX 4가지 독립 UI 스타일을 빠르게 전환할 수 있습니다. Windows에서는 트레이, `HKCU` 파일 연결, 명명된 파이프 기반 단일 인스턴스 연동을 지원합니다.
- **편집과 임시 저장.** 10 MiB 이하의 텍스트와 `.md`는 GPU Rope 편집기로 열리며 중국어/일본어 IME, 실행 취소/다시 실행, 블록 들여쓰기, 괄호 자동 완성, 찾기 및 바꾸기(`Ctrl+H`), Markdown 분할 실시간 미리보기, 인코딩과 CRLF를 보존하는 저장을 지원합니다. 상한을 넘는 파일은 읽기 전용 `mmap` 엔진을 유지합니다.
- **Hot Exit와 충돌 보호.** 창을 닫으면 저장하지 않은 초안(무제 탭 포함)을 조용히 보관하고 다음 실행 시 복원합니다. 변경된 탭을 닫으면 저장/저장 안 함/취소를 묻습니다. 외부에서 디스크 파일이 바뀌면 비차단 충돌 바에서 Diff 보기, 덮어쓰기 저장, 초안 버리고 다시 로드를 선택할 수 있습니다.
- **텍스트 Diff.** 저장된 버전과 비교는 나란히/통합 보기, 단어 단위 인라인 강조, `F7` / `Shift+F7` 이동, 변경 블록별 복원, 모든 변경 버리기를 지원합니다. 독립 Diff 탭에서는 두 로컬 파일, 클립보드, 또는 자유롭게 붙여 넣은 두 패널을 비교합니다.

## 아키텍처

코어 엔진(`src/engine/`, `src/markdown/`)은 GPUI 의존성이 전혀 없어 창 없이도 독립 단위 테스트가 가능하며, UI 계층(`src/ui/`)은 비동기 워커의 스냅샷만 소비합니다. 세부 불변식은 [아키텍처](docs/architecture.md)를 참고하세요.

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

### 핵심 경계와 보호 한도

| 메커니즘 | 설계 한도 및 가드레일 |
| --- | --- |
| 하이브리드 저장소와 첫 화면 | `<= 4 MiB` 메모리 `Arc<[u8]>`, `> 4 MiB` 읽기 전용 `mmap`; 첫 4 MiB 동기 인덱싱 후 8 MiB 백그라운드 청크 처리 |
| 희소 줄 인덱스 | `CHECKPOINT_STRIDE = 64`로 64줄마다 오프셋을 기록해 낮은 메모리로 빠른 임의 줄 이동 지원 |
| 장문 한 줄과 클립보드 | `16 KiB` 초과 줄은 UTF-8 경계로 분할하고, 복사는 `32 MiB`로 제한해 초대형 파일 전체 선택 시 메모리 급증 방지 |
| 미리보기 및 포맷 상한 | Markdown 미리보기 `10 MiB`, JSON 포맷팅 `5 MiB`, CSV/TSV 테이블 `1 MiB` (`1,000`행 / `128`열) |
| 이미지 안전 검증 | GPUI 전달 전 디코드 검증: 최대 `20 MiB`, 한 변 `8192 px`, `16M` 픽셀, SVG `512 KiB`; 초과 시 자리표시자 표시 |
| 파서 및 경로 방어 | Markdown/수식 중첩 깊이 32단계 제한(Windows 메인 스레드 8 MiB 스택 확보); UNC, `\\?\`, `file://host/` 경로 차단 |

## 빌드

안정판 Rust가 필요합니다(`edition = "2024"`, 1.99 이상에서 확인). Windows에는 MSVC와 Windows SDK, macOS에는 Xcode Command Line Tools가 필요하며, Linux 의존성은 [기여 안내](CONTRIBUTING.md)에 있습니다.

```bash
cargo build --release
cargo run --release -- path/to/file.md
```

전체 검사와 벤치마크 명령은 [기여 안내](CONTRIBUTING.md)에 있습니다.

## 단축키

macOS에서는 이 표의 `Ctrl`이 `Cmd`입니다. 전체 목록은 [키보드 단축키](docs/shortcuts.md)에 있습니다.

| 단축키 | 동작 |
| --- | --- |
| `Ctrl+O` | 파일 열기 |
| `Ctrl+N` | 새 무제 초안 |
| `Ctrl+S` / `Ctrl+Shift+S` | 저장 / 다른 이름으로 저장 |
| `Ctrl+H` / `Alt+D` | 찾기 및 바꾸기 / 저장된 버전과 비교 |
| `F7` / `Shift+F7` | 다음 / 이전 Diff 변경 |
| `Ctrl+F` | 검색 |
| `Ctrl+P` / `Ctrl+Shift+P` | 빠른 열기 / 명령 팔레트 |
| `Alt+Z` | 자동 줄 바꿈 전환 |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | 소스 / 미리보기 / 분할 |
| `Ctrl+,` | 설정 |
| `F2` / `Shift+F2` | 다음 / 이전 북마크 |

## 문서

- [아키텍처](docs/architecture.md)
- [키보드 단축키](docs/shortcuts.md)
- [기여 안내](CONTRIBUTING.md)
- [변경 기록](CHANGELOG.md) · [중국어 로그](CHANGELOG.zh.md)

## 라이선스

[MIT](LICENSE)
