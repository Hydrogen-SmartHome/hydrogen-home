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

const OFFICIAL: &str = "Hydrogen-SmartHome/hydrogen-addons";
const SNAPSHOT: &[u8] = include_bytes!("../../../marketplace/catalog.json");

async fn download(repo: &str) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(
        repo.split('/').count() == 2 && repo.split('/').all(valid),
        "Expected GitHub owner/repository"
    );
    let url = format!("https://github.com/{repo}/releases/download/marketplace/catalog.json");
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
    Ok(output.stdout)
}

const NATIVE: &str = include_str!("sigenergy/addon.json");

fn native_package() -> Package {
    Package {
        version: env!("CARGO_PKG_VERSION").into(),
        files: BTreeMap::from([("addon.json".into(), NATIVE.into())]),
    }
}

pub(super) fn unpack_native(root: &std::path::Path) -> anyhow::Result<()> {
    unpack(root, "sigenergy", native_package())
}

async fn load() -> anyhow::Result<(String, String, BTreeMap<String, Package>)> {
    let bundled = || ("Bundled catalog".to_owned(), SNAPSHOT.to_vec());
    let (source, bytes) = match std::env::var("H2_MARKETPLACE_REPO") {
        Ok(repo) if repo == "bundled" => bundled(),
        Ok(repo) => {
            let bytes = download(&repo).await?;
            (repo, bytes)
        }
        Err(_) => match download(OFFICIAL).await {
            Ok(bytes) if parse(&bytes).is_ok() => (OFFICIAL.to_owned(), bytes),
            _ => bundled(),
        },
    };
    let mut packages = parse(&bytes)?;
    packages.insert("sigenergy".into(), native_package());
    let mut hash = Sha256::new().chain_update(&bytes).chain_update(NATIVE);
    let mut files = BTreeMap::new();
    for (name, data) in [
        ("addon.json", include_str!("../../../marketplace/vesync/addon.json")),
        ("fryer.py", include_str!("../../../marketplace/vesync/fryer.py")),
        ("requirements.txt", include_str!("../../../marketplace/vesync/requirements.txt")),
    ] {
        hash.update(data);
        files.insert(name.into(), data.into());
    }
    packages.insert("vesync".into(), Package { version: "1.0.0".into(), files });
    let digest = hash.finalize();
    Ok((source, format!("{digest:x}"), packages))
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

// Restore previously configured bridges after upgrading from tracked source directories.
// Only use the embedded packages and never overwrite existing files or pairing data.
pub(super) async fn migrate(root: &std::path::Path, db: &crate::db::Db) -> anyhow::Result<()> {
    if crate::db::kv_get(db, "addons.migrated").await?.is_some() {
        return Ok(());
    }
    for (id, package) in parse(SNAPSHOT)? {
        let dir = root.join(&id);
        if dir.join("addon.json").exists()
            || crate::db::kv_get(db, &format!("addon:{id}"))
                .await?
                .is_none()
        {
            continue;
        }
        if !dir.exists() {
            unpack(root, &id, package)?;
        } else if !dir.is_symlink() && package.files.keys().all(|name| !dir.join(name).exists()) {
            // HomeKit installations can retain node_modules and pairing after a Git update.
            for (name, data) in &package.files {
                if name != "addon.json" {
                    std::io::Write::write_all(
                        &mut fs::File::create_new(dir.join(name))?,
                        data.as_bytes(),
                    )?;
                }
            }
            std::io::Write::write_all(
                &mut fs::File::create_new(dir.join("addon.json"))?,
                package.files["addon.json"].as_bytes(),
            )?;
        }
    }
    crate::db::kv_set(db, "addons.migrated", "1").await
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
    fn install_bundled_remotes() {
        let root = std::env::temp_dir().join(format!("remote-install-{}", std::process::id()));
        let mut packages = parse(SNAPSHOT).unwrap();
        for id in ["ps4", "wiiu", "samsungtv"] {
            unpack(&root, id, packages.remove(id).unwrap()).unwrap();
            let registry = discover_in(&Config::default(), root.clone());
            assert_eq!(registry[id].manifest.args, ["remote.py", id]);
            assert!(root.join(id).join("remote.py").is_file());
            assert!(root.join(id).join("requirements.txt").is_file());
            assert!(!*registry[id].enabled.borrow());
        }
        fs::remove_dir_all(root).unwrap();
    }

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
