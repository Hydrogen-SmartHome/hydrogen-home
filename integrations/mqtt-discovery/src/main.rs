#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
    h2_mqtt_discovery::run(h2_mqtt_discovery::Settings::from_env()).await
}
