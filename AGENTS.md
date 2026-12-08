# AGENTS.md — dueboard

에이전트는 세션을 시작할 때마다 이 파일을 먼저 읽는다.

## 이 프로젝트
LearningX(Canvas)의 과제 마감일과 공지사항 속 일정(시험, 마감 연장 등)을 한 화면에 모아 보여주는 1인용 대시보드.
언어는 Rust, 웹은 axum, 저장소는 SQLite(Docker volume `/data`).

## TDD 순서 (반드시 지킬 것)
1. 새 규칙은 먼저 `tests/`에 **실패하는 테스트만** 추가한다.
2. `cargo test`를 실행해 **기대한 이유로** 실패하는지 보여준다.
3. 사람이 `test: …`로 커밋한다.
4. 테스트를 통과시키는 **가장 작은 변경**만 한다.
5. 사람이 `feat: …`(또는 `fix: …`)로 커밋한다.
- 테스트와 구현을 한 커밋에 섞지 않는다.
- 이미 있는 테스트를 통과시키려고 테스트를 고치지 않는다. 규칙이 바뀐 경우에만, 그 이유를 커밋 메시지에 적는다.

## 구조 규칙
- 판단 로직은 `src/` 안의 순수 모듈에 둔다: DB, 네트워크, 현재 시각을 직접 부르지 않는다. 현재 시각은 인자로 받는다.
  - `status.rs` 마감 상태 분류/정렬, `validate.rs` LLM 출력 검증, `fallback.rs` 정규식 추출,
    `merge.rs` 중복 합치기/연장 반영, `ics.rs` 캘린더 피드 파싱, `canvas.rs` Canvas 응답 파싱, `html.rs` 이스케이프
- 외부 호출(LLM, Canvas)은 **전송 함수를 주입**받는다. 테스트는 가짜 함수를 넣는다.
- 테스트는 네트워크, API 키, Canvas 토큰 없이 통과해야 한다.

## LLM 규칙
- LLM 응답은 믿지 않는다. 항상 `validate.rs`를 거친다.
- JSON이 아니거나 호출이 실패하면 **정확히 한 번** 재시도한다. 두 번째도 실패하면 `fallback.rs`로 대체한다.
- 키가 없으면 LLM을 부르지 않고 바로 대체 동작을 쓴다.
- 호출 수, 실패 수, 버린 항목 수(사유별), 대체 횟수를 `metrics`에 기록한다.

## 비밀값
- `FACTCHAT_API_KEY`, `CANVAS_TOKEN`, `CANVAS_ICS_URL`, `APP_PASSWORD`는 환경 변수로만 받는다.
- 코드, 테스트, 로그, Docker 이미지, 커밋 어디에도 넣지 않는다. 로그에 URL을 찍을 때도 토큰이 든 쿼리는 지운다.

## 커밋 메시지
`test:`, `feat:`, `fix:`, `chore:`, `docs:`, `ci:` 접두사를 쓴다.

## 확인 명령
- `cargo test` — 전체 테스트(오프라인)
- `cargo clippy -- -D warnings`
- `docker build -t dueboard .`
