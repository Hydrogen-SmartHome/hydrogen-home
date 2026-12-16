use std::net::SocketAddr;
use std::time::Instant;

use anyhow::{Context, Result};
use hydrogen_core::{api, config, db, App, Config};
use tracing_subscriber::EnvFilter;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            print!("{}", config::USAGE);
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("hydrogen {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("healthcheck") => return healthcheck(),
        Some("integration") => return run_integration(args.get(1).map(String::as_str).unwrap_or("")),
        _ => {}
    }
    let config = Config::from_args(args)?;
    init_logging(config.log_json);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(config.worker_threads)
        .max_blocking_threads(4)
        .thread_stack_size(512 * 1024)
        .enable_all()
        .build()?;
    rt.block_on(run(config))
}

fn init_logging(json: bool) {
    let filter = EnvFilter::try_from_env("H2_LOG").unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    let b = tracing_subscriber::fmt().with_env_filter(filter).with_target(false);
    if json {
        b.json().init();
    } else {
        b.init();
    }
}

/// Exit 0 if the local server answers /api/health (for container health checks).
fn healthcheck() -> Result<()> {
    use std::io::{Read, Write};
    let bind: SocketAddr = std::env::var("H2_BIND").ok().and_then(|b| b.parse().ok()).unwrap_or_else(|| "127.0.0.1:8123".parse().unwrap());
    let addr = if bind.ip().is_unspecified() { SocketAddr::new([127, 0, 0, 1].into(), bind.port()) } else { bind };
    let mut s = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(3))?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(3)))?;
    s.write_all(b"GET /api/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut buf = [0u8; 16];
    s.read_exact(&mut buf)?;
    if buf.starts_with(b"HTTP/1.1 200") {
        Ok(())
    } else {
        anyhow::bail!("unhealthy")
    }
}

/// Entry point for bundled integrations, started as child processes by the supervisor.
fn run_integration(name: &str) -> Result<()> {
    init_logging(std::env::var("H2_LOG_JSON").is_ok());
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    match name {
        h2_mqtt_discovery::NAME => rt.block_on(h2_mqtt_discovery::run(h2_mqtt_discovery::Settings::from_env())),
        h2_lan::NAME => rt.block_on(h2_lan::run(h2_lan::Settings::from_env())),
        h2_example::NAME => rt.block_on(h2_example::run(hydrogen_sdk::Options::from_env(h2_example::NAME))),
        other => anyhow::bail!("unknown integration {other:?}; bundled: {}, {}, {}", h2_mqtt_discovery::NAME, h2_lan::NAME, h2_example::NAME),
    }
}

async fn run(config: Config) -> Result<()> {
    let t0 = Instant::now();
    std::fs::create_dir_all(&config.data_dir).with_context(|| format!("creating {}", config.data_dir.display()))?;
    if hydrogen_core::backup::apply_staged(&config.data_dir).context("applying staged restore")? {
        tracing::info!("restored from backup");
    }
    let db = db::open(&config.db_path()).await.context("opening database")?;
    let bind = config.bind;
    let app = App::new(config, db).await?;
    app.start().await?;

    let listener = tokio::net::TcpListener::bind(bind).await.with_context(|| format!("binding {bind}"))?;
    tracing::info!(
        addr = %bind,
        entities = app.registry.entities().len(),
        startup_ms = t0.elapsed().as_millis() as u64,
        "hydrogen {} ready",
        env!("CARGO_PKG_VERSION")
    );

    let shutdown_app = app.clone();
    axum::serve(listener, api::router(app.clone()).into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = shutdown_signal() => {}
                _ = shutdown_app.shutdown.cancelled() => {}
            }
            tracing::info!("shutting down");
            shutdown_app.shutdown.trigger();
        })
        .await?;
    // Give background tasks a moment to flush.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    app.db.close().await;
    if app.restart.load(std::sync::atomic::Ordering::SeqCst) {
        restart_self();
    }
    Ok(())
}

/// Replace this process with a fresh copy of itself (used after a restore).
fn restart_self() {
    tracing::info!("restarting");
    let exe = std::env::current_exe().expect("own executable");
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = std::process::Command::new(&exe).args(&args).exec();
        tracing::error!(error = %err, "restart failed; start Hydrogen again to finish the restore");
    }
    #[cfg(not(unix))]
    {
        let _ = std::process::Command::new(&exe).args(&args).spawn();
    }
}

async fn shutdown_signal() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal handler");
        tokio::select! {
            _ = ctrl_c => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = ctrl_c.await;
}
