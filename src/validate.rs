use chrono::{Datelike, Duration, NaiveDate, NaiveTime, TimeZone};
use serde::Deserialize;

use crate::domain::{Announcement, Item, Kind, Source, kst};
use crate::fallback::month_day_pairs;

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
        match self {
            Reason::NoEvidence => "no_evidence",
            Reason::DateNotInEvidence => "date_not_in_evidence",
            Reason::BadDate => "bad_date",
            Reason::EmptyTitle => "empty_title",
            Reason::OutOfRange => "out_of_range",
        }
    }
}

#[derive(Debug, Default)]
pub struct Validated {
    pub items: Vec<Item>,
    /// (LLM 응답에서의 순번, 버린 이유)
    pub discarded: Vec<(usize, Reason)>,
}

/// 근거 문장으로 인정할 최소 길이(글자 수).
const MIN_EVIDENCE_CHARS: usize = 4;
const MAX_TITLE_CHARS: usize = 80;

/// 모든 공백(줄바꿈 포함)을 한 칸으로 줄인다.
pub fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn validate(raw: &[RawItem], ann: &Announcement, source: Source) -> Validated {
    let text = normalize_ws(&ann.text);
    let mut out = Validated::default();

    for (idx, r) in raw.iter().enumerate() {
        match check(r, &text, ann) {
            Ok(due) => {
                let title: String = r.title.trim().chars().take(MAX_TITLE_CHARS).collect();
                let kind = r
                    .kind
                    .as_deref()
                    .and_then(Kind::parse)
                    .unwrap_or(Kind::Other);
                out.items.push(Item {
                    key: format!("{}:{}", ann.key, idx),
                    course: ann.course.clone(),
                    title,
                    due,
                    kind,
                    source,
                    submitted: false,
                    original_due: None,
                    url: None,
                });
            }
            Err(reason) => out.discarded.push((idx, reason)),
        }
    }
    out
}

fn check(
    r: &RawItem,
    text: &str,
    ann: &Announcement,
) -> Result<chrono::DateTime<chrono::FixedOffset>, Reason> {
    if r.title.trim().is_empty() {
        return Err(Reason::EmptyTitle);
    }

    let evidence = normalize_ws(&r.evidence);
    if evidence.chars().count() < MIN_EVIDENCE_CHARS || !text.contains(&evidence) {
        return Err(Reason::NoEvidence);
    }

    let date = NaiveDate::parse_from_str(r.date.trim(), "%Y-%m-%d").map_err(|_| Reason::BadDate)?;
    let time = match r.time.as_deref().map(str::trim) {
        None | Some("") => NaiveTime::from_hms_opt(23, 59, 0).expect("valid time"),
        Some(t) => NaiveTime::parse_from_str(t, "%H:%M").map_err(|_| Reason::BadDate)?,
    };

    let due = kst()
        .from_local_datetime(&date.and_time(time))
        .single()
        .ok_or(Reason::BadDate)?;
    if due < ann.posted_at - Duration::days(7) || due > ann.posted_at + Duration::days(365) {
        return Err(Reason::OutOfRange);
    }

    // 근거 문장 안의 날짜(월·일)와 정확히 맞아야 한다. '일'만 맞는 숫자는 인정하지 않는다.
    if !month_day_pairs(&evidence).contains(&(date.month(), date.day())) {
        return Err(Reason::DateNotInEvidence);
    }
    Ok(due)
}
