//! 웹 서버: 대시보드, 공지 붙여넣기, 동기화, /health.
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method as HttpMethod, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use base64::Engine;
use chrono::{DateTime, Datelike, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db::Db;
use crate::domain::{Announcement, Item, Kind, Source};
use crate::html::{escape, safe_url};
use crate::llm::{Extractor, LlmConfig, LlmRequest, Metrics, MetricsSnapshot};
use crate::merge::merge;
use crate::sources::{FetchRequest, Mode, SourceConfig, collect};
use crate::status::{Status, classify, sort_items};

pub type LlmFn = Arc<dyn Fn(&LlmRequest) -> Result<String, String> + Send + Sync>;
pub type FetchFn = Arc<dyn Fn(&FetchRequest) -> Result<String, String> + Send + Sync>;
pub type ClockFn = Arc<dyn Fn() -> DateTime<FixedOffset> + Send + Sync>;

/// 붙여넣는 공지 최대 길이(글자 수).
const MAX_PASTE_CHARS: usize = 20_000;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub llm: LlmConfig,
    pub sources: SourceConfig,
    pub app_password: Option<String>,
    pub version: String,
}

fn env_opt(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

impl AppConfig {
    pub fn from_env() -> Self {
        AppConfig {
            llm: LlmConfig {
                api_key: env_opt("FACTCHAT_API_KEY"),
                base_url: env_opt("LLM_BASE_URL")
                    .unwrap_or_else(|| "https://factchat-cloud.mindlogic.ai/v1/gateway".into()),
                model: env_opt("LLM_MODEL").unwrap_or_else(|| "gpt-4o-mini".into()),
            },
            sources: SourceConfig {
                canvas_base: env_opt("CANVAS_BASE_URL")
                    .or_else(|| Some("https://e-campus.khu.ac.kr".into())),
                canvas_token: env_opt("CANVAS_TOKEN"),
                ics_url: env_opt("CANVAS_ICS_URL"),
            },
            app_password: env_opt("APP_PASSWORD"),
            version: env_opt("APP_VERSION").unwrap_or_else(|| "dev".into()),
        }
    }

    pub fn source_mode(&self) -> Mode {
        let has = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.trim().is_empty());
        if has(&self.sources.canvas_base) && has(&self.sources.canvas_token) {
            Mode::Canvas
        } else if has(&self.sources.ics_url) {
            Mode::Ics
        } else {
            Mode::Manual
        }
    }
}

pub struct Deps {
    pub llm: LlmFn,
    pub fetch: FetchFn,
    pub clock: ClockFn,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncReport {
    pub at: String,
    pub mode: String,
    pub items: usize,
    pub new_announcements: usize,
    pub errors: Vec<String>,
}

pub struct AppState {
    cfg: AppConfig,
    db: Mutex<Db>,
    metrics: Arc<Metrics>,
    deps: Deps,
}

impl AppState {
    fn db(&self) -> std::sync::MutexGuard<'_, Db> {
        // 다른 요청이 패닉해도 DB는 계속 쓸 수 있게 한다.
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save_metrics(&self) {
        if let Ok(s) = serde_json::to_string(&self.metrics.snapshot()) {
            let _ = self.db().kv_set("metrics", &s);
        }
    }

    fn last_sync(&self) -> Option<SyncReport> {
        self.db()
            .kv_get("last_sync")
            .and_then(|s| serde_json::from_str(&s).ok())
    }

    /// 처음 보는 공지면 추출해서 저장한다. 처리했으면 true.
    fn process_announcement(&self, ann: &Announcement) -> bool {
        if self.db().has_announcement(&ann.key) {
            return false;
        }
        let llm = self.deps.llm.clone();
        let extractor = Extractor::new(
            self.cfg.llm.clone(),
            move |r: &LlmRequest| llm(r),
            self.metrics.clone(),
        );
        let out = extractor.extract(ann);
        if let Err(e) =
            self.db()
                .save_announcement(ann, out.method.as_str(), out.discarded.len(), &out.items)
        {
            eprintln!("공지 저장 실패: {e}");
            return false;
        }
        self.save_metrics();
        true
    }

