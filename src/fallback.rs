use crate::domain::{Announcement, Item};

/// LLM 없이 정규식만으로 공지에서 날짜를 뽑는다.
pub fn extract(_ann: &Announcement) -> Vec<Item> {
    Vec::new()
}
