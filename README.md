# OpenCuts

Windows용 로컬 영상 편집기입니다. V1–V8 영상 레인, 빈 구간과 겹침, 소스별 오디오 스트림, 오디오 전용 파일, 정지 이미지를 편집하며 원본 파일은 경로로 참조합니다. 제품 전체는 계속 개발 중입니다.

![합성 영상과 OBS형 두 오디오 스트림을 연 OpenCuts 편집 화면](docs/editor.png)

## Rust 개발 환경

Rust stable과 Windows용 MSVC C++ 빌드 도구가 필요합니다. 저장소 루트에서 `cargo build --workspace`를 실행합니다.
첫 빌드는 Cargo 의존성을 다운로드합니다. 코덱 설치 정책은 [보안 문서](SECURITY.md)를 참고하세요.

## Rust 편집기

`cargo run --release -p opencuts-desktop`으로 시작합니다. Windows x64에서 첫 실행 시 FFmpeg 도구를 자동 설치합니다.
오프라인 사용 시 OPENCUTS_BIN에 ffmpeg, ffprobe, ffplay가 있는 폴더를 지정하세요.
앱을 실행하면 프로젝트 목록이 먼저 열립니다. **새 프로젝트**에서 이름과 폴더를 지정하고 **프로젝트 만들기**를 누르면 `.ocproject` 파일을 만들고 편집기로 전환합니다. 기존 파일은 **프로젝트 열기** 또는 최근 목록에서 선택합니다. Windows 최근 목록은 사용자 로컬 앱 데이터의 OpenCuts/recent.json에 저장됩니다.

**가져오기**에서 영상·오디오·정지 이미지를 여러 개 선택하거나 편집기 창으로 드래그합니다. 기본 추가는 V1 끝에 이어집니다. 미디어 카드를 타임라인의 원하는 행과 시간으로 끌어 놓으면 다른 레인이나 빈 위치에 배치됩니다. 정지 이미지는 기본 5초이며 조절할 수 있습니다. 오디오 전용 클립은 영상 프리뷰에 검은 화면을 냅니다.
타임라인 도구의 **+ V**를 눌러 V5–V8 행을 열 수 있으며, 레인이 많으면 세로로 스크롤합니다.
기본 키에는 Ctrl+N 새 프로젝트, Ctrl+S 저장, Ctrl+Shift+S 복사본 저장, Ctrl+O 열기, Ctrl+I 가져오기, Ctrl+E 내보내기, Ctrl+Z/Y 실행 취소/다시 실행, Ctrl+B 선택 클립 분할, Ctrl+Shift+B 전체 트랙 분할, Q/W 왼쪽·오른쪽 리플 트림, Ctrl+D 복제, Ctrl+A 타임라인 전체 선택, Ctrl+X/C/V 잘라내기·복사·재생 헤드에 붙여넣기, Delete 삭제, Ctrl+Shift+D 간격을 닫으며 삭제, Space 재생, ←/→ 1프레임 및 Shift+←/→ 5프레임 이동, M 음소거 전환, R 90도 회전, F 미리보기 집중, Esc 집중 모드 나가기와 Home/End 타임라인 이동, Ctrl+0 전체 맞춤, Ctrl++/− 확대·축소, N 스냅 전환, T 롤링 편집 도구, S 슬립 편집 도구, Shift+S 슬라이드 편집 도구 전환이 포함됩니다. 맞닿은 두 클립의 경계는 롤 도구 또는 Alt+드래그로 조정합니다. 슬립 도구는 클립의 원본 구간을 옮기고, 슬라이드 도구는 양옆에 맞닿은 클립의 경계를 조정하며 가운데 클립을 옮깁니다. Ctrl+1/2로 미디어·속성 패널을 전환하고 Ctrl+Alt+K로 단축키 설정을 열며 Ctrl+J로 렌더 대기열을 표시합니다. 선택한 클립의 영상 트랙은 Ctrl+L로 잠그거나 풀고 Ctrl+Shift+H로 표시하거나 숨길 수 있습니다. 타임라인에서 Shift+클릭은 범위를, Ctrl+클릭은 개별 클립을 더하거나 빼며, 빈 영상 트랙 드래그는 여러 클립을 사각형으로 선택합니다. 이미 선택된 묶음은 클립 하나를 잡아 함께 이동할 수 있습니다. **작업 공간 → 단축키 설정**에서 기록을 누르고 새 조합을 입력해 바꿀 수 있습니다. 설정은 사용자 로컬 OpenCuts 폴더에 저장됩니다. [설정 창 화면](docs/shortcuts.png)
미디어 카드의 +를 누르면 원본 길이의 클립이 끝에 추가됩니다. 양쪽 패널과 타임라인의 경계는 드래그로 조절합니다.

1. 눈금자나 빈 공간을 클릭해 재생 헤드를 옮깁니다. 클립 몸통을 클릭하면 해당 레인의 클립만 선택되고 재생 시각은 유지됩니다. Space로 재생·정지하고 ← / →로 모니터 기준 한 프레임씩 이동합니다.
2. 클립 몸통을 가로로 끌어 시작 시각을 바꾸거나 다른 영상 행으로 옮깁니다. 선택한 클립 양끝의 민트색 손잡이를 끌어 길이를 조절합니다. **스냅**을 켜면 클립 경계와 재생 헤드 근처에서 맞춰집니다. Ctrl+B는 분할, Ctrl+D는 복제, Delete는 삭제, Ctrl+Z와 Ctrl+Y는 실행 취소와 다시 실행입니다.
3. 오른쪽 **영상**에서 크기·위치·회전·반전을 설정합니다. **오디오**에서 전체 클립 믹스와 각 소스 오디오 스트림의 게인·팬·음소거를 조정하고, 원하는 스트림을 미리 들을 수 있습니다. 출력할 트랙도 선택합니다.
4. **작업 공간**에서 패널을 숨기거나 F로 미리보기에 집중합니다. Esc로 되돌아갑니다.
5. **저장** 또는 Ctrl+S로 현재 파일에 반영합니다. 외부에서 바뀐 파일은 덮어쓰지 않습니다. **복사본 저장**으로 새 파일을 만들어 전환할 수 있습니다. **원본**에서 이동한 미디어를 다시 연결하면 같은 경로의 모든 구간에 적용됩니다. 왼쪽 위 **프로젝트**를 눌러 목록으로 돌아갑니다.

모니터는 640×360, 30fps입니다. 소스가 가변 프레임레이트이거나 30fps를 넘으면 프레임 이동은 미리보기 시간 기준입니다. [내보내기 설정 화면](docs/export-panel.png)에서 최종 해상도와 FPS를 직접 입력할 수 있습니다.
멀티트랙 프리뷰와 위치 간격이 있는 합성 예시는 [CapCut과 비교한 화면](docs/COMPARISON.md)과 [OpenCuts 화면](docs/multitrack.png)에서 볼 수 있습니다.
Windows에서는 맑은 고딕을 사용합니다. Linux는 한글 폰트와 ALSA 개발 패키지가 필요합니다.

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
