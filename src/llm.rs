//! ChatKHU(OpenAI 호환) 호출. 네트워크 함수는 주입받는다.
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::domain::{Announcement, Item, Source};
use crate::fallback;
use crate::validate::{RawItem, Reason, validate};

#[derive(Debug, Clone)]
pub struct LlmConfig {
    pub api_key: Option<String>,
    pub base_url: String,
    pub model: String,
}

impl LlmConfig {
    /// 키가 비어 있거나 공백뿐이면 없는 것으로 본다.
    pub fn key(&self) -> Option<&str> {
        self.api_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
    }
}

/// 전송 함수가 받는 요청. 키는 `api_key`에만 있고 `body`에는 없다.
#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub url: String,
    pub api_key: String,
    pub body: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackReason {
    NoKey,
    LlmFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Llm,
    Fallback(FallbackReason),
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Llm => "llm",
            Method::Fallback(FallbackReason::NoKey) => "fallback_no_key",
            Method::Fallback(FallbackReason::LlmFailed) => "fallback_llm_failed",
        }
    }
}

#[derive(Debug)]
pub struct Outcome {
    pub items: Vec<Item>,
    pub discarded: Vec<(usize, Reason)>,
    pub method: Method,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct MetricsSnapshot {
    pub llm_calls: u64,
    pub llm_failures: u64,
    pub llm_retries: u64,
    pub fallbacks: u64,
    pub items_from_llm: u64,
    pub items_from_fallback: u64,
    pub discarded: BTreeMap<String, u64>,
}

/// LLM 호출 통계. 보고서에 쓸 숫자.
#[derive(Debug, Default)]
pub struct Metrics {
    llm_calls: AtomicU64,
    llm_failures: AtomicU64,
    llm_retries: AtomicU64,
    fallbacks: AtomicU64,
    items_from_llm: AtomicU64,
    items_from_fallback: AtomicU64,
    discarded: Mutex<BTreeMap<String, u64>>,
}

impl Metrics {
    pub fn from_snapshot(s: &MetricsSnapshot) -> Self {
        Self {
            llm_calls: AtomicU64::new(s.llm_calls),
            llm_failures: AtomicU64::new(s.llm_failures),
            llm_retries: AtomicU64::new(s.llm_retries),
            fallbacks: AtomicU64::new(s.fallbacks),
            items_from_llm: AtomicU64::new(s.items_from_llm),
            items_from_fallback: AtomicU64::new(s.items_from_fallback),
            discarded: Mutex::new(s.discarded.clone()),
        }
    }

    pub fn snapshot(&self) -> MetricsSnapshot {
        MetricsSnapshot {
            llm_calls: self.llm_calls.load(Ordering::Relaxed),
            llm_failures: self.llm_failures.load(Ordering::Relaxed),
            llm_retries: self.llm_retries.load(Ordering::Relaxed),
            fallbacks: self.fallbacks.load(Ordering::Relaxed),
            items_from_llm: self.items_from_llm.load(Ordering::Relaxed),
            items_from_fallback: self.items_from_fallback.load(Ordering::Relaxed),
            discarded: self.discarded.lock().map(|d| d.clone()).unwrap_or_default(),
        }
    }

    fn inc(c: &AtomicU64, n: u64) {
        c.fetch_add(n, Ordering::Relaxed);
    }

