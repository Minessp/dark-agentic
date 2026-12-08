//! Google OAuth (desktop loopback + PKCE) and YouTube Data / Analytics API calls.
use crate::{db::Db, secrets};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::Path,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener};

const SCOPES: &str = "https://www.googleapis.com/auth/youtube https://www.googleapis.com/auth/youtube.upload \
https://www.googleapis.com/auth/yt-analytics.readonly https://www.googleapis.com/auth/yt-analytics-monetary.readonly";
const API: &str = "https://www.googleapis.com/youtube/v3";
const UPLOAD: &str = "https://www.googleapis.com/upload/youtube/v3";

pub static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder().user_agent("dark-hub/0.1").connect_timeout(Duration::from_secs(20)).build().unwrap()
});
/// channel row id -> (access token, expiry)
static TOKENS: LazyLock<Mutex<HashMap<i64, (String, Instant)>>> = LazyLock::new(Default::default);

fn oauth_client(app: &AppHandle) -> Result<(String, String), String> {
    let db = app.state::<Db>();
    let c = db.0.lock().unwrap();
    let id = secrets::setting(&c, "google_client_id").filter(|s| !s.is_empty());
    let secret = secrets::get(&c, "google_client_secret")?;
    match (id, secret) {
        (Some(id), Some(secret)) => Ok((id, secret)),
        _ => Err("Configure o Client ID e o Client Secret do Google em Config".into()),
    }
}

/// Turns a non-2xx response into the API's own error message.
async fn check(res: reqwest::Response) -> Result<Value, String> {
    let status = res.status();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    let msg = body["error"]["message"].as_str().or(body["error_description"].as_str()).or(body["error"].as_str()).unwrap_or("sem detalhes");
    Err(format!("Google respondeu {status}: {msg}"))
}

pub async fn access_token(app: &AppHandle, channel_id: i64) -> Result<String, String> {
    if let Some((tok, exp)) = TOKENS.lock().unwrap().get(&channel_id) {
        if *exp > Instant::now() {
            return Ok(tok.clone());
        }
    }
    let (cid, cs) = oauth_client(app)?;
    let refresh = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        secrets::get(&c, &format!("yt_refresh:{channel_id}"))?.ok_or("Canal não conectado ao YouTube")?
    };
    let res = HTTP
        .post("https://oauth2.googleapis.com/token")
        .form(&[("client_id", cid.as_str()), ("client_secret", &cs), ("refresh_token", &refresh), ("grant_type", "refresh_token")])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let v = check(res).await?;
    let tok = v["access_token"].as_str().ok_or("token ausente")?.to_owned();
    let ttl = v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(120);
    TOKENS.lock().unwrap().insert(channel_id, (tok.clone(), Instant::now() + Duration::from_secs(ttl)));
    Ok(tok)
}

pub async fn get(app: &AppHandle, channel_id: i64, url: &str, query: &[(&str, &str)]) -> Result<Value, String> {
    let tok = access_token(app, channel_id).await?;
    check(HTTP.get(url).query(query).bearer_auth(tok).send().await.map_err(|e| e.to_string())?).await
}

/// Reads `?code=..&state=..` from the browser's redirect and answers with a closing page.
async fn wait_redirect(listener: TcpListener) -> Result<HashMap<String, String>, String> {
    let (mut sock, _) = listener.accept().await.map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 8192];
    let n = sock.read(&mut buf).await.map_err(|e| e.to_string())?;
    let req = String::from_utf8_lossy(&buf[..n]);
    let path = req.split_whitespace().nth(1).unwrap_or("/");
    let url = url::Url::parse(&format!("http://localhost{path}")).map_err(|e| e.to_string())?;
    let params: HashMap<String, String> = url.query_pairs().into_owned().collect();
    let html = "<html><body style='font-family:sans-serif;background:#0b0b0d;color:#eee;display:grid;place-items:center;height:100vh'>\
<h2>Dark Hub conectado. Pode fechar esta aba.</h2></body></html>";
    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len());
    let _ = sock.write_all(resp.as_bytes()).await;
    Ok(params)
}

