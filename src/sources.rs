//! Canvas API / 캘린더 피드에서 일정과 공지를 모은다. 네트워크는 주입된 fetch로만.
use chrono::{DateTime, FixedOffset};

use crate::domain::{Announcement, Item};

#[derive(Debug, Clone, Default)]
pub struct SourceConfig {
    pub canvas_base: Option<String>,
    pub canvas_token: Option<String>,
    pub ics_url: Option<String>,
}

/// fetch 함수가 받는 요청. 토큰은 URL이 아니라 `token`으로 따로 넘긴다(헤더로 보냄).
#[derive(Debug, Clone, PartialEq)]
pub struct FetchRequest {
    pub url: String,
    pub token: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Canvas,
    Ics,
    Manual,
}

#[derive(Debug)]
pub struct Collected {
    pub mode: Mode,
    pub items: Vec<Item>,
    pub announcements: Vec<Announcement>,
    pub errors: Vec<String>,
}

pub fn collect<F>(_cfg: &SourceConfig, _now: DateTime<FixedOffset>, _fetch: &F) -> Collected
where
    F: Fn(&FetchRequest) -> Result<String, String>,
{
    Collected { mode: Mode::Canvas, items: vec![], announcements: vec![], errors: vec![] }
}
