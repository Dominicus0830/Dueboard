use std::sync::LazyLock;

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveTime, TimeZone};
use regex::Regex;

use crate::domain::{Announcement, Item, Kind, Source, kst};

const MAX_TITLE_CHARS: usize = 40;

static DATE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        (?P<y>\d{4})[-.](?P<m1>\d{1,2})[-.](?P<d1>\d{1,2})
        | (?P<m2>\d{1,2})\s*월\s*(?P<d2>\d{1,2})\s*일
        | (?P<m3>\d{1,2})\s*/\s*(?P<d3>\d{1,2})
        ",
    )
    .expect("valid regex")
});

static TIME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        ^\s*(?:\([^)]{0,6}\)\s*)?(?:까지\s*)?
        (?:(?P<ap>오전|오후)\s*)?
        (?P<h>\d{1,2})\s*
        (?: :\s*(?P<mi>\d{2})
          | 시(?:\s*(?P<mi2>\d{1,2})\s*분|\s*(?P<half>반))?
        )
        ",
    )
    .expect("valid regex")
});

static SENTENCE_SPLIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[.!?。]\s+").expect("valid regex"));

/// 문장 안에서 날짜로 보이는 (월, 일) 쌍을 모두 찾는다. 연도는 무시한다.
pub fn month_day_pairs(text: &str) -> Vec<(u32, u32)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    for caps in DATE_RE.captures_iter(text) {
        let m = caps.get(0).expect("whole match");
        let before = m.start().checked_sub(1).map(|i| bytes[i]);
        let after = bytes.get(m.end()).copied();
        if before.is_some_and(|b| b.is_ascii_digit() || b == b'/')
            || after.is_some_and(|b| b.is_ascii_digit() || b == b'/')
        {
            continue;
        }
        let num = |name: &str| caps.name(name).and_then(|v| v.as_str().parse::<u32>().ok());
        let pair = if num("y").is_some() {
            (num("m1"), num("d1"))
        } else if num("m2").is_some() {
            (num("m2"), num("d2"))
        } else {
            (num("m3"), num("d3"))
        };
        if let (Some(mo), Some(d)) = pair {
            out.push((mo, d));
        }
    }
    out
}

/// LLM 없이 정규식만으로 공지에서 날짜를 뽑는다.
pub fn extract(ann: &Announcement) -> Vec<Item> {
    let mut out = Vec::new();
    for line in ann.text.lines() {
        for sentence in SENTENCE_SPLIT.split(line) {
            extract_sentence(sentence, ann, &mut out);
        }
    }
    out
}

fn extract_sentence(sentence: &str, ann: &Announcement, out: &mut Vec<Item>) {
    let bytes = sentence.as_bytes();
    for caps in DATE_RE.captures_iter(sentence) {
        let m = caps.get(0).expect("whole match");
        // 더 긴 숫자의 일부(예: 112/30, 3/45)는 날짜가 아니다.
        let before = m.start().checked_sub(1).map(|i| bytes[i]);
        let after = bytes.get(m.end()).copied();
        if before.is_some_and(|b| b.is_ascii_digit() || b == b'/')
            || after.is_some_and(|b| b.is_ascii_digit() || b == b'/')
        {
            continue;
        }

        let num = |name: &str| caps.name(name).and_then(|v| v.as_str().parse::<u32>().ok());
        let (year, month, day) = if let Some(y) = num("y") {
            (Some(y as i32), num("m1"), num("d1"))
        } else if num("m2").is_some() {
            (None, num("m2"), num("d2"))
        } else {
            (None, num("m3"), num("d3"))
        };
        let (Some(month), Some(day)) = (month, day) else {
            continue;
        };

        let Some(date) = resolve_date(year, month, day, ann.posted_at) else {
            continue;
        };
        let time = parse_time(&sentence[m.end()..])
            .unwrap_or_else(|| NaiveTime::from_hms_opt(23, 59, 0).expect("valid"));
        let Some(due) = kst().from_local_datetime(&date.and_time(time)).single() else {
            continue;
        };

        let title = make_title(sentence);
        out.push(Item {
            key: format!("{}:r{}", ann.key, out.len()),
            course: ann.course.clone(),
            kind: guess_kind(sentence),
            title,
            due,
            source: Source::Regex,
            submitted: false,
            original_due: None,
            url: None,
        });
    }
}

/// 연도가 없으면 공지 연도를 쓰되, 공지일보다 30일 넘게 과거면 다음 해로 본다.
fn resolve_date(
    year: Option<i32>,
    month: u32,
    day: u32,
    posted: DateTime<FixedOffset>,
) -> Option<NaiveDate> {
    if let Some(y) = year {
        return NaiveDate::from_ymd_opt(y, month, day);
    }
    let posted_date = posted.date_naive();
    let this_year = NaiveDate::from_ymd_opt(posted_date.year(), month, day);
    match this_year {
        Some(d) if d >= posted_date - Duration::days(30) => Some(d),
        _ => NaiveDate::from_ymd_opt(posted_date.year() + 1, month, day),
    }
}

fn parse_time(rest: &str) -> Option<NaiveTime> {
    let caps = TIME_RE.captures(rest)?;
    let mut h: u32 = caps.name("h")?.as_str().parse().ok()?;
    let mi: u32 = if caps.name("half").is_some() {
        30
    } else {
        caps.name("mi")
            .or_else(|| caps.name("mi2"))
            .map(|v| v.as_str().parse().unwrap_or(0))
            .unwrap_or(0)
    };
    match caps.name("ap").map(|v| v.as_str()) {
        Some("오후") if h < 12 => h += 12,
        Some("오전") if h == 12 => h = 0,
        _ => {}
    }
    NaiveTime::from_hms_opt(h, mi, 0)
}

fn make_title(sentence: &str) -> String {
    sentence
        .trim()
        .trim_start_matches(['-', '*', '•', '·', ' '])
        .trim()
        .chars()
        .take(MAX_TITLE_CHARS)
        .collect()
}

pub fn guess_kind(text: &str) -> Kind {
    let t = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    if has(&["연장", "extend", "extension"]) {
        Kind::Extension
    } else if has(&["시험", "고사", "퀴즈", "quiz", "exam", "midterm", "final"]) {
        Kind::Exam
    } else if has(&[
        "과제",
        "제출",
        "마감",
        "레포트",
        "보고서",
        "assignment",
        "homework",
        "hw",
    ]) {
        Kind::Assignment
    } else {
        Kind::Other
    }
}
