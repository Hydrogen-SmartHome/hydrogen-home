#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
    h2_example::run(hydrogen_sdk::Options::from_env(h2_example::NAME)).await
}