    /// 대시보드에 보일 최종 목록.
    fn current_items(&self, now: DateTime<FixedOffset>) -> Vec<Item> {
        let db = self.db();
        let hidden = db.hidden_keys();
        let done = db.done_keys();
        let base = db.base_items();
        let extracted: Vec<Item> = db
            .extracted_items()
            .into_iter()
            .filter(|i| !hidden.contains(&i.key))
            .collect();
        drop(db);
        let mut items = merge(base, extracted);
        for it in &mut items {
            if done.contains(&it.key) {
                it.submitted = true;
            }
        }
        sort_items(items, now)
    }
}

pub fn open_state(cfg: AppConfig, db_path: &str, deps: Deps) -> Result<Arc<AppState>, String> {
    let db = Db::open(db_path).map_err(|e| format!("DB 열기 실패({db_path}): {e}"))?;
    let snapshot: MetricsSnapshot = db
        .kv_get("metrics")
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    Ok(Arc::new(AppState {
        cfg,
        db: Mutex::new(db),
        metrics: Arc::new(Metrics::from_snapshot(&snapshot)),
        deps,
    }))
}

/// Canvas/캘린더에서 새로 가져오고, 새 공지만 LLM으로 처리한다.
pub async fn sync_now(state: &Arc<AppState>) -> SyncReport {
    let st = state.clone();
    tokio::task::spawn_blocking(move || {
        let now = (st.deps.clock)();
        let fetch = st.deps.fetch.clone();
        let collected = collect(&st.cfg.sources, now, &move |r: &FetchRequest| fetch(r));

        // 전부 실패했으면 이전 목록을 지우지 않는다.
        if collected.mode != Mode::Manual
            && (!collected.items.is_empty() || collected.errors.is_empty())
            && let Err(e) = st.db().replace_base_items(&collected.items)
        {
            eprintln!("일정 저장 실패: {e}");
        }
        let new_announcements = collected
            .announcements
            .iter()
            .filter(|a| st.process_announcement(a))
            .count();

        let report = SyncReport {
            at: now.format("%Y-%m-%d %H:%M").to_string(),
            mode: collected.mode.as_str().to_string(),
            items: collected.items.len(),
            new_announcements,
            errors: collected.errors,
        };
        if let Ok(s) = serde_json::to_string(&report) {
            let _ = st.db().kv_set("last_sync", &s);
        }
        for e in &report.errors {
            eprintln!("sync: {e}");
        }
        report
    })
    .await
    .unwrap_or_default()
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(dashboard))
        .route("/health", get(health))
        .route("/ops", get(ops))
        .route("/announcements", post(paste_announcement))
        .route("/sync", post(sync_handler))
        .route("/items/done", post(mark_done))
        .route("/items/undone", post(mark_undone))
        .route("/items/hide", post(hide_item))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

// ---------- 보안: 비밀번호 + 교차 사이트 POST 차단 ----------

fn password_ok(headers: &HeaderMap, expected: &str) -> bool {
    let Some(v) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let Some(b64) = v.strip_prefix("Basic ") else {
        return false;
    };
    let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) else {
        return false;
    };
    let Ok(s) = String::from_utf8(raw) else {
        return false;
    };
    let Some((_, pw)) = s.split_once(':') else {
        return false;
    };
    constant_time_eq(pw.as_bytes(), expected.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn cross_site(headers: &HeaderMap) -> bool {
    if headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) == Some("cross-site") {
        return true;
    }
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let origin_host = origin.split("://").nth(1).unwrap_or(origin);
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    origin_host != host
}

async fn guard(State(st): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    if req.uri().path() == "/health" {
        return next.run(req).await;
    }
    if let Some(pw) = st.cfg.app_password.as_deref()
        && !password_ok(req.headers(), pw)
    {
        return (
            StatusCode::UNAUTHORIZED,
            [(
                header::WWW_AUTHENTICATE,
                "Basic realm=\"dueboard\", charset=\"UTF-8\"",
            )],
            "비밀번호가 필요합니다",
        )
            .into_response();
    }
    if req.method() == HttpMethod::POST && cross_site(req.headers()) {
        return (
            StatusCode::FORBIDDEN,
            "다른 사이트에서 보낸 요청은 받지 않습니다",
        )
            .into_response();
    }
    next.run(req).await
}

// ---------- 핸들러 ----------

async fn health(State(st): State<Arc<AppState>>) -> Response {
    let db_ok = st.db().ping();
    let body = json!({
        "status": if db_ok { "ok" } else { "error" },
        "version": st.cfg.version,
        "db": if db_ok { "ok" } else { "error" },
        "llm": if st.cfg.llm.key().is_some() { "configured" } else { "no_key" },
        "source": st.cfg.source_mode().as_str(),
        "last_sync": st.last_sync().map(|s| s.at),
    });
    let code = if db_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (code, Json(body)).into_response()
}

async fn ops(State(st): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(json!({
        "metrics": st.metrics.snapshot(),
        "last_sync": st.last_sync(),
        "recent_announcements": st.db().recent_announcements(50),
    }))
}

#[derive(Deserialize)]
struct PasteForm {
    course: String,
    text: String,
}

/// 같은 공지를 두 번 붙여넣어도 같은 키가 나오게 하는 FNV-1a 해시.
fn fnv1a(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

async fn paste_announcement(State(st): State<Arc<AppState>>, Form(f): Form<PasteForm>) -> Response {
    let course = f.course.trim().chars().take(100).collect::<String>();
    let text = f.text.trim().to_string();
    if text.is_empty() {
        return Redirect::to("/").into_response();
    }
    if text.chars().count() > MAX_PASTE_CHARS {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            "공지가 너무 깁니다 (2만 자 이하)",
        )
            .into_response();
    }
    let course = if course.is_empty() {
        "기타".to_string()
    } else {
        course
    };
    let ann = Announcement {
        key: format!("paste:{:016x}", fnv1a(&format!("{course}\n{text}"))),
        course,
        posted_at: (st.deps.clock)(),
        text,
    };
    let s = st.clone();
    let _ = tokio::task::spawn_blocking(move || s.process_announcement(&ann)).await;
    Redirect::to("/").into_response()
}

async fn sync_handler(State(st): State<Arc<AppState>>) -> Redirect {
    sync_now(&st).await;
    Redirect::to("/")
}

#[derive(Deserialize)]
struct KeyForm {
    key: String,
}

/// 일정 키 최대 길이. 실제 키는 `canvas:123`, `paste:<16자리>:r0` 정도라 200자면 충분하다.
const MAX_KEY_CHARS: usize = 200;

fn key_ok(key: &str) -> bool {
    !key.is_empty() && key.chars().count() <= MAX_KEY_CHARS
}

fn bad_key() -> Response {
    (StatusCode::BAD_REQUEST, "잘못된 일정 키").into_response()
}

async fn mark_done(State(st): State<Arc<AppState>>, Form(f): Form<KeyForm>) -> Response {
    if !key_ok(&f.key) {
        return bad_key();
    }
    let _ = st.db().set_done(&f.key, true);
    Redirect::to("/").into_response()
}

async fn mark_undone(State(st): State<Arc<AppState>>, Form(f): Form<KeyForm>) -> Response {
    if !key_ok(&f.key) {
        return bad_key();
    }
    let _ = st.db().set_done(&f.key, false);
    Redirect::to("/").into_response()
}

async fn hide_item(State(st): State<Arc<AppState>>, Form(f): Form<KeyForm>) -> Response {
    if !key_ok(&f.key) {
        return bad_key();
    }
    let _ = st.db().hide(&f.key);
    Redirect::to("/").into_response()
}

// ---------- 화면 ----------

const WEEKDAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

fn fmt_due(d: DateTime<FixedOffset>) -> String {
    format!(
        "{}/{}({}) {}",
        d.month(),
        d.day(),
        WEEKDAYS[d.weekday().num_days_from_monday() as usize],
        d.format("%H:%M")
    )
}

fn fmt_left(due: DateTime<FixedOffset>, now: DateTime<FixedOffset>) -> String {
    let mins = (due - now).num_minutes();
    let (abs, suffix) = if mins < 0 {
        (-mins, "지남")
    } else {
        (mins, "남음")
    };
    if abs < 60 {
        format!("{abs}분 {suffix}")
    } else if abs < 24 * 60 {
        format!("{}시간 {suffix}", abs / 60)
    } else if abs < 72 * 60 {
        format!("{}일 {}시간 {suffix}", abs / (24 * 60), (abs / 60) % 24)
    } else {
        format!("{}일 {suffix}", abs / (24 * 60))
    }
}

fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Assignment => "과제",
        Kind::Exam => "시험",
        Kind::Extension => "연장",
        Kind::Other => "기타",
    }
}

