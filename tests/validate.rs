mod common;
use common::at;
use dueboard::domain::{Announcement, Kind, Source};
use dueboard::validate::{RawItem, Reason, validate};

fn ann(text: &str) -> Announcement {
    Announcement {
        key: "ann1".into(),
        course: "미분방정식".into(),
        posted_at: at(2026, 12, 1, 10, 0),
        text: text.into(),
    }
}

fn raw(title: &str, date: &str, time: Option<&str>, kind: &str, evidence: &str) -> RawItem {
    RawItem {
        title: title.into(),
        date: date.into(),
        time: time.map(|t| t.into()),
        kind: Some(kind.into()),
        evidence: evidence.into(),
    }
}

const TEXT: &str = "안녕하세요. 기말고사는 12월 14일 오후 3시에 공학관 101호에서 봅니다.\n과제 5는 12/12 까지 제출하세요.";

#[test]
fn valid_item_is_accepted_with_time_and_kind() {
    let out = validate(
        &[raw(
            "기말고사",
            "2026-12-14",
            Some("15:00"),
            "exam",
            "기말고사는 12월 14일 오후 3시에",
        )],
        &ann(TEXT),
        Source::Llm,
    );
    assert!(out.discarded.is_empty(), "{:?}", out.discarded);
    assert_eq!(out.items.len(), 1);
    let it = &out.items[0];
    assert_eq!(it.title, "기말고사");
    assert_eq!(it.course, "미분방정식");
    assert_eq!(it.due, at(2026, 12, 14, 15, 0));
    assert_eq!(it.kind, Kind::Exam);
    assert_eq!(it.source, Source::Llm);
    assert_eq!(it.key, "ann1:0");
}

#[test]
fn missing_time_defaults_to_2359() {
    let out = validate(
        &[raw(
            "과제 5",
            "2026-12-12",
            None,
            "assignment",
            "과제 5는 12/12 까지 제출하세요.",
        )],
        &ann(TEXT),
        Source::Llm,
    );
    assert_eq!(out.items[0].due, at(2026, 12, 12, 23, 59));
}

#[test]
fn evidence_not_in_announcement_is_discarded_as_no_evidence() {
    let out = validate(
        &[raw(
            "기말고사",
            "2026-12-14",
            None,
            "exam",
            "기말고사는 12월 14일 온라인으로",
        )],
        &ann(TEXT),
        Source::Llm,
    );
    assert!(out.items.is_empty());
    assert_eq!(out.discarded, vec![(0, Reason::NoEvidence)]);
}

#[test]
fn evidence_too_short_is_no_evidence() {
    let out = validate(
        &[raw("과제", "2026-12-12", None, "assignment", "12")],
        &ann(TEXT),
        Source::Llm,
    );
    assert_eq!(out.discarded, vec![(0, Reason::NoEvidence)]);
}

#[test]
fn whitespace_differences_in_evidence_are_tolerated() {
    let out = validate(
        &[raw(
            "기말고사",
            "2026-12-14",
            None,
            "exam",
            "기말고사는   12월 14일\n오후 3시에",
        )],
        &ann(TEXT),
        Source::Llm,
    );
    assert_eq!(out.items.len(), 1, "{:?}", out.discarded);
}

#[test]
fn date_whose_day_is_not_in_evidence_is_discarded() {
    // LLM이 "다음 주 월요일" 같은 걸 마음대로 날짜로 바꾼 경우
    let text = "퀴즈는 다음 주 월요일 수업 시간에 봅니다.";
    let out = validate(
        &[raw(
            "퀴즈",
            "2026-12-07",
            None,
            "exam",
            "퀴즈는 다음 주 월요일 수업 시간에",
        )],
        &ann(text),
        Source::Llm,
    );
    assert_eq!(out.discarded, vec![(0, Reason::DateNotInEvidence)]);
}

