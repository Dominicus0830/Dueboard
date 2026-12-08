//! 웹 서버: 대시보드, 공지 붙여넣기, 동기화, /health.
use std::sync::Arc;

use axum::Router;
use chrono::{DateTime, FixedOffset};

use crate::llm::{LlmConfig, LlmRequest};
use crate::sources::{FetchRequest, SourceConfig};

pub type LlmFn = Arc<dyn Fn(&LlmRequest) -> Result<String, String> + Send + Sync>;
pub type FetchFn = Arc<dyn Fn(&FetchRequest) -> Result<String, String> + Send + Sync>;
pub type ClockFn = Arc<dyn Fn() -> DateTime<FixedOffset> + Send + Sync>;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub llm: LlmConfig,
    pub sources: SourceConfig,
    pub app_password: Option<String>,
    pub version: String,
}

pub struct Deps {
    pub llm: LlmFn,
    pub fetch: FetchFn,
    pub clock: ClockFn,
}

pub struct AppState {}

pub fn open_state(_cfg: AppConfig, _db_path: &str, _deps: Deps) -> Result<Arc<AppState>, String> {
    Ok(Arc::new(AppState {}))
}

pub fn router(_state: Arc<AppState>) -> Router {
    Router::new()
}

pub async fn sync_now(_state: &Arc<AppState>) {}
