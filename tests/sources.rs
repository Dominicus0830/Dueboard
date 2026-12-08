#![allow(clippy::type_complexity)]
mod common;
use std::sync::{Arc, Mutex};

use common::at;
use dueboard::domain::Source;
use dueboard::sources::{FetchRequest, Mode, SourceConfig, collect};

const BASE: &str = "https://e.khu.test";

fn canvas_cfg(ics: Option<&str>) -> SourceConfig {
    SourceConfig {
        canvas_base: Some(BASE.into()),
        canvas_token: Some("TOKEN123".into()),
        ics_url: ics.map(String::from),
    }
}

const COURSES: &str = r#"[{"id":1,"name":"미분방정식"},{"id":2,"name":"확률"}]"#;
const A1: &str = r#"[{"id":10,"name":"과제 5","due_at":"2026-12-12T14:59:00Z"}]"#;
const A2: &str = r#"[{"id":20,"name":"HW 3","due_at":"2026-12-15T14:59:00Z"}]"#;
const ANNS: &str = r#"[{"id":5,"title":"기말","message":"<p>12월 14일 시험</p>","posted_at":"2026-12-01T00:00:00Z","context_code":"course_1"}]"#;
const ICS: &str = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20261212T145900Z\nSUMMARY:과제 5 [미분방정식]\nUID:event-assignment-10\nEND:VEVENT\nEND:VCALENDAR\n";

/// URL 경로로 답을 고르는 가짜 fetch. 받은 요청을 기록한다.
fn fake(
    routes: Vec<(&'static str, Result<&'static str, &'static str>)>,
) -> (
    Arc<Mutex<Vec<FetchRequest>>>,
    impl Fn(&FetchRequest) -> Result<String, String>,
) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = seen.clone();
    let f = move |req: &FetchRequest| {
        s.lock().unwrap().push(req.clone());
        for (needle, reply) in &routes {
            if req.url.contains(needle) {
                return reply.map(String::from).map_err(String::from);
            }
        }
        Err(format!("unexpected url {}", req.url))
    };
    (seen, f)
}

#[test]
fn canvas_mode_collects_all_courses_and_announcements() {
    let (seen, f) = fake(vec![
        ("/courses/1/assignments", Ok(A1)),
        ("/courses/2/assignments", Ok(A2)),
        ("/api/v1/courses?", Ok(COURSES)),
        ("/api/v1/announcements", Ok(ANNS)),
    ]);
    let out = collect(&canvas_cfg(None), at(2026, 12, 8, 10, 0), &f);
    assert_eq!(out.mode, Mode::Canvas);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let keys: Vec<_> = out.items.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, vec!["canvas:10", "canvas:20"]);
    assert_eq!(out.items[1].course, "확률");
    assert_eq!(out.announcements.len(), 1);
    assert_eq!(out.announcements[0].course, "미분방정식");

    let reqs = seen.lock().unwrap();
    let ann_req = reqs
        .iter()
        .find(|r| r.url.contains("announcements"))
        .unwrap();
    assert!(ann_req.url.contains("context_codes[]=course_1"));
    assert!(ann_req.url.contains("context_codes[]=course_2"));
    assert!(ann_req.url.contains("start_date=2026-11-08"));
    for r in reqs.iter() {
        assert!(
            !r.url.contains("TOKEN123"),
            "token leaked into url {}",
            r.url
        );
        assert_eq!(r.token.as_deref(), Some("TOKEN123"));
    }
}

#[test]
fn one_failing_course_does_not_hide_the_others() {
    let (_, f) = fake(vec![
        ("/courses/1/assignments", Err("HTTP 500")),
        ("/courses/2/assignments", Ok(A2)),
        ("/api/v1/courses?", Ok(COURSES)),
        ("/api/v1/announcements", Ok("[]")),
    ]);
    let out = collect(&canvas_cfg(None), at(2026, 12, 8, 10, 0), &f);
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].key, "canvas:20");
    assert_eq!(out.errors.len(), 1);
    assert!(out.errors[0].contains("미분방정식"));
}

#[test]
fn canvas_failure_falls_back_to_calendar_feed() {
    let (_, f) = fake(vec![
        ("/api/v1/courses?", Err("HTTP 401")),
        ("/feeds/calendars/", Ok(ICS)),
    ]);
    let cfg = canvas_cfg(Some("https://e.khu.test/feeds/calendars/user_SECRET.ics"));
    let out = collect(&cfg, at(2026, 12, 8, 10, 0), &f);
    assert_eq!(out.mode, Mode::Ics);
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].source, Source::Ics);
    assert_eq!(out.errors.len(), 1);
}

#[test]
fn ics_only_config_sends_no_token() {
    let (seen, f) = fake(vec![("/feeds/calendars/", Ok(ICS))]);
    let cfg = SourceConfig {
        canvas_base: None,
        canvas_token: None,
        ics_url: Some("https://e.khu.test/feeds/calendars/user_SECRET.ics".into()),
    };
    let out = collect(&cfg, at(2026, 12, 8, 10, 0), &f);
    assert_eq!(out.mode, Mode::Ics);
    assert_eq!(out.items.len(), 1);
    assert_eq!(seen.lock().unwrap()[0].token, None);
}

#[test]
fn errors_never_contain_secrets() {
    let (_, f) = fake(vec![(
        "/feeds/calendars/",
        Err("connect failed: https://e.khu.test/feeds/calendars/user_SECRET.ics"),
    )]);
    let cfg = SourceConfig {
        canvas_base: None,
        canvas_token: None,
        ics_url: Some("https://e.khu.test/feeds/calendars/user_SECRET.ics".into()),
    };
    let out = collect(&cfg, at(2026, 12, 8, 10, 0), &f);
    assert!(!out.errors.is_empty());
    for e in &out.errors {
        assert!(!e.contains("SECRET"), "{e}");
    }
}

#[test]
fn non_calendar_reply_is_reported() {
    let (_, f) = fake(vec![("/feeds/calendars/", Ok("<html>로그인</html>"))]);
    let cfg = SourceConfig {
        canvas_base: None,
        canvas_token: None,
        ics_url: Some("https://e.khu.test/feeds/calendars/u.ics".into()),
    };
    let out = collect(&cfg, at(2026, 12, 8, 10, 0), &f);
    assert!(out.items.is_empty());
    assert_eq!(out.errors.len(), 1);
}

#[test]
fn nothing_configured_means_manual_mode() {
    let (seen, f) = fake(vec![]);
    let cfg = SourceConfig {
        canvas_base: None,
        canvas_token: None,
        ics_url: None,
    };
    let out = collect(&cfg, at(2026, 12, 8, 10, 0), &f);
    assert_eq!(out.mode, Mode::Manual);
    assert!(out.items.is_empty() && out.errors.is_empty());
    assert!(seen.lock().unwrap().is_empty());
}
