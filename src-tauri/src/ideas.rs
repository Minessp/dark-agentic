//! Viral & outlier hunting: recent high-traction videos in a niche.
use crate::{db::Db, tools};
use chrono::{Local, NaiveDate};
use rusqlite::params;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State};

/// Default time window for recommended viral videos: 2 months (60 days).
pub const DEFAULT_MAX_AGE_DAYS: u32 = 60;
/// Default absolute view floor for a video to count as viral in the niche.
pub const DEFAULT_MIN_VIEWS: i64 = 10_000;
const MIN_OUTLIER_X: f64 = 1.5;
const MIN_OUTLIER_VIEWS: i64 = 1_000;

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
pub(crate) async fn ytdlp(args: &[&str]) -> Result<Vec<Value>, String> {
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
    if !out.status.success() && out.stdout.is_empty() {
        return Err("Falha na consulta ao YouTube pelo yt-dlp".into());
    }
    Ok(out.stdout.split(|&byte| byte == b'\n').filter_map(|line| serde_json::from_slice(line).ok()).collect())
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

pub fn resolve_min_views(min_views: Option<i64>) -> i64 {
    match min_views {
        Some(v) => v.max(0),
        None => DEFAULT_MIN_VIEWS,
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

/// A video counts as viral when it hits the absolute view threshold (default 10k+) OR beats its
/// own channel's median by ≥ 1.5x (catching breakout videos on smaller channels too).
pub fn is_viral(views: i64, outlier_x: Option<f64>, min_views: i64) -> bool {
    if min_views == 0 {
        return views > 0;
    }
    views >= min_views || outlier_x.is_some_and(|x| x >= MIN_OUTLIER_X && views >= MIN_OUTLIER_VIEWS)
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

const STOP_WORDS: &[&str] = &[
    "de", "do", "da", "dos", "das", "e", "em", "no", "na", "nos", "nas", "para", "por", "com", "sobre", "um", "uma", "o", "a", "os", "as",
    "the", "of", "and", "in", "on", "to", "for", "with", "about", "a", "an",
    "y", "en", "el", "la", "los", "las", "del", "con", "sobre",
];

const GENRE_MODIFIERS: &[&str] = &[
    "curiosidades", "curiosidade", "misterios", "mistérios", "misterio", "mistério", "fatos", "historia", "história",
    "documentario", "documentário", "explicado", "noticias", "notícias", "dicas", "segredos", "teorias", "shorts",
    "facts", "mystery", "mysteries", "explained", "stories", "news", "tips", "secrets", "documentary",
];

/// Splits a multi-keyword niche into focused YouTube search queries so YouTube's strict AND
/// matching does not starve results when the user enters several topics at once
/// (e.g. `"ciencia espaco universo corpo humano curiosidades"` or `"ciência, espaço, universo"`).
pub fn expand_niche_queries(niche: &str) -> Vec<String> {
    let trimmed = niche.trim();
    if trimmed.is_empty() {
        return vec![];
    }

    let mut out: Vec<String> = vec![];
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |q: String| {
        let clean: String = q.split_whitespace().collect::<Vec<_>>().join(" ");
        let key = clean.to_ascii_lowercase();
        if !clean.is_empty() && seen.insert(key) {
            out.push(clean);
        }
    };

    // 1. Explicit list separators: commas, semicolons, pipes, or slashes.
    let explicit: Vec<&str> = trimmed
        .split([',', ';', '|', '/'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if explicit.len() >= 2 {
        for part in explicit.into_iter().take(6) {
            push(part.to_owned());
        }
        return out;
    }

    let tokens: Vec<&str> = trimmed
        .split_whitespace()
        .filter(|w| !STOP_WORDS.contains(&w.to_ascii_lowercase().as_str()))
        .collect();

    // Short queries (1-3 meaningful words) work well directly on YouTube.
    if tokens.len() <= 3 {
        push(trimmed.to_owned());
        return out;
    }

    // 2. Multi-keyword query (4+ words): keep full query plus focused sub-queries.
    push(trimmed.to_owned());

    let last_is_modifier = tokens
        .last()
        .is_some_and(|w| GENRE_MODIFIERS.contains(&w.to_ascii_lowercase().as_str()));
    let first_is_modifier = !last_is_modifier
        && tokens
            .first()
            .is_some_and(|w| GENRE_MODIFIERS.contains(&w.to_ascii_lowercase().as_str()));

    if last_is_modifier || first_is_modifier {
        let (modifier, topics) = if last_is_modifier {
            (tokens[tokens.len() - 1], &tokens[..tokens.len() - 1])
        } else {
            (tokens[0], &tokens[1..])
        };
        if topics.len() <= 3 {
            for t in topics {
                push(format!("{t} {modifier}"));
            }
        } else {
            // Pair the first topics individually with the modifier and keep the tail pair together
            // (e.g. "corpo humano curiosidades") while capping total queries at 5.
            let split = topics.len().saturating_sub(2).min(3);
            for t in &topics[..split] {
                push(format!("{t} {modifier}"));
            }
            push(format!("{} {modifier}", topics[split..].join(" ")));
        }
    } else {
        // Group consecutive tokens into 2-word sub-queries; if odd count, overlap the last pair.
        let mut i = 0;
        while i + 1 < tokens.len() {
            push(format!("{} {}", tokens[i], tokens[i + 1]));
            i += 2;
        }
        if tokens.len() % 2 == 1 {
            let n = tokens.len();
            push(format!("{} {}", tokens[n - 2], tokens[n - 1]));
        }
    }

    out.truncate(5);
    out
}

/// Fetches candidate videos from YouTube tailored to the requested recency window.
/// Multi-keyword niches are automatically expanded into focused sub-queries and merged.
async fn fetch_candidates(niche: &str, count: u32, max_age: Option<u32>) -> Result<Vec<Value>, String> {
    let queries = expand_niche_queries(niche);
    let multi = queries.len() > 1;
    let per_query = if multi { count.clamp(12, 20) } else { count.clamp(15, 40) };
    let range = format!("1:{per_query}");

    let mut urls: Vec<String> = Vec::new();
    for (idx, q) in queries.iter().enumerate() {
        let sps: &[&str] = match max_age {
            Some(1..=7) => &[SP_WEEK_VIEWS, SP_WEEK_RELEVANCE],
            Some(8..=31) => &[SP_MONTH_VIEWS, SP_MONTH_RELEVANCE],
            Some(32..=365) => {
                if multi && idx > 0 {
                    &[SP_MONTH_VIEWS, SP_YEAR_VIEWS]
                } else {
                    &[SP_MONTH_VIEWS, SP_MONTH_RELEVANCE, SP_YEAR_RELEVANCE]
                }
            }
            _ => &[SP_YEAR_VIEWS],
        };
        for sp in sps {
            urls.push(youtube_search_url(q, sp));
        }
    }

    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for batch in urls.chunks(6) {
        let results = futures::future::join_all(batch.iter().map(|u| {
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
    }

    // For all-time / >1 year searches, or if filtered URL searches yielded nothing, also query ytsearch.
    if max_age.is_none_or(|d| d > 365) || found.is_empty() {
        for q in queries.iter().take(3) {
            let query = format!("ytsearch{}:{q}", if multi { 15 } else { count.clamp(15, 60) });
            if let Ok(items) = ytdlp(&[&query]).await {
                for item in items {
                    if let Some(id) = item["id"].as_str() {
                        if seen.insert(id.to_owned()) {
                            found.push(item);
                        }
                    }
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
pub async fn hunt_ideas(
    app: AppHandle,
    niche: String,
    count: Option<u32>,
    max_age_days: Option<u32>,
    min_views: Option<i64>,
) -> Result<Vec<Idea>, String> {
    let niche = niche.trim().to_owned();
    if niche.is_empty() {
        return Err("Informe um nicho".into());
    }
    let count = count.unwrap_or(30).clamp(5, 60);
    let max_age = resolve_max_age_days(max_age_days);
    let min_v = resolve_min_views(min_views);
    let today = Local::now().date_naive();
    let cutoff = cutoff_date(today, max_age_days);

    let found = fetch_candidates(&niche, count, max_age).await?;
    if found.is_empty() {
        return Err("Nenhum vídeo encontrado (verifique a conexão ou o yt-dlp)".into());
    }

    // Filter by recency BEFORE computing channel medians to save time and enforce the time window.
    let mut recent: Vec<(Value, Option<NaiveDate>)> = found
        .into_iter()
        .filter_map(|v| {
            let pub_date = extract_published_date(&v);
            within_max_age(pub_date, cutoff).then_some((v, pub_date))
        })
        .collect();

    if recent.is_empty() {
        let period = max_age.map(|d| format!("nos últimos {d} dias")).unwrap_or_else(|| "no período escolhido".into());
        return Err(format!("Nenhum vídeo encontrado {period} para \"{niche}\". Tente ampliar o período ou variar as palavras-chave."));
    }

    // Prioritize higher-view candidates first and cap channel median lookups so hunting stays snappy.
    recent.sort_by(|a, b| b.0["view_count"].as_i64().unwrap_or(0).cmp(&a.0["view_count"].as_i64().unwrap_or(0)));
    recent.truncate((count as usize).max(40));

    let mut channels: Vec<String> = Vec::new();
    for (v, _) in &recent {
        if let Some(cid) = v["channel_id"].as_str() {
            if !channels.iter().any(|c| c == cid) {
                channels.push(cid.to_owned());
                if channels.len() >= 24 {
                    break;
                }
            }
        }
    }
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
            if !is_viral(views, outlier, min_v) {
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
            "Nenhum vídeo viral (≥ {min_v} views ou outlier ≥ 1.5x) encontrado {period} para \"{niche}\". Tente ampliar o período ou testar outras palavras-chave."
        ));
    }

    let _ = app.emit("ideas", &niche);
    list_ideas(app.state::<Db>(), Some(niche), max_age_days, min_views)
}

pub fn query_ideas(
    c: &rusqlite::Connection,
    niche: Option<String>,
    max_age_days: Option<u32>,
    min_views: Option<i64>,
    today: NaiveDate,
) -> Result<Vec<Idea>, String> {
    let cutoff = cutoff_date(today, max_age_days).map(|d| d.format("%Y-%m-%d").to_string());
    let min_v = resolve_min_views(min_views);
    let mut st = c
        .prepare(
            "SELECT id, niche, video_id, title, channel_title, views, outlier_x, published_at FROM ideas
             WHERE (?1 IS NULL OR niche = ?1)
               AND (?2 IS NULL OR (published_at IS NOT NULL AND published_at >= ?2))
               AND (
                    (?3 = 0 AND views > 0)
                 OR views >= ?3
                 OR (outlier_x IS NOT NULL AND outlier_x >= 1.5 AND views >= 1000)
               )
             ORDER BY
               CASE WHEN outlier_x IS NOT NULL AND outlier_x >= 1.5 THEN 0 ELSE 1 END,
               CASE WHEN outlier_x IS NOT NULL AND outlier_x >= 1.5 THEN outlier_x ELSE 0 END DESC,
               views DESC
             LIMIT 300",
        )
        .map_err(|e| e.to_string())?;
    st.query_map(params![niche, cutoff, min_v], |r| {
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
pub fn list_ideas(db: State<Db>, niche: Option<String>, max_age_days: Option<u32>, min_views: Option<i64>) -> Result<Vec<Idea>, String> {
    let c = db.0.lock().unwrap();
    query_ideas(&c, niche, max_age_days, min_views, Local::now().date_naive())
}

#[tauri::command]
pub fn list_niches(db: State<Db>) -> Result<Vec<String>, String> {
    let c = db.0.lock().unwrap();
    let mut st = c.prepare("SELECT niche FROM ideas GROUP BY niche ORDER BY max(found_at) DESC").map_err(|e| e.to_string())?;
    st.query_map([], |r| r.get(0)).and_then(|rows| rows.collect()).map_err(|e| e.to_string())
}

fn remove_niche(c: &rusqlite::Connection, niche: &str) -> Result<usize, String> {
    c.execute("DELETE FROM ideas WHERE niche = ?1", [niche]).map_err(|e| e.to_string())
}

fn remove_all_niches(c: &rusqlite::Connection) -> Result<usize, String> {
    c.execute("DELETE FROM ideas", []).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_niche(app: AppHandle, db: State<Db>, niche: String) -> Result<usize, String> {
    let deleted = {
        let c = db.0.lock().unwrap();
        remove_niche(&c, &niche)?
    };
    let _ = app.emit("ideas", "");
    Ok(deleted)
}

#[tauri::command]
pub fn clear_niches(app: AppHandle, db: State<Db>) -> Result<usize, String> {
    let deleted = {
        let c = db.0.lock().unwrap();
        remove_all_niches(&c)?
    };
    let _ = app.emit("ideas", "");
    Ok(deleted)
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

        // >= 10k views qualifies even on big channels with modest outlier_x
        assert!(is_viral(74_000, Some(0.8), DEFAULT_MIN_VIEWS));
        assert!(is_viral(12_000, None, DEFAULT_MIN_VIEWS));
        // Smaller channel breakout (>= 1.5x and >= 1k views) also qualifies
        assert!(is_viral(3_500, Some(2.4), DEFAULT_MIN_VIEWS));
        // Low-view non-outliers are filtered out
        assert!(!is_viral(400, Some(3.2), DEFAULT_MIN_VIEWS));
        assert!(!is_viral(4_000, Some(0.9), DEFAULT_MIN_VIEWS));
        assert!(!is_viral(4_000, None, DEFAULT_MIN_VIEWS));
    }

    #[test]
    fn expands_multi_keyword_niches_into_focused_subqueries() {
        assert_eq!(expand_niche_queries("ciencia"), vec!["ciencia"]);
        assert_eq!(expand_niche_queries("mistérios do espaço"), vec!["mistérios do espaço"]);

        let multi = expand_niche_queries("ciencia espaco universo corpo humano curiosidades");
        assert_eq!(
            multi,
            vec![
                "ciencia espaco universo corpo humano curiosidades",
                "ciencia curiosidades",
                "espaco curiosidades",
                "universo curiosidades",
                "corpo humano curiosidades",
            ]
        );

        let geo = expand_niche_queries("geopolitica mapas fronteiras curiosidades");
        assert_eq!(
            geo,
            vec![
                "geopolitica mapas fronteiras curiosidades",
                "geopolitica curiosidades",
                "mapas curiosidades",
                "fronteiras curiosidades",
            ]
        );

        let comma = expand_niche_queries("ciência, espaço, corpo humano");
        assert_eq!(comma, vec!["ciência", "espaço", "corpo humano"]);

        let plain = expand_niche_queries("financas investimentos bolsa cripto renda");
        assert_eq!(
            plain,
            vec![
                "financas investimentos bolsa cripto renda",
                "financas investimentos",
                "bolsa cripto",
                "cripto renda",
            ]
        );
    }

    #[test]
    fn query_ideas_enforces_recency_and_viral_threshold() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        c.execute(
            "INSERT INTO ideas (niche, video_id, title, channel_title, views, outlier_x, published_at) VALUES
             ('misterios', 'recent_outlier', 'Outlier recente', 'C1', 50000, 4.2, '2026-11-20'),
             ('misterios', 'recent_big', 'Grande recente', 'C4', 80000, 0.9, '2026-12-02'),
             ('misterios', 'old_viral', 'Viral antigo', 'C2', 90000, 5.1, '2026-07-01'),
             ('misterios', 'recent_flop', 'Recente fraco', 'C3', 2000, 0.4, '2026-12-01')",
            [],
        )
        .unwrap();

        let default_list = query_ideas(&c, Some("misterios".into()), None, None, today).unwrap();
        assert_eq!(default_list.len(), 2);
        assert_eq!(default_list[0].video_id, "recent_outlier");
        assert_eq!(default_list[1].video_id, "recent_big");

        let expanded = query_ideas(&c, Some("misterios".into()), Some(180), None, today).unwrap();
        assert_eq!(expanded.len(), 3);
        assert_eq!(expanded[0].video_id, "old_viral");
    }

    #[test]
    fn deletes_single_niche_and_clears_all_niches() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute(
            "INSERT INTO ideas (niche, video_id, title, channel_title, views) VALUES
             ('ciencia', 'v1', 'A', 'C1', 20000),
             ('ciencia', 'v2', 'B', 'C1', 30000),
             ('historia', 'v3', 'C', 'C2', 40000)",
            [],
        )
        .unwrap();

        assert_eq!(remove_niche(&c, "ciencia").unwrap(), 2);
        let left: i64 = c.query_row("SELECT count(*) FROM ideas", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 1);

        assert_eq!(remove_all_niches(&c).unwrap(), 1);
        let after_clear: i64 = c.query_row("SELECT count(*) FROM ideas", [], |r| r.get(0)).unwrap();
        assert_eq!(after_clear, 0);
    }
}
