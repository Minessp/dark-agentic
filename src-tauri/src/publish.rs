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
            let msg = format!("Upload: {e}");
            let db = app.state::<Db>();
            let _ = db.0.lock().unwrap().execute("UPDATE videos SET error = ?1, progress = '' WHERE id = ?2", params![msg, video_id]);
            let _ = app.emit("video_progress", json!({ "id": video_id, "progress": "", "error": msg }));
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
    let note_opt = (!note.is_empty()).then_some(note);
    let db = app.state::<Db>();
    db.0.lock()
        .unwrap()
        .execute(
            "UPDATE videos SET status = ?1, youtube_video_id = ?2, publish_at = ?3, progress = '', error = ?4, updated_at = datetime('now') WHERE id = ?5",
            params![new_status, yt_id, publish_at, note_opt.as_deref(), id],
        )
        .map_err(|e| e.to_string())?;
    let _ = app.emit("video_progress", json!({ "id": id, "status": new_status, "progress": "", "error": note_opt }));
    let _ = app.emit("videos", id);
    let _ = app.emit("dashboard", id);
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
    let _ = app.emit("dashboard", 0);
    let _ = app.emit("channels", 0);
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

/// Marks any scheduled video whose `publish_at` has passed as `published`.
pub fn reconcile_scheduled_at(c: &rusqlite::Connection, now: chrono::DateTime<chrono::Utc>) -> Result<Vec<i64>, String> {
    let rows: Vec<(i64, String)> = {
        let mut st = c
            .prepare("SELECT id, publish_at FROM videos WHERE status = 'scheduled' AND publish_at IS NOT NULL")
            .map_err(|e| e.to_string())?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .and_then(|r| r.collect())
            .map_err(|e| e.to_string())?
    };
    let mut promoted = vec![];
    for (id, at) in rows {
        if let Ok(t) = chrono::DateTime::parse_from_rfc3339(&at) {
            if t.with_timezone(&chrono::Utc) <= now {
                let changed = c
                    .execute(
                        "UPDATE videos SET status = 'published', progress = '', updated_at = datetime('now') WHERE id = ?1 AND status = 'scheduled'",
                        [id],
                    )
                    .map_err(|e| e.to_string())?;
                if changed > 0 {
                    promoted.push(id);
                }
            }
        }
    }
    Ok(promoted)
}

pub fn reconcile_scheduled(c: &rusqlite::Connection) -> Result<Vec<i64>, String> {
    reconcile_scheduled_at(c, chrono::Utc::now())
}

/// Promotes due scheduled videos and notifies the UI when any changed.
pub fn sync_scheduled_videos(app: &AppHandle) -> Result<Vec<i64>, String> {
    let promoted = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        reconcile_scheduled(&c)?
    };
    for &id in &promoted {
        let _ = app.emit("video_progress", json!({ "id": id, "status": "published", "progress": "", "error": serde_json::Value::Null }));
    }
    if let Some(&last) = promoted.last() {
        let _ = app.emit("videos", last);
        let _ = app.emit("dashboard", last);
    }
    Ok(promoted)
}

/// Background loop that flips scheduled videos to `published` once `publish_at` arrives.
pub fn start_scheduled_watcher(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let _ = sync_scheduled_videos(&app);
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        }
    });
}

