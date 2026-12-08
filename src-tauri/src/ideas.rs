//! Outlier hunting: recent viral videos that beat their own channel's typical views.
use crate::{db::Db, tools};
use chrono::{Local, NaiveDate};
use rusqlite::params;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};
use tauri::{AppHandle, Manager, State};

/// Default time window for recommended viral videos: 2 months (60 days).
pub const DEFAULT_MAX_AGE_DAYS: u32 = 60;
const MIN_VIRAL_OUTLIER_X: f64 = 1.5;
const MIN_VIRAL_VIEWS: i64 = 1_000;
const HIGH_VIRAL_VIEWS_NO_MEDIAN: i64 = 25_000;
const MEGA_VIRAL_VIEWS: i64 = 100_000;

// YouTube search `sp` protobuf filters (type=video):
const SP_WEEK_RELEVANCE: &str = "EgQIAxAB";
const SP_WEEK_VIEWS: &str = "CAMSBAgDEAE=";
const SP_MONTH_RELEVANCE: &str = "EgQIBBAB";
const SP_MONTH_VIEWS: &str = "CAMSBAgEEAE=";
const SP_YEAR_RELEVANCE: &str = "EgQIBRAB";
const SP_YEAR_VIEWS: &str = "CAMSBAgFEAE=";

#[derive(Serialize, Debug, Clone)]
pub struct Idea {
    pub id: i64,
    pub niche: String,
    pub video_id: String,
    pub title: String,
    pub channel_title: String,
    pub views: i64,
    pub outlier_x: Option<f64>,
    pub published_at: Option<String>,
}

/// Runs yt-dlp and parses one JSON object per output line.
/// Passes `youtubetab:approximate_date` so search results include approximate publish dates without extra requests.
async fn ytdlp(args: &[&str]) -> Result<Vec<Value>, String> {
    let bin = which::which("yt-dlp").map_err(|_| "yt-dlp não encontrado. Veja Config.")?;
    let fut = tools::command(&bin)
        .args(args)
        .args([
            "--flat-playlist",
            "--dump-json",
            "--no-warnings",
            "--extractor-args",
            "youtubetab:approximate_date",
        ])
        .env("PYTHONUTF8", "1")
        .output();
    let out = tokio::time::timeout(Duration::from_secs(120), fut)
        .await
        .map_err(|_| "yt-dlp demorou demais")?
        .map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
}

pub fn median(mut v: Vec<i64>) -> Option<f64> {
    v.retain(|&x| x > 0);
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    let m = v.len() / 2;
    Some(if v.len() % 2 == 0 { (v[m - 1] + v[m]) as f64 / 2.0 } else { v[m] as f64 })
}

/// Resolves `max_age_days`: `None` -> default 60 days (2 months), `Some(0)` -> no limit (`None`).
pub fn resolve_max_age_days(max_age_days: Option<u32>) -> Option<u32> {
    match max_age_days {
        Some(0) => None,
        Some(d) => Some(d.min(3650)),
        None => Some(DEFAULT_MAX_AGE_DAYS),
    }
}

pub fn cutoff_date(today: NaiveDate, max_age_days: Option<u32>) -> Option<NaiveDate> {
    resolve_max_age_days(max_age_days).map(|d| today - chrono::Duration::days(i64::from(d)))
}

pub fn within_max_age(published: Option<NaiveDate>, cutoff: Option<NaiveDate>) -> bool {
    match cutoff {
        None => true,
        Some(min_date) => published.is_some_and(|d| d >= min_date),
    }
}

/// A video counts as viral when it beats its channel's median (or has very high views when median is unavailable).
pub fn is_viral(views: i64, outlier_x: Option<f64>) -> bool {
    match outlier_x {
        Some(x) => (x >= MIN_VIRAL_OUTLIER_X && views >= MIN_VIRAL_VIEWS) || (x >= 1.0 && views >= MEGA_VIRAL_VIEWS),
        None => views >= HIGH_VIRAL_VIEWS_NO_MEDIAN,
    }
}

