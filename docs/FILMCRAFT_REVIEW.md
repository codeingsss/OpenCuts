# FilmCraft 공개 소스 검토

2027-01-02에 [공식 FilmCraft 페이지](https://getartcraft.com/apps/filmcraft)가 안내한 [공개 저장소](https://github.com/storytold/filmcraft)의 커밋 b46355bfdfab070bd04bd685d2a2f656c108ba2d 소스를 읽었다. 이 문서는 구조와 확인된 한계만 기록한다. FilmCraft를 빌드하거나 성능을 재측정한 결과는 아니다.

|확인한 소스|확인된 설계|OpenCuts에 적용할 판단|
|---|---|---|
|[Cargo workspace](https://github.com/storytold/filmcraft/blob/b46355bfdfab070bd04bd685d2a2f656c108ba2d/Cargo.toml), [프로젝트 모델](https://github.com/storytold/filmcraft/blob/b46355bfdfab070bd04bd685d2a2f656c108ba2d/crates/project/src/lib.rs)|시간·미디어·프로젝트·편집·엔진·UI·출력을 분리하고 프로젝트 항목과 클립에 안정적인 ID를 둔다.|OpenCuts의 `Vec<Clip>` 인덱스 명령은 순서가 바뀔 때 대상 추적이 어렵다. 중첩 시퀀스·플러그인·에이전트 API 전에 안정적인 클립/트랙 ID와 명시적 의존 방향을 설계한다.|
|[시간 모듈](https://github.com/storytold/filmcraft/blob/b46355bfdfab070bd04bd685d2a2f656c108ba2d/crates/time/src/lib.rs)|공통 라이브러리의 정수 tick 모델을 사용하며 초당 254,016,000,000 tick을 표기한다.|OpenCuts의 정수 나노초는 누적 부동소수점 오차를 피하지만 30000/1001 FPS의 프레임 길이를 정수 나노초 하나로 정확히 나타내지 못한다. 프레임/샘플 경계 왕복과 프로젝트 형식 마이그레이션을 검증한 뒤 시간 모델을 확장한다.|
|[명령 등록부](https://github.com/storytold/filmcraft/blob/b46355bfdfab070bd04bd685d2a2f656c108ba2d/crates/engine/src/commands.rs)|명령마다 ID·메뉴·기본 단축키·매개변수·사용 가능 조건·실행 함수·작업 기록 여부를 함께 정의한다.|OpenCuts의 편집 `Command`와 UI `Action`은 분리되어 있고 일부 동작은 화면 코드에 있다. UI·CLI·플러그인·AI가 공유할 명령 등록부와 권한/실행 가능 조건을 우선 구축한다. 기존 프로젝트 명령의 직렬화 호환성을 보존한다.|
|[타임라인 모델](https://github.com/storytold/filmcraft/blob/b46355bfdfab070bd04bd685d2a2f656c108ba2d/crates/ui-egui/src/panels/timeline/model.rs)|변경 불가능한 프로젝트 스냅샷별 인덱스를 사용하고, 정렬된 클립의 누적 최대 종료 시각으로 화면에 보이는 후보를 좁힌다.|OpenCuts의 압축 표시 최적화에 더해, 큰 프로젝트의 hit-test와 그리기 후보를 화면 범위로 제한한다. 같은 입력에서 p95 프레임 시간과 선택 정확도를 비교한다.|

[FilmCraft README의 상태 설명](https://github.com/storytold/filmcraft#status)은 제품을 alpha로 표기하며 플러그인 호스팅, 실제 미디어·플랫폼 검증, 일부 출력 코덱을 남은 작업으로 명시한다. 기능 목록이나 성능 수치를 OpenCuts의 검증 결과로 취급하지 않는다. FilmCraft의 네이티브 코덱 접근과 달리 OpenCuts는 현재 FFmpeg 설치·라이선스·하드웨어 지원을 검증하며 미리보기와 출력을 발전시킨다.

FilmCraft 소스는 [MIT 또는 Apache-2.0](https://github.com/storytold/filmcraft#license-and-credits)이지만 브랜드·에셋에는 별도 조건이 있다. OpenCuts에는 타사 코드·아이콘·프리셋·프로젝트 리소스를 가져오지 않고 공개 설계에서 확인한 문제와 검증 방법만 반영한다.

## OpenCuts에 반영한 첫 단계

OpenCuts 코어에 32개 실제 `Command` 변형의 안정적인 ID와 JSON 입력 설명을 등록했다. `CommandRequest`는 ID와 인수를 기존 타입 명령으로 변환하고, CLI `commands`가 목록을 출력하며 `edit-id`가 데스크톱과 동일한 `Project::apply`를 실행한다. 기존 `edit` JSON 형식은 그대로 유지한다. 모든 변형의 JSON 왕복 및 CLI 두 실행 경로의 결과 동등성을 테스트했다.

이 등록부는 프로젝트 편집 명령만 다룬다. UI 단축키 `Action` 전체, 실행 가능 조건, 권한·미리보기·감사 기록, 플러그인·MCP 호출은 아직 통합되지 않았다. 다음 단계는 안정적인 클립/트랙 ID를 도입하고 인덱스 기반 명령의 재정렬 문제를 마이그레이션 테스트와 함께 해결하는 것이다.
