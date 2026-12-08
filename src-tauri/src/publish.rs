//! Upload queue (YouTube native scheduling via publishAt) and analytics dashboard.
use crate::{db::Db, google, pipeline};
use rusqlite::params;
use serde::Serialize;
use serde_json::json;
use std::sync::LazyLock;
use tauri::{AppHandle, Emitter, Manager, State};

static UPLOADER: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);

/// Uploads a ready video. `publish_at` (RFC 3339, future) schedules it; `None` publishes now.
#[tauri::command]
pub fn publish_video(app: AppHandle, video_id: i64, publish_at: Option<String>) -> Result<(), String> {
    if let Some(at) = &publish_at {
        let t = chrono::DateTime::parse_from_rfc3339(at).map_err(|_| "Data de agendamento inválida")?;
        if t <= chrono::Utc::now() + chrono::Duration::minutes(15) {
            return Err("Agende pelo menos 15 minutos no futuro".into());
        }
    }
    let (status, channel_id, format): (String, Option<i64>, String) = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        c.query_row("SELECT status, channel_id, format FROM videos WHERE id = ?1", [video_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(|e| e.to_string())?
    };
    if status != "ready" {
        return Err("Só vídeos prontos podem ser publicados".into());
    }
    let channel_id = channel_id.ok_or("O molde deste vídeo não tem canal. Ligue o molde a um canal.")?;
    pipeline::set_progress(&app, video_id, "Na fila de upload");
    tauri::async_runtime::spawn(async move {
        let _turn = UPLOADER.lock().await;
        if let Err(e) = upload(&app, video_id, channel_id, format == "short", publish_at).await {
            let db = app.state::<Db>();
            let _ = db.0.lock().unwrap().execute("UPDATE videos SET error = ?1, progress = '' WHERE id = ?2", params![format!("Upload: {e}"), video_id]);
            let _ = app.emit("videos", video_id);
        }
    });
    Ok(())
}

async fn upload(app: &AppHandle, id: i64, channel_id: i64, short: bool, publish_at: Option<String>) -> Result<(), String> {
    let (title, description, tags, language): (String, String, String, String) = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        c.query_row(
            "SELECT coalesce(v.title, ''), coalesce(v.description, ''), v.tags, coalesce(m.language, 'pt-BR') FROM videos v LEFT JOIN molds m ON m.id = v.mold_id WHERE v.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|e| e.to_string())?
    };
    let tags: Vec<String> = serde_json::from_str(&tags).unwrap_or_default();
    let mut status = json!({ "privacyStatus": if publish_at.is_some() { "private" } else { "public" }, "selfDeclaredMadeForKids": false });
    if let Some(at) = &publish_at {
        status["publishAt"] = json!(at);
    }
    let meta = json!({
        "snippet": {
            "title": title.chars().take(100).collect::<String>(),
            "description": description.chars().take(4900).collect::<String>(),
            "tags": tags,
            "categoryId": "24",
            "defaultLanguage": language,
            "defaultAudioLanguage": language,
        },
        "status": status,
    });
    let dir = pipeline::video_dir(app, id);
    let yt_id = google::upload_video(app, channel_id, &dir.join("final.mp4"), &meta, |sent, total| {
        pipeline::set_progress(app, id, &format!("Enviando {}%", sent * 100 / total.max(1)));
    })
    .await?;

    let mut note = String::new();
    if !short && dir.join("thumb.jpg").exists() {
        if let Err(e) = google::set_thumbnail(app, channel_id, &yt_id, &dir.join("thumb.jpg")).await {
            note = format!("Thumbnail não aplicada ({e}). Verifique o canal por telefone em youtube.com/verify.");
        }
    }
    let new_status = if publish_at.is_some() { "scheduled" } else { "published" };
    let db = app.state::<Db>();
    db.0.lock()
        .unwrap()
        .execute(
            "UPDATE videos SET status = ?1, youtube_video_id = ?2, publish_at = ?3, progress = '', error = ?4, updated_at = datetime('now') WHERE id = ?5",
            params![new_status, yt_id, publish_at, (!note.is_empty()).then_some(note), id],
        )
        .map_err(|e| e.to_string())?;
    let _ = app.emit("videos", id);
    Ok(())
}

/// Pulls the last 28 days of analytics for every connected channel.
#[tauri::command]
pub async fn sync_analytics(app: AppHandle) -> Result<Vec<String>, String> {
    let channels: Vec<(i64, String)> = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        let mut st = c.prepare("SELECT c.id, c.name FROM channels c JOIN secrets s ON s.key = 'yt_refresh:' || c.id").map_err(|e| e.to_string())?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).and_then(|r| r.collect()).map_err(|e| e.to_string())?
    };
    let end = chrono::Local::now().date_naive();
    let start = end - chrono::Duration::days(28);
    let mut errors = vec![];
    for (id, name) in channels {
        let res = async {
            let rows = google::analytics(&app, id, &start.to_string(), &end.to_string()).await?;
            let subs = google::subscribers(&app, id).await.ok().flatten();
            let db = app.state::<Db>();
            let c = db.0.lock().unwrap();
            for (day, views, minutes, gained, revenue) in rows {
                c.execute(
                    "INSERT INTO analytics_daily (channel_id, day, views, watch_minutes, subscribers_gained, revenue) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(channel_id, day) DO UPDATE SET views = excluded.views, watch_minutes = excluded.watch_minutes,
                     subscribers_gained = excluded.subscribers_gained, revenue = excluded.revenue",
                    params![id, day, views, minutes, gained, revenue],
                )
                .map_err(|e| e.to_string())?;
            }
            if subs.is_some() {
                c.execute("UPDATE channels SET subscribers = ?1 WHERE id = ?2", params![subs, id]).map_err(|e| e.to_string())?;
            }
            Ok::<_, String>(())
        }
        .await;
        if let Err(e) = res {
            errors.push(format!("{name}: {e}"));
        }
    }
    Ok(errors)
}

