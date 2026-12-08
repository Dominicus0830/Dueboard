#![allow(clippy::type_complexity)]
mod common;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::at;
use dueboard::domain::{Announcement, Source};
use dueboard::llm::{
    Extractor, FallbackReason, LlmConfig, LlmRequest, Method, Metrics, parse_reply,
};

const TEXT: &str = "기말고사는 12월 14일 오후 3시에 봅니다.";

fn ann() -> Announcement {
    Announcement {
        key: "a1".into(),
        course: "미분방정식".into(),
        posted_at: at(2026, 12, 1, 9, 0),
        text: TEXT.into(),
    }
}

fn cfg(key: Option<&str>) -> LlmConfig {
    LlmConfig {
        api_key: key.map(String::from),
        base_url: "https://llm.test/v1".into(),
        model: "test-model".into(),
    }
}

/// OpenAI 호환 응답 형태로 감싼다.
fn wrap(content: &str) -> String {
    serde_json::json!({"choices": [{"message": {"role": "assistant", "content": content}}]})
        .to_string()
}

const GOOD: &str = r#"{"items":[{"title":"기말고사","date":"2026-12-14","time":"15:00","kind":"exam","evidence":"기말고사는 12월 14일 오후 3시에"}]}"#;

/// 미리 정한 답을 차례대로 돌려주는 가짜 전송 함수.
fn scripted(
    replies: Vec<Result<String, String>>,
) -> (
    Arc<AtomicUsize>,
    Arc<Mutex<Vec<LlmRequest>>>,
    impl Fn(&LlmRequest) -> Result<String, String> + Send + Sync + Clone + 'static,
) {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (c, s) = (calls.clone(), seen.clone());
    let f = move |req: &LlmRequest| {
        let i = c.fetch_add(1, Ordering::SeqCst);
        s.lock().unwrap().push(req.clone());
        replies
            .get(i)
            .cloned()
            .unwrap_or_else(|| Err("no more replies".into()))
    };
    (calls, seen, f)
}

#[test]
fn valid_reply_is_used_and_validated() {
    let (calls, _, f) = scripted(vec![Ok(wrap(GOOD))]);
    let m = Arc::new(Metrics::default());
    let out = Extractor::new(cfg(Some("k")), f, m.clone()).extract(&ann());
    assert_eq!(out.method, Method::Llm);
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].source, Source::Llm);
    assert_eq!(out.items[0].due, at(2026, 12, 14, 15, 0));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(m.snapshot().llm_calls, 1);
    assert_eq!(m.snapshot().items_from_llm, 1);
}

#[test]
fn non_json_reply_is_retried_exactly_once() {
    let (calls, _, f) = scripted(vec![
        Ok(wrap("죄송합니다, 일정을 찾을 수 없어요")),
        Ok(wrap(GOOD)),
    ]);
    let m = Arc::new(Metrics::default());
    let out = Extractor::new(cfg(Some("k")), f, m.clone()).extract(&ann());
    assert_eq!(out.method, Method::Llm);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let s = m.snapshot();
    assert_eq!((s.llm_calls, s.llm_failures, s.llm_retries), (2, 1, 1));
}

#[test]
fn two_failures_fall_back_to_regex_without_a_third_call() {
    let (calls, _, f) = scripted(vec![
        Ok("not json at all".into()),
        Err("timeout".into()),
        Ok(wrap(GOOD)),
    ]);
    let m = Arc::new(Metrics::default());
    let out = Extractor::new(cfg(Some("k")), f, m.clone()).extract(&ann());
    assert_eq!(out.method, Method::Fallback(FallbackReason::LlmFailed));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].source, Source::Regex);
    assert_eq!(out.items[0].due, at(2026, 12, 14, 15, 0));
    assert_eq!(m.snapshot().fallbacks, 1);
}

#[test]
fn missing_key_never_calls_the_llm() {
    let (calls, _, f) = scripted(vec![Ok(wrap(GOOD))]);
    let m = Arc::new(Metrics::default());
    for key in [None, Some(""), Some("   ")] {
        let out = Extractor::new(cfg(key), f.clone(), m.clone()).extract(&ann());
        assert_eq!(out.method, Method::Fallback(FallbackReason::NoKey));
        assert_eq!(out.items[0].source, Source::Regex);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(m.snapshot().llm_calls, 0);
}

#[test]
fn discarded_items_are_counted_by_reason() {
    let bad = r#"{"items":[
        {"title":"기말고사","date":"2026-12-14","kind":"exam","evidence":"기말고사는 12월 14일 오후 3시에"},
        {"title":"가짜","date":"2026-12-20","kind":"exam","evidence":"없는 문장"},
        {"title":"","date":"2026-12-14","kind":"exam","evidence":"기말고사는 12월 14일"}
    ]}"#;
    let (_, _, f) = scripted(vec![Ok(wrap(bad))]);
    let m = Arc::new(Metrics::default());
    let out = Extractor::new(cfg(Some("k")), f, m.clone()).extract(&ann());
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.discarded.len(), 2);
    let s = m.snapshot();
    assert_eq!(s.discarded.get("no_evidence"), Some(&1));
    assert_eq!(s.discarded.get("empty_title"), Some(&1));
}

#[test]
fn empty_item_list_is_a_valid_answer_not_a_failure() {
    let (calls, _, f) = scripted(vec![Ok(wrap(r#"{"items": []}"#))]);
    let m = Arc::new(Metrics::default());
    let out = Extractor::new(cfg(Some("k")), f, m.clone()).extract(&ann());
    assert_eq!(out.method, Method::Llm);
    assert!(out.items.is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(m.snapshot().fallbacks, 0);
}

#[test]
fn key_goes_only_in_the_auth_field_and_prompt_has_text_and_posted_date() {
    let (_, seen, f) = scripted(vec![Ok(wrap(GOOD))]);
    Extractor::new(cfg(Some("SECRET-KEY")), f, Arc::new(Metrics::default())).extract(&ann());
    let req = seen.lock().unwrap()[0].clone();
    assert_eq!(req.api_key, "SECRET-KEY");
    assert_eq!(req.url, "https://llm.test/v1/chat/completions");
    let body = req.body.to_string();
    assert!(!body.contains("SECRET-KEY"));
    assert!(body.contains("test-model"));
    assert!(body.contains("12월 14일"));
    assert!(body.contains("2026-12-01"));
}

#[test]
fn reply_parser_accepts_code_fences_and_bare_arrays() {
    let fenced = format!("```json\n{GOOD}\n```");
    assert_eq!(parse_reply(&wrap(&fenced)).unwrap().len(), 1);
    let bare = r#"[{"title":"t","date":"2026-12-14","evidence":"e"}]"#;
    assert_eq!(parse_reply(&wrap(bare)).unwrap().len(), 1);
    assert!(parse_reply("<html>502 Bad Gateway</html>").is_none());
    assert!(parse_reply(&wrap("그냥 문장")).is_none());
    assert!(parse_reply(&wrap(r#"{"items": "nope"}"#)).is_none());
}