    fn add_discarded(&self, reasons: &[(usize, Reason)]) {
        if let Ok(mut d) = self.discarded.lock() {
            for (_, r) in reasons {
                *d.entry(r.as_str().to_string()).or_insert(0) += 1;
            }
        }
    }
}

/// OpenAI 호환 응답에서 항목 목록을 꺼낸다. 형식이 틀리면 None (재시도 대상).
pub fn parse_reply(body: &str) -> Option<Vec<RawItem>> {
    let outer: Value = serde_json::from_str(body).ok()?;
    let content = outer
        .get("choices")?
        .get(0)?
        .get("message")?
        .get("content")?
        .as_str()?;
    let content = strip_fences(content);

    let value: Value = serde_json::from_str(content).ok().or_else(|| {
        // 앞뒤에 설명 문장이 붙은 경우 가장 바깥 JSON만 잘라 본다.
        let start = content.find(['{', '['])?;
        let end = content.rfind(['}', ']'])?;
        (end > start)
            .then(|| serde_json::from_str(&content[start..=end]).ok())
            .flatten()
    })?;

    let arr = match value {
        Value::Array(_) => value,
        Value::Object(mut o) => o.remove("items")?,
        _ => return None,
    };
    serde_json::from_value(arr).ok()
}

fn strip_fences(s: &str) -> &str {
    let t = s.trim();
    if let Some(rest) = t.strip_prefix("```") {
        let rest = rest.split_once('\n').map(|(_, r)| r).unwrap_or("");
        return rest.trim_end().strip_suffix("```").unwrap_or(rest).trim();
    }
    t
}

const SYSTEM_PROMPT: &str = "너는 대학 강의 공지사항에서 일정(과제 마감, 시험, 마감 연장)을 뽑는 도구다. \
반드시 JSON 하나만 출력하고 다른 문장은 쓰지 않는다.";

fn user_prompt(ann: &Announcement) -> String {
    format!(
        "아래 공지에서 날짜가 있는 일정을 모두 뽑아라.\n\
출력 형식: {{\"items\":[{{\"title\":\"짧은 제목\",\"date\":\"YYYY-MM-DD\",\"time\":\"HH:MM 또는 null\",\
\"kind\":\"assignment|exam|extension|other\",\"evidence\":\"공지에서 그대로 복사한 문장\"}}]}}\n\
규칙:\n\
- evidence는 공지 원문에서 글자 그대로 복사한다. 바꾸거나 요약하지 않는다.\n\
- 날짜 숫자가 원문에 없으면(예: \"다음 주 월요일\") 그 일정은 넣지 않는다.\n\
- 연도가 없으면 게시일 기준으로 가장 가까운 미래 연도를 쓴다.\n\
- 마감 연장 공지면 kind를 extension으로 하고 title에 원래 과제 이름을 넣는다.\n\
- 일정이 없으면 {{\"items\":[]}}를 출력한다.\n\n\
과목: {}\n게시일: {}\n공지 원문:\n\"\"\"\n{}\n\"\"\"",
        ann.course,
        ann.posted_at.format("%Y-%m-%d"),
        ann.text
    )
}

pub struct Extractor<F> {
    cfg: LlmConfig,
    transport: F,
    metrics: Arc<Metrics>,
}

impl<F> Extractor<F>
where
    F: Fn(&LlmRequest) -> Result<String, String> + Send + Sync,
{
    pub fn new(cfg: LlmConfig, transport: F, metrics: Arc<Metrics>) -> Self {
        Self {
            cfg,
            transport,
            metrics,
        }
    }

    pub fn extract(&self, ann: &Announcement) -> Outcome {
        let Some(key) = self.cfg.key() else {
            return self.fallback(ann, FallbackReason::NoKey);
        };

        let req = LlmRequest {
            url: format!(
                "{}/chat/completions",
                self.cfg.base_url.trim_end_matches('/')
            ),
            api_key: key.to_string(),
            body: json!({
                "model": self.cfg.model,
                "temperature": 0,
                "messages": [
                    {"role": "system", "content": SYSTEM_PROMPT},
                    {"role": "user", "content": user_prompt(ann)},
                ],
            }),
        };

        // 처음 1번 + 재시도 정확히 1번.
        for attempt in 0..2 {
            if attempt > 0 {
                Metrics::inc(&self.metrics.llm_retries, 1);
            }
            Metrics::inc(&self.metrics.llm_calls, 1);
            let parsed = (self.transport)(&req)
                .ok()
                .and_then(|body| parse_reply(&body));
            match parsed {
                Some(raw) => {
                    let v = validate(&raw, ann, Source::Llm);
                    self.metrics.add_discarded(&v.discarded);
                    Metrics::inc(&self.metrics.items_from_llm, v.items.len() as u64);
                    return Outcome {
                        items: v.items,
                        discarded: v.discarded,
                        method: Method::Llm,
                    };
                }
                None => Metrics::inc(&self.metrics.llm_failures, 1),
            }
        }
        self.fallback(ann, FallbackReason::LlmFailed)
    }

    fn fallback(&self, ann: &Announcement, reason: FallbackReason) -> Outcome {
        Metrics::inc(&self.metrics.fallbacks, 1);
        let items = fallback::extract(ann);
        Metrics::inc(&self.metrics.items_from_fallback, items.len() as u64);
        Outcome {
            items,
            discarded: vec![],
            method: Method::Fallback(reason),
        }
    }
}

/// blocking 클라이언트는 tokio 런타임 안에서 만들면 패닉하므로,
/// 처음 쓰는 순간(spawn_blocking 스레드)에 한 번만 만든다.
fn llm_client() -> &'static reqwest::blocking::Client {
    static CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(40))
            .build()
            .expect("http client")
    })
}

/// 실제 네트워크 전송 함수. 오류 메시지에 키를 넣지 않는다.
pub fn http_transport() -> impl Fn(&LlmRequest) -> Result<String, String> + Send + Sync + Clone {
    move |req: &LlmRequest| {
        let resp = llm_client()
            .post(&req.url)
            .bearer_auth(&req.api_key)
            .json(&req.body)
            .send()
            .map_err(|e| format!("LLM 요청 실패: {}", e.without_url()))?;
        let status = resp.status();
        let text = resp
            .text()
            .map_err(|e| format!("LLM 응답 읽기 실패: {}", e.without_url()))?;
        if !status.is_success() {
            return Err(format!("LLM HTTP {status}"));
        }
        Ok(text)
    }
}