/// Runs the browser consent flow; the user picks the (brand) channel there.
/// Saves the refresh token and links the channel row to the YouTube channel.
pub async fn connect(app: &AppHandle, channel_id: i64) -> Result<(), String> {
    let (cid, cs) = oauth_client(app)?;
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let verifier = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 16]>());
    let auth = url::Url::parse_with_params(
        "https://accounts.google.com/o/oauth2/v2/auth",
        [
            ("client_id", cid.as_str()), ("redirect_uri", &redirect), ("response_type", "code"), ("scope", SCOPES),
            ("access_type", "offline"), ("prompt", "consent select_account"), ("code_challenge", &challenge),
            ("code_challenge_method", "S256"), ("state", &state),
        ],
    )
    .unwrap();
    tauri_plugin_opener::open_url(auth.as_str(), None::<&str>).map_err(|e| e.to_string())?;

    let params = tokio::time::timeout(Duration::from_secs(300), wait_redirect(listener)).await.map_err(|_| "Tempo esgotado esperando o login")??;
    if let Some(e) = params.get("error") {
        return Err(format!("Login recusado: {e}"));
    }
    if params.get("state") != Some(&state) {
        return Err("Resposta de login inválida (state)".into());
    }
    let code = params.get("code").ok_or("Google não devolveu o código")?;
    let res = HTTP
        .post("https://oauth2.googleapis.com/token")
        .form(&[("client_id", cid.as_str()), ("client_secret", &cs), ("code", code), ("code_verifier", &verifier), ("redirect_uri", &redirect), ("grant_type", "authorization_code")])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let tok = check(res).await?;
    let refresh = tok["refresh_token"].as_str().ok_or("Google não devolveu refresh token. Remova o app em myaccount.google.com/permissions e tente de novo.")?;
    let access = tok["access_token"].as_str().ok_or("token ausente")?;

    let me = check(HTTP.get(format!("{API}/channels")).query(&[("part", "snippet,statistics"), ("mine", "true")]).bearer_auth(access).send().await.map_err(|e| e.to_string())?).await?;
    let ch = me["items"].get(0).ok_or("Esta conta não tem canal no YouTube. Crie o canal primeiro.")?;
    let yt_id = ch["id"].as_str().unwrap_or_default();

    let db = app.state::<Db>();
    let c = db.0.lock().unwrap();
    let taken: Option<i64> = c.query_row("SELECT id FROM channels WHERE youtube_channel_id = ?1 AND id != ?2", rusqlite::params![yt_id, channel_id], |r| r.get(0)).ok();
    if taken.is_some() {
        return Err("Este canal do YouTube já está ligado a outro canal do Hub".into());
    }
    secrets::set(&c, &format!("yt_refresh:{channel_id}"), refresh)?;
    c.execute(
        "UPDATE channels SET youtube_channel_id = ?1, handle = ?2, subscribers = ?3 WHERE id = ?4",
        rusqlite::params![yt_id, ch["snippet"]["customUrl"].as_str(), ch["statistics"]["subscriberCount"].as_str().and_then(|s| s.parse::<i64>().ok()), channel_id],
    )
    .map_err(|e| e.to_string())?;
    TOKENS.lock().unwrap().remove(&channel_id);
    Ok(())
}

async fn upload_media(app: &AppHandle, channel_id: i64, url: &str, file: &Path, mime: &str) -> Result<Value, String> {
    let tok = access_token(app, channel_id).await?;
    let bytes = tokio::fs::read(file).await.map_err(|e| e.to_string())?;
    check(HTTP.post(url).bearer_auth(tok).header("Content-Type", mime).body(bytes).send().await.map_err(|e| e.to_string())?).await
}

fn mime(p: &Path) -> &'static str {
    if p.extension().is_some_and(|e| e == "png") { "image/png" } else { "image/jpeg" }
}

/// Uploads the banner and merges description/keywords/country/language into brandingSettings.
pub async fn apply_branding(app: &AppHandle, channel_id: i64, banner: &Path, identity: &Value) -> Result<(), String> {
    let up = upload_media(app, channel_id, &format!("{UPLOAD}/channelBanners/insert?uploadType=media"), banner, mime(banner)).await?;
    let banner_url = up["url"].as_str().ok_or("upload do banner sem URL")?;

    let cur = get(app, channel_id, &format!("{API}/channels"), &[("part", "brandingSettings"), ("mine", "true")]).await?;
    let item = cur["items"].get(0).ok_or("canal não encontrado")?;
    let mut branding = item["brandingSettings"].clone();
    let ch = &mut branding["channel"];
    if let Some(d) = identity["description"].as_str() { ch["description"] = json!(d); }
    if let Some(k) = identity["keywords"].as_array() {
        // YouTube wants space-separated keywords, multi-word ones quoted.
        let kw: Vec<String> = k.iter().filter_map(|x| x.as_str()).map(|x| if x.contains(' ') { format!("\"{x}\"") } else { x.to_owned() }).collect();
        ch["keywords"] = json!(kw.join(" "));
    }
    if let Some(c) = identity["country"].as_str() { ch["country"] = json!(c); }
    if let Some(l) = identity["language"].as_str() { ch["defaultLanguage"] = json!(l); }
    branding["image"] = json!({ "bannerExternalUrl": banner_url });

    let tok = access_token(app, channel_id).await?;
    let body = json!({ "id": item["id"], "brandingSettings": branding });
    check(HTTP.put(format!("{API}/channels?part=brandingSettings")).bearer_auth(tok).json(&body).send().await.map_err(|e| e.to_string())?).await?;
    Ok(())
}