fn render_item(out: &mut String, it: &Item, status: Status, now: DateTime<FixedOffset>) {
    let title = escape(&it.title);
    let title_html = match it.url.as_deref().and_then(safe_url) {
        Some(u) => format!(
            "<a href=\"{}\" target=\"_blank\" rel=\"noopener\">{title}</a>",
            escape(u)
        ),
        None => title,
    };
    let key = escape(&it.key);
    let extended = it
        .original_due
        .map(|o| format!(" · <span class=\"ext\">원래 {} → 연장</span>", fmt_due(o)))
        .unwrap_or_default();
    let src = match it.source {
        Source::Canvas => "canvas",
        Source::Ics => "ics",
        Source::Llm => "llm",
        Source::Regex => "regex",
    };
    let (toggle_action, toggle_label) = if status == Status::Done {
        ("/items/undone", "되돌리기")
    } else {
        ("/items/done", "완료")
    };
    let hide = if matches!(it.source, Source::Llm | Source::Regex) {
        format!(
            "<form method=\"post\" action=\"/items/hide\"><input type=\"hidden\" name=\"key\" value=\"{key}\">\
             <button class=\"ghost\" title=\"잘못 뽑힌 일정 숨기기\">숨기기</button></form>"
        )
    } else {
        String::new()
    };
    let _ = write!(
        out,
        "<li class=\"item {css}\">\
<div class=\"due\"><b>{due}</b><span>{left}</span></div>\
<div class=\"body\"><div class=\"course\">{course}</div><div class=\"title\">{title_html}</div>\
<div class=\"meta\"><span class=\"src src-{src}\">{srcl}</span> <span class=\"kind\">{kind}</span>{extended}</div></div>\
<div class=\"actions\"><form method=\"post\" action=\"{toggle_action}\"><input type=\"hidden\" name=\"key\" value=\"{key}\">\
<button>{toggle_label}</button></form>{hide}</div></li>",
        css = status.css(),
        due = fmt_due(it.due),
        left = if status == Status::Done {
            "완료".to_string()
        } else {
            fmt_left(it.due, now)
        },
        course = escape(&it.course),
        srcl = it.source.label(),
        kind = kind_label(it.kind),
    );
}

