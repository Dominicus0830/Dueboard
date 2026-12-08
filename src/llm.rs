//! ChatKHU(OpenAI 호환) 호출. 네트워크 함수는 주입받는다.
use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Serialize;

use crate::domain::{Announcement, Item};
use crate::validate::{RawItem, Reason};

#[derive(Debug, Clone)]
pub struct LlmConfig {
    pub api_key: Option<String>,
    pub base_url: String,
    pub model: String,
}

/// 전송 함수가 받는 요청. 키는 `api_key`에만 있고 `body`에는 없다.
#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub url: String,
    pub api_key: String,
    pub body: serde_json::Value,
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

#[derive(Debug)]
pub struct Outcome {
    pub items: Vec<Item>,
    pub discarded: Vec<(usize, Reason)>,
    pub method: Method,
}

#[derive(Debug, Default, Clone, Serialize, PartialEq)]
pub struct MetricsSnapshot {
    pub llm_calls: u64,
    pub llm_failures: u64,
    pub llm_retries: u64,
    pub fallbacks: u64,
    pub items_from_llm: u64,
    pub items_from_fallback: u64,
    pub discarded: BTreeMap<String, u64>,
}

#[derive(Debug, Default)]
pub struct Metrics {}

impl Metrics {
    pub fn snapshot(&self) -> MetricsSnapshot {
        MetricsSnapshot::default()
    }
}

pub fn parse_reply(_body: &str) -> Option<Vec<RawItem>> {
    None
}

pub struct Extractor<F> {
    #[allow(dead_code)]
    cfg: LlmConfig,
    #[allow(dead_code)]
    transport: F,
    #[allow(dead_code)]
    metrics: Arc<Metrics>,
}

impl<F> Extractor<F>
where
    F: Fn(&LlmRequest) -> Result<String, String> + Send + Sync,
{
    pub fn new(cfg: LlmConfig, transport: F, metrics: Arc<Metrics>) -> Self {
        Self { cfg, transport, metrics }
    }

    pub fn extract(&self, _ann: &Announcement) -> Outcome {
        Outcome { items: vec![], discarded: vec![], method: Method::Llm }
    }
}