#[tauri::command]
pub fn dashboard(db: State<Db>) -> Result<Vec<ChannelStats>, String> {
    let c = db.0.lock().unwrap();
    let _ = reconcile_scheduled(&c);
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

#[derive(Serialize)]
pub struct CreatePlaylistResult {
    pub playlist: google::PlaylistInfo,
    pub added_video_ids: Vec<String>,
    pub add_errors: Vec<String>,
}

#[derive(Serialize)]
pub struct AddToPlaylistResult {
    pub playlist_id: String,
    pub added_video_ids: Vec<String>,
    pub add_errors: Vec<String>,
}

fn ensure_channel_exists(c: &rusqlite::Connection, channel_id: i64) -> Result<(), String> {
    let exists: bool = c
        .query_row("SELECT exists(SELECT 1 FROM channels WHERE id = ?1)", [channel_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if !exists {
        return Err(format!("Canal #{channel_id} não encontrado no Hub"));
    }
    Ok(())
}

/// Resolves Hub video IDs and raw YouTube video IDs into a deduplicated list of YouTube video IDs.
fn resolve_youtube_video_ids(
    c: &rusqlite::Connection,
    video_ids: &[i64],
    youtube_video_ids: &[String],
) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = vec![];
    let mut push_unique = |yt: String| {
        if !yt.is_empty() && !out.contains(&yt) {
            out.push(yt);
        }
    };
    for &vid in video_ids {
        let row: Result<(Option<String>, Option<String>), _> =
            c.query_row("SELECT youtube_video_id, title FROM videos WHERE id = ?1", [vid], |r| Ok((r.get(0)?, r.get(1)?)));
        match row {
            Ok((Some(yt), _)) if !yt.trim().is_empty() => push_unique(yt.trim().to_owned()),
            Ok((_, title)) => {
                let label = title.unwrap_or_else(|| format!("Vídeo #{vid}"));
                return Err(format!("O vídeo #{vid} (\"{label}\") ainda não foi enviado ao YouTube"));
            }
            Err(_) => return Err(format!("Vídeo #{vid} não encontrado no Hub")),
        }
    }
    for raw in youtube_video_ids {
        push_unique(raw.trim().to_owned());
    }
    Ok(out)
}

#[tauri::command]
pub async fn list_playlists(app: AppHandle, channel_id: i64) -> Result<Vec<google::PlaylistInfo>, String> {
    {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        ensure_channel_exists(&c, channel_id)?;
    }
    google::list_playlists(&app, channel_id).await
}

#[tauri::command]
pub async fn create_playlist(
    app: AppHandle,
    channel_id: i64,
    title: String,
    description: Option<String>,
    privacy_status: Option<String>,
    default_language: Option<String>,
    video_ids: Option<Vec<i64>>,
    youtube_video_ids: Option<Vec<String>>,
) -> Result<CreatePlaylistResult, String> {
    let privacy = google::normalize_privacy_status(privacy_status.as_deref())?;
    let yt_videos = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        ensure_channel_exists(&c, channel_id)?;
        resolve_youtube_video_ids(&c, video_ids.as_deref().unwrap_or(&[]), youtube_video_ids.as_deref().unwrap_or(&[]))?
    };

    let mut playlist = google::create_playlist(
        &app,
        channel_id,
        &title,
        description.as_deref().unwrap_or(""),
        privacy,
        default_language.as_deref(),
    )
    .await?;

    let mut added_video_ids = vec![];
    let mut add_errors = vec![];
    for yt_id in yt_videos {
        match google::add_video_to_playlist(&app, channel_id, &playlist.id, &yt_id, None).await {
            Ok(_) => added_video_ids.push(yt_id),
            Err(e) => add_errors.push(format!("{yt_id}: {e}")),
        }
    }
    playlist.item_count = added_video_ids.len() as u64;
    Ok(CreatePlaylistResult { playlist, added_video_ids, add_errors })
}

#[tauri::command]
pub async fn add_to_playlist(
    app: AppHandle,
    channel_id: i64,
    playlist_id: String,
    video_ids: Option<Vec<i64>>,
    youtube_video_ids: Option<Vec<String>>,
    position: Option<u32>,
) -> Result<AddToPlaylistResult, String> {
    let yt_videos = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        ensure_channel_exists(&c, channel_id)?;
        resolve_youtube_video_ids(&c, video_ids.as_deref().unwrap_or(&[]), youtube_video_ids.as_deref().unwrap_or(&[]))?
    };
    if yt_videos.is_empty() {
        return Err("Informe ao menos um vídeo em video_ids ou youtube_video_ids".into());
    }
    let mut added_video_ids = vec![];
    let mut add_errors = vec![];
    for (idx, yt_id) in yt_videos.into_iter().enumerate() {
        let pos = position.map(|p| p + idx as u32);
        match google::add_video_to_playlist(&app, channel_id, &playlist_id, &yt_id, pos).await {
            Ok(_) => added_video_ids.push(yt_id),
            Err(e) => add_errors.push(format!("{yt_id}: {e}")),
        }
    }
    Ok(AddToPlaylistResult { playlist_id, added_video_ids, add_errors })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_hub_and_youtube_video_ids_for_playlists() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute("INSERT INTO videos (id, format, status, title, youtube_video_id) VALUES (1, 'long', 'published', 'Ep 1', 'ytAAA')", []).unwrap();
        c.execute("INSERT INTO videos (id, format, status, title, youtube_video_id) VALUES (2, 'long', 'ready', 'Ep 2', NULL)", []).unwrap();

        let ids = resolve_youtube_video_ids(&c, &[1], &["ytBBB".into(), "ytAAA".into()]).unwrap();
        assert_eq!(ids, vec!["ytAAA", "ytBBB"]);

        assert!(resolve_youtube_video_ids(&c, &[2], &[]).is_err(), "unuploaded video must fail clearly");
        assert!(resolve_youtube_video_ids(&c, &[99], &[]).is_err(), "missing video must fail clearly");
    }

    #[test]
    fn reconciles_due_scheduled_videos_to_published() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute(
            "INSERT INTO videos (id, format, status, title, publish_at) VALUES
                (1, 'long', 'scheduled', 'Past', '2026-12-16T10:00:00Z'),
                (2, 'long', 'scheduled', 'Future', '2026-12-16T18:00:00Z'),
                (3, 'long', 'ready', 'Ready', NULL)",
            [],
        )
        .unwrap();
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-16T12:00:00Z").unwrap().with_timezone(&chrono::Utc);
        let promoted = reconcile_scheduled_at(&c, now).unwrap();
        assert_eq!(promoted, vec![1]);

        let status = |id: i64| -> String { c.query_row("SELECT status FROM videos WHERE id = ?1", [id], |r| r.get(0)).unwrap() };
        assert_eq!(status(1), "published");
        assert_eq!(status(2), "scheduled");
        assert_eq!(status(3), "ready");
        assert!(reconcile_scheduled_at(&c, now).unwrap().is_empty());
    }
}
