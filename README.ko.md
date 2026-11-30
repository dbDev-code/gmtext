# Gmtext

[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · 한국어 · [Español](README.es.md)

**아주 큰 텍스트와 Markdown을 읽기 전용으로 열며, 첫 화면은 빠르고 메모리는 낮게 유지되며 스크롤과 검색은 부드럽게 유지됩니다.**

Gmtext는 Rust와 GPUI로 만든 데스크톱 뷰어입니다. 원본 파일은 수정하지 않습니다. 일반적인 Markdown은 미리보기로 열리고 Mermaid, LaTeX, GitHub 스타일 알림 블록을 렌더링합니다. 인터페이스는 간체 중국어, English, 日本語를 지원합니다.

## 할 수 있는 일

- **초대형 파일.** 작은 파일은 메모리에 읽고, 큰 파일은 읽기 전용으로 매핑합니다. 열 때 첫 화면을 먼저 그리고, 나머지 인덱스는 백그라운드에서 만듭니다. 자동 줄 바꿈은 기본으로 켜져 있습니다. 한 줄이 너무 길면 문자 경계에서 나누어 줄 전체를 스크롤할 수 있습니다.
- **인코딩과 검색.** 인코딩은 자동으로 감지되며 상태 표시줄에서 바꿀 수 있습니다. 검색은 백그라운드에서 실행되고 취소할 수 있으며, 일반 텍스트와 정규식을 지원합니다.
- **Markdown 미리보기.** 소스, 미리보기, 분할 보기를 전환할 수 있습니다. 코드 블록은 복사하고 가로로 스크롤할 수 있습니다. 로컬 및 원격 이미지가 모두 표시되며, 원격 다운로드는 설정에서 끌 수 있습니다.
- **탭과 창.** 파일 또는 폴더를 열 수 있고, 파일 트리, 개요, 명령 팔레트, 세션 복원이 있습니다. Windows에서는 트레이, 파일 연결, 단일 인스턴스도 있습니다.
- **원하는 방식으로 보기.** 어두운 테마, 밝은 테마, 또는 시스템 따르기. 줄 바꿈, 글자 크기, 언어는 단축키, 상태 표시줄, 설정에서 바꿀 수 있습니다.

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
| `Ctrl+F` | 검색 |
| `Alt+Z` | 자동 줄 바꿈 전환 |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | 소스 / 미리보기 / 분할 |
| `Ctrl+,` | 설정 |
| `F2` / `Shift+F2` | 다음 / 이전 북마크 |

## 문서

- [아키텍처](docs/architecture.md)
- [키보드 단축키](docs/shortcuts.md)
- [기여 안내](CONTRIBUTING.md)
- [변경 기록](CHANGELOG.md)

## 라이선스

[MIT](LICENSE)