#[derive(Serialize)]
pub struct ChannelStats {
    id: i64,
    name: String,
    subscribers: Option<i64>,
    views: i64,
    watch_hours: f64,
    subs_gained: i64,
    revenue: f64,
    /// (day, views, revenue) for the last 28 days.
    daily: Vec<(String, i64, f64)>,
    scheduled: i64,
    published: i64,
}

#[tauri::command]
pub fn dashboard(db: State<Db>) -> Result<Vec<ChannelStats>, String> {
    let c = db.0.lock().unwrap();
    let since = (chrono::Local::now().date_naive() - chrono::Duration::days(28)).to_string();
    let chans: Vec<(i64, String, Option<i64>)> = {
        let mut st = c.prepare("SELECT id, name, subscribers FROM channels ORDER BY name").map_err(|e| e.to_string())?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).and_then(|r| r.collect()).map_err(|e| e.to_string())?
    };
    let mut out = vec![];
    for (id, name, subscribers) in chans {
        let mut st = c.prepare("SELECT day, views, watch_minutes, subscribers_gained, revenue FROM analytics_daily WHERE channel_id = ?1 AND day >= ?2 ORDER BY day").map_err(|e| e.to_string())?;
        let rows: Vec<(String, i64, i64, i64, f64)> = st
            .query_map(params![id, since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .and_then(|r| r.collect())
            .map_err(|e| e.to_string())?;
        let count = |s: &str| c.query_row("SELECT count(*) FROM videos WHERE channel_id = ?1 AND status = ?2", params![id, s], |r| r.get(0)).unwrap_or(0);
        out.push(ChannelStats {
            id,
            name,
            subscribers,
            views: rows.iter().map(|r| r.1).sum(),
            watch_hours: rows.iter().map(|r| r.2).sum::<i64>() as f64 / 60.0,
            subs_gained: rows.iter().map(|r| r.3).sum(),
            revenue: rows.iter().map(|r| r.4).sum(),
            daily: rows.iter().map(|r| (r.0.clone(), r.1, r.4)).collect(),
            scheduled: count("scheduled"),
            published: count("published"),
        });
    }
    Ok(out)
}
