use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};

/// 한국 시간(UTC+9).
pub fn kst() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).expect("valid offset")
}

/// 일정이 어디서 왔는지. 숫자가 작을수록 신뢰도가 높다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Source {
    Canvas,
    Ics,
    Llm,
    Regex,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Canvas => "Canvas",
            Source::Ics => "캘린더",
            Source::Llm => "공지(LLM)",
            Source::Regex => "공지(규칙)",
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Canvas => "canvas",
            Source::Ics => "ics",
            Source::Llm => "llm",
            Source::Regex => "regex",
        }
    }
    pub fn parse(s: &str) -> Option<Source> {
        match s {
            "canvas" => Some(Source::Canvas),
            "ics" => Some(Source::Ics),
            "llm" => Some(Source::Llm),
            "regex" => Some(Source::Regex),
            _ => None,
        }
    }
}

/// 일정 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Assignment,
    Exam,
    Extension,
    Other,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Assignment => "assignment",
            Kind::Exam => "exam",
            Kind::Extension => "extension",
            Kind::Other => "other",
        }
    }
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "assignment" => Some(Kind::Assignment),
            "exam" => Some(Kind::Exam),
            "extension" => Some(Kind::Extension),
            "other" => Some(Kind::Other),
            _ => None,
        }
    }
}

/// 대시보드에 보이는 일정 하나.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// 출처 안에서 고유한 키. 예: `canvas:123`, `ics:uid`, `ann:abc:0`
    pub key: String,
    pub course: String,
    pub title: String,
    pub due: DateTime<FixedOffset>,
    pub kind: Kind,
    pub source: Source,
    pub submitted: bool,
    /// 연장 공지로 바뀐 경우 원래 마감.
    pub original_due: Option<DateTime<FixedOffset>>,
    pub url: Option<String>,
}

/// 공지사항 하나 (Canvas에서 가져왔거나 직접 붙여넣은 것).
#[derive(Debug, Clone, PartialEq)]
pub struct Announcement {
    pub key: String,
    pub course: String,
    pub posted_at: DateTime<FixedOffset>,
    pub text: String,
}