async fn dashboard(State(st): State<Arc<AppState>>) -> Html<String> {
    let now = (st.deps.clock)();
    let items = st.current_items(now);
    let metrics = st.metrics.snapshot();
    let last = st.last_sync();
    let recent = st.db().recent_announcements(8);
    let courses: BTreeSet<String> = items.iter().map(|i| i.course.clone()).collect();

    let mut body = String::new();
    let groups = [
        Status::Overdue,
        Status::Urgent,
        Status::Soon,
        Status::Upcoming,
        Status::Done,
    ];
    let mut any = false;
    for g in groups {
        let in_group: Vec<&Item> = items
            .iter()
            .filter(|i| classify(i.due, now, i.submitted) == g)
            .collect();
        if in_group.is_empty() {
            continue;
        }
        any = true;
        let mut list = String::new();
        for it in &in_group {
            render_item(&mut list, it, g, now);
        }
        if g == Status::Done {
            let _ = write!(
                body,
                "<details><summary>{} ({})</summary><ul>{list}</ul></details>",
                g.label(),
                in_group.len()
            );
        } else {
            let _ = write!(
                body,
                "<h2 class=\"h-{}\">{} <small>{}</small></h2><ul>{list}</ul>",
                g.css(),
                g.label(),
                in_group.len()
            );
        }
    }
    if !any {
        body.push_str("<p class=\"empty\">아직 일정이 없어요. 아래에 공지를 붙여넣거나 동기화를 눌러보세요.</p>");
    }

    let course_options: String = courses
        .iter()
        .map(|c| format!("<option value=\"{}\">", escape(c)))
        .collect();

    let sync_info = match &last {
        Some(s) => {
            let errs: String = s
                .errors
                .iter()
                .map(|e| format!("<li>{}</li>", escape(e)))
                .collect();
            format!(
                "마지막 동기화 {} · {} · 일정 {}개 · 새 공지 {}개{}",
                escape(&s.at),
                escape(&s.mode),
                s.items,
                s.new_announcements,
                if errs.is_empty() {
                    String::new()
                } else {
                    format!("<ul class=\"errors\">{errs}</ul>")
                }
            )
        }
        None => "아직 동기화하지 않음".into(),
    };
    let discarded: String = if metrics.discarded.is_empty() {
        "없음".into()
    } else {
        metrics
            .discarded
            .iter()
            .map(|(k, v)| format!("{} {v}", escape(k)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let recent_rows: String = recent
        .iter()
        .map(|r| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(&r.course),
                escape(&r.preview),
                escape(&r.method),
                r.items,
                r.discarded
            )
        })
        .collect();

    Html(format!(
        r#"<!doctype html><html lang="ko"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>dueboard · 마감 대시보드</title><style>{CSS}</style></head><body>
<header><h1>dueboard</h1><p>지금 {now} · 출처 {mode} · LLM {llm}</p>
<form method="post" action="/sync"><button>지금 동기화</button></form></header>
<main>{body}</main>
<section class="panel"><h3>공지 붙여넣기</h3>
<form method="post" action="/announcements">
<input name="course" list="courses" placeholder="과목명" required maxlength="100"><datalist id="courses">{course_options}</datalist>
<textarea name="text" rows="6" placeholder="카톡·메일·LearningX 공지를 그대로 붙여넣기" required></textarea>
<button>일정 뽑기</button></form></section>
<section class="panel small"><h3>상태</h3><p>{sync_info}</p>
<p>LLM 호출 {calls} · 실패 {fails} · 재시도 {retries} · 대체 동작 {fallbacks} · LLM 일정 {from_llm} · 규칙 일정 {from_fb}</p>
<p>버린 항목: {discarded}</p>
<table><tr><th>과목</th><th>공지</th><th>처리</th><th>일정</th><th>버림</th></tr>{recent_rows}</table>
<p><a href="/ops">/ops</a> · <a href="/health">/health</a> · v{version}</p></section>
</body></html>"#,
        now = fmt_due(now),
        mode = st.cfg.source_mode().as_str(),
        llm = if st.cfg.llm.key().is_some() {
            "켜짐"
        } else {
            "꺼짐(규칙 기반)"
        },
        calls = metrics.llm_calls,
        fails = metrics.llm_failures,
        retries = metrics.llm_retries,
        fallbacks = metrics.fallbacks,
        from_llm = metrics.items_from_llm,
        from_fb = metrics.items_from_fallback,
        version = escape(&st.cfg.version),
    ))
}

const CSS: &str = r#"
:root{--bg:#f6f7f9;--card:#fff;--ink:#1d2330;--mute:#6b7280;--line:#e5e7eb;--red:#d93025;--orange:#e8710a;--yellow:#b08800;--blue:#1a73e8;--green:#188038}
@media (prefers-color-scheme:dark){:root{--bg:#111418;--card:#1b1f24;--ink:#e6e8eb;--mute:#9aa1ab;--line:#2a2f36}}
*{box-sizing:border-box}body{margin:0;font:15px/1.5 -apple-system,"Apple SD Gothic Neo","Noto Sans KR",sans-serif;background:var(--bg);color:var(--ink)}
header{display:flex;flex-wrap:wrap;align-items:center;gap:12px;padding:16px 20px;border-bottom:1px solid var(--line)}
header h1{margin:0;font-size:20px}header p{margin:0;color:var(--mute);flex:1}
main,.panel{max-width:860px;margin:0 auto;padding:8px 20px}
h2{font-size:16px;margin:20px 0 8px}h2 small{color:var(--mute);font-weight:400}
.h-overdue{color:var(--red)}.h-urgent{color:var(--orange)}.h-soon{color:var(--yellow)}
ul{list-style:none;margin:0;padding:0}
.item{display:flex;gap:14px;align-items:center;background:var(--card);border:1px solid var(--line);border-left:5px solid var(--blue);border-radius:10px;padding:10px 12px;margin:6px 0}
.item.overdue{border-left-color:var(--red)}.item.urgent{border-left-color:var(--orange)}.item.soon{border-left-color:var(--yellow)}.item.done{border-left-color:var(--green);opacity:.6}
.due{min-width:118px;display:flex;flex-direction:column}.due span{color:var(--mute);font-size:13px}
.body{flex:1;min-width:0}.course{font-size:12px;color:var(--mute)}.title{font-weight:600;overflow-wrap:anywhere}.title a{color:inherit}
.meta{font-size:12px;color:var(--mute)}.src{padding:1px 6px;border-radius:6px;background:var(--line)}.ext{color:var(--orange)}
.actions{display:flex;gap:6px}button{font:inherit;padding:6px 12px;border-radius:8px;border:1px solid var(--line);background:var(--card);color:var(--ink);cursor:pointer}
button.ghost{color:var(--mute)}details{margin:16px 0}summary{cursor:pointer;color:var(--mute)}
.panel{margin-top:16px}.panel h3{font-size:15px;margin:8px 0}.panel form{display:flex;flex-direction:column;gap:8px}
input,textarea{font:inherit;padding:8px;border-radius:8px;border:1px solid var(--line);background:var(--card);color:var(--ink)}
.small{font-size:13px;color:var(--mute)}table{border-collapse:collapse;width:100%}td,th{border-bottom:1px solid var(--line);padding:4px;text-align:left}
.errors{color:var(--red)}.empty{color:var(--mute);padding:24px 0}
@media (max-width:560px){.item{flex-wrap:wrap}.due{min-width:0;flex-direction:row;gap:8px}}
"#;