pub fn extract_published_date(v: &Value) -> Option<NaiveDate> {
    if let Some(s) = v["upload_date"].as_str().filter(|s| s.len() == 8) {
        if let Ok(d) = NaiveDate::parse_from_str(s, "%Y%m%d") {
            return Some(d);
        }
    }
    for key in ["timestamp", "release_timestamp"] {
        if let Some(ts) = v[key].as_i64() {
            if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
                return Some(dt.date_naive());
            }
        }
    }
    None
}

fn youtube_search_url(niche: &str, sp: &str) -> String {
    url::Url::parse_with_params("https://www.youtube.com/results", [("search_query", niche), ("sp", sp)])
        .unwrap()
        .to_string()
}

/// Fetches candidate videos from YouTube tailored to the requested recency window.
async fn fetch_candidates(niche: &str, count: u32, max_age: Option<u32>) -> Result<Vec<Value>, String> {
    let per_query = count.clamp(10, 40);
    let range = format!("1:{per_query}");

    let urls: Vec<String> = match max_age {
        Some(1..=7) => vec![youtube_search_url(niche, SP_WEEK_VIEWS), youtube_search_url(niche, SP_WEEK_RELEVANCE)],
        Some(8..=31) => vec![youtube_search_url(niche, SP_MONTH_VIEWS), youtube_search_url(niche, SP_MONTH_RELEVANCE)],
        Some(32..=365) => vec![
            youtube_search_url(niche, SP_MONTH_VIEWS),
            youtube_search_url(niche, SP_MONTH_RELEVANCE),
            youtube_search_url(niche, SP_YEAR_RELEVANCE),
        ],
        _ => vec![youtube_search_url(niche, SP_YEAR_VIEWS)],
    };

    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let results = futures::future::join_all(urls.iter().map(|u| {
        let range = range.as_str();
        async move { ytdlp(&[u.as_str(), "-I", range]).await }
    }))
    .await;
    for res in results {
        if let Ok(items) = res {
            for item in items {
                if let Some(id) = item["id"].as_str() {
                    if seen.insert(id.to_owned()) {
                        found.push(item);
                    }
                }
            }
        }
    }

    // For all-time / >1 year searches, or if filtered URL searches yielded nothing, also query ytsearch.
    if max_age.is_none_or(|d| d > 365) || found.is_empty() {
        let query = format!("ytsearch{}:{niche}", count.clamp(10, 60));
        for item in ytdlp(&[&query]).await? {
            if let Some(id) = item["id"].as_str() {
                if seen.insert(id.to_owned()) {
                    found.push(item);
                }
            }
        }
    }
    Ok(found)
}

/// Median views of a channel's latest uploads.
async fn channel_median(channel_id: &str) -> Option<f64> {
    let url = format!("https://www.youtube.com/channel/{channel_id}/videos");
    let items = ytdlp(&[&url, "-I", "1:15"]).await.ok()?;
    median(items.iter().filter_map(|v| v["view_count"].as_i64()).collect())
}

