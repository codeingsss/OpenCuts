# 기여 절차

변경 목적과 재현 입력을 기록하고 작은 단위로 제출한다. 기존 Python 사용 경로를 보존한다.
새 형식은 이전 파일과 잘못된 입력으로 시험한다. 미디어 테스트에는 직접 생성한 단색 영상과 무음만 사용한다.

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

PR에는 OS, 도구 버전, 실행한 명령과 실패 항목을 포함한다. UI는 실제 창에서 불러오기, 탐색, 종료를 확인한다.
미디어 변경은 출력 스트림, 길이, 첫 프레임 및 오디오 오프셋을 조사한다. 성능 변경은 PERFORMANCE.md의 동일 입력으로 전후를 비교한다.