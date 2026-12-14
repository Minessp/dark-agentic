//! Channels and molds (per-channel production profiles).
use crate::db::Db;
use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

type R<T> = Result<T, String>;

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

#[derive(Serialize)]
pub struct Channel {
    pub id: i64,
    pub name: String,
    pub handle: Option<String>,
    pub youtube_channel_id: Option<String>,
    pub identity: serde_json::Value,
    pub subscribers: Option<i64>,
    pub connected: bool,
    pub has_previous_identity: bool,
    pub banner: Option<String>,
    pub avatar: Option<String>,
    pub watermark: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Mold {
    #[serde(default)]
    pub id: i64,
    pub channel_id: Option<i64>,
    pub name: String,
    pub niche: String,
    pub language: String,
    pub tone: String,
    pub voice: String,
    /// "long" | "short" | "both" (enforced by a CHECK constraint).
    pub format: String,
    pub style: String,
    pub base_prompt: String,
    pub title_rules: String,
    pub thumb_rules: String,
}

const MOLD_COLS: &str = "id, channel_id, name, niche, language, tone, voice, format, style, base_prompt, title_rules, thumb_rules";

fn mold_row(r: &Row) -> rusqlite::Result<Mold> {
    Ok(Mold {
        id: r.get(0)?, channel_id: r.get(1)?, name: r.get(2)?, niche: r.get(3)?, language: r.get(4)?,
        tone: r.get(5)?, voice: r.get(6)?, format: r.get(7)?, style: r.get(8)?,
        base_prompt: r.get(9)?, title_rules: r.get(10)?, thumb_rules: r.get(11)?,
    })
}

pub fn channels(c: &Connection) -> rusqlite::Result<Vec<Channel>> {
    let mut st = c.prepare("SELECT id, name, handle, youtube_channel_id, identity, subscribers FROM channels ORDER BY name")?;
    let mut list: Vec<Channel> = st
        .query_map([], |r| {
            Ok(Channel {
                id: r.get(0)?, name: r.get(1)?, handle: r.get(2)?, youtube_channel_id: r.get(3)?,
                identity: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                subscribers: r.get(5)?, connected: false, has_previous_identity: false, banner: None, avatar: None, watermark: None,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    for ch in &mut list {
        ch.connected = crate::secrets::has(c, &format!("yt_refresh:{}", ch.id));
        ch.has_previous_identity = crate::secrets::setting(c, &format!("channel_prev_identity:{}", ch.id)).is_some();
    }
    Ok(list)
}

pub fn molds(c: &Connection) -> rusqlite::Result<Vec<Mold>> {
    let mut st = c.prepare(&format!("SELECT {MOLD_COLS} FROM molds ORDER BY name"))?;
    st.query_map([], mold_row)?.collect()
}

pub fn mold(c: &Connection, id: i64) -> rusqlite::Result<Mold> {
    c.query_row(&format!("SELECT {MOLD_COLS} FROM molds WHERE id = ?1"), [id], mold_row)
}

/// Inserts when `id == 0`, else updates. Returns the id.
pub fn upsert_mold(c: &Connection, m: &Mold) -> rusqlite::Result<i64> {
    let p = params![m.channel_id, m.name, m.niche, m.language, m.tone, m.voice, m.format, m.style, m.base_prompt, m.title_rules, m.thumb_rules];
    if m.id == 0 {
        c.execute(
            "INSERT INTO molds (channel_id, name, niche, language, tone, voice, format, style, base_prompt, title_rules, thumb_rules)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            p,
        )?;
        Ok(c.last_insert_rowid())
    } else {
        c.execute(
            "UPDATE molds SET channel_id=?1, name=?2, niche=?3, language=?4, tone=?5, voice=?6, format=?7, style=?8,
             base_prompt=?9, title_rules=?10, thumb_rules=?11 WHERE id=?12",
            params![m.channel_id, m.name, m.niche, m.language, m.tone, m.voice, m.format, m.style, m.base_prompt, m.title_rules, m.thumb_rules, m.id],
        )?;
        Ok(m.id)
    }
}

#[tauri::command]
pub fn list_channels(app: tauri::AppHandle, db: State<Db>) -> R<Vec<Channel>> {
    let mut list = channels(&db.0.lock().unwrap()).map_err(err)?;
    for ch in &mut list {
        let dir = crate::data_dir(&app).join("channels").join(ch.id.to_string());
        let file = |n: &str| Some(dir.join(n)).filter(|p| p.exists()).map(|p| p.display().to_string());
        ch.banner = file("banner.png");
        ch.avatar = file("avatar.png");
        ch.watermark = file("watermark.png");
    }
    Ok(list)
}

#[tauri::command]
pub fn create_channel(app: AppHandle, db: State<Db>, name: String, handle: Option<String>) -> R<i64> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Nome do canal vazio".into());
    }
    let id = {
        let c = db.0.lock().unwrap();
        c.execute("INSERT INTO channels (name, handle) VALUES (?1, ?2)", params![name, handle]).map_err(err)?;
        c.last_insert_rowid()
    };
    let _ = app.emit("channels", id);
    let _ = app.emit("dashboard", id);
    Ok(id)
}

#[tauri::command]
pub fn delete_channel(app: AppHandle, db: State<Db>, id: i64) -> R<()> {
    {
        let c = db.0.lock().unwrap();
        // Tokens and vault go with the channel.
        c.execute("DELETE FROM secrets WHERE key IN (?1, ?2)", params![format!("yt_refresh:{id}"), format!("vault:{id}")]).map_err(err)?;
        c.execute("DELETE FROM settings WHERE key = ?1", [format!("channel_prev_identity:{id}")]).map_err(err)?;
        c.execute("DELETE FROM channels WHERE id = ?1", [id]).map_err(err)?;
    }
    let _ = app.emit("channels", id);
    let _ = app.emit("molds", id);
    let _ = app.emit("dashboard", id);
    Ok(())
}

#[tauri::command]
pub fn list_molds(db: State<Db>) -> R<Vec<Mold>> {
    molds(&db.0.lock().unwrap()).map_err(err)
}

#[tauri::command]
pub fn save_mold(app: AppHandle, db: State<Db>, mold: Mold) -> R<i64> {
    if mold.name.trim().is_empty() {
        return Err("Nome do molde vazio".into());
    }
    let id = upsert_mold(&db.0.lock().unwrap(), &mold).map_err(err)?;
    let _ = app.emit("molds", id);
    Ok(id)
}

#[tauri::command]
pub fn delete_mold(app: AppHandle, db: State<Db>, id: i64) -> R<()> {
    db.0.lock().unwrap().execute("DELETE FROM molds WHERE id = ?1", [id]).map_err(err)?;
    let _ = app.emit("molds", id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mold_upsert_roundtrip_and_cascade() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute("INSERT INTO channels (name) VALUES ('Canal A')", []).unwrap();
        let ch = c.last_insert_rowid();
        let mut m = Mold { channel_id: Some(ch), name: "Mistérios".into(), format: "both".into(), ..Default::default() };
        m.id = upsert_mold(&c, &m).unwrap();
        m.tone = "sombrio".into();
        assert_eq!(upsert_mold(&c, &m).unwrap(), m.id);
        assert_eq!(mold(&c, m.id).unwrap().tone, "sombrio");

        let bad = Mold { name: "x".into(), format: "vertical".into(), ..Default::default() };
        assert!(upsert_mold(&c, &bad).is_err(), "CHECK must reject unknown format");

        c.execute("DELETE FROM channels WHERE id = ?1", [ch]).unwrap();
        assert!(molds(&c).unwrap().is_empty(), "molds cascade with their channel");
    }
}
