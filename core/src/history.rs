//! History downsampling and queries.
//!
//! Raw samples live 7 days, 5-minute buckets 90 days, hourly buckets forever.
//! Bucket means are time-weighted: a value counts for as long as it was held.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde::Serialize;
use serde_json::Value;
use sqlx::Row;

use crate::db::{self, Db};
use crate::util::now_ms;
use crate::App;

pub const MIN: i64 = 60_000;
pub const B5M: i64 = 5 * MIN;
pub const B1H: i64 = 60 * MIN;
pub const DAY: i64 = 24 * B1H;

#[derive(Debug, Clone, Copy)]
pub struct Retention {
    pub raw_ms: i64,
    pub five_min_ms: i64,
}

impl Default for Retention {
    fn default() -> Self {
        Self { raw_ms: 7 * DAY, five_min_ms: 90 * DAY }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bucket {
    pub ts: i64,
    pub mean: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub last: Option<String>,
}

#[derive(Debug, Clone)]
struct Sample {
    ts: i64,
    num: Option<f64>,
    txt: Option<String>,
}

impl Sample {
    fn last_text(&self) -> Option<String> {
        self.txt.clone().or_else(|| self.num.map(fmt_num))
    }
}

fn fmt_num(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// Aggregate one entity's samples into buckets of `size` covering [from, to).
/// `carry` is the last sample before `from`, if any.
fn aggregate(carry: Option<Sample>, samples: &[Sample], from: i64, to: i64, size: i64) -> Vec<Bucket> {
    let mut out = Vec::new();
    let mut cur = carry;
    let mut i = 0;
    let mut start = from;
    while start < to {
        let end = start + size;
        let mut weighted = 0.0;
        let mut weight = 0i64;
        let mut min: Option<f64> = None;
        let mut max: Option<f64> = None;
        let mut seen = false;
        let mut t = start;
        loop {
            let next = samples.get(i).filter(|s| s.ts < end);
            let seg_end = next.map(|s| s.ts.max(start)).unwrap_or(end);
            if let Some(c) = &cur {
                if seg_end > t || next.is_none() {
                    seen = true;
                    if let Some(n) = c.num {
                        weighted += n * (seg_end - t) as f64;
                        weight += seg_end - t;
                        min = Some(min.map_or(n, |m: f64| m.min(n)));
                        max = Some(max.map_or(n, |m: f64| m.max(n)));
                    }
                }
            }
            match next {
                Some(s) => {
                    cur = Some(s.clone());
                    t = seg_end;
                    i += 1;
                    if let Some(n) = s.num {
                        seen = true;
                        min = Some(min.map_or(n, |m: f64| m.min(n)));
                        max = Some(max.map_or(n, |m: f64| m.max(n)));
                    } else {
                        seen = true;
                    }
                }
                None => break,
            }
        }
        if seen {
            let mean = if weight > 0 { Some(weighted / weight as f64) } else { cur.as_ref().and_then(|c| c.num) };
            out.push(Bucket { ts: start, mean, min, max, last: cur.as_ref().and_then(Sample::last_text) });
        }
        start = end;
    }
    out
}

/// Roll 5-minute buckets up into an hour.
fn rollup(rows: &[Bucket], hour: i64) -> Bucket {
    let means: Vec<f64> = rows.iter().filter_map(|b| b.mean).collect();
    Bucket {
        ts: hour,
        mean: if means.is_empty() { None } else { Some(means.iter().sum::<f64>() / means.len() as f64) },
        min: rows.iter().filter_map(|b| b.min).reduce(f64::min),
        max: rows.iter().filter_map(|b| b.max).reduce(f64::max),
        last: rows.last().and_then(|b| b.last.clone()),
    }
}

async fn insert_bucket(conn: &mut sqlx::SqliteConnection, table: &str, eid: i64, b: &Bucket) -> Result<()> {
    sqlx::query(&format!("INSERT OR REPLACE INTO {table} (eid, ts, mean, min, max, last) VALUES (?, ?, ?, ?, ?, ?)"))
        .bind(eid)
        .bind(b.ts)
        .bind(b.mean)
        .bind(b.min)
        .bind(b.max)
        .bind(&b.last)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Fill 5-minute buckets for every completed bucket up to `now`.
async fn downsample_5m(db: &Db, now: i64) -> Result<()> {
    let until = (now / B5M) * B5M;
    let from = match db::kv_get(db, "history.5m_until").await? {
        Some(s) => s.parse().unwrap_or(until),
        None => match sqlx::query_scalar::<_, Option<i64>>("SELECT min(ts) FROM history_raw").fetch_one(db).await? {
            Some(t) => (t / B5M) * B5M,
            None => until,
        },
    };
    if from >= until {
        return Ok(());
    }
    let eids: Vec<i64> = sqlx::query_scalar("SELECT DISTINCT eid FROM history_raw WHERE ts < ?").bind(until).fetch_all(db).await?;
    let mut tx = db.begin().await?;
    for eid in eids {
        let carry = sqlx::query("SELECT ts, num, txt FROM history_raw WHERE eid = ? AND ts < ? ORDER BY ts DESC LIMIT 1")
            .bind(eid)
            .bind(from)
            .fetch_optional(&mut *tx)
            .await?
            .map(|r| Sample { ts: r.get(0), num: r.get(1), txt: r.get(2) });
        let samples: Vec<Sample> =
            sqlx::query("SELECT ts, num, txt FROM history_raw WHERE eid = ? AND ts >= ? AND ts < ? ORDER BY ts")
                .bind(eid)
                .bind(from)
                .bind(until)
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .map(|r| Sample { ts: r.get(0), num: r.get(1), txt: r.get(2) })
                .collect();
        // Skip the empty prefix before the entity's first sample.
        let start = match (&carry, samples.first()) {
            (Some(_), _) => from,
            (None, Some(s)) => (s.ts / B5M) * B5M,
            (None, None) => continue,
        };
        for b in aggregate(carry, &samples, start, until, B5M) {
            insert_bucket(&mut tx, "history_5m", eid, &b).await?;
        }
    }
    db::kv_set(&mut *tx, "history.5m_until", &until.to_string()).await?;
    tx.commit().await?;
    Ok(())
}

/// Fill hourly buckets from 5-minute buckets for every completed hour.
async fn downsample_1h(db: &Db) -> Result<()> {
    let done_5m: i64 = match db::kv_get(db, "history.5m_until").await? {
        Some(s) => s.parse()?,
        None => return Ok(()),
    };
    let until = (done_5m / B1H) * B1H;
    let from = match db::kv_get(db, "history.1h_until").await? {
        Some(s) => s.parse().unwrap_or(until),
        None => match sqlx::query_scalar::<_, Option<i64>>("SELECT min(ts) FROM history_5m").fetch_one(db).await? {
            Some(t) => (t / B1H) * B1H,
            None => until,
        },
    };
    if from >= until {
        return Ok(());
    }
    let rows = sqlx::query("SELECT eid, ts, mean, min, max, last FROM history_5m WHERE ts >= ? AND ts < ? ORDER BY eid, ts")
        .bind(from)
        .bind(until)
        .fetch_all(db)
        .await?;
    let mut tx = db.begin().await?;
    let mut group: Vec<Bucket> = Vec::new();
    let mut key: Option<(i64, i64)> = None;
    for r in rows {
        let eid: i64 = r.get(0);
        let b = Bucket { ts: r.get(1), mean: r.get(2), min: r.get(3), max: r.get(4), last: r.get(5) };
        let k = (eid, (b.ts / B1H) * B1H);
        if key.is_some() && key != Some(k) {
            let (e, h) = key.unwrap();
            insert_bucket(&mut tx, "history_1h", e, &rollup(&group, h)).await?;
            group.clear();
        }
        key = Some(k);
        group.push(b);
    }
    if let Some((e, h)) = key {
        insert_bucket(&mut tx, "history_1h", e, &rollup(&group, h)).await?;
    }
    db::kv_set(&mut *tx, "history.1h_until", &until.to_string()).await?;
    tx.commit().await?;
    Ok(())
}

async fn prune(db: &Db, now: i64, r: Retention) -> Result<()> {
    // Keep each entity's newest raw sample so a long-unchanged value can still carry forward.
    sqlx::query(
        "DELETE FROM history_raw WHERE ts < ? AND ts < (SELECT max(h2.ts) FROM history_raw h2 WHERE h2.eid = history_raw.eid)",
    )
    .bind(now - r.raw_ms)
    .execute(db)
    .await?;
    sqlx::query("DELETE FROM history_5m WHERE ts < ?").bind(now - r.five_min_ms).execute(db).await?;
    Ok(())
}

pub async fn maintain(db: &Db, now: i64, r: Retention) -> Result<()> {
    downsample_5m(db, now).await?;
    downsample_1h(db).await?;
    prune(db, now, r).await
}

pub async fn run(app: Arc<App>) {
    let mut tick = tokio::time::interval(Duration::from_secs(300));
    loop {
        tokio::select! {
            _ = tick.tick() => {
                if let Err(e) = maintain(&app.db, now_ms(), app.config.retention).await {
                    tracing::error!(error = %e, "history maintenance failed");
                }
            }
            _ = app.shutdown.cancelled() => break,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    Raw,
    #[serde(rename = "5m")]
    FiveMin,
    #[serde(rename = "1h")]
    Hour,
}

#[derive(Debug, Serialize)]
pub struct Series {
    pub entity_id: String,
    pub resolution: Resolution,
    /// Raw: [ts, value]. Buckets: [ts, mean, min, max, last].
    pub points: Vec<Value>,
}

/// Query history for one entity. Picks the finest resolution that covers `start`
/// unless one is requested.
pub async fn query(db: &Db, entity_id: &str, start: i64, end: i64, res: Option<Resolution>, now: i64, r: Retention) -> Result<Series> {
    let res = res.unwrap_or(if start >= now - r.raw_ms {
        Resolution::Raw
    } else if start >= now - r.five_min_ms {
        Resolution::FiveMin
    } else {
        Resolution::Hour
    });
    let eid: Option<i64> = sqlx::query_scalar("SELECT id FROM history_keys WHERE entity_id = ?").bind(entity_id).fetch_optional(db).await?;
    let mut points = Vec::new();
    if let Some(eid) = eid {
        match res {
            Resolution::Raw => {
                // Include the value in effect at `start`.
                let prior = sqlx::query("SELECT ts, num, txt FROM history_raw WHERE eid = ? AND ts < ? ORDER BY ts DESC LIMIT 1")
                    .bind(eid)
                    .bind(start)
                    .fetch_optional(db)
                    .await?;
                let rows = sqlx::query("SELECT ts, num, txt FROM history_raw WHERE eid = ? AND ts >= ? AND ts <= ? ORDER BY ts")
                    .bind(eid)
                    .bind(start)
                    .bind(end)
                    .fetch_all(db)
                    .await?;
                for (i, r) in prior.into_iter().chain(rows).enumerate() {
                    let ts: i64 = if i == 0 { r.get::<i64, _>(0).max(start) } else { r.get(0) };
                    let num: Option<f64> = r.get(1);
                    let txt: Option<String> = r.get(2);
                    let v = match (num, txt) {
                        (Some(n), _) => serde_json::json!(n),
                        (None, Some(t)) => Value::String(t),
                        _ => Value::Null,
                    };
                    points.push(serde_json::json!([ts, v]));
                }
            }
            Resolution::FiveMin | Resolution::Hour => {
                let table = if res == Resolution::FiveMin { "history_5m" } else { "history_1h" };
                let rows = sqlx::query(&format!(
                    "SELECT ts, mean, min, max, last FROM {table} WHERE eid = ? AND ts >= ? AND ts <= ? ORDER BY ts"
                ))
                .bind(eid)
                .bind(start)
                .bind(end)
                .fetch_all(db)
                .await?;
                for r in rows {
                    let (ts, mean, min, max, last): (i64, Option<f64>, Option<f64>, Option<f64>, Option<String>) =
                        (r.get(0), r.get(1), r.get(2), r.get(3), r.get(4));
                    points.push(serde_json::json!([ts, mean, min, max, last]));
                }
            }
        }
    }
    Ok(Series { entity_id: entity_id.to_string(), resolution: res, points })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(ts: i64, v: f64) -> Sample {
        Sample { ts, num: Some(v), txt: None }
    }

    #[test]
    fn time_weighted_mean() {
        // 10 for the first minute, 20 for the remaining four.
        let b = aggregate(None, &[n(0, 10.0), n(MIN, 20.0)], 0, B5M, B5M);
        assert_eq!(b.len(), 1);
        assert!((b[0].mean.unwrap() - 18.0).abs() < 1e-9);
        assert_eq!((b[0].min, b[0].max), (Some(10.0), Some(20.0)));
        assert_eq!(b[0].last.as_deref(), Some("20"));
    }

    #[test]
    fn carry_fills_quiet_buckets() {
        let b = aggregate(Some(n(-1, 5.0)), &[], 0, 3 * B5M, B5M);
        assert_eq!(b.len(), 3);
        assert!(b.iter().all(|x| x.mean == Some(5.0)));
    }

    #[test]
    fn text_states_keep_last() {
        let s = [
            Sample { ts: 10, num: None, txt: Some("on".into()) },
            Sample { ts: 20, num: None, txt: Some("off".into()) },
        ];
        let b = aggregate(None, &s, 0, B5M, B5M);
        assert_eq!(b[0].last.as_deref(), Some("off"));
        assert_eq!(b[0].mean, None);
    }

    #[tokio::test]
    async fn downsampling_pipeline() {
        let db = crate::db::open_memory().await.unwrap();
        sqlx::query("INSERT INTO history_keys (id, entity_id) VALUES (1, 'sensor.t')").execute(&db).await.unwrap();
        let t0 = 1_700_000_000_000 / B1H * B1H;
        // One sample per minute for two hours: value = minute index.
        for m in 0..120 {
            sqlx::query("INSERT INTO history_raw (eid, ts, num) VALUES (1, ?, ?)")
                .bind(t0 + m * MIN)
                .bind(m as f64)
                .execute(&db)
                .await
                .unwrap();
        }
        let now = t0 + 2 * B1H + 1;
        maintain(&db, now, Retention::default()).await.unwrap();

        let five: i64 = sqlx::query_scalar("SELECT count(*) FROM history_5m").fetch_one(&db).await.unwrap();
        assert_eq!(five, 24);
        let first_mean: f64 = sqlx::query_scalar("SELECT mean FROM history_5m ORDER BY ts LIMIT 1").fetch_one(&db).await.unwrap();
        assert!((first_mean - 2.0).abs() < 1e-9); // mean of 0..4

        let hours = query(&db, "sensor.t", t0, now, Some(Resolution::Hour), now, Retention::default()).await.unwrap();
        assert_eq!(hours.points.len(), 2);
        assert!((hours.points[0][1].as_f64().unwrap() - 29.5).abs() < 1e-9);

        // Running again is a no-op; pruning far in the future keeps the newest raw row.
        maintain(&db, now, Retention::default()).await.unwrap();
        prune(&db, now + 100 * DAY, Retention::default()).await.unwrap();
        let raw: i64 = sqlx::query_scalar("SELECT count(*) FROM history_raw").fetch_one(&db).await.unwrap();
        assert_eq!(raw, 1);
        let five: i64 = sqlx::query_scalar("SELECT count(*) FROM history_5m").fetch_one(&db).await.unwrap();
        assert_eq!(five, 0);
        let hourly: i64 = sqlx::query_scalar("SELECT count(*) FROM history_1h").fetch_one(&db).await.unwrap();
        assert_eq!(hourly, 2);
    }
}
