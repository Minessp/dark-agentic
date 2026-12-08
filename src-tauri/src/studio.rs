//! Channel studio: AI identity, visual kit, YouTube connection, branding and credential vault.
use crate::{ai, data_dir, db::Db, google, media::kit, secrets};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::PathBuf, time::Duration};
use tauri::{AppHandle, Manager, State};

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
    let db = app.state::<Db>();
    let c = db.0.lock().unwrap();
    let json = serde_json::to_string(&id).unwrap();
    // A connected channel keeps its real YouTube name.
    let sql = if connected { "UPDATE channels SET identity = ?1 WHERE id = ?3" } else { "UPDATE channels SET identity = ?1, name = ?2 WHERE id = ?3" };
    c.execute(sql, rusqlite::params![json, id.name, channel_id]).map_err(|e| e.to_string())?;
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
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn connect_channel(app: AppHandle, channel_id: i64) -> Result<(), String> {
    google::connect(&app, channel_id).await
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
    google::apply_branding(&app, channel_id, &banner, &identity).await
}

/// Vault entries are a JSON object chosen by the UI (email, password, recovery, 2FA codes, notes).
#[tauri::command]
pub fn get_vault(db: State<Db>, channel_id: i64) -> Result<String, String> {
    Ok(secrets::get(&db.0.lock().unwrap(), &format!("vault:{channel_id}"))?.unwrap_or_else(|| "{}".into()))
}

#[tauri::command]
pub fn save_vault(db: State<Db>, channel_id: i64, data: String) -> Result<(), String> {
    serde_json::from_str::<Value>(&data).map_err(|e| format!("cofre inválido: {e}"))?;
    secrets::set(&db.0.lock().unwrap(), &format!("vault:{channel_id}"), &data)
}
