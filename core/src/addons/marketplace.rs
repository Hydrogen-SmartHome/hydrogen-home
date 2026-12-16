use super::*;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
struct Package {
    version: String,
    files: BTreeMap<String, String>,
}

fn valid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && !value.starts_with('.')
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
}

fn parse(bytes: &[u8]) -> anyhow::Result<BTreeMap<String, Package>> {
    let packages: BTreeMap<String, Package> = serde_json::from_slice(bytes)?;
    for (id, p) in &packages {
        anyhow::ensure!(
            valid(id)
                && !id.contains('.')
                && p.files.len() <= 100
                && p.files.keys().all(|f| valid(f)),
            "Invalid package path"
        );
        let _: Manifest = serde_json::from_str(
            p.files
                .get("addon.json")
                .ok_or_else(|| anyhow::anyhow!("Missing manifest"))?,
        )?;
    }
    Ok(packages)
}

async fn load() -> anyhow::Result<(String, String, BTreeMap<String, Package>)> {
    let (source, bytes) = match std::env::var("H2_MARKETPLACE_REPO") {
        Ok(repo) => {
            anyhow::ensure!(
                repo.split('/').count() == 2 && repo.split('/').all(valid),
                "Expected GitHub owner/repository"
            );
            let url =
                format!("https://github.com/{repo}/releases/download/marketplace/catalog.json");
            let output = Command::new("curl")
                .args([
                    "-q",
                    "-fsSL",
                    "--proto",
                    "=https",
                    "--max-time",
                    "20",
                    "--max-filesize",
                    "2097152",
                    &url,
                ])
                .kill_on_drop(true)
                .output()
                .await?;
            anyhow::ensure!(
                output.status.success() && output.stdout.len() <= 2097152,
                "Could not download the GitHub marketplace release"
            );
            (repo, output.stdout)
        }
        Err(_) => (
            "Bundled catalog".into(),
            include_bytes!("../../../marketplace/catalog.json").to_vec(),
        ),
    };
    Ok((
        source,
        format!("{:x}", Sha256::digest(&bytes)),
        parse(&bytes)?,
    ))
}

pub async fn catalog(_: Admin) -> ApiResult<Json<Value>> {
    let (source, digest, packages) = load().await?;
    let items = packages.iter().map(|(id,p)| {
        let m: Manifest = serde_json::from_str(&p.files["addon.json"]).expect("validated manifest");
        json!({"id":id,"version":p.version,"name":m.name,"description":m.description,"command":m.command,"args":m.args})
    }).collect::<Vec<_>>();
    Ok(Json(json!({"source":source,"digest":digest,"items":items})))
}

#[derive(Deserialize)]
pub struct Install {
    digest: String,
}

fn unpack(root: &std::path::Path, id: &str, package: Package) -> anyhow::Result<()> {
    fs::create_dir_all(root)?;
    let dest = root.join(id);
    anyhow::ensure!(!dest.try_exists()?, "Add-on directory already exists");
    let mut nonce = [0; 16];
    getrandom::getrandom(&mut nonce)
        .map_err(|_| anyhow::anyhow!("Cannot create staging directory"))?;
    let stage = root.join(format!(".install-{nonce:x?}"));
    fs::create_dir(&stage)?;
    let result = (|| {
        for (name, contents) in package.files {
            std::fs::File::create_new(stage.join(name))
                .and_then(|mut file| std::io::Write::write_all(&mut file, contents.as_bytes()))?;
        }
        fs::rename(&stage, dest)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(stage);
    }
    Ok(result?)
}

pub async fn install(
    State(app): State<AppState>,
    admin: Admin,
    Path(id): Path<String>,
    Json(body): Json<Install>,
) -> ApiResult<Json<Vec<Value>>> {
    let (_, digest, mut packages) = load().await?;
    if body.digest != digest {
        return Err(ApiError::bad_request(
            "Catalog changed. Refresh before installing.",
        ));
    }
    let package = packages
        .remove(&id)
        .ok_or_else(|| ApiError::not_found("Unknown package"))?;
    if crate::db::kv_get(&app.db, &format!("addon:{id}"))
        .await?
        .is_some()
    {
        return Err(ApiError::bad_request(
            "This ID has saved settings. Choose a new add-on ID.",
        ));
    }
    let root = root_dir();
    let host = app.clone();
    tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let mut registry = host.addons.write().unwrap();
        anyhow::ensure!(
            !registry.contains_key(&id)
                && !host
                    .config
                    .data_dir
                    .join("enabled-addons")
                    .join(&id)
                    .try_exists()?,
            "Already installed or previously enabled"
        );
        unpack(&root, &id, package)?;
        let addon = discover_in(&host.config, root)
            .remove(&id)
            .ok_or_else(|| anyhow::anyhow!("Cannot load installed add-on"))?;
        registry.insert(id.clone(), addon);
        tokio::spawn(run(
            host.clone(),
            id,
            host.addon_endpoint.get().cloned().flatten(),
        ));
        Ok(())
    })
    .await
    .map_err(anyhow::Error::from)??;
    Ok(list(State(app), admin).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marketplace_install() {
        let bytes = include_bytes!("../../../marketplace/catalog.json");
        let mut packages = parse(bytes).unwrap();
        let mut bad: Value = serde_json::from_slice(bytes).unwrap();
        bad["uptime"]["files"]["../escape"] = json!("bad");
        assert!(parse(&serde_json::to_vec(&bad).unwrap()).is_err());
        let root = std::env::temp_dir().join(format!("marketplace-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        unpack(&root, "uptime", packages.remove("uptime").unwrap()).unwrap();
        assert!(root.join("uptime/uptime.py").is_file());
        assert!(unpack(&root, "uptime", packages.remove("homekit").unwrap()).is_err());
        assert!(!*discover_in(&Config::default(), root.clone())["uptime"]
            .enabled
            .borrow());
        fs::remove_dir_all(root).unwrap();
    }
}
