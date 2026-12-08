use serde::Deserialize;

use crate::domain::{Announcement, Item, Source};

/// LLM이 돌려준 항목 하나 (검증 전).
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct RawItem {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub time: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub evidence: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Reason {
    NoEvidence,
    DateNotInEvidence,
    BadDate,
    EmptyTitle,
    OutOfRange,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        ""
    }
}

#[derive(Debug, Default)]
pub struct Validated {
    pub items: Vec<Item>,
    /// (LLM 응답에서의 순번, 버린 이유)
    pub discarded: Vec<(usize, Reason)>,
}

pub fn validate(_raw: &[RawItem], _ann: &Announcement, _source: Source) -> Validated {
    Validated::default()
}
