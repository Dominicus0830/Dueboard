mod common;
use common::at;
use dueboard::domain::{Announcement, Kind, Source};
use dueboard::fallback::extract;

fn ann_at(text: &str, posted: chrono::DateTime<chrono::FixedOffset>) -> Announcement {
    Announcement {
        key: "a".into(),
        course: "확률".into(),
        posted_at: posted,
        text: text.into(),
    }
}
fn ann(text: &str) -> Announcement {
    ann_at(text, at(2026, 12, 1, 9, 0))
}

#[test]
fn korean_month_day_with_pm_hour() {
    let items = extract(&ann("기말고사는 12월 14일 오후 3시에 봅니다."));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].due, at(2026, 12, 14, 15, 0));
    assert_eq!(items[0].kind, Kind::Exam);
    assert_eq!(items[0].source, Source::Regex);
    assert_eq!(items[0].course, "확률");
}

#[test]
fn slash_date_without_time_defaults_to_2359() {
    let items = extract(&ann("과제 5는 12/12 까지 제출"));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].due, at(2026, 12, 12, 23, 59));
    assert_eq!(items[0].kind, Kind::Assignment);
}

#[test]
fn iso_date_with_24h_time() {
    let items = extract(&ann("보고서 마감: 2026-12-20 18:00"));
    assert_eq!(items[0].due, at(2026, 12, 20, 18, 0));
}

#[test]
fn am_hour_with_minutes() {
    let items = extract(&ann("퀴즈 12월 9일 오전 9시 30분"));
    assert_eq!(items[0].due, at(2026, 12, 9, 9, 30));
}

#[test]
fn date_more_than_30_days_before_posting_rolls_to_next_year() {
    let items = extract(&ann_at("재시험은 1월 5일입니다", at(2026, 12, 20, 9, 0)));
    assert_eq!(items[0].due, at(2027, 1, 5, 23, 59));
}

#[test]
fn recent_past_date_keeps_current_year() {
    // 공지일보다 조금 전 날짜(예: 지난 과제 언급)는 올해 그대로
    let items = extract(&ann_at("11/25 과제는 채점 완료", at(2026, 12, 1, 9, 0)));
    assert_eq!(items[0].due, at(2026, 11, 25, 23, 59));
}

#[test]
fn extension_wording_is_detected() {
    let items = extract(&ann("과제 3 마감을 12월 18일로 연장합니다."));
    assert_eq!(items[0].kind, Kind::Extension);
}

#[test]
fn invalid_calendar_date_is_ignored() {
    assert!(extract(&ann("2월 30일에 봅시다")).is_empty());
}

#[test]
fn text_without_dates_gives_nothing() {
    assert!(extract(&ann("이번 주는 휴강입니다.")).is_empty());
}

#[test]
fn each_line_with_a_date_becomes_an_item_titled_by_that_line() {
    let items = extract(&ann(
        "공지입니다\n- 과제 4: 12/10\n- 기말: 12월 16일 오전 10시\n감사합니다",
    ));
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].title, "과제 4: 12/10");
    assert_eq!(items[1].title, "기말: 12월 16일 오전 10시");
    assert_eq!(items[1].due, at(2026, 12, 16, 10, 0));
    assert_ne!(items[0].key, items[1].key);
}

#[test]
fn long_lines_are_trimmed_for_title() {
    let line = format!("{} 12/10", "가".repeat(100));
    let items = extract(&ann(&line));
    assert!(items[0].title.chars().count() <= 40);
}
