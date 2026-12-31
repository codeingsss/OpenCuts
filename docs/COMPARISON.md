# CapCut PC 화면 비교

2026-12-30 기준의 공개 [CapCut 데스크톱 가이드](https://www.capcut.com/resource/capcut-desktop-tutorial)에서 편집기 전체가 보이는 그림 3을 OpenCuts와 비교했다. CapCut 그림 파일은 저장소에 복제하지 않았다. OpenCuts 화면에는 개인 미디어 대신 FFmpeg로 만든 합성 영상과 테스트 오디오를 넣어 직접 렌더했다.

## 편집 화면

1440×900으로 렌더한 화면에서 측정했다. CapCut 참고 화면은 왼쪽 미디어, 가운데 플레이어, 오른쪽 속성 폭이 대략 32:37:30이고, 타임라인이 창 아래쪽 약 45%를 차지한다. OpenCuts는 약 32:39:29와 약 45%다. 세로 분할선과 타임라인 경계를 같은 위치로 조정했다. 가이드 화면의 실제 프로젝트 소재는 참고 자료에만 있고 OpenCuts 쪽에는 넣지 않았다.

OpenCuts 렌더는 [편집 화면](editor.png), [소스별 오디오 편집](audio-streams.png), [오디오 전용 WAV](audio-only.png), [정지 이미지](still-image.png), [출력 설정](export-panel.png)을 확인한다. 화면은 1440×900이다. 합성 OBS 샘플의 소스 스트림과 파일 종류별 화면을 따로 열어 검사했다.

## 멀티트랙 화면

CapCut 공식 가이드의 같은 편집기 화면을 왼쪽에 두고, OpenCuts에서 만든 파랑 V1(3초)과 1초 늦게 시작하는 빨강 V2(1초)를 오른쪽에 두었다. 두 화면은 `target/opencuts-capcut-multitrack-comparison.png`에 나란히 렌더했다. OpenCuts 단독 화면은 [멀티트랙 편집기](multitrack.png)다. OpenCuts 타임라인은 레인마다 클립을 선택할 수 있고, 빈 구간 클릭은 재생 헤드를 옮긴다. CapCut 참고 화면보다 작은 도구 세트와 낮은 밀도는 아직 차이가 있다.

## 다음 비교 기준

[두 트랙 선택 상태](selection-state.png)는 같은 합성 프로젝트의 최신 1440×900 화면이다. 선택 상태는 시각 검사 모드에서 설정했으며, 사각형 드래그 조작 자체는 egui 포인터 이벤트 테스트로 검증했다. CapCut 참고 화면과 비교하면 클립 테두리와 현재 선택 수는 분명하지만, OpenCuts에는 아직 롤링·슬립·슬라이드 도구와 그 도구를 고르는 UI가 없다.

- CapCut PC의 공개 단축키표에는 Ctrl+A 전체 선택, Ctrl+D 복제, Ctrl+Shift+D 간격을 닫는 삭제, Ctrl+Shift+B 전체 트랙 분할, Q/W 리플 트림, Shift+←/→ 5프레임 이동, M 음소거와 R 90도 회전이 나온다. OpenCuts는 Ctrl+A·Ctrl/Shift 클릭, 빈 트랙 사각형 선택, 묶음 이동·복제·삭제, 트랙별 간격 닫는 삭제, 선택 클립과 전체 트랙 분할, Q/W 리플 트림, 5프레임 이동, 선택 묶음 음소거와 회전, Ctrl+X/C/V 편집기 내부 복사/붙여넣기를 연결했다. 현재 단축키 설정은 32개 동작이다. 롤링·슬립·슬라이드 편집 도구와 해당 키는 아직 구현하지 않았다. [겹친 트랙 분할 전 화면](split-all.png)에서 선택 상태와 재생 헤드 위치를 확인할 수 있다. 참고: [CapCut Desktop Tutorial 단축키 표](https://www.capcut.com/resource/capcut-desktop-tutorial#keyboard-shortcuts-cheat-sheet).
- 미디어함에 종류별 필터·정렬 동선을 실제 기능으로 추가한다.
- 리플/롤/슬립 도구, 오디오 파형의 위치 간격, 같은 레인에서 겹치는 클립의 편집 규칙을 추가해 CapCut과 조작 동선을 프레임 단위로 비교한다.
- 미리보기와 속성 패널의 실제 조작을 프레임 단위로 확인하고, 세부 디자인은 OpenCuts 고유 형태로 유지한다.
- 두 소스 스트림이 든 합성 OBS형 파일에서 파형을 분리했다. 한 스트림에 +6 dB를 적용하면 미리듣기 PCM peak가 두 배 이상이 된다. 오른쪽 100 팬을 프리뷰와 WAV 출력에 모두 적용하면 왼쪽 채널은 10% 미만으로 줄어든다. 한 클립의 Mic만 음소거하면 프리뷰와 WAV 출력에서 그 구간은 무음이고 다음 클립의 Mic 구간은 유지된다. 실제 OBS 장시간 녹화와 싱크는 아직 검증하지 않았다.
