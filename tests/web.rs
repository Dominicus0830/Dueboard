mod common;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::at;
use dueboard::app::{AppConfig, Deps, open_state, router, sync_now};
use dueboard::llm::{LlmConfig, LlmRequest};
use dueboard::sources::{FetchRequest, SourceConfig};
use http_body_util::BodyExt;
use tower::ServiceExt;

const GOOD: &str = r#"{"items":[{"title":"기말고사","date":"2026-12-14","time":"15:00","kind":"exam","evidence":"기말고사는 12월 14일 오후 3시"}]}"#;

fn wrap(content: &str) -> String {
    serde_json::json!({"choices": [{"message": {"content": content}}]}).to_string()
}

fn config(key: Option<&str>, password: Option<&str>, sources: SourceConfig) -> AppConfig {
    AppConfig {
        llm: LlmConfig {
            api_key: key.map(String::from),
            base_url: "https://llm.test/v1".into(),
            model: "m".into(),
        },
        sources,
        app_password: password.map(String::from),
        version: "test-sha".into(),
    }
}

struct Harness {
    app: Router,
    llm_calls: Arc<AtomicUsize>,
    state: Arc<dueboard::app::AppState>,
}

fn harness_at(
    db: &str,
    key: Option<&str>,
    password: Option<&str>,
    sources: SourceConfig,
    fetch_reply: fn(&FetchRequest) -> Result<String, String>,
) -> Harness {
    let llm_calls = Arc::new(AtomicUsize::new(0));
    let c = llm_calls.clone();
    let deps = Deps {
        llm: Arc::new(move |_req: &LlmRequest| {
            c.fetch_add(1, Ordering::SeqCst);
            Ok(wrap(GOOD))
        }),
        fetch: Arc::new(fetch_reply),
        clock: Arc::new(|| at(2026, 12, 10, 9, 0)),
    };
    let state = open_state(config(key, password, sources), db, deps).expect("state");
    Harness {
        app: router(state.clone()),
        llm_calls,
        state,
    }
}

fn no_fetch(_: &FetchRequest) -> Result<String, String> {
    Err("offline".into())
}

fn harness(key: Option<&str>, password: Option<&str>) -> Harness {
    harness_at(":memory:", key, password, SourceConfig::default(), no_fetch)
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, String) {
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).unwrap()
}

fn post_form(path: &str, form: &str) -> Request<Body> {
    Request::post(path)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form.to_string()))
        .unwrap()
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[tokio::test]
async fn health_reports_version_db_and_llm_without_auth() {
    let h = harness(None, Some("pw"));
    let (status, body) = send(&h.app, get("/health")).await;
    assert_eq!(status, StatusCode::OK);
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["status"], "ok");
    assert_eq!(v["version"], "test-sha");
    assert_eq!(v["db"], "ok");
    assert_eq!(v["llm"], "no_key");
    assert_eq!(v["source"], "manual_only");
}

