//! Trusted local add-ons. Admins can configure fields declared by installed manifests.
use crate::{
    api::{Admin, ApiError, ApiResult, AppState},
    App, Config,
};
use axum::{
    extract::{Path, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{process::Command, sync::watch};

#[derive(Deserialize)]
struct Manifest {
    name: String,
    description: String,
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    fields: Vec<Field>,
}

#[derive(Deserialize)]
struct Field {
    key: String,
    label: String,
    kind: String,
    required: bool,
}

type Values = BTreeMap<String, String>;

#[derive(Default, Deserialize, serde::Serialize)]
struct Settings {
    enabled: bool,
    values: Values,
}

pub struct Addon {
    manifest: Manifest,
    settings: tokio::sync::Mutex<Settings>,
    dir: PathBuf,
    marker: PathBuf,
    enabled: watch::Sender<bool>,
    status: watch::Sender<String>,
}

pub type Registry = BTreeMap<String, Arc<Addon>>;
pub mod marketplace;
mod sigenergy;

pub fn enabled(app: &App, id: &str) -> bool {
    app.addons.read().unwrap().get(id).is_some_and(|a| *a.enabled.borrow())
}

fn root_dir() -> PathBuf {
    std::env::var_os("H2_ADDONS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| "integrations".into())
}

pub async fn discover(config: &Config, db: &crate::db::Db) -> anyhow::Result<Registry> {
    let root = root_dir();
    if let Err(error) = marketplace::migrate(&root, db).await {
        tracing::warn!(%error, "could not migrate local add-ons");
    }
    sigenergy::migrate(&root, db).await?;
    let addons = discover_in(config, root);
    for (id, addon) in &addons {
        if !addon.manifest.fields.is_empty() {
            let settings: Settings = crate::db::kv_get_json(db, &format!("addon:{id}"))
                .await?
                .unwrap_or_default();
            addon.enabled.send_replace(settings.enabled);
            *addon.settings.lock().await = settings;
        }
    }
    Ok(addons)
}

fn discover_in(config: &Config, root: PathBuf) -> Registry {
    let mut addons = BTreeMap::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let dir = entry.path();
        let id = entry.file_name().to_string_lossy().into_owned();
        if !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            continue;
        }
        let Ok(bytes) = fs::read(dir.join("addon.json")) else {
            continue;
        };
        let manifest = match serde_json::from_slice(&bytes) {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!(%id, %e, "invalid addon.json");
                continue;
            }
        };
        let marker = config.data_dir.join("enabled-addons").join(&id);
        let enabled = watch::channel(marker.is_file()).0;
        addons.insert(
            id,
            Arc::new(Addon {
                manifest,
                settings: Default::default(),
                dir,
                marker,
                enabled,
                status: watch::channel("Stopped".into()).0,
            }),
        );
    }
    addons
}

pub fn start(app: &Arc<App>, ep: Option<crate::mqtt::Endpoint>) {
    let _ = app.addon_endpoint.set(ep.clone());
    for id in app.addons.read().unwrap().keys() {
        tokio::spawn(run(app.clone(), id.clone(), ep.clone()));
    }
}

