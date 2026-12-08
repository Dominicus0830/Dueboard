use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};

use crate::domain::{Item, Kind, Source, kst};
use crate::fallback::guess_kind;

/// 줄 접기(다음 줄이 공백/탭으로 시작)를 풀어 논리적인 줄 목록으로 만든다.
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = raw.strip_prefix([' ', '\t'])
            && let Some(last) = lines.last_mut()
        {
            last.push_str(rest);
            continue;
        }
        lines.push(raw.to_string());
    }
    lines
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `DTSTART;VALUE=DATE:20261214`, `DTSTART:20261212T145900Z`, `DTSTART;TZID=..:20261216T100000`
fn parse_dt(params: &str, value: &str) -> Option<DateTime<FixedOffset>> {
    let value = value.trim();
    if params.contains("VALUE=DATE") || value.len() == 8 {
        let d = NaiveDate::parse_from_str(value, "%Y%m%d").ok()?;
        let t = NaiveTime::from_hms_opt(23, 59, 0)?;
        return kst().from_local_datetime(&d.and_time(t)).single();
    }
    if let Some(v) = value.strip_suffix('Z') {
        let naive = NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S").ok()?;
        return Some(Utc.from_utc_datetime(&naive).with_timezone(&kst()));
    }
    // TZID가 있거나 없는 로컬 시각은 한국 시간으로 본다.
    let naive = NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%S").ok()?;
    kst().from_local_datetime(&naive).single()
}

/// "과제 5 [미분방정식 (02)]" → ("과제 5", "미분방정식 (02)")
fn split_course(summary: &str) -> (String, String) {
    let s = summary.trim();
    if s.ends_with(']')
        && let Some(open) = s.rfind('[')
    {
        let title = s[..open].trim().to_string();
        let course = s[open + 1..s.len() - 1].trim().to_string();
        if !title.is_empty() && !course.is_empty() {
            return (title, course);
        }
    }
    (s.to_string(), "기타".to_string())
}

/// Canvas 캘린더 피드(.ics)를 일정 목록으로 바꾼다.
pub fn parse_ics(text: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let mut in_event = false;
    let mut summary: Option<String> = None;
    let mut uid: Option<String> = None;
    let mut url: Option<String> = None;
    let mut due: Option<DateTime<FixedOffset>> = None;

    for line in unfold(text) {
        if line == "BEGIN:VEVENT" {
            in_event = true;
            (summary, uid, url, due) = (None, None, None, None);
            continue;
        }
        if line == "END:VEVENT" {
            in_event = false;
            if let (Some(s), Some(d)) = (summary.take(), due.take()) {
                let uid = uid.take().unwrap_or_default();
                let (title, course) = split_course(&s);
                let kind = if uid.contains("assignment") {
                    Kind::Assignment
                } else {
                    guess_kind(&title)
                };
                items.push(Item {
                    key: format!("ics:{uid}"),
                    course,
                    title,
                    due: d,
                    kind,
                    source: Source::Ics,
                    submitted: false,
                    original_due: None,
                    url: url.take(),
                });
            }
            continue;
        }
        if !in_event {
            continue;
        }
        let Some((name_params, value)) = line.split_once(':') else {
            continue;
        };
        let (name, params) = name_params.split_once(';').unwrap_or((name_params, ""));
        match name {
            "SUMMARY" => summary = Some(unescape(value)),
            "UID" => uid = Some(value.trim().to_string()),
            "URL" => url = Some(value.trim().to_string()),
            "DTSTART" => due = parse_dt(params, value),
            _ => {}
        }
    }
    items
}
