# 출력 설정

GUI와 CLI render는 같은 Settings를 사용한다. JSON에서 생략한 필드에는 기본값을 적용하며 오타는 오류로 처리한다.
확장자로 컨테이너를 선택한다. 각 작업은 등록 시점의 편집 내용을 사용한다. 임시 파일을 검사한 뒤 새 경로로만 저장한다.

|키|기본값|단위와 조건|
|---|---|---|
|width, height|1280, 720|픽셀 단위. 4:2:0은 짝수 크기 필요|
|fps|"30"|양의 정수나 "30000/1001" 같은 분수 문자열. 프레임을 복제하거나 건너뛰어 맞춘다.|
|encoder, pixel|libx264, yuv420p|설치된 FFmpeg에서 지원하는 조합을 사용한다.|
|mode|Auto|VBR은 평균 목표, CBR은 x264·x265 버퍼 제어, CQ는 CRF를 사용한다. 실제 순간 비트레이트는 달라질 수 있다.|
|bitrate, quality|8000, 20|비디오 kbit/s와 CQ용 CRF 값|
|color|Source|명시적 변환 생략. BT.709, BT.2020 PQ, BT.2020 HLG는 zscale로 변환한다.|
|input_color|Auto|색 정보 누락 시 알려진 입력 색을 지정한다. 전체 구간에 동일하게 적용한다. HDR 마스터링 메타데이터 생성은 미지원이다.|
|sample_rate, audio_kbps|48000, 192|Hz와 각 스테레오 스트림의 kbit/s. WAV와 FLAC에서는 비트레이트 생략|
|tracks|[0]|0부터 시작한다. [1,2]는 첫 믹스를 제외한 두 트랙을 따로 출력한다. 일부 클립에 해당 트랙이 없으면 무음으로 채운다. []는 오디오 생략|
|burn_captions|true|영상에 프로젝트 자막을 합성한다. false면 영상에서 제외한다. 별도 SRT 파일은 편집 메뉴에서 내보낸다.|
|interval|null|타임라인 나노초 단위. [200000000,700000000]은 0.2초부터 0.7초 직전까지다.|

## 조합별 참고 사항

프로젝트의 A1/A2 스트림별 Mute와 Solo 상태는 프리뷰와 내보내기 모두에 적용한다. 하나 이상 Solo를 켜면 Solo가 켜진 스트림만 들린다. 스트림을 여러 개 별도 출력할 때 음소거된 스트림은 무음 트랙으로 남는다. 클립의 오디오 시작 시각은 출력 샘플레이트의 샘플 단위로 올림해 배치한다.
프로젝트 `captions`는 `burn_captions`를 켜면 MP4·MOV·MKV·WebM·GIF 영상 프레임에 직접 합성된다. 오디오 전용 출력에는 적용되지 않는다. 별도 SRT 파일은 편집 메뉴에서 내보내며, 현재 영상 출력 설정에 독립 자막 스트림을 넣는 기능은 없다. 자막을 합성할 때는 설치된 FFmpeg에 `subtitles` 필터가 있어야 한다.
편집기 모니터의 **전체 믹스**는 활성 스트림을 하나의 스테레오 PCM으로 합쳐 듣는다. 기본 모니터 선택은 A1 단독이다. 내보내기의 `tracks` 배열은 스트림을 별도 오디오 트랙으로 보존하므로 모니터의 믹스 선택에 영향받지 않는다.

- MP4와 MKV에는 H.264·HEVC·AV1 등의 후보를 표시한다. 하드웨어는 렌더 직전 한 프레임으로 초기화를 검사한다. 실패하면 libx264, Auto, yuv420p 조합으로 변경할 수 있다.
- MOV 투명 여백은 png와 rgba 또는 qtrle와 argb로 출력한다. 원본의 불투명한 피사체는 그대로 남는다.
- WebM은 VP9 또는 AV1과 Opus를 사용한다. 48000 Hz를 권장한다. GIF는 gif와 rgb8을 고른다. GIF 프레임 지연은 1/100초 단위다.
- WAV, MP3, FLAC는 트랙 하나를 선택한다.
- 작업 대기열은 메모리에 유지한다. 대기 중인 작업만 취소할 수 있다. 긴 프로젝트는 클립 수에 따라 명령 길이와 메모리 한계에 도달할 수 있다.

코덱 도구를 준비한 뒤 다음 명령으로 검사한다.

```sh
cargo test -p opencuts-cli --test media -- --ignored
cargo test -p opencuts-cli --test output output_matrix -- --ignored
```

NVIDIA 장치에서만 `cargo test -p opencuts-cli --test output nvenc_cli_render -- --ignored`를 추가한다.
이 테스트는 CLI로 새 프로젝트와 출력 설정을 읽고 4K 60fps H.264 출력의 크기와 프레임 수를 검사한다.
