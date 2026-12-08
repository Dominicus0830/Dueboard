//! Canvas(LearningX) REST 응답 파싱. 네트워크 호출은 `client.rs`에서 주입된 함수로 한다.
use std::collections::HashMap;

use crate::domain::{Announcement, Item};

#[derive(Debug, Clone, PartialEq)]
pub struct Course {
    pub id: u64,
    pub name: String,
}

pub fn parse_courses(_json: &str) -> Result<Vec<Course>, String> {
    Ok(Vec::new())
}

pub fn parse_assignments(_json: &str, _course: &str) -> Result<Vec<Item>, String> {
    Ok(Vec::new())
}

pub fn parse_announcements(_json: &str, _courses: &HashMap<u64, String>) -> Result<Vec<Announcement>, String> {
    Ok(Vec::new())
}

pub fn strip_html(s: &str) -> String {
    s.to_string()
}

pub fn redact(url: &str) -> String {
    url.to_string()
}
