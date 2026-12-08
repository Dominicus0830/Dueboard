mod common;
use common::at;
use dueboard::domain::{Kind, Source};
use dueboard::ics::parse_ics;

const FEED: &str = "BEGIN:VCALENDAR\r
VERSION:2.0\r
BEGIN:VEVENT\r
DTSTART:20261212T145900Z\r
DTEND:20261212T145900Z\r
SUMMARY:과제 5 [미분방정식 (02)]\r
UID:event-assignment-12345\r
URL;VALUE=URI:https://e-campus.khu.ac.kr/courses/1/assignments/12345\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;VALUE=DATE:20261214\r
SUMMARY:기말고사\\, 공학관 [확률과 랜덤변수]\r
UID:event-calendar-event-77\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=Asia/Seoul:20261216T100000\r
SUMMARY:아주 긴 제목이 여러 줄로 접혀\r
  있는 과제 [객체지향프로그래밍]\r
UID:event-assignment-9\r
END:VEVENT\r
BEGIN:VEVENT\r
SUMMARY:날짜 없는 이벤트\r
UID:event-calendar-event-1\r
END:VEVENT\r
END:VCALENDAR\r
";

#[test]
fn utc_time_is_converted_to_kst_and_course_comes_from_brackets() {
    let items = parse_ics(FEED);
    let a = &items[0];
    assert_eq!(a.due, at(2026, 12, 12, 23, 59));
    assert_eq!(a.title, "과제 5");
    assert_eq!(a.course, "미분방정식 (02)");
    assert_eq!(a.key, "ics:event-assignment-12345");
    assert_eq!(a.kind, Kind::Assignment);
    assert_eq!(a.source, Source::Ics);
    assert_eq!(
        a.url.as_deref(),
        Some("https://e-campus.khu.ac.kr/courses/1/assignments/12345")
    );
}

#[test]
fn date_only_event_is_due_at_2359_and_escapes_are_removed() {
    let items = parse_ics(FEED);
    let b = &items[1];
    assert_eq!(b.due, at(2026, 12, 14, 23, 59));
    assert_eq!(b.title, "기말고사, 공학관");
    assert_eq!(b.course, "확률과 랜덤변수");
    assert_eq!(b.kind, Kind::Exam);
}

#[test]
fn folded_lines_are_joined_and_local_time_is_kst() {
    let items = parse_ics(FEED);
    let c = &items[2];
    assert_eq!(c.title, "아주 긴 제목이 여러 줄로 접혀 있는 과제");
    assert_eq!(c.course, "객체지향프로그래밍");
    assert_eq!(c.due, at(2026, 12, 16, 10, 0));
}

#[test]
fn event_without_start_is_skipped() {
    assert_eq!(parse_ics(FEED).len(), 3);
}

#[test]
fn summary_without_brackets_has_unknown_course() {
    let feed = "BEGIN:VEVENT\nDTSTART:20261212T145900Z\nSUMMARY:개인 일정\nUID:x\nEND:VEVENT\n";
    let items = parse_ics(feed);
    assert_eq!(items[0].course, "기타");
    assert_eq!(items[0].title, "개인 일정");
}

#[test]
fn garbage_input_gives_no_items() {
    assert!(parse_ics("<html>로그인이 필요합니다</html>").is_empty());
}
