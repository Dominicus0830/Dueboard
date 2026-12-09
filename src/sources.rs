//! Canvas API / 캘린더 피드에서 일정과 공지를 모은다. 네트워크는 주입된 fetch로만.
use std::collections::HashMap;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, FixedOffset};

use crate::canvas::{parse_announcements, parse_assignments, parse_courses, redact};
use crate::domain::{Announcement, Item};
use crate::ics::parse_ics;

#[derive(Debug, Clone, Default)]
pub struct SourceConfig {
    pub canvas_base: Option<String>,
    pub canvas_token: Option<String>,
    pub ics_url: Option<String>,
}

fn non_empty(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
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

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Canvas => "canvas_api",
            Mode::Ics => "calendar_feed",
            Mode::Manual => "manual_only",
        }
    }
}

#[derive(Debug)]
pub struct Collected {
    pub mode: Mode,
    pub items: Vec<Item>,
    pub announcements: Vec<Announcement>,
    pub errors: Vec<String>,
}

/// 공지는 최근 30일 것만 가져온다.
const ANNOUNCEMENT_DAYS: i64 = 30;

pub fn collect<F>(cfg: &SourceConfig, now: DateTime<FixedOffset>, fetch: &F) -> Collected
where
    F: Fn(&FetchRequest) -> Result<String, String>,
{
    let mut errors = Vec::new();

    if let (Some(base), Some(token)) = (non_empty(&cfg.canvas_base), non_empty(&cfg.canvas_token)) {
        match collect_canvas(base.trim_end_matches('/'), token, now, fetch, &mut errors) {
            Some((items, announcements)) => {
                return Collected {
                    mode: Mode::Canvas,
                    items,
                    announcements,
                    errors,
                };
            }
            None if non_empty(&cfg.ics_url).is_none() => {
                return Collected {
                    mode: Mode::Canvas,
                    items: vec![],
                    announcements: vec![],
                    errors,
                };
            }
            None => {} // 아래에서 캘린더 피드로 대체
        }
    }

    if let Some(url) = non_empty(&cfg.ics_url) {
        let req = FetchRequest {
            url: url.to_string(),
            token: None,
        };
        let items = match fetch(&req) {
            Ok(body) if body.contains("BEGIN:VCALENDAR") || body.contains("BEGIN:VEVENT") => {
                parse_ics(&body)
            }
            Ok(_) => {
                errors.push("캘린더 피드 응답이 .ics 형식이 아님 (주소를 확인하세요)".into());
                vec![]
            }
            Err(e) => {
                errors.push(format!("캘린더 피드 가져오기 실패: {}", redact(&e)));
                vec![]
            }
        };
        return Collected {
            mode: Mode::Ics,
            items,
            announcements: vec![],
            errors,
        };
    }

    Collected {
        mode: Mode::Manual,
        items: vec![],
        announcements: vec![],
        errors,
    }
}

/// 과목 목록을 못 가져오면 None. 과목별 실패는 errors에 남기고 계속한다.
fn collect_canvas<F>(
    base: &str,
    token: &str,
    now: DateTime<FixedOffset>,
    fetch: &F,
    errors: &mut Vec<String>,
) -> Option<(Vec<Item>, Vec<Announcement>)>
where
    F: Fn(&FetchRequest) -> Result<String, String>,
{
    let get = |url: String| {
        fetch(&FetchRequest {
            url,
            token: Some(token.to_string()),
        })
    };

    let courses = match get(format!(
        "{base}/api/v1/courses?enrollment_state=active&per_page=100"
    ))
    .and_then(|b| parse_courses(&b))
    {
        Ok(c) => c,
        Err(e) => {
            errors.push(format!("Canvas 과목 목록 실패: {}", redact(&e)));
            return None;
        }
    };

    let mut items = Vec::new();
    for c in &courses {
        let url = format!(
            "{base}/api/v1/courses/{}/assignments?include[]=submission&per_page=100",
            c.id
        );
        match get(url).and_then(|b| parse_assignments(&b, &c.name)) {
            Ok(mut v) => items.append(&mut v),
            Err(e) => errors.push(format!("{} 과제 가져오기 실패: {}", c.name, redact(&e))),
        }
    }

    let mut announcements = Vec::new();
    if !courses.is_empty() {
        let names: HashMap<u64, String> = courses.iter().map(|c| (c.id, c.name.clone())).collect();
        let codes: String = courses
            .iter()
            .map(|c| format!("context_codes[]=course_{}&", c.id))
            .collect();
        let since = (now - Duration::days(ANNOUNCEMENT_DAYS)).format("%Y-%m-%d");
        let url = format!("{base}/api/v1/announcements?{codes}start_date={since}&per_page=100");
        match get(url).and_then(|b| parse_announcements(&b, &names)) {
            Ok(v) => announcements = v,
            Err(e) => errors.push(format!("공지 가져오기 실패: {}", redact(&e))),
        }
    }
    Some((items, announcements))
}

/// blocking 클라이언트는 tokio 런타임 안에서 만들면 패닉하므로,
/// 처음 쓰는 순간(spawn_blocking 스레드)에 한 번만 만든다.
fn fetch_client() -> &'static reqwest::blocking::Client {
    static CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .timeout(StdDuration::from_secs(30))
            .build()
            .expect("http client")
    })
}

/// 실제 네트워크 fetch. 토큰은 Authorization 헤더로만 보낸다.
pub fn http_fetch() -> impl Fn(&FetchRequest) -> Result<String, String> + Send + Sync + Clone {
    move |req: &FetchRequest| {
        let mut rb = fetch_client().get(&req.url);
        if let Some(t) = &req.token {
            rb = rb.bearer_auth(t);
        }
        let resp = rb
            .send()
            .map_err(|e| format!("요청 실패: {}", e.without_url()))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("HTTP {status}"));
        }
        resp.text()
            .map_err(|e| format!("응답 읽기 실패: {}", e.without_url()))
    }
}
