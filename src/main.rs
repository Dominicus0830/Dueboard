use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use dueboard::app::{AppConfig, Deps, open_state, router, sync_now};
use dueboard::domain::kst;
use dueboard::llm::http_transport;
use dueboard::sources::{Mode, http_fetch};

#[tokio::main]
async fn main() {
    let cfg = AppConfig::from_env();
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let db_path = std::env::var("DB_PATH").unwrap_or_else(|_| "/data/dueboard.db".into());
    let sync_minutes: u64 = std::env::var("SYNC_MINUTES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30)
        .max(5);

    // 키 값은 찍지 않고 설정 여부만 남긴다.
    println!(
        "dueboard {} · source={} · llm={} · password={}",
        cfg.version,
        cfg.source_mode().as_str(),
        if cfg.llm.key().is_some() {
            "configured"
        } else {
            "no_key"
        },
        if cfg.app_password.is_some() {
            "set"
        } else {
            "none"
        },
    );
    if cfg.app_password.is_none() {
        eprintln!("경고: APP_PASSWORD가 없어서 누구나 대시보드를 볼 수 있습니다.");
    }

    let mode = cfg.source_mode();
    let deps = Deps {
        llm: Arc::new(http_transport()),
        fetch: Arc::new(http_fetch()),
        clock: Arc::new(|| Utc::now().with_timezone(&kst())),
    };
    let state = match open_state(cfg, &db_path, deps) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };

    if mode != Mode::Manual {
        let st = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let mut tick = tokio::time::interval(Duration::from_secs(sync_minutes * 60));
            loop {
                tick.tick().await;
                let r = sync_now(&st).await;
                println!(
                    "sync {} · {} · items {} · new announcements {}",
                    r.at, r.mode, r.items, r.new_announcements
                );
            }
        });
    }

    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .expect("bind port");
    println!("listening on :{port}");
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server");
}

/// `docker stop`은 SIGTERM을 보낸다.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
}