#[tauri::command]
pub async fn hunt_ideas(app: AppHandle, niche: String, count: Option<u32>, max_age_days: Option<u32>) -> Result<Vec<Idea>, String> {
    let niche = niche.trim().to_owned();
    if niche.is_empty() {
        return Err("Informe um nicho".into());
    }
    let count = count.unwrap_or(30).clamp(5, 60);
    let max_age = resolve_max_age_days(max_age_days);
    let today = Local::now().date_naive();
    let cutoff = cutoff_date(today, max_age_days);

    let found = fetch_candidates(&niche, count, max_age).await?;
    if found.is_empty() {
        return Err("Nenhum vídeo encontrado (verifique a conexão ou o yt-dlp)".into());
    }

    // Filter by recency BEFORE computing channel medians to save time and enforce the time window.
    let recent: Vec<(Value, Option<NaiveDate>)> = found
        .into_iter()
        .filter_map(|v| {
            let pub_date = extract_published_date(&v);
            within_max_age(pub_date, cutoff).then_some((v, pub_date))
        })
        .collect();

    if recent.is_empty() {
        let period = max_age.map(|d| format!("nos últimos {d} dias")).unwrap_or_else(|| "no período escolhido".into());
        return Err(format!("Nenhum vídeo encontrado {period} para \"{niche}\". Tente ampliar o período de busca."));
    }

    let mut channels: Vec<String> = recent
        .iter()
        .filter_map(|(v, _)| v["channel_id"].as_str().map(str::to_owned))
        .collect();
    channels.sort();
    channels.dedup();
    let mut medians: HashMap<String, f64> = HashMap::new();
    for batch in channels.chunks(6) {
        let res = futures::future::join_all(batch.iter().map(|c| channel_median(c))).await;
        medians.extend(batch.iter().cloned().zip(res).filter_map(|(c, m)| Some((c, m?))));
    }

    let mut saved_viral = 0usize;
    {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        for (v, pub_date) in &recent {
            let (Some(id), Some(title)) = (v["id"].as_str(), v["title"].as_str()) else { continue };
            let views = v["view_count"].as_i64().unwrap_or(0);
            let outlier = v["channel_id"].as_str().and_then(|cid| medians.get(cid)).map(|m| views as f64 / m);
            if !is_viral(views, outlier) {
                continue;
            }
            let published_str = pub_date.map(|d| d.format("%Y-%m-%d").to_string());
            c.execute(
                "INSERT INTO ideas (niche, video_id, title, channel_title, views, outlier_x, published_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(video_id) DO UPDATE SET
                   niche = excluded.niche,
                   views = excluded.views,
                   outlier_x = excluded.outlier_x,
                   published_at = coalesce(excluded.published_at, ideas.published_at),
                   found_at = datetime('now')",
                params![niche, id, title, v["channel"].as_str().unwrap_or_default(), views, outlier, published_str],
            )
            .map_err(|e| e.to_string())?;
            saved_viral += 1;
        }
    }

    if saved_viral == 0 {
        let period = max_age.map(|d| format!("nos últimos {d} dias")).unwrap_or_else(|| "no período escolhido".into());
        return Err(format!(
            "Nenhum vídeo viral (outlier ≥ 1.5x) encontrado {period} para \"{niche}\". Tente ampliar o período de busca."
        ));
    }

    list_ideas(app.state::<Db>(), Some(niche), max_age_days)
}

