#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_env("H2_LOG").unwrap_or_else(|_| "info".into())).init();
    h2_lan::run(h2_lan::Settings::from_env()).await
}