async fn run(app: Arc<App>, id: String, ep: Option<crate::mqtt::Endpoint>) {
    let addon = app.addons.read().unwrap()[&id].clone();
    if id == "sigenergy" {
        return sigenergy::run(app, addon).await;
    }
    let mut enabled = addon.enabled.subscribe();
    let mut delay = 1;
    loop {
        if app.shutdown.is_triggered() {
            return;
        }
        if !*enabled.borrow_and_update() {
            addon.status.send_replace("Stopped".into());
            delay = 1;
            tokio::select! {
                _ = app.shutdown.cancelled() => return,
                _ = enabled.changed() => continue,
            }
        }
        let started = Instant::now();
        let python = addon.manifest.command.starts_with("python")
            || matches!(
                id.as_str(),
                "jellyfin" | "audiobookshelf" | "bambulab" | "homeassistant"
            );
        // An add-on's own environment (for its dependencies) wins over the shared one.
        let own_venv = std::env::current_dir()
            .unwrap_or_default()
            .join(&addon.dir)
            .join(".venv/bin/python");
        let venv = std::env::current_dir()
            .unwrap_or_default()
            .join(".venv/bin/python");
        let mut command = if python && own_venv.is_file() {
            Command::new(own_venv)
        } else if python && venv.is_file() {
            Command::new(venv)
        } else {
            Command::new(&addon.manifest.command)
        };
        command
            .current_dir(&addon.dir)
            .args(&addon.manifest.args)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true);
        // Keep server credentials out of the child environment.
        command.env_clear();
        for key in ["PATH", "HOME", "LANG", "TMPDIR", "SystemRoot"] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        let settings = addon.settings.lock().await;
        for field in &addon.manifest.fields {
            if let Some(value) = settings.values.get(&field.key) {
                command.env(&field.key, value);
            }
        }
        drop(settings);
        if python {
            let Some(ep) = &ep else {
                addon.status.send_replace("MQTT disabled".into());
                tokio::select! { _ = app.shutdown.cancelled()=>return, _ = enabled.changed()=>continue }
            };
            command
                .env("H2_MQTT_HOST", &ep.host)
                .env("H2_MQTT_PORT", ep.port.to_string());
            if let Some(user) = &ep.username {
                command.env("H2_MQTT_USER", user);
            }
            if let Some(password) = &ep.password {
                command.env("H2_MQTT_PASSWORD", password);
            }
        }
        if id == "homekit" {
            let mut addr = app.config.bind;
            if addr.ip().is_unspecified() {
                addr.set_ip(std::net::Ipv4Addr::LOCALHOST.into());
            }
            command.env("HYDROGEN_URL", format!("http://{addr}"));
        }
        let reason = match command.spawn() {
            Ok(mut child) => {
                addon.status.send_replace("Running".into());
                tokio::select! {
                    _ = app.shutdown.cancelled() => { let _ = child.kill().await; return }
                    _ = enabled.changed() => { let _ = child.kill().await; continue }
                    result = child.wait() => result.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string()),
                }
            }
            Err(e) => e.to_string(),
        };
        if started.elapsed().as_secs() >= 60 {
            delay = 1;
        }
        tracing::warn!(%id, %reason, "add-on stopped");
        addon.status.send_replace(format!("Retrying · {reason}"));
        tokio::select! {
            _ = app.shutdown.cancelled() => return,
            _ = enabled.changed() => continue,
            _ = tokio::time::sleep(Duration::from_secs(delay)) => {}
        }
        delay = (delay * 2).min(60);
    }
}

pub async fn list(State(app): State<AppState>, _: Admin) -> Json<Vec<Value>> {
    let mut result = vec![];
    let registry = app.addons.read().unwrap().clone();
    for (id, a) in registry {
        let settings = a.settings.lock().await;
        let fields: Vec<_> = a
            .manifest
            .fields
            .iter()
            .map(|f| {
                let value = settings.values.get(&f.key);
                json!({"key":f.key,"label":f.label,"kind":f.kind,"required":f.required,
                "saved":value.is_some(),"value":if f.kind=="password" {None} else {value}})
            })
            .collect();
        result.push(
            json!({"id":id,"name":a.manifest.name,"description":a.manifest.description,
            "enabled":*a.enabled.borrow(),"status":*a.status.borrow(),"fields":fields}),
        );
    }
    Json(result)
}

#[derive(Deserialize)]
pub struct Toggle {
    enabled: bool,
    #[serde(default)]
    values: Values,
}

