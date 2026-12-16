// Make sure the embedded UI folder exists so the core builds before the frontend has been built.
fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../web/build");
    if !dir.join("index.html").exists() {
        std::fs::create_dir_all(&dir).expect("create web/build");
        std::fs::write(
            dir.join("index.html"),
            "<!doctype html><meta charset=utf-8><title>Hydrogen</title><p>The web UI has not been built. Run <code>pnpm build</code> in <code>web/</code>.</p>",
        )
        .expect("write placeholder");
    }
    println!("cargo:rerun-if-changed=../web/build");
    println!("cargo:rerun-if-changed=migrations");
}
