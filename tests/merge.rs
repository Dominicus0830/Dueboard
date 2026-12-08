mod common;
use common::{at, item};
use dueboard::domain::{Kind, Source};
use dueboard::merge::{merge, similar_title};

#[test]
fn llm_duplicate_of_canvas_item_is_dropped_and_canvas_time_wins() {
    let base = vec![item(
        "canvas:1",
        "미분방정식",
        "과제 5",
        at(2026, 12, 12, 23, 59),
        Source::Canvas,
    )];
    let ext = vec![item(
        "ann:0",
        "미분방정식",
        "과제 5 제출",
        at(2026, 12, 12, 23, 0),
        Source::Llm,
    )];
    let out = merge(base, ext);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].key, "canvas:1");
    assert_eq!(out[0].due, at(2026, 12, 12, 23, 59));
}

#[test]
fn different_numbers_are_not_the_same_assignment() {
    assert!(!similar_title("과제 1", "과제 12"));
    let base = vec![item(
        "canvas:1",
        "A",
        "과제 1",
        at(2026, 12, 12, 23, 59),
        Source::Canvas,
    )];
    let ext = vec![item(
        "ann:0",
        "A",
        "과제 12",
        at(2026, 12, 12, 23, 59),
        Source::Llm,
    )];
    assert_eq!(merge(base, ext).len(), 2);
}

#[test]
fn same_title_in_different_course_is_kept() {
    let base = vec![item(
        "canvas:1",
        "확률",
        "과제 5",
        at(2026, 12, 12, 23, 59),
        Source::Canvas,
    )];
    let ext = vec![item(
        "ann:0",
        "미분방정식",
        "과제 5",
        at(2026, 12, 12, 23, 59),
        Source::Llm,
    )];
    assert_eq!(merge(base, ext).len(), 2);
}

#[test]
fn same_title_on_different_day_is_kept() {
    let base = vec![item(
        "canvas:1",
        "A",
        "과제 5",
        at(2026, 12, 12, 23, 59),
        Source::Canvas,
    )];
    let ext = vec![item(
        "ann:0",
        "A",
        "과제 5",
        at(2026, 12, 13, 23, 59),
        Source::Llm,
    )];
    assert_eq!(merge(base, ext).len(), 2);
}

#[test]
fn course_name_with_section_suffix_still_matches() {
    let base = vec![item(
        "canvas:1",
        "미분방정식(02분반)",
        "과제 5",
        at(2026, 12, 12, 23, 59),
        Source::Canvas,
    )];
    let ext = vec![item(
        "ann:0",
        "미분방정식",
        "과제 5",
        at(2026, 12, 12, 20, 0),
        Source::Regex,
    )];
    assert_eq!(merge(base, ext).len(), 1);
}

#[test]
fn extension_moves_matching_assignment_and_keeps_original_due() {
    let base = vec![item(
        "canvas:3",
        "A",
        "과제 3",
        at(2026, 12, 10, 23, 59),
        Source::Canvas,
    )];
    let mut ext = item(
        "ann:0",
        "A",
        "과제 3 마감 연장",
        at(2026, 12, 15, 23, 59),
        Source::Llm,
    );
    ext.kind = Kind::Extension;
    let out = merge(base, vec![ext]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].key, "canvas:3");
    assert_eq!(out[0].due, at(2026, 12, 15, 23, 59));
    assert_eq!(out[0].original_due, Some(at(2026, 12, 10, 23, 59)));
    assert_eq!(out[0].source, Source::Canvas);
}

#[test]
fn extension_to_an_earlier_date_is_ignored() {
    let base = vec![item(
        "canvas:3",
        "A",
        "과제 3",
        at(2026, 12, 15, 23, 59),
        Source::Canvas,
    )];
    let mut ext = item(
        "ann:0",
        "A",
        "과제 3 연장",
        at(2026, 12, 10, 23, 59),
        Source::Llm,
    );
    ext.kind = Kind::Extension;
    let out = merge(base, vec![ext]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].due, at(2026, 12, 15, 23, 59));
    assert_eq!(out[0].original_due, None);
}

#[test]
fn extension_without_matching_item_is_kept_as_its_own_item() {
    let mut ext = item(
        "ann:0",
        "A",
        "프로젝트 마감 연장",
        at(2026, 12, 15, 23, 59),
        Source::Llm,
    );
    ext.kind = Kind::Extension;
    let out = merge(vec![], vec![ext]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, Kind::Extension);
}

#[test]
fn duplicates_among_extracted_items_keep_the_more_trusted_source() {
    let ext = vec![
        item(
            "ann:r0",
            "A",
            "기말고사",
            at(2026, 12, 14, 23, 59),
            Source::Regex,
        ),
        item(
            "ann:0",
            "A",
            "기말고사",
            at(2026, 12, 14, 15, 0),
            Source::Llm,
        ),
    ];
    let out = merge(vec![], ext);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].source, Source::Llm);
    assert_eq!(out[0].due, at(2026, 12, 14, 15, 0));
}
