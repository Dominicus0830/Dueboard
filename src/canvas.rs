//! Canvas(LearningX) REST 응답 파싱. 네트워크 호출은 `client.rs`에서 주입된 함수로 한다.
use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use regex::Regex;
use serde::Deserialize;

use crate::domain::{Announcement, Item, Kind, Source, kst};

#[derive(Debug, Clone, PartialEq)]
pub struct Course {
    pub id: u64,
    pub name: String,
}

#[derive(Deserialize)]
struct RawCourse {
    id: u64,
    name: Option<String>,
    #[serde(default)]
    access_restricted_by_date: bool,
}

#[derive(Deserialize)]
struct RawSubmission {
    workflow_state: Option<String>,
    submitted_at: Option<String>,
}

#[derive(Deserialize)]
struct RawAssignment {
    id: u64,
    name: Option<String>,
    due_at: Option<DateTime<Utc>>,
    html_url: Option<String>,
    submission: Option<RawSubmission>,
}

#[derive(Deserialize)]
struct RawAnnouncement {
    id: u64,
    title: Option<String>,
    message: Option<String>,
    posted_at: Option<DateTime<Utc>>,
    context_code: Option<String>,
}

fn json_err(e: serde_json::Error) -> String {
    format!("Canvas 응답이 JSON 배열이 아님: {e}")
}

pub fn parse_courses(json: &str) -> Result<Vec<Course>, String> {
    let raw: Vec<RawCourse> = serde_json::from_str(json).map_err(json_err)?;
    Ok(raw
        .into_iter()
        .filter(|c| !c.access_restricted_by_date)
        .filter_map(|c| c.name.map(|name| Course { id: c.id, name }))
        .collect())
}

pub fn parse_assignments(json: &str, course: &str) -> Result<Vec<Item>, String> {
    let raw: Vec<RawAssignment> = serde_json::from_str(json).map_err(json_err)?;
    Ok(raw
        .into_iter()
        .filter_map(|a| {
            let due = a.due_at?.with_timezone(&kst());
            let submitted = a.submission.as_ref().is_some_and(|s| {
                s.submitted_at.is_some()
                    || matches!(
                        s.workflow_state.as_deref(),
                        Some("submitted" | "graded" | "pending_review")
                    )
            });
            Some(Item {
                key: format!("canvas:{}", a.id),
                course: course.to_string(),
                title: a.name.unwrap_or_else(|| "(제목 없음)".into()),
                due,
                kind: Kind::Assignment,
                source: Source::Canvas,
                submitted,
                original_due: None,
                url: a.html_url,
            })
        })
        .collect())
}

pub fn parse_announcements(
    json: &str,
    courses: &HashMap<u64, String>,
) -> Result<Vec<Announcement>, String> {
    let raw: Vec<RawAnnouncement> = serde_json::from_str(json).map_err(json_err)?;
    Ok(raw
        .into_iter()
        .filter_map(|a| {
            let course_id: u64 = a
                .context_code
                .as_deref()?
                .strip_prefix("course_")?
                .parse()
                .ok()?;
            let course = courses.get(&course_id)?.clone();
            let posted_at = a.posted_at?.with_timezone(&kst());
            let body = strip_html(a.message.as_deref().unwrap_or(""));
            let title = a.title.unwrap_or_default();
            let text = [title.trim(), body.as_str()]
                .iter()
                .filter(|s| !s.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join("\n");
            Some(Announcement {
                key: format!("canvas-ann:{}", a.id),
                course,
                posted_at,
                text,
            })
        })
        .collect())
}

static SCRIPT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<(script|style)\b.*?</(script|style)\s*>").expect("valid"));
static BREAK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>|</(p|div|li|h[1-6]|tr)\s*>").expect("valid"));
static TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").expect("valid"));

/// 공지 HTML을 줄 단위 평문으로 바꾼다.
pub fn strip_html(s: &str) -> String {
    let s = SCRIPT_RE.replace_all(s, "");
    let s = BREAK_RE.replace_all(&s, "\n");
    let s = TAG_RE.replace_all(&s, "");
    let s = s
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

static TOKEN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(access_token=)[^&#]+").expect("valid"));
static FEED_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(/feeds/calendars/)[^/?#]+").expect("valid"));

/// 로그에 남겨도 되도록 URL 속 토큰을 가린다.
pub fn redact(url: &str) -> String {
    let s = TOKEN_RE.replace_all(url, "${1}***");
    FEED_RE.replace_all(&s, "${1}***").into_owned()
}
