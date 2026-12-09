//! Channel studio: AI identity, visual kit, YouTube connection, branding and credential vault.
use crate::{ai, data_dir, db::Db, google, media::kit, secrets};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::PathBuf, time::Duration};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Serialize, Deserialize)]
pub struct Identity {
    pub name: String,
    pub handle: String,
    pub description: String,
    pub keywords: Vec<String>,
    pub tagline: String,
    /// Two hex colors: dark base, accent.
    pub colors: [String; 2],
    /// ISO 3166 code, e.g. "BR".
    pub country: String,
    /// BCP-47, e.g. "pt-BR".
    pub language: String,
}

pub fn channel_dir(app: &AppHandle, id: i64) -> PathBuf {
    let d = data_dir(app).join("channels").join(id.to_string());
    let _ = std::fs::create_dir_all(&d);
    d
}

fn identity_of(app: &AppHandle, id: i64) -> Result<(String, Value, bool), String> {
    let db = app.state::<Db>();
    let c = db.0.lock().unwrap();
    let (name, identity, yt): (String, String, Option<String>) = c
        .query_row("SELECT name, identity, youtube_channel_id FROM channels WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|e| e.to_string())?;
    Ok((name, serde_json::from_str(&identity).unwrap_or(Value::Null), yt.is_some()))
}

fn prev_identity_key(channel_id: i64) -> String {
    format!("channel_prev_identity:{channel_id}")
}

fn save_previous_snapshot(c: &rusqlite::Connection, channel_id: i64) -> Result<(), String> {
    let (name, identity): (String, String) = c
        .query_row("SELECT name, identity FROM channels WHERE id = ?1", [channel_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?;
    let parsed: Value = serde_json::from_str(&identity).unwrap_or(Value::Null);
    if parsed.get("description").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()) {
        let snap = serde_json::json!({ "name": name, "identity": parsed }).to_string();
        c.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![prev_identity_key(channel_id), snap],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn apply_identity_update(c: &rusqlite::Connection, channel_id: i64, new_identity: &Value, new_name: Option<&str>, connected: bool) -> Result<(), String> {
    let json = serde_json::to_string(new_identity).map_err(|e| e.to_string())?;
    // A connected channel keeps its real YouTube name.
    if connected {
        c.execute("UPDATE channels SET identity = ?1 WHERE id = ?2", rusqlite::params![json, channel_id])
            .map_err(|e| e.to_string())?;
    } else if let Some(n) = new_name.map(str::trim).filter(|s| !s.is_empty()) {
        c.execute("UPDATE channels SET identity = ?1, name = ?2 WHERE id = ?3", rusqlite::params![json, n, channel_id])
            .map_err(|e| e.to_string())?;
    } else {
        c.execute("UPDATE channels SET identity = ?1 WHERE id = ?2", rusqlite::params![json, channel_id])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub async fn generate_identity(app: AppHandle, channel_id: i64, niche: String, language: String) -> Result<(), String> {
    let (provider, model) = ai::choice(&app);
    let prompt = format!(
        "Crie a identidade de um canal dark (faceless) no YouTube.\n\
Nicho: {niche}\nIdioma do público: {language}\n\n\
Regras: nome curto, memorável e pesquisável (2-3 palavras, sem nomes de marcas existentes). \
handle sem @, só letras/números, até 20 caracteres. descrição de 600-900 caracteres, otimizada para busca, \
dizendo o que o canal entrega e a frequência, terminando com convite para se inscrever. \
10-15 keywords. tagline com até 6 palavras para o banner. colors: dois hex (base escura e acento) que combinem com o nicho. \
country: código ISO de 2 letras do público principal. language: código BCP-47.\n\n\
Formato JSON: {{\"name\":\"\",\"handle\":\"\",\"description\":\"\",\"keywords\":[\"\"],\"tagline\":\"\",\"colors\":[\"#000000\",\"#ffffff\"],\"country\":\"BR\",\"language\":\"pt-BR\"}}"
    );
    let id: Identity = ai::run_json(provider, model.as_deref(), &prompt, Duration::from_secs(600)).await?;
    let (_, _, connected) = identity_of(&app, channel_id)?;
    {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        save_previous_snapshot(&c, channel_id)?;
        let val = serde_json::to_value(&id).map_err(|e| e.to_string())?;
        apply_identity_update(&c, channel_id, &val, Some(&id.name), connected)?;
    }
    let _ = app.emit("channels", channel_id);
    Ok(())
}

/// Restores the previous identity snapshot (swapping current <-> previous so the user can also redo).
#[tauri::command]
pub fn undo_identity(app: AppHandle, db: State<Db>, channel_id: i64) -> Result<(), String> {
    {
        let c = db.0.lock().unwrap();
        undo_identity_inner(&c, channel_id)?;
    }
    let _ = app.emit("channels", channel_id);
    Ok(())
}

fn undo_identity_inner(c: &rusqlite::Connection, channel_id: i64) -> Result<(), String> {
    let key = prev_identity_key(channel_id);
    let raw = secrets::setting(c, &key).ok_or("Nenhuma versão anterior da identidade para desfazer")?;
    let prev: Value = serde_json::from_str(&raw).map_err(|_| "Snapshot anterior inválido")?;
    let prev_identity = prev.get("identity").cloned().ok_or("Snapshot anterior incompleto")?;
    let prev_name = prev.get("name").and_then(Value::as_str).map(str::to_owned);
    let connected: bool = c
        .query_row("SELECT youtube_channel_id IS NOT NULL FROM channels WHERE id = ?1", [channel_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    save_previous_snapshot(c, channel_id)?;
    apply_identity_update(c, channel_id, &prev_identity, prev_name.as_deref(), connected)?;
    Ok(())
}

/// Saves manual edits to a channel's identity (keeping a snapshot of the prior identity for undo).
#[tauri::command]
pub fn save_identity(app: AppHandle, db: State<Db>, channel_id: i64, identity: Value) -> Result<(), String> {
    {
        let c = db.0.lock().unwrap();
        save_identity_inner(&c, channel_id, identity)?;
    }
    let _ = app.emit("channels", channel_id);
    Ok(())
}

fn save_identity_inner(c: &rusqlite::Connection, channel_id: i64, identity: Value) -> Result<(), String> {
    if !identity.is_object() {
        return Err("Identidade inválida".into());
    }
    let connected: bool = c
        .query_row("SELECT youtube_channel_id IS NOT NULL FROM channels WHERE id = ?1", [channel_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    save_previous_snapshot(c, channel_id)?;
    let new_name = identity.get("name").and_then(Value::as_str);
    apply_identity_update(c, channel_id, &identity, new_name, connected)?;
    Ok(())
}

#[tauri::command]
pub async fn generate_kit(app: AppHandle, channel_id: i64) -> Result<(), String> {
    let (name, identity, _) = identity_of(&app, channel_id)?;
    let dir = channel_dir(&app, channel_id);
    let s = |k: &str| identity[k].as_str().unwrap_or_default().to_owned();
    let a = identity["colors"][0].as_str().unwrap_or("#15121f").to_owned();
    let b = identity["colors"][1].as_str().unwrap_or("#e8743b").to_owned();
    let tagline = s("tagline");
    tauri::async_runtime::spawn_blocking(move || {
        kit::banner(&name, &tagline, &a, &b, &dir.join("banner.png"))?;
        kit::avatar(&name, &a, &b, &dir.join("avatar.png"))
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("channels", channel_id);
    Ok(())
}

#[tauri::command]
pub async fn connect_channel(app: AppHandle, channel_id: i64) -> Result<(), String> {
    google::connect(&app, channel_id).await?;
    let _ = app.emit("channels", channel_id);
    let _ = app.emit("dashboard", channel_id);
    Ok(())
}

#[tauri::command]
pub async fn apply_branding(app: AppHandle, channel_id: i64) -> Result<(), String> {
    let (_, identity, connected) = identity_of(&app, channel_id)?;
    if !connected {
        return Err("Conecte o canal ao YouTube primeiro".into());
    }
    let banner = channel_dir(&app, channel_id).join("banner.png");
    if !banner.exists() {
        return Err("Gere o kit visual primeiro".into());
    }
    google::apply_branding(&app, channel_id, &banner, &identity).await?;
    let _ = app.emit("channels", channel_id);
    Ok(())
}

/// Vault entries are a JSON object chosen by the UI (email, password, recovery, 2FA codes, notes).
#[tauri::command]
pub fn get_vault(db: State<Db>, channel_id: i64) -> Result<String, String> {
    Ok(secrets::get(&db.0.lock().unwrap(), &format!("vault:{channel_id}"))?.unwrap_or_else(|| "{}".into()))
}

#[tauri::command]
pub fn save_vault(app: AppHandle, db: State<Db>, channel_id: i64, data: String) -> Result<(), String> {
    serde_json::from_str::<Value>(&data).map_err(|e| format!("cofre inválido: {e}"))?;
    secrets::set(&db.0.lock().unwrap(), &format!("vault:{channel_id}"), &data)?;
    let _ = app.emit("vault", channel_id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_save_and_undo_roundtrip() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute("INSERT INTO channels (id, name, identity) VALUES (1, 'Além do Visível', ?1)", [
            r#"{"name":"Além do Visível","handle":"alemdovisivel","description":"Desc A","keywords":["ciência"]}"#,
        ])
        .unwrap();

        save_identity_inner(
            &c,
            1,
            serde_json::json!({"name":"Escala Infinita","handle":"escalainfinita","description":"Desc B","keywords":["universo"]}),
        )
        .unwrap();
        let after_save: (String, String) = c.query_row("SELECT name, identity FROM channels WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(after_save.0, "Escala Infinita");
        assert!(after_save.1.contains("escalainfinita"));

        undo_identity_inner(&c, 1).unwrap();
        let after_undo: (String, String) = c.query_row("SELECT name, identity FROM channels WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(after_undo.0, "Além do Visível");
        assert!(after_undo.1.contains("alemdovisivel"));
    }
}