/// Resumable upload. `meta` = { snippet, status } per videos.insert. Returns the video id.
pub async fn upload_video(app: &AppHandle, channel_id: i64, file: &Path, meta: &Value, on_progress: impl Fn(u64, u64)) -> Result<String, String> {
    let tok = access_token(app, channel_id).await?;
    let size = tokio::fs::metadata(file).await.map_err(|e| e.to_string())?.len();
    let init = HTTP
        .post(format!("{UPLOAD}/videos?uploadType=resumable&part=snippet,status"))
        .bearer_auth(&tok)
        .header("X-Upload-Content-Type", "video/mp4")
        .header("X-Upload-Content-Length", size)
        .json(meta)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !init.status().is_success() {
        return Err(check(init).await.unwrap_err());
    }
    let session = init.headers().get("location").and_then(|v| v.to_str().ok()).ok_or("sessão de upload sem Location")?.to_owned();

    let f = tokio::fs::File::open(file).await.map_err(|e| e.to_string())?;
    let sent = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let counter = sent.clone();
    let stream = futures::StreamExt::inspect(tokio_util::io::ReaderStream::with_capacity(f, 1 << 20), move |chunk| {
        if let Ok(b) = chunk {
            counter.fetch_add(b.len() as u64, std::sync::atomic::Ordering::Relaxed);
        }
    });
    let put = HTTP.put(&session).header("Content-Type", "video/mp4").header("Content-Length", size).body(reqwest::Body::wrap_stream(stream)).send();
    tokio::pin!(put);
    let res = loop {
        tokio::select! {
            r = &mut put => break r.map_err(|e| e.to_string())?,
            _ = tokio::time::sleep(Duration::from_secs(1)) => on_progress(sent.load(std::sync::atomic::Ordering::Relaxed), size),
        }
    };
    let v = check(res).await?;
    v["id"].as_str().map(str::to_owned).ok_or("upload sem id de vídeo".into())
}

pub async fn set_thumbnail(app: &AppHandle, channel_id: i64, video_id: &str, thumb: &Path) -> Result<(), String> {
    upload_media(app, channel_id, &format!("{UPLOAD}/thumbnails/set?videoId={video_id}&uploadType=media"), thumb, mime(thumb)).await.map(|_| ())
}

/// Daily rows: (day, views, minutes watched, subscribers gained, revenue).
pub async fn analytics(app: &AppHandle, channel_id: i64, start: &str, end: &str) -> Result<Vec<(String, i64, i64, i64, f64)>, String> {
    let url = "https://youtubeanalytics.googleapis.com/v2/reports";
    let q = |metrics: &'static str| [("ids", "channel==MINE"), ("startDate", start), ("endDate", end), ("metrics", metrics), ("dimensions", "day"), ("sort", "day")];
    // Revenue needs a monetized channel; fall back to the non-monetary metrics.
    let v = match get(app, channel_id, url, &q("views,estimatedMinutesWatched,subscribersGained,estimatedRevenue")).await {
        Ok(v) => v,
        Err(_) => get(app, channel_id, url, &q("views,estimatedMinutesWatched,subscribersGained")).await?,
    };
    let rows = v["rows"].as_array().cloned().unwrap_or_default();
    Ok(rows
        .iter()
        .map(|r| (
            r[0].as_str().unwrap_or_default().to_owned(),
            r[1].as_i64().unwrap_or(0),
            r[2].as_i64().unwrap_or(0),
            r[3].as_i64().unwrap_or(0),
            r.get(4).and_then(Value::as_f64).unwrap_or(0.0),
        ))
        .collect())
}

pub async fn subscribers(app: &AppHandle, channel_id: i64) -> Result<Option<i64>, String> {
    let v = get(app, channel_id, &format!("{API}/channels"), &[("part", "statistics"), ("mine", "true")]).await?;
    Ok(v["items"][0]["statistics"]["subscriberCount"].as_str().and_then(|s| s.parse().ok()))
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct PlaylistInfo {
    pub id: String,
    pub title: String,
    pub description: String,
    pub privacy_status: String,
    pub item_count: u64,
    pub url: String,
}

pub fn normalize_privacy_status(raw: Option<&str>) -> Result<&'static str, String> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None | Some("public") => Ok("public"),
        Some("unlisted") => Ok("unlisted"),
        Some("private") => Ok("private"),
        Some(other) => Err(format!("privacy_status inválido: '{other}' (use public, unlisted ou private)")),
    }
}

