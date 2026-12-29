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

### 내보내기

**Export settings**에서 컨테이너를 고르고 해상도와 FPS를 입력합니다. 가로·세로를 바꾸려면 Swap을 누릅니다.
정수 또는 30000/1001 같은 분수로 FPS를 지정합니다. 출력은 원본 비율을 유지하며 여백을 채웁니다.
장치와 코덱의 실제 제약에 따라 지원하는 설정이 다릅니다. 저장과 내보내기는 새 경로를 사용합니다.

CLI에서도 같은 설정을 사용합니다. 다음 JSON을 UTF-8(BOM 없음)으로 portrait.json에 저장합니다.

```json
{
  "width": 1080, "height": 1920, "fps": "60000/1001",
  "encoder": "libx264", "pixel": "yuv420p", "mode": "VBR", "bitrate": 12000,
  "sample_rate": 48000, "audio_kbps": 192, "tracks": [0, 1]
}
```

`& $oc render first.ocproject portrait.json vertical.mp4`로 실행합니다. 예제는 오디오가 두 개 이상인 소스용입니다.
`export`는 하위 호환용 720p30 프리셋입니다. [세부 설정과 제약](docs/EXPORT.md)을 참고하세요.

## 기존 Python 편집기

Python 3.13, Tkinter, FFmpeg가 필요합니다. `python main.py`로 실행합니다.
시작과 종료를 초 단위로 입력하고 구간 추가를 눌러 영상을 선택합니다.
목록 순서대로 무음 1280×720 30fps MP4를 만듭니다. 화면 비율이 바뀔 수 있습니다.
저장할 때 새 파일명을 사용하세요.

[로드맵](ROADMAP.md) · [설계](ARCHITECTURE.md) · [기여](CONTRIBUTING.md)

SPDX-License-Identifier: MIT