#[test]
fn day_must_match_as_a_whole_number() {
    // 14일이라고 했는데 근거에는 "114호"만 있음
    let text = "시험 장소는 114호입니다.";
    let out = validate(
        &[raw(
            "시험",
            "2026-12-14",
            None,
            "exam",
            "시험 장소는 114호입니다.",
        )],
        &ann(text),
        Source::Llm,
    );
    assert_eq!(out.discarded, vec![(0, Reason::DateNotInEvidence)]);
}

#[test]
fn malformed_date_or_time_is_bad_date() {
    let out = validate(
        &[
            raw(
                "기말고사",
                "2026-13-14",
                None,
                "exam",
                "기말고사는 12월 14일 오후 3시에",
            ),
            raw(
                "기말고사",
                "2026-12-14",
                Some("25:00"),
                "exam",
                "기말고사는 12월 14일 오후 3시에",
            ),
        ],
        &ann(TEXT),
        Source::Llm,
    );
    assert_eq!(
        out.discarded,
        vec![(0, Reason::BadDate), (1, Reason::BadDate)]
    );
}

#[test]
fn empty_title_is_discarded() {
    let out = validate(
        &[raw(
            "   ",
            "2026-12-14",
            None,
            "exam",
            "기말고사는 12월 14일 오후 3시에",
        )],
        &ann(TEXT),
        Source::Llm,
    );
    assert_eq!(out.discarded, vec![(0, Reason::EmptyTitle)]);
}

#[test]
fn date_far_from_posted_date_is_out_of_range() {
    let out = validate(
        &[
            raw(
                "기말고사",
                "2028-12-14",
                None,
                "exam",
                "기말고사는 12월 14일 오후 3시에",
            ),
            raw(
                "기말고사",
                "2026-11-14",
                None,
                "exam",
                "기말고사는 12월 14일 오후 3시에",
            ),
        ],
        &ann(TEXT),
        Source::Llm,
    );
    assert_eq!(
        out.discarded,
        vec![(0, Reason::OutOfRange), (1, Reason::OutOfRange)]
    );
}

#[test]
fn unknown_kind_becomes_other_and_mixed_batch_keeps_good_items() {
    let out = validate(
        &[
            raw(
                "기말고사",
                "2026-12-14",
                None,
                "party",
                "기말고사는 12월 14일 오후 3시에",
            ),
            raw("가짜", "2026-12-20", None, "exam", "없는 문장입니다"),
        ],
        &ann(TEXT),
        Source::Llm,
    );
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].kind, Kind::Other);
    assert_eq!(out.discarded, vec![(1, Reason::NoEvidence)]);
}

#[test]
fn reason_codes_are_stable_strings() {
    assert_eq!(Reason::NoEvidence.as_str(), "no_evidence");
    assert_eq!(Reason::DateNotInEvidence.as_str(), "date_not_in_evidence");
    assert_eq!(Reason::BadDate.as_str(), "bad_date");
    assert_eq!(Reason::EmptyTitle.as_str(), "empty_title");
    assert_eq!(Reason::OutOfRange.as_str(), "out_of_range");
}

// 리뷰 지적(정확성): 날짜의 '일'만 근거에 있으면 통과해서, 월이 틀린 날짜도 받아들였음.
#[test]
fn month_and_day_must_both_match_a_date_in_the_evidence() {
    let text = "과제 3은 12월 5일까지 제출하세요";
    let ev = "과제 3은 12월 5일까지 제출하세요";
    let out = validate(
        &[
            raw("과제 3", "2026-12-12", None, "assignment", ev),
            raw("과제 3", "2027-03-05", None, "assignment", ev),
            raw("과제 3", "2026-12-05", None, "assignment", ev),
        ],
        &ann(text),
        Source::Llm,
    );
    assert_eq!(
        out.discarded,
        vec![
            (0, Reason::DateNotInEvidence),
            (1, Reason::DateNotInEvidence)
        ]
    );
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].due, at(2026, 12, 5, 23, 59));
}
