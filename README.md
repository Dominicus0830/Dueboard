# dueboard — LearningX 마감 대시보드

LearningX(Canvas)의 **과제 마감**과 **공지에만 적힌 일정**(시험, 마감 연장 등)을 한 화면에 모아 급한 순서로 보여주는 1인용 서비스.

- 과제 마감은 Canvas API 또는 캘린더 피드(.ics)에서 그대로 가져온다.
- 공지 글은 LLM(ChatKHU)이 일정을 뽑고, **원문에 있는 문장인지 코드가 검증**한다.
- LLM 키가 없거나 LLM이 실패하면 **정규식 규칙으로 대체**해서 계속 동작한다.
- 카톡·메일로 받은 공지는 직접 붙여넣을 수 있다.

![screenshot](docs/screenshot.png)

## 빠른 실행 (Docker)

```bash
docker run -d --name dueboard -p 8080:8080 \
  -v dueboard-data:/data \
  -e APP_PASSWORD=원하는비번 \
  -e CANVAS_ICS_URL='캘린더 피드 주소' \
  -e FACTCHAT_API_KEY='ChatKHU 키(선택)' \
  <dockerhub-id>/dueboard:latest
```

http://localhost:8080 접속 → 아이디는 아무거나, 비밀번호는 `APP_PASSWORD`.
데이터는 `dueboard-data` 볼륨에 저장되어 컨테이너를 바꿔도 남는다.

직접 빌드: `docker build -t dueboard .`

## 설정 (환경 변수)

| 이름 | 필수 | 설명 |
|---|---|---|
| `APP_PASSWORD` | 권장 | 대시보드 비밀번호. 없으면 누구나 볼 수 있음 |
| `FACTCHAT_API_KEY` | 선택 | ChatKHU 키. 없으면 규칙 기반으로만 추출 |
| `LLM_BASE_URL` | 선택 | 기본 `https://factchat-cloud.mindlogic.ai/v1/gateway` |
| `LLM_MODEL` | 선택 | 기본 `gpt-4o-mini`. 게이트웨이의 `/models`에서 쓸 수 있는 이름 확인 |
| `CANVAS_TOKEN` | 선택 | LearningX 액세스 토큰. 있으면 과제·제출 여부·공지를 API로 가져옴 |
| `CANVAS_BASE_URL` | 선택 | 기본 `https://e-campus.khu.ac.kr` |
| `CANVAS_ICS_URL` | 선택 | 캘린더 피드 주소. 토큰이 없거나 API가 실패하면 이걸 씀 |
| `SYNC_MINUTES` | 선택 | 자동 동기화 간격(분), 기본 30 |
| `DB_PATH` | 선택 | 기본 `/data/dueboard.db` |

**LearningX 연결 방법**
- 토큰: LearningX → 계정 → 설정 → 승인된 통합 → 새 액세스 토큰 (학교 설정에 따라 없을 수 있음)
- 캘린더 피드: LearningX → 캘린더 → 오른쪽 아래 `캘린더 피드` → 주소 복사

둘 다 없어도 공지 붙여넣기로 쓸 수 있다.

## 개발

```bash
cargo test      # 전체 테스트. 네트워크·키 없이 돈다
cargo run       # DB_PATH=./dev.db cargo run 으로 로컬 실행
```

| 모듈 | 역할 | 테스트 |
|---|---|---|
| `status.rs` | 마감 상태 분류·정렬 | `tests/status.rs` |
| `validate.rs` | LLM 출력 검증 | `tests/validate.rs` |
| `fallback.rs` | 정규식 날짜 추출 | `tests/fallback.rs` |
| `merge.rs` | 중복 합치기·연장 반영 | `tests/merge.rs` |
| `ics.rs` / `canvas.rs` | 캘린더 피드·Canvas 응답 파싱 | `tests/ics.rs`, `tests/canvas.rs` |
| `llm.rs` | LLM 호출, 1회 재시도, 대체 동작, 통계 | `tests/llm.rs` |
| `sources.rs` | Canvas → 캘린더 피드 순서로 수집 | `tests/sources.rs` |
| `app.rs` / `db.rs` | 웹, `/health`, SQLite | `tests/web.rs` |

규칙 목록과 LLM 대체 동작은 [PLAN.md](PLAN.md), 에이전트 규칙은 [AGENTS.md](AGENTS.md).

## LLM을 믿지 않는 방법

| LLM이… | 서비스는 | 테스트 |
|---|---|---|
| 원문에 없는 문장을 근거로 댐 | 버림 `no_evidence` | `tests/validate.rs` |
| 근거 문장에 없는 날짜를 냄 | 버림 `date_not_in_evidence` | `tests/validate.rs` |
| 날짜 형식이 틀림 / 범위 밖 | 버림 `bad_date` / `out_of_range` | `tests/validate.rs` |
| JSON이 아닌 답 | 정확히 1번 재시도 | `tests/llm.rs` |
| 2번 실패 / 시간 초과 | 정규식 추출로 대체 | `tests/llm.rs` |
| 키 없음 | LLM을 부르지 않고 정규식 추출 | `tests/llm.rs` |

호출 수·실패·재시도·대체 횟수·버린 항목(사유별)은 대시보드 아래와 `/ops`에서 볼 수 있다.

## 배포 (GitHub Actions → 내 PC의 Docker Desktop)

`push → test → build → deploy`. 테스트가 실패하면 build·deploy는 실행되지 않는다.

| job | 실행 위치 | 하는 일 |
|---|---|---|
| test | GitHub 러너 (`ubuntu-latest`) | `cargo test --locked` (키·네트워크 없이) |
| build | 내 PC (self-hosted runner) | `docker build -t dueboard:<커밋SHA>` |
| deploy | 내 PC (self-hosted runner) | 컨테이너 교체 → `/health`가 `status: ok`와 **새 커밋 SHA**를 보고할 때까지 대기 → 실패하면 이전 이미지로 롤백 |

**Settings → Secrets and variables → Actions**

| Secret | 용도 |
|---|---|
| `FACTCHAT_API_KEY` | 배포 단계에서만 컨테이너로 전달 (테스트에는 안 씀) |
| `APP_PASSWORD` | 대시보드 비밀번호 |
| `CANVAS_TOKEN`, `CANVAS_ICS_URL` | 선택 |

| Variable (선택) | 기본값 |
|---|---|
| `HOST_PORT` | `8080` |
| `LLM_MODEL`, `LLM_BASE_URL` | 앱 기본값 |

**self-hosted runner 준비 (Windows)**: Settings → Actions → Runners → New self-hosted runner → Windows의 명령을 그대로 실행하고, Docker Desktop을 켠 상태에서 `run.cmd`를 띄워 둔다.
PR에서는 build·deploy가 돌지 않으므로 외부 PR 코드가 내 PC에서 실행되지 않는다.

## 제출 전 체크

- [ ] `git log`에서 `test:` 커밋이 짝이 되는 `feat:`보다 먼저
- [ ] Wi-Fi 끄고 `cargo test` 통과
- [ ] `FACTCHAT_API_KEY` 없이 실행해도 공지 붙여넣기가 동작
- [ ] 테스트를 일부러 깨고 push → build·deploy skipped
- [ ] 재배포 후에도 데이터 그대로
- [ ] 저장소에서 키 검색 → 결과 없음
