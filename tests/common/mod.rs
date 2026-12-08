#![allow(dead_code)]
use chrono::{DateTime, FixedOffset, TimeZone};
use dueboard::domain::{Item, Kind, Source, kst};

/// KST 기준 시각을 만든다.
pub fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<FixedOffset> {
    kst().with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
}

pub fn item(
    key: &str,
    course: &str,
    title: &str,
    due: DateTime<FixedOffset>,
    source: Source,
) -> Item {
    Item {
        key: key.to_string(),
        course: course.to_string(),
        title: title.to_string(),
        due,
        kind: Kind::Assignment,
        source,
        submitted: false,
        original_due: None,
        url: None,
    }
}
