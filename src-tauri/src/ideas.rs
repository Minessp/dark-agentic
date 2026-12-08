//! Outlier hunting: videos that beat their own channel's typical views.
use crate::{db::Db, tools};
use rusqlite::params;
use serde::Serialize;
use serde_json::Value;
use std::{collections::HashMap, time::Duration};
use tauri::{AppHandle, Manager, State};

#[derive(Serialize)]
pub struct Idea {
    id: i64,
    niche: String,
    video_id: String,
    title: String,
    channel_title: String,
    views: i64,
    outlier_x: Option<f64>,
}

/// Runs yt-dlp and parses one JSON object per output line.
async fn ytdlp(args: &[&str]) -> Result<Vec<Value>, String> {
    let bin = which::which("yt-dlp").map_err(|_| "yt-dlp não encontrado. Veja Config.")?;
    let fut = tools::command(&bin).args(args).args(["--flat-playlist", "--dump-json", "--no-warnings"]).env("PYTHONUTF8", "1").output();
    let out = tokio::time::timeout(Duration::from_secs(120), fut).await.map_err(|_| "yt-dlp demorou demais")?.map_err(|e| e.to_string())?;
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

/// Median views of a channel's latest uploads.
async fn channel_median(channel_id: &str) -> Option<f64> {
    let url = format!("https://www.youtube.com/channel/{channel_id}/videos");
    let items = ytdlp(&[&url, "-I", "1:15"]).await.ok()?;
    median(items.iter().filter_map(|v| v["view_count"].as_i64()).collect())
}

#[tauri::command]
pub async fn hunt_ideas(app: AppHandle, niche: String, count: Option<u32>) -> Result<Vec<Idea>, String> {
    let niche = niche.trim().to_owned();
    if niche.is_empty() {
        return Err("Informe um nicho".into());
    }
    let query = format!("ytsearch{}:{niche}", count.unwrap_or(30).clamp(5, 60));
    let found = ytdlp(&[&query]).await?;
    if found.is_empty() {
        return Err("Nenhum vídeo encontrado (verifique a conexão ou o yt-dlp)".into());
    }

    let mut channels: Vec<String> = found.iter().filter_map(|v| v["channel_id"].as_str().map(str::to_owned)).collect();
    channels.sort();
    channels.dedup();
    let mut medians: HashMap<String, f64> = HashMap::new();
    for batch in channels.chunks(6) {
        let res = futures::future::join_all(batch.iter().map(|c| channel_median(c))).await;
        medians.extend(batch.iter().cloned().zip(res).filter_map(|(c, m)| Some((c, m?))));
    }

    {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        for v in &found {
            let (Some(id), Some(title)) = (v["id"].as_str(), v["title"].as_str()) else { continue };
            let views = v["view_count"].as_i64().unwrap_or(0);
            let outlier = v["channel_id"].as_str().and_then(|c| medians.get(c)).map(|m| views as f64 / m);
            c.execute(
                "INSERT INTO ideas (niche, video_id, title, channel_title, views, outlier_x) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(video_id) DO UPDATE SET niche = excluded.niche, views = excluded.views, outlier_x = excluded.outlier_x, found_at = datetime('now')",
                params![niche, id, title, v["channel"].as_str().unwrap_or_default(), views, outlier],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    list_ideas(app.state::<Db>(), Some(niche))
}

#[tauri::command]
pub fn list_ideas(db: State<Db>, niche: Option<String>) -> Result<Vec<Idea>, String> {
    let c = db.0.lock().unwrap();
    let mut st = c
        .prepare(
            "SELECT id, niche, video_id, title, channel_title, views, outlier_x FROM ideas
             WHERE ?1 IS NULL OR niche = ?1 ORDER BY outlier_x IS NULL, outlier_x DESC, views DESC LIMIT 300",
        )
        .map_err(|e| e.to_string())?;
    st.query_map([niche], |r| {
        Ok(Idea { id: r.get(0)?, niche: r.get(1)?, video_id: r.get(2)?, title: r.get(3)?, channel_title: r.get(4)?, views: r.get(5)?, outlier_x: r.get(6)? })
    })
    .and_then(|rows| rows.collect())
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_niches(db: State<Db>) -> Result<Vec<String>, String> {
    let c = db.0.lock().unwrap();
    let mut st = c.prepare("SELECT niche FROM ideas GROUP BY niche ORDER BY max(found_at) DESC").map_err(|e| e.to_string())?;
    st.query_map([], |r| r.get(0)).and_then(|rows| rows.collect()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn median_ignores_missing_views() {
        assert_eq!(super::median(vec![0, 10, 30, 20]), Some(20.0));
        assert_eq!(super::median(vec![10, 20, 30, 40]), Some(25.0));
        assert_eq!(super::median(vec![0]), None);
    }
}
