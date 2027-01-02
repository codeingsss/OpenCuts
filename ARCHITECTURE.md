# 엔진 경계와 선택 기록

desktop과 cli → media 및 project → core. core는 파일이나 UI를 알지 못한다.
타임라인은 소스의 반열린 구간과 독립된 절대 시작 시각을 저장한다. 예전 v1 클립은 레인 안에서 순서대로 이어지며, 위치가 있는 새 클립은 빈 구간과 겹침을 보존한다. `clip_starts`는 한 번의 순회로 레인 위치를 계산해 프레임마다 전체 클립을 재귀 탐색하지 않는다. 시간은 정수 나노초로 저장하고 프레임 이동은 원점에서 유리수 FPS로 계산한다.
미디어는 경로로 참조한다. Clip의 kind는 Video, Audio, Image를 구분한다. 정지 이미지 길이는 기본 5초이며 비파괴 트림으로 바꾼다. 오디오 전용 클립은 검은 영상 구간과 오디오 스트림을 제공한다. 워커가 메타데이터와 재생을 담당한다. 향후 renderer는 동일한 명령 스냅샷으로 프리뷰와 출력을 만든다.

## 재생 및 미디어 패널

FFmpeg로 레인 내 클립을 시작 시각에 배치하고 RGBA 투명 레이어를 V1에서 상위 트랙 순서로 합성한다. 같은 명령 그래프를 미리보기와 내보내기에서 함께 사용한다. RGB24 640×360 영상과 선택 트랙의 48 kHz PCM을 별도 프로세스로 디코드한다.
백그라운드 디코더와 UI 사이의 큐 길이를 제한하고 이전 탐색 요청은 취소한다. 재생은 30Hz 모니터 시간을 기준으로 한다. 장시간 오디오 드리프트는 추가 측정이 필요하다.
미디어함은 Video와 Image마다 대표 프레임 하나와 타임라인용 8개 표본을 읽는다. Audio는 프레임 디코드 없이 카드와 파형을 표시한다. 각 오디오 스트림의 파형은 스테레오 최대 진폭을 2048개 구간으로 축약한다.
rodio 0.20.1은 MIT 또는 Apache-2.0이며 기본 디코더 기능을 끄고 장치 재생에만 사용한다. 운영체제 글꼴은 배포물에 포함하지 않는다.

## .ocproject v1

JSON 루트는 version(1)과 clips 배열이다. 각 항목의 path는 절대 경로, start와 end는 원본 기준 나노초, duration은 컨테이너 전체 나노초다. track은 V1–V8, 선택적 timeline_start는 시퀀스 절대 시작 나노초를 뜻한다. 빠진 timeline_start는 해당 레인의 이전 편집 뒤에 배치한다.
codec은 비디오 코덱 이름이고 audio는 원본 순서의 트랙 이름 배열이다. audio_edits는 오디오 스트림별 이득, 음소거, 팬 설정을 기록한다. 필드가 없는 v1 프로젝트는 기본값으로 연다.
명령은 Append(Clip), Remove(index), Trim(index,start,end), Split(index,at), AssignTrack(index,track), Place(index,track,start)이다. 인덱스는 0부터 시작한다.
선택 필드 adjust는 scale(크기 %), x와 y(캔버스 대비 %), rotation(도), flip(수평 반전), gain_db(전체 클립 오디오 이득), mute(전체 음소거)를 기록한다. audio_edits는 스트림별 게인, 음소거, 팬이다. 이전 파일은 원본 크기와 0 dB 및 팬 중앙으로 열린다. Command::Adjust, AudioAdjust, Move, Duplicate, Relink를 CLI와 UI에서 사용한다.
Project::apply는 검증한 새 스냅샷을 반환한다. load는 버전과 범위를 검사하고 save는 새 파일만 생성한다. snapshot은 검증한 프로젝트와 원본 바이트를 반환한다. update는 열었을 때의 바이트와 디스크를 대조하고 같은 디렉터리의 임시 파일을 원자적으로 교체한다. 외부 프로세스와의 동시 쓰기 잠금은 지원하지 않는다.
update는 교체 직전 원본 바이트를 프로젝트 폴더의 `.opencuts-backups`에 고유 이름으로 동기화해 보존한다. 원본 충돌이 확인되면 백업을 새로 만들지 않는다. 백업을 쓸 수 없으면 프로젝트 본파일 교체를 중단한다. 백업 자동 정리·복구 UI·충돌 없는 동시 쓰기 보장은 아직 없다.

## UI 후보 비교

아래는 설계 가설이다. 각 후보에 같은 1만 클립을 넣고 4K 화면에서 팬 지연 p95, 유휴 RSS, GPU 복사량, 키보드 탐색 및 Narrator 출력을 비교한다.

|후보|렌더링과 메모리|타임라인과 GPU|접근성 및 확장 비용|
|---|---|---|---|
|[egui](https://github.com/emilk/egui)|즉시 모드, 매 프레임 할당 측정|Painter로 보이는 영역 직접 그리기, glow 또는 wgpu|AccessKit 연동 가능, 커스텀 영역 의미 정의 필요|
|[Slint](https://slint.dev/)|선언형 속성 갱신, 객체 수 측정|별도 그리기 표면과 렌더 백엔드 연결|표준 위젯 활용, DSL과 배포 조건 검토|
|[Tauri](https://v2.tauri.app/concept/architecture/)|WebView 프로세스 포함 측정|Canvas와 Rust 사이 프레임 전송 비용|웹 접근성 도구 활용, IPC 관리 필요|
|[Iced](https://github.com/iced-rs/iced)|메시지 기반 뷰 재구성 비용|Canvas 및 wgpu 연동|커스텀 위젯 탐색과 메시지 설계 필요|

첫 구현은 egui와 glow를 선택한다. Rust 명령을 직접 연결하고 트랙을 그리기 쉽다. 고해상도 합성은 별도 wgpu 실험으로 결정한다.
FFmpeg 프로세스는 네이티브 바인딩보다 실행 비용이 크지만 교체와 오류 격리가 쉽다. 장기적으로 디코더 재사용과 프레임 전송 비용을 비교한다.
