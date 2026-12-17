//! Secrets encrypted with Windows DPAPI (bound to the current Windows user), stored in SQLite.
use crate::db::Db;
use rusqlite::{params, Connection, OptionalExtension};
use std::ffi::c_void;
use tauri::{AppHandle, Emitter, State};

#[repr(C)]
struct Blob {
    len: u32,
    data: *mut u8,
}

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(input: *const Blob, desc: *const u16, entropy: *const Blob, reserved: *const c_void, prompt: *const c_void, flags: u32, out: *mut Blob) -> i32;
    fn CryptUnprotectData(input: *const Blob, desc: *mut *mut u16, entropy: *const Blob, reserved: *const c_void, prompt: *const c_void, flags: u32, out: *mut Blob) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(mem: *mut c_void) -> *mut c_void;
}

const UI_FORBIDDEN: u32 = 0x1;

fn dpapi(data: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    let input = Blob { len: data.len() as u32, data: data.as_ptr() as *mut u8 };
    let mut out = Blob { len: 0, data: std::ptr::null_mut() };
    let null = std::ptr::null();
    // SAFETY: input points to a live slice; out is filled by the OS and freed with LocalFree.
    let ok = unsafe {
        if encrypt {
            CryptProtectData(&input, null as _, null as _, null, null, UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), null as _, null, null, UI_FORBIDDEN, &mut out)
        }
    };
    if ok == 0 {
        return Err(format!("DPAPI falhou ({})", std::io::Error::last_os_error()));
    }
    let bytes = unsafe { std::slice::from_raw_parts(out.data, out.len as usize).to_vec() };
    unsafe { LocalFree(out.data as *mut c_void) };
    Ok(bytes)
}

pub fn set(c: &Connection, key: &str, value: &str) -> Result<(), String> {
    if value.is_empty() {
        c.execute("DELETE FROM secrets WHERE key = ?1", [key]).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let blob = dpapi(value.as_bytes(), true)?;
    c.execute("INSERT INTO secrets (key, blob) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET blob = excluded.blob", params![key, blob])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn get(c: &Connection, key: &str) -> Result<Option<String>, String> {
    let blob: Option<Vec<u8>> = c.query_row("SELECT blob FROM secrets WHERE key = ?1", [key], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
    blob.map(|b| dpapi(&b, false).and_then(|v| String::from_utf8(v).map_err(|e| e.to_string()))).transpose()
}

pub fn has(c: &Connection, key: &str) -> bool {
    c.query_row("SELECT 1 FROM secrets WHERE key = ?1", [key], |_| Ok(())).optional().ok().flatten().is_some()
}

pub fn setting(c: &Connection, key: &str) -> Option<String> {
    c.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
}

/// Secret-backed settings the UI may write but never read back.
const SECRET_SETTINGS: &[&str] = &[
    "google_client_secret",
    "pexels_key",
    "pixabay_key",
    "conn_elevenlabs_key",
    "conn_openai_tts_key",
    "conn_fish_audio_key",
    "conn_cartesia_key",
    "conn_playht_key",
    "conn_higgsfield_key",
    "conn_google_ai_studio_key",
    "conn_kling_key",
    "conn_runway_key",
    "conn_luma_key",
    "conn_openrouter_key",
    "conn_groq_key",
    "conn_cerebras_key",
    "conn_mistral_key",
];
const PLAIN_SETTINGS: &[&str] = &[
    "google_client_id",
    "default_llm",
    "default_model",
    "chat_auto_approve",
    "render_encoder",
    "connector_tts",
    "connector_tts_voice",
    "connector_video",
    "connector_video_model",
    "connector_llm",
    "connector_llm_model",
];

#[derive(serde::Serialize)]
pub struct Settings {
    google_client_id: String,
    default_llm: String,
    default_model: String,
    chat_auto_approve: bool,
    render_encoder: String,
    gpu_encoder: Option<String>,
    connector_tts: String,
    connector_tts_voice: String,
    connector_video: String,
    connector_video_model: String,
    connector_llm: String,
    connector_llm_model: String,
    has_google_client_secret: bool,
    has_pexels_key: bool,
    has_pixabay_key: bool,
}

#[tauri::command]
pub fn get_settings(db: State<Db>) -> Settings {
    let c = db.0.lock().unwrap();
    Settings {
        google_client_id: setting(&c, "google_client_id").unwrap_or_default(),
        default_llm: setting(&c, "default_llm").unwrap_or_else(|| "antigravity".into()),
        default_model: setting(&c, "default_model").unwrap_or_default(),
        chat_auto_approve: setting(&c, "chat_auto_approve").map(|v| v != "false").unwrap_or(true),
        render_encoder: setting(&c, "render_encoder").unwrap_or_else(|| "auto".into()),
        gpu_encoder: crate::tools::detect_gpu_encoder().map(str::to_owned),
        connector_tts: setting(&c, "connector_tts").unwrap_or_else(|| "edge".into()),
        connector_tts_voice: setting(&c, "connector_tts_voice").unwrap_or_default(),
        connector_video: setting(&c, "connector_video").unwrap_or_else(|| "stock".into()),
        connector_video_model: setting(&c, "connector_video_model").unwrap_or_default(),
        connector_llm: setting(&c, "connector_llm").unwrap_or_else(|| "cli".into()),
        connector_llm_model: setting(&c, "connector_llm_model").unwrap_or_default(),
        has_google_client_secret: has(&c, "google_client_secret"),
        has_pexels_key: has(&c, "pexels_key"),
        has_pixabay_key: has(&c, "pixabay_key"),
    }
}

#[tauri::command]
pub fn save_setting(app: AppHandle, db: State<Db>, key: String, value: String) -> Result<(), String> {
    {
        let c = db.0.lock().unwrap();
        let value = value.trim();
        if SECRET_SETTINGS.contains(&key.as_str()) {
            set(&c, &key, value)?;
        } else if PLAIN_SETTINGS.contains(&key.as_str()) {
            c.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key, value])
                .map_err(|e| e.to_string())?;
        } else {
            return Err(format!("configuração desconhecida: {key}"));
        }
    }
    let _ = app.emit("settings", &key);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip_and_storage() {
        let enc = dpapi(b"senha-secreta", true).unwrap();
        assert_ne!(enc, b"senha-secreta");
        assert_eq!(dpapi(&enc, false).unwrap(), b"senha-secreta");

        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        set(&c, "k", "v1").unwrap();
        set(&c, "k", "v2").unwrap();
        assert_eq!(get(&c, "k").unwrap().as_deref(), Some("v2"));
        set(&c, "k", "").unwrap();
        assert!(!has(&c, "k"));
    }
}
