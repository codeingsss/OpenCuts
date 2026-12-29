# OpenCuts

Windows 우선의 로컬 영상 편집기입니다. Rust 워크스페이스는 개발 중입니다.

## Rust 개발 환경

Rust stable과 Windows용 MSVC C++ 빌드 도구가 필요합니다. 저장소 루트에서 `cargo build --workspace`를 실행합니다.
첫 빌드는 Cargo 의존성을 다운로드합니다. 코덱 설치 정책은 [보안 문서](SECURITY.md)를 참고하세요.

## Rust 편집기

`cargo run --release -p opencuts-desktop`으로 시작합니다. Windows x64에서 첫 실행 시 FFmpeg 도구를 자동 설치합니다.
오프라인 사용 시 OPENCUTS_BIN에 ffmpeg, ffprobe, ffplay가 있는 폴더를 지정하세요.
Import video로 추가하고 타임라인에서 선택한 뒤 In / Out을 초 단위로 조절합니다. Play selection은 별도 창에서 재생합니다.
Save as는 새 .ocproject 파일에 저장합니다. 미디어를 옮겼다면 원래 위치에 복원해야 합니다.

### CLI (PowerShell)

```powershell
$oc = '.\target\release\opencuts-cli.exe'
& $oc codecs
& $oc import input.mkv first.ocproject
& $oc inspect first.ocproject
& $oc play first.ocproject
& $oc export first.ocproject libx264 result.mp4
```

MP4 출력은 현재 720p30, 첫 오디오 스트림 AAC 스테레오이며 무음 입력에는 무음을 채웁니다.
libx264, libx265, mpeg4를 검증했습니다. 하드웨어 옵션은 장치와 드라이버에 따라 실패할 수 있습니다.
저장과 내보내기는 새 경로를 사용합니다.

## 기존 Python 편집기

Python 3.13, Tkinter, FFmpeg가 필요합니다. `python main.py`로 실행합니다.
시작과 종료를 초 단위로 입력하고 구간 추가를 눌러 영상을 선택합니다.
목록 순서대로 무음 1280×720 30fps MP4를 만듭니다. 화면 비율이 바뀔 수 있습니다.
저장할 때 새 파일명을 사용하세요.

[로드맵](ROADMAP.md) · [설계](ARCHITECTURE.md) · [기여](CONTRIBUTING.md)

SPDX-License-Identifier: MIT
