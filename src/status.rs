use chrono::{DateTime, FixedOffset};

use crate::domain::Item;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Overdue,
    Urgent,
    Soon,
    Upcoming,
    Done,
}

pub fn classify(_due: DateTime<FixedOffset>, _now: DateTime<FixedOffset>, _submitted: bool) -> Status {
    Status::Upcoming
}

pub fn sort_items(items: Vec<Item>, _now: DateTime<FixedOffset>) -> Vec<Item> {
    items
}