fn validate(fields: &[Field], old: &Values, body: &Toggle) -> ApiResult<Values> {
    let mut values = Values::new();
    let changed = fields
        .iter()
        .filter(|f| f.kind == "url" || f.key == "BAMBU_HOST" || f.key == "BAMBU_SERIAL" || f.key == "REMOTE_HOST" || f.key == "VESYNC_EMAIL")
        .any(|f| {
            body.values
                .get(&f.key)
                .is_some_and(|s| Some(s.trim()) != old.get(&f.key).map(String::as_str))
        });
    for f in fields {
        let mut value = body
            .values
            .get(&f.key)
            .or_else(|| old.get(&f.key))
            .map(|s| if f.kind == "password" { s.as_str() } else { s.trim() })
            .unwrap_or("");
        if f.kind == "password" {
            if changed && (f.required || old.contains_key(&f.key)) && body.values.get(&f.key).is_none_or(|s| s.trim().is_empty()) {
                return Err(ApiError::bad_request(format!(
                    "Enter {} for this connection",
                    f.label
                )));
            }
            if value.is_empty() {
                value = old.get(&f.key).map(String::as_str).unwrap_or("");
            }
        }
        if value.is_empty() && !f.required {
            continue;
        }
        let valid = match f.key.as_str() {
            "VESYNC_EMAIL" => value.contains('@') && !value.contains(char::is_whitespace),
            "VESYNC_COUNTRY" => value.len() == 2 && value.bytes().all(|c| c.is_ascii_alphabetic()),
            "REMOTE_HOST" => value.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_private()),
            "WII_PORT" => value.parse::<u16>().is_ok_and(|port| port != 0),
            "PS_PIN" => value.len() == 8 && value.bytes().all(|c| c.is_ascii_digit()),
            "TV_MAC" => {
                let mac = value.replace([':', '-'], "");
                mac.len() == 12 && mac.bytes().all(|c| c.is_ascii_hexdigit())
            }
            "BAMBU_SERIAL" => value.len() <= 48 && value.bytes().all(|b| b.is_ascii_alphanumeric()),
            "BAMBU_HOST" => value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b)),
            _ if f.kind == "url" => value.parse::<axum::http::Uri>().is_ok_and(|u| {
                matches!(u.scheme_str(), Some("http" | "https"))
                    && u.host().is_some()
                    && u.query().is_none()
                    && !value.contains(['@', '#'])
            }),
            _ => true,
        };
        if !valid || value.is_empty() || value.len() > 4096 || value.chars().any(char::is_control) {
            return Err(ApiError::bad_request(format!("Check {}", f.label)));
        }
        values.insert(f.key.clone(), value.into());
    }
    Ok(values)
}