#[tokio::test]
async fn dashboard_requires_password_when_set() {
    let h = harness(None, Some("pw"));
    let (status, _) = send(&h.app, get("/")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // "me:pw" base64
    let req = Request::get("/")
        .header(header::AUTHORIZATION, "Basic bWU6cHc=")
        .body(Body::empty())
        .unwrap();
    let (status, _) = send(&h.app, req).await;
    assert_eq!(status, StatusCode::OK);

    // "me:no" base64
    let req = Request::get("/")
        .header(header::AUTHORIZATION, "Basic bWU6bm8=")
        .body(Body::empty())
        .unwrap();
    let (status, _) = send(&h.app, req).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn pasted_announcement_is_extracted_by_llm_and_shown() {
    let h = harness(Some("k"), None);
    let form = format!(
        "course={}&text={}",
        enc("미분방정식"),
        enc("기말고사는 12월 14일 오후 3시에 봅니다.")
    );
    let (status, _) = send(&h.app, post_form("/announcements", &form)).await;
    assert!(status.is_redirection() || status.is_success(), "{status}");

    let (_, page) = send(&h.app, get("/")).await;
    assert!(page.contains("기말고사"));
    assert!(page.contains("공지(LLM)"));
    assert!(page.contains("미분방정식"));
    assert_eq!(h.llm_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn same_announcement_pasted_twice_calls_llm_once() {
    let h = harness(Some("k"), None);
    let form = format!(
        "course={}&text={}",
        enc("미분방정식"),
        enc("기말고사는 12월 14일 오후 3시에 봅니다.")
    );
    send(&h.app, post_form("/announcements", &form)).await;
    send(&h.app, post_form("/announcements", &form)).await;
    assert_eq!(h.llm_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn without_key_the_regex_fallback_still_works() {
    let h = harness(None, None);
    let form = format!(
        "course={}&text={}",
        enc("확률"),
        enc("과제 5는 12/12 까지 제출")
    );
    send(&h.app, post_form("/announcements", &form)).await;
    let (_, page) = send(&h.app, get("/")).await;
    assert!(page.contains("공지(규칙)"));
    assert!(page.contains("과제 5는 12/12"));
    assert_eq!(h.llm_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn script_in_announcement_is_escaped_on_the_page() {
    let h = harness(None, None);
    let form = format!(
        "course={}&text={}",
        enc("확률"),
        enc("<script>alert(1)</script> 과제 12/12")
    );
    send(&h.app, post_form("/announcements", &form)).await;
    let (_, page) = send(&h.app, get("/")).await;
    assert!(!page.contains("<script>alert(1)"));
    assert!(page.contains("&lt;script&gt;"));
}

#[tokio::test]
async fn cross_site_form_post_is_rejected() {
    let h = harness(None, None);
    let req = Request::post("/announcements")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::HOST, "due.example.com")
        .header(header::ORIGIN, "https://evil.example")
        .body(Body::from("course=a&text=12%2F12"))
        .unwrap();
    let (status, _) = send(&h.app, req).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn marking_done_moves_item_to_done() {
    let h = harness(None, None);
    let form = format!(
        "course={}&text={}",
        enc("확률"),
        enc("과제 5는 12/12 까지 제출")
    );
    send(&h.app, post_form("/announcements", &form)).await;
    let (_, page) = send(&h.app, get("/")).await;
    assert!(!page.contains("class=\"item done\""));
    let key = page
        .split("name=\"key\" value=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_string();
    send(
        &h.app,
        post_form("/items/done", &format!("key={}", enc(&key))),
    )
    .await;
    let (_, page) = send(&h.app, get("/")).await;
    assert!(page.contains("class=\"item done\""));
}

#[tokio::test]
async fn data_survives_a_restart_with_the_same_db_file() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("due.db");
    let db = db.to_str().unwrap();
    {
        let h = harness_at(db, None, None, SourceConfig::default(), no_fetch);
        let form = format!(
            "course={}&text={}",
            enc("확률"),
            enc("과제 5는 12/12 까지 제출")
        );
        send(&h.app, post_form("/announcements", &form)).await;
    }
    let h = harness_at(db, None, None, SourceConfig::default(), no_fetch);
    let (_, page) = send(&h.app, get("/")).await;
    assert!(page.contains("과제 5는 12/12"));
}

fn canvas_fetch(req: &FetchRequest) -> Result<String, String> {
    if req.url.contains("/assignments") {
        Ok(r#"[{"id":10,"name":"과제 5","due_at":"2026-12-12T14:59:00Z"}]"#.into())
    } else if req.url.contains("/announcements") {
        Ok(r#"[{"id":7,"title":"기말","message":"<p>기말고사는 12월 14일 오후 3시</p>","posted_at":"2026-12-01T00:00:00Z","context_code":"course_1"}]"#.into())
    } else if req.url.contains("/courses") {
        Ok(r#"[{"id":1,"name":"미분방정식"}]"#.into())
    } else {
        Err("?".into())
    }
}

#[tokio::test]
async fn sync_pulls_canvas_and_extracts_each_announcement_once() {
    let sources = SourceConfig {
        canvas_base: Some("https://e.test".into()),
        canvas_token: Some("t".into()),
        ics_url: None,
    };
    let h = harness_at(":memory:", Some("k"), None, sources, canvas_fetch);
    sync_now(&h.state).await;
    sync_now(&h.state).await;
    assert_eq!(h.llm_calls.load(Ordering::SeqCst), 1);
    let (_, page) = send(&h.app, get("/")).await;
    assert!(page.contains("과제 5"));
    assert!(page.contains("기말고사"));
    let (_, health) = send(&h.app, get("/health")).await;
    assert!(health.contains("canvas_api"));
}

// 리뷰 지적(보안): /items/done·/items/hide의 key 길이 제한이 없어 거대한 key가 DB에 영구 저장됨.
#[tokio::test]
async fn oversized_item_key_is_rejected_and_not_stored() {
    let h = harness(None, None);
    let huge = "a".repeat(10_000);
    for path in ["/items/hide", "/items/done"] {
        let (status, _) = send(&h.app, post_form(path, &format!("key={huge}"))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
    }
    let (_, ops) = send(&h.app, get("/ops")).await;
    assert!(!ops.contains(&huge));
}
