use crate::domain::Item;

pub fn similar_title(_a: &str, _b: &str) -> bool {
    true
}

/// base(Canvas/캘린더)와 공지에서 뽑은 항목을 합친다.
pub fn merge(mut base: Vec<Item>, extracted: Vec<Item>) -> Vec<Item> {
    base.extend(extracted);
    base
}