pub async fn toggle(
    State(app): State<AppState>,
    admin: Admin,
    Path(id): Path<String>,
    Json(body): Json<Toggle>,
) -> ApiResult<Json<Vec<Value>>> {
    let addon = app
        .addons
        .read()
        .unwrap()
        .get(&id)
        .cloned()
        .ok_or_else(|| ApiError::not_found("Unknown add-on"))?;
    if !addon.manifest.fields.is_empty() {
        let mut saved = addon.settings.lock().await;
        let values = if !body.enabled && body.values.is_empty() {
            saved.values.clone()
        } else {
            validate(&addon.manifest.fields, &saved.values, &body)?
        };
        if id == "sigenergy" && body.enabled {
            sigenergy::check(&values).await?;
        }
        let next = Settings {
            enabled: body.enabled,
            values,
        };
        crate::db::kv_set_json(&app.db, &format!("addon:{id}"), &next).await?;
        *saved = next;
        addon.enabled.send_replace(body.enabled);
        drop(saved);
        return Ok(list(State(app), admin).await);
    }
    let mut failure = None;
    addon.enabled.send_if_modified(|enabled| {
        if *enabled == body.enabled {
            return false;
        }
        let result = if body.enabled {
            fs::create_dir_all(addon.marker.parent().unwrap())
                .and_then(|_| fs::write(&addon.marker, b""))
        } else {
            fs::remove_file(&addon.marker)
        };
        if let Err(e) = result {
            failure = Some(e);
            return false;
        }
        *enabled = body.enabled;
        true
    });
    if let Some(e) = failure {
        return Err(ApiError::bad_request(e.to_string()));
    }
    Ok(list(State(app), admin).await)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{auth::User, db};

    #[tokio::test]
    async fn settings_protect_saved_credentials() {
        let config = Config::default();
        let app = App::new(config.clone(), db::open_memory().await.unwrap())
            .await
            .unwrap();
        let root = std::env::temp_dir().join(format!("addon-settings-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        db::kv_set(&app.db, "addon:jellyfin", "{}").await.unwrap();
        sqlx::query("DELETE FROM kv WHERE key='addons.migrated'")
            .execute(&app.db)
            .await
            .unwrap();
        marketplace::migrate(&root, &app.db).await.unwrap();
        assert!(root.join("jellyfin/bridge.py").is_file());
        *app.addons.write().unwrap() = discover_in(&config, root.clone());
        fs::remove_dir_all(root).unwrap();
        let save = |url: &str, token: &str| {
            let values = Values::from([
                ("JELLYFIN_URL".into(), url.into()),
                ("JELLYFIN_TOKEN".into(), token.into()),
                ("PATH".into(), "ignored".into()),
            ]);
            toggle(
                State(app.clone()),
                Admin(User {
                    id: 1,
                    username: "test".into(),
                    display_name: "Test".into(),
                    is_admin: true,
                }),
                Path("jellyfin".into()),
                Json(Toggle {
                    enabled: true,
                    values,
                }),
            )
        };
        let response = save("https://media.local", "private-token").await.unwrap();
        let body = serde_json::to_string(&response.0).unwrap();
        assert!(!body.contains("private-token"));
        assert!(body.contains("https://media.local"));
        let _ = save("https://media.local", "").await.unwrap();
        assert!(save("https://other.local", "").await.is_err());
        let saved: Settings = db::kv_get_json(&app.db, "addon:jellyfin")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(saved.values["JELLYFIN_TOKEN"], "private-token");
        assert_eq!(saved.values["JELLYFIN_URL"], "https://media.local");
        assert!(!saved.values.contains_key("PATH"));
    }

    #[tokio::test]
    async fn addon_lifecycle() {
        let root = std::env::temp_dir().join(format!("hydrogen-addon-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let dir = root.join("sample");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("addon.json"), r#"{"name":"Sample","description":"Test","command":"/bin/sh","args":["-c","if [ -f started ]; then exec sleep 30; else touch started; exit 1; fi"]}"#).unwrap();
        let config = Config {
            data_dir: root.clone(),
            ..Config::default()
        };
        let app = App::new(config.clone(), db::open_memory().await.unwrap())
            .await
            .unwrap();
        *app.addons.write().unwrap() = discover_in(&config, root.clone());
        let mut status = app.addons.read().unwrap()["sample"].status.subscribe();
        start(&app, None);
        let set = |enabled| {
            toggle(
                State(app.clone()),
                Admin(User {
                    id: 1,
                    username: "test".into(),
                    display_name: "Test".into(),
                    is_admin: true,
                }),
                Path("sample".into()),
                Json(Toggle {
                    enabled,
                    values: Values::new(),
                }),
            )
        };
        let _ = set(true).await.unwrap();
        assert!(*discover_in(&config, root.clone())["sample"]
            .enabled
            .borrow());
        tokio::time::timeout(Duration::from_secs(8), async {
            status
                .wait_for(|s| s.starts_with("Retrying"))
                .await
                .unwrap();
            status.wait_for(|s| s == "Running").await.unwrap();
            let _ = set(false).await.unwrap();
            status.wait_for(|s| s == "Stopped").await.unwrap();
        })
        .await
        .unwrap();
        assert!(!*discover_in(&config, root.clone())["sample"]
            .enabled
            .borrow());
        app.shutdown.trigger();
        fs::remove_dir_all(root).unwrap();
    }
}