pub fn query_ideas(c: &rusqlite::Connection, niche: Option<String>, max_age_days: Option<u32>, today: NaiveDate) -> Result<Vec<Idea>, String> {
    let cutoff = cutoff_date(today, max_age_days).map(|d| d.format("%Y-%m-%d").to_string());
    let mut st = c
        .prepare(
            "SELECT id, niche, video_id, title, channel_title, views, outlier_x, published_at FROM ideas
             WHERE (?1 IS NULL OR niche = ?1)
               AND (?2 IS NULL OR (published_at IS NOT NULL AND published_at >= ?2))
               AND (
                    (outlier_x IS NOT NULL AND outlier_x >= 1.5 AND views >= 1000)
                 OR (outlier_x IS NOT NULL AND outlier_x >= 1.0 AND views >= 100000)
                 OR (outlier_x IS NULL AND views >= 25000)
               )
             ORDER BY outlier_x IS NULL, outlier_x DESC, views DESC
             LIMIT 300",
        )
        .map_err(|e| e.to_string())?;
    st.query_map(params![niche, cutoff], |r| {
        Ok(Idea {
            id: r.get(0)?,
            niche: r.get(1)?,
            video_id: r.get(2)?,
            title: r.get(3)?,
            channel_title: r.get(4)?,
            views: r.get(5)?,
            outlier_x: r.get(6)?,
            published_at: r.get(7)?,
        })
    })
    .and_then(|rows| rows.collect())
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_ideas(db: State<Db>, niche: Option<String>, max_age_days: Option<u32>) -> Result<Vec<Idea>, String> {
    let c = db.0.lock().unwrap();
    query_ideas(&c, niche, max_age_days, Local::now().date_naive())
}

#[tauri::command]
pub fn list_niches(db: State<Db>) -> Result<Vec<String>, String> {
    let c = db.0.lock().unwrap();
    let mut st = c.prepare("SELECT niche FROM ideas GROUP BY niche ORDER BY max(found_at) DESC").map_err(|e| e.to_string())?;
    st.query_map([], |r| r.get(0)).and_then(|rows| rows.collect()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn median_ignores_missing_views() {
        assert_eq!(median(vec![0, 10, 30, 20]), Some(20.0));
        assert_eq!(median(vec![10, 20, 30, 40]), Some(25.0));
        assert_eq!(median(vec![0]), None);
    }

    #[test]
    fn recency_defaults_to_two_months_and_allows_expanding() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let default_cutoff = cutoff_date(today, None).unwrap();
        assert_eq!(default_cutoff, NaiveDate::from_ymd_opt(2026, 10, 9).unwrap());
        assert!(within_max_age(NaiveDate::from_ymd_opt(2026, 11, 1), Some(default_cutoff)));
        assert!(!within_max_age(NaiveDate::from_ymd_opt(2026, 9, 15), Some(default_cutoff)));
        assert!(!within_max_age(None, Some(default_cutoff)));

        // Expanded window (180 days) accepts older videos; 0 disables the cap.
        let six_months = cutoff_date(today, Some(180)).unwrap();
        assert!(within_max_age(NaiveDate::from_ymd_opt(2026, 9, 15), Some(six_months)));
        assert!(cutoff_date(today, Some(0)).is_none());
        assert!(within_max_age(None, cutoff_date(today, Some(0))));
    }

    #[test]
    fn extracts_publish_date_and_filters_viral_ideas() {
        let d1 = extract_published_date(&json!({ "upload_date": "20261120" }));
        assert_eq!(d1, NaiveDate::from_ymd_opt(2026, 11, 20));
        let d2 = extract_published_date(&json!({ "timestamp": 1795132800 }));
        assert!(d2.is_some());

        assert!(is_viral(5_000, Some(3.2)));
        assert!(!is_viral(400, Some(3.2)), "tiny view count is not viral");
        assert!(!is_viral(8_000, Some(0.9)), "below channel median is not viral");
        assert!(is_viral(150_000, Some(1.1)), "mega views above median is viral");
        assert!(is_viral(30_000, None));
        assert!(!is_viral(10_000, None));
    }

    #[test]
    fn query_ideas_enforces_recency_and_viral_threshold() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        c.execute(
            "INSERT INTO ideas (niche, video_id, title, channel_title, views, outlier_x, published_at) VALUES
             ('misterios', 'recent_viral', 'Viral recente', 'C1', 50000, 4.2, '2026-11-20'),
             ('misterios', 'old_viral', 'Viral antigo', 'C2', 90000, 5.1, '2026-07-01'),
             ('misterios', 'recent_flop', 'Recente fraco', 'C3', 2000, 0.4, '2026-12-01')",
            [],
        )
        .unwrap();

        let default_list = query_ideas(&c, Some("misterios".into()), None, today).unwrap();
        assert_eq!(default_list.len(), 1);
        assert_eq!(default_list[0].video_id, "recent_viral");

        let expanded = query_ideas(&c, Some("misterios".into()), Some(180), today).unwrap();
        assert_eq!(expanded.len(), 2);
        assert_eq!(expanded[0].video_id, "old_viral");
        assert_eq!(expanded[1].video_id, "recent_viral");
    }
}
