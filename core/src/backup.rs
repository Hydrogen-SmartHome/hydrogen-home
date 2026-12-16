//! One-file backups: a gzipped tar with a consistent SQLite snapshot, the MQTT users
//! and a manifest. Restores are staged and applied on the next start, so a running
//! database is never swapped out from under the server.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use serde_json::json;

use crate::App;

const DB: &str = "hydrogen.db";
const USERS: &str = "mqtt_users.json";
const MANIFEST: &str = "manifest.json";
const STAGED: &str = "restore-pending";
pub const MAX_SIZE: usize = 512 * 1024 * 1024;

fn add(tar: &mut tar::Builder<impl Write>, name: &str, data: &[u8]) -> Result<()> {
    let mut h = tar::Header::new_gnu();
    h.set_size(data.len() as u64);
    h.set_mode(0o600);
    h.set_mtime((crate::util::now_ms() / 1000) as u64);
    h.set_cksum();
    tar.append_data(&mut h, name, data)?;
    Ok(())
}

/// Build a backup archive in memory.
pub async fn create(app: &App) -> Result<Vec<u8>> {
    // VACUUM INTO writes a consistent, compacted copy even while we keep writing.
    // Snapshot next to the database, not in /tmp, which is RAM-backed on many Pis.
    std::fs::create_dir_all(&app.config.data_dir)?;
    let dir = std::fs::canonicalize(&app.config.data_dir)?;
    let tmp = dir.join(format!(".backup-{}.db", &crate::util::random_token()[..8]));
    sqlx::query("VACUUM INTO ?").bind(tmp.to_string_lossy().to_string()).execute(&app.db).await?;
    let db = std::fs::read(&tmp);
    let _ = std::fs::remove_file(&tmp);
    let db = db.with_context(|| format!("reading snapshot {}", tmp.display()))?;
    let users = std::fs::read(app.config.data_dir.join(USERS)).ok();
    let manifest = json!({
        "format": 1,
        "version": env!("CARGO_PKG_VERSION"),
        "created_at": crate::util::now_ms(),
        "files": [DB, USERS],
    });
    tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
        add(&mut tar, MANIFEST, serde_json::to_vec_pretty(&manifest)?.as_slice())?;
        add(&mut tar, DB, &db)?;
        if let Some(u) = users {
            add(&mut tar, USERS, &u)?;
        }
        Ok(tar.into_inner()?.finish()?)
    })
    .await?
}

/// Check an archive and stage it for the next start.
pub fn stage(data_dir: &Path, archive: &[u8]) -> Result<()> {
    let r = stage_inner(data_dir, archive);
    if r.is_err() {
        let _ = std::fs::remove_dir_all(data_dir.join(STAGED));
    }
    r
}

fn stage_inner(data_dir: &Path, archive: &[u8]) -> Result<()> {
    let staged = data_dir.join(STAGED);
    let _ = std::fs::remove_dir_all(&staged);
    std::fs::create_dir_all(&staged)?;
    let mut found_db = false;
    let mut found_manifest = false;
    let mut total = 0usize;
    let mut tar = tar::Archive::new(GzDecoder::new(archive));
    for entry in tar.entries().context("not a Hydrogen backup")? {
        let mut entry = entry?;
        let name = entry.path()?.to_string_lossy().to_string();
        if ![DB, USERS, MANIFEST].contains(&name.as_str()) {
            bail!("unexpected file {name:?} in backup");
        }
        let mut buf = Vec::new();
        entry.by_ref().take((MAX_SIZE - total) as u64 + 1).read_to_end(&mut buf)?;
        total += buf.len();
        if total > MAX_SIZE {
            bail!("backup is too large");
        }
        match name.as_str() {
            DB => {
                if !buf.starts_with(b"SQLite format 3\0") {
                    bail!("backup database is not SQLite");
                }
                found_db = true;
            }
            MANIFEST => {
                let m: serde_json::Value = serde_json::from_slice(&buf).context("bad manifest")?;
                if m["format"] != 1 {
                    bail!("unsupported backup format {}", m["format"]);
                }
                found_manifest = true;
            }
            _ => {
                serde_json::from_slice::<serde_json::Value>(&buf).context("bad mqtt_users.json")?;
            }
        }
        std::fs::write(staged.join(&name), buf)?;
    }
    if !found_db || !found_manifest {
        let _ = std::fs::remove_dir_all(&staged);
        bail!("not a Hydrogen backup");
    }
    Ok(())
}

/// Called at startup before the database is opened. Returns true if a restore happened.
pub fn apply_staged(data_dir: &Path) -> Result<bool> {
    let staged = data_dir.join(STAGED);
    if !staged.join(DB).exists() {
        return Ok(false);
    }
    // Keep the previous database next to it in case the restore was a mistake.
    let db = data_dir.join(DB);
    if db.exists() {
        let keep: PathBuf = data_dir.join(format!("hydrogen.before-restore-{}.db", crate::util::now_ms() / 1000));
        std::fs::rename(&db, keep)?;
    }
    for ext in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(data_dir.join(format!("{DB}{ext}")));
    }
    std::fs::rename(staged.join(DB), &db)?;
    if staged.join(USERS).exists() {
        std::fs::rename(staged.join(USERS), data_dir.join(USERS))?;
    }
    std::fs::remove_dir_all(&staged)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_garbage_and_foreign_files() {
        let dir = std::env::temp_dir().join(format!("h2-backup-{}", crate::util::random_token()[..8].to_string()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(stage(&dir, b"not a tarball").is_err());

        let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
        add(&mut tar, "../../etc/passwd", b"x").ok();
        add(&mut tar, "evil.sh", b"x").unwrap();
        let bad = tar.into_inner().unwrap().finish().unwrap();
        assert!(stage(&dir, &bad).is_err());
        assert!(!apply_staged(&dir).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
