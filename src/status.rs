use chrono::{DateTime, Duration, FixedOffset};

use crate::domain::Item;

/// 정렬 순서가 곧 선언 순서다 (Overdue가 맨 앞, Done이 맨 뒤).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Overdue,
    Urgent,
    Soon,
    Upcoming,
    Done,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Overdue => "지남",
            Status::Urgent => "24시간 이내",
            Status::Soon => "3일 이내",
            Status::Upcoming => "예정",
            Status::Done => "완료",
        }
    }
    pub fn css(self) -> &'static str {
        match self {
            Status::Overdue => "overdue",
            Status::Urgent => "urgent",
            Status::Soon => "soon",
            Status::Upcoming => "upcoming",
            Status::Done => "done",
        }
    }
}

pub fn classify(due: DateTime<FixedOffset>, now: DateTime<FixedOffset>, submitted: bool) -> Status {
    if submitted {
        return Status::Done;
    }
    let left = due - now;
    if left < Duration::zero() {
        Status::Overdue
    } else if left <= Duration::hours(24) {
        Status::Urgent
    } else if left <= Duration::hours(72) {
        Status::Soon
    } else {
        Status::Upcoming
    }
}

pub fn sort_items(mut items: Vec<Item>, now: DateTime<FixedOffset>) -> Vec<Item> {
    items.sort_by(|a, b| {
        let sa = classify(a.due, now, a.submitted);
        let sb = classify(b.due, now, b.submitted);
        sa.cmp(&sb).then(a.due.cmp(&b.due)).then(a.key.cmp(&b.key))
    });
    items
}
