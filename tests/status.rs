mod common;
use common::{at, item};
use dueboard::domain::Source;
use dueboard::status::{Status, classify, sort_items};

#[test]
fn submitted_item_is_done_even_after_deadline() {
    let now = at(2026, 12, 10, 12, 0);
    assert_eq!(classify(at(2026, 12, 9, 23, 59), now, true), Status::Overdue);
}

#[test]
fn past_deadline_and_not_submitted_is_overdue() {
    let now = at(2026, 12, 10, 12, 0);
    assert_eq!(
        classify(at(2026, 12, 10, 11, 59), now, false),
        Status::Overdue
    );
}

#[test]
fn within_24_hours_is_urgent() {
    let now = at(2026, 12, 10, 12, 0);
    assert_eq!(
        classify(at(2026, 12, 11, 12, 0), now, false),
        Status::Urgent
    );
    assert_eq!(
        classify(at(2026, 12, 10, 12, 0), now, false),
        Status::Urgent
    );
}

#[test]
fn within_72_hours_is_soon() {
    let now = at(2026, 12, 10, 12, 0);
    assert_eq!(classify(at(2026, 12, 11, 12, 1), now, false), Status::Soon);
    assert_eq!(classify(at(2026, 12, 13, 12, 0), now, false), Status::Soon);
}

#[test]
fn later_than_72_hours_is_upcoming() {
    let now = at(2026, 12, 10, 12, 0);
    assert_eq!(
        classify(at(2026, 12, 13, 12, 1), now, false),
        Status::Upcoming
    );
}

#[test]
fn sort_puts_overdue_first_then_by_due_and_done_last() {
    let now = at(2026, 12, 10, 12, 0);
    let mut done = item("d", "A", "제출함", at(2026, 12, 10, 13, 0), Source::Canvas);
    done.submitted = true;
    let items = vec![
        item(
            "up",
            "A",
            "먼 과제",
            at(2026, 12, 20, 23, 59),
            Source::Canvas,
        ),
        done,
        item("soon", "A", "곧", at(2026, 12, 12, 23, 59), Source::Canvas),
        item(
            "urgent2",
            "A",
            "급함2",
            at(2026, 12, 11, 9, 0),
            Source::Canvas,
        ),
        item("over", "A", "지남", at(2026, 12, 9, 23, 59), Source::Canvas),
        item(
            "urgent1",
            "A",
            "급함1",
            at(2026, 12, 10, 18, 0),
            Source::Canvas,
        ),
    ];
    let keys: Vec<String> = sort_items(items, now).into_iter().map(|i| i.key).collect();
    assert_eq!(keys, vec!["over", "urgent1", "urgent2", "soon", "up", "d"]);
}
