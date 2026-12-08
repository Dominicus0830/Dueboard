mod common;
use std::collections::HashMap;

use common::at;
use dueboard::canvas::{parse_announcements, parse_assignments, parse_courses, redact, strip_html};
use dueboard::domain::{Kind, Source};

#[test]
fn courses_without_name_or_restricted_are_skipped() {
    let json = r#"[
        {"id": 1, "name": "미분방정식(02)"},
        {"id": 2, "access_restricted_by_date": true},
        {"id": 3, "name": "확률과 랜덤변수"}
    ]"#;
    let courses = parse_courses(json).unwrap();
    assert_eq!(courses.len(), 2);
    assert_eq!(courses[0].id, 1);
    assert_eq!(courses[1].name, "확률과 랜덤변수");
}

#[test]
fn non_json_course_reply_is_an_error() {
    assert!(parse_courses("<html>login</html>").is_err());
}

#[test]
fn assignments_convert_due_to_kst_and_skip_missing_due() {
    let json = r#"[
        {"id": 10, "name": "과제 5", "due_at": "2026-12-12T14:59:00Z", "html_url": "https://e/a/10",
         "submission": {"workflow_state": "unsubmitted", "submitted_at": null}},
        {"id": 11, "name": "자유 과제", "due_at": null},
        {"id": 12, "name": "과제 4", "due_at": "2026-12-05T14:59:00Z",
         "submission": {"workflow_state": "graded", "submitted_at": "2026-12-04T10:00:00Z"}}
    ]"#;
    let items = parse_assignments(json, "미분방정식(02)").unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].key, "canvas:10");
    assert_eq!(items[0].due, at(2026, 12, 12, 23, 59));
    assert_eq!(items[0].course, "미분방정식(02)");
    assert_eq!(items[0].kind, Kind::Assignment);
    assert_eq!(items[0].source, Source::Canvas);
    assert!(!items[0].submitted);
    assert_eq!(items[0].url.as_deref(), Some("https://e/a/10"));
    assert!(items[1].submitted);
}

#[test]
fn submitted_at_alone_marks_submitted() {
    let json = r#"[{"id": 1, "name": "과제", "due_at": "2026-12-12T14:59:00Z",
                    "submission": {"workflow_state": "unsubmitted", "submitted_at": "2026-12-01T00:00:00Z"}}]"#;
    assert!(parse_assignments(json, "A").unwrap()[0].submitted);
}

#[test]
fn announcements_get_course_name_and_plain_text() {
    let json = r#"[{"id": 5, "title": "기말 안내", "posted_at": "2026-12-01T01:00:00Z",
                    "context_code": "course_1",
                    "message": "<p>기말고사는 <b>12월 14일</b>입니다.</p><p>장소: 101&amp;102호</p>"}]"#;
    let names = HashMap::from([(1u64, "미분방정식(02)".to_string())]);
    let anns = parse_announcements(json, &names).unwrap();
    assert_eq!(anns.len(), 1);
    assert_eq!(anns[0].key, "canvas-ann:5");
    assert_eq!(anns[0].course, "미분방정식(02)");
    assert_eq!(anns[0].posted_at, at(2026, 12, 1, 10, 0));
    assert_eq!(
        anns[0].text,
        "기말 안내\n기말고사는 12월 14일입니다.\n장소: 101&102호"
    );
}

#[test]
fn strip_html_turns_breaks_into_newlines_and_decodes_entities() {
    assert_eq!(strip_html("a<br>b<br/>c&nbsp;d &lt;x&gt;"), "a\nb\nc d <x>");
    assert_eq!(strip_html("<script>alert(1)</script>ok"), "ok");
}

#[test]
fn redact_hides_tokens_in_urls() {
    assert_eq!(
        redact("https://e.khu.ac.kr/api/v1/courses?access_token=SECRET&per_page=50"),
        "https://e.khu.ac.kr/api/v1/courses?access_token=***&per_page=50"
    );
    assert_eq!(
        redact("https://e.khu.ac.kr/feeds/calendars/user_AbCdSecret.ics"),
        "https://e.khu.ac.kr/feeds/calendars/***"
    );
}