fn build_playlist_body(title: &str, description: &str, privacy_status: &str, default_language: Option<&str>) -> Result<Value, String> {
    let title: String = title.trim().chars().take(150).collect();
    if title.is_empty() {
        return Err("Título da playlist obrigatório".into());
    }
    let description: String = description.trim().chars().take(5000).collect();
    let mut snippet = json!({
        "title": title,
        "description": description,
    });
    if let Some(lang) = default_language.map(str::trim).filter(|s| !s.is_empty()) {
        snippet["defaultLanguage"] = json!(lang);
    }
    Ok(json!({
        "snippet": snippet,
        "status": { "privacyStatus": privacy_status }
    }))
}

fn parse_playlist_info(v: &Value) -> Option<PlaylistInfo> {
    let id = v["id"].as_str()?.to_owned();
    Some(PlaylistInfo {
        url: format!("https://www.youtube.com/playlist?list={id}"),
        id,
        title: v["snippet"]["title"].as_str().unwrap_or_default().to_owned(),
        description: v["snippet"]["description"].as_str().unwrap_or_default().to_owned(),
        privacy_status: v["status"]["privacyStatus"].as_str().unwrap_or("private").to_owned(),
        item_count: v["contentDetails"]["itemCount"].as_u64().unwrap_or(0),
    })
}

pub async fn list_playlists(app: &AppHandle, channel_id: i64) -> Result<Vec<PlaylistInfo>, String> {
    let v = get(
        app,
        channel_id,
        &format!("{API}/playlists"),
        &[("part", "snippet,status,contentDetails"), ("mine", "true"), ("maxResults", "50")],
    )
    .await?;
    Ok(v["items"].as_array().into_iter().flatten().filter_map(parse_playlist_info).collect())
}

pub async fn create_playlist(
    app: &AppHandle,
    channel_id: i64,
    title: &str,
    description: &str,
    privacy_status: &str,
    default_language: Option<&str>,
) -> Result<PlaylistInfo, String> {
    let body = build_playlist_body(title, description, privacy_status, default_language)?;
    let tok = access_token(app, channel_id).await?;
    let res = HTTP
        .post(format!("{API}/playlists?part=snippet,status"))
        .bearer_auth(tok)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let v = check(res).await?;
    parse_playlist_info(&v).ok_or_else(|| "YouTube não retornou o ID da playlist criada".into())
}

pub async fn add_video_to_playlist(
    app: &AppHandle,
    channel_id: i64,
    playlist_id: &str,
    youtube_video_id: &str,
    position: Option<u32>,
) -> Result<String, String> {
    let playlist_id = playlist_id.trim();
    let youtube_video_id = youtube_video_id.trim();
    if playlist_id.is_empty() {
        return Err("playlist_id obrigatório".into());
    }
    if youtube_video_id.is_empty() {
        return Err("youtube_video_id obrigatório".into());
    }
    let mut snippet = json!({
        "playlistId": playlist_id,
        "resourceId": {
            "kind": "youtube#video",
            "videoId": youtube_video_id,
        }
    });
    if let Some(pos) = position {
        snippet["position"] = json!(pos);
    }
    let body = json!({ "snippet": snippet });
    let tok = access_token(app, channel_id).await?;
    let res = HTTP
        .post(format!("{API}/playlistItems?part=snippet"))
        .bearer_auth(tok)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let v = check(res).await?;
    v["id"].as_str().map(str::to_owned).ok_or_else(|| "YouTube não retornou o ID do item na playlist".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_validation_and_body_building() {
        assert_eq!(normalize_privacy_status(None).unwrap(), "public");
        assert_eq!(normalize_privacy_status(Some("unlisted")).unwrap(), "unlisted");
        assert_eq!(normalize_privacy_status(Some("private")).unwrap(), "private");
        assert!(normalize_privacy_status(Some("secret")).is_err());

        assert!(build_playlist_body("   ", "", "public", None).is_err());
        let body = build_playlist_body("  Mistérios do Oceano ", "Série completa", "unlisted", Some("pt-BR")).unwrap();
        assert_eq!(body["snippet"]["title"], "Mistérios do Oceano");
        assert_eq!(body["snippet"]["description"], "Série completa");
        assert_eq!(body["snippet"]["defaultLanguage"], "pt-BR");
        assert_eq!(body["status"]["privacyStatus"], "unlisted");

        let parsed = parse_playlist_info(&json!({
            "id": "PL12345",
            "snippet": { "title": "Série A", "description": "Desc" },
            "status": { "privacyStatus": "public" },
            "contentDetails": { "itemCount": 4 }
        }))
        .unwrap();
        assert_eq!(parsed.id, "PL12345");
        assert_eq!(parsed.item_count, 4);
        assert_eq!(parsed.url, "https://www.youtube.com/playlist?list=PL12345");
    }
}
