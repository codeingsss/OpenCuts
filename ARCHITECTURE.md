# 엔진 경계와 선택 기록

desktop과 cli → media 및 project → core. core는 파일이나 UI를 알지 못한다.
타임라인은 소스의 반열린 구간을 순서대로 배치한다. 정수 나노초로 저장하고 프레임 이동은 원점에서 유리수 FPS로 계산한다.
미디어는 경로로 참조한다. 워커가 메타데이터와 재생을 담당한다. 향후 renderer는 동일한 명령 스냅샷으로 프리뷰와 출력을 만든다.

## .ocproject v1

JSON 루트는 version(1)과 clips 배열이다. 각 항목의 path는 절대 경로, start와 end는 원본 기준 나노초, duration은 컨테이너 전체 나노초다.
codec은 비디오 코덱 이름이고 audio는 원본 순서의 트랙 이름 배열이다. 누락된 제목은 Audio 1부터 순차 부여한다.
명령은 Append(Clip), Remove(index), Trim(index,start,end), Split(index,at)이다. 인덱스는 0부터 시작한다.
Project::apply는 검증한 새 스냅샷을 반환한다. load는 버전과 범위를 검사하고 save는 신규 경로만 허용한다.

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
