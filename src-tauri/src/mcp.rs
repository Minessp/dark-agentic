//! MCP server (Streamable HTTP, JSON responses only) living inside the app, so the chat agent
//! (Antigravity, Claude Code or Codex) can operate the Hub with tools.
//! Bound to 127.0.0.1; every request needs the token from the URL and no browser Origin.
use crate::{chat, db::Db, ideas, library, pipeline, publish, secrets, tools};
use serde_json::{json, Value};
use std::sync::OnceLock;
use tauri::{AppHandle, Manager};

pub static URL: OnceLock<String> = OnceLock::new();
const PREFERRED_PORT: u16 = 47821;

pub fn start(app: &AppHandle) -> Result<(), String> {
    let token = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        match secrets::get(&c, "mcp_token")? {
            Some(t) => t,
            None => {
                use base64::Engine;
                let t = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(rand::random::<[u8; 24]>());
                secrets::set(&c, "mcp_token", &t)?;
                t
            }
        }
    };
    let server = tiny_http::Server::http(("127.0.0.1", PREFERRED_PORT))
        .or_else(|_| tiny_http::Server::http("127.0.0.1:0"))
        .map_err(|e| e.to_string())?;
    let port = server.server_addr().to_ip().map(|a| a.port()).ok_or("porta MCP")?;
    let url = format!("http://127.0.0.1:{port}/mcp?k={token}");
    let _ = URL.set(url.clone());

    let app = app.clone();
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let app = app.clone();
            let token = token.clone();
            // Dispatch onto Tokio's warm multi-core blocking pool so parallel MCP calls
            // scale across all CPU threads without per-request OS thread creation overhead.
            tauri::async_runtime::spawn_blocking(move || handle(&app, req, &token));
        }
    });
    // Antigravity reads MCP servers from its global config; keep the entry pointing here.
    std::thread::spawn(move || {
        if let Some(agy) = tools::resolve("antigravity") {
            let mut cmd = std::process::Command::new(agy);
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
            let _ = cmd.args(["mcp", "add", "darkhub", &url]).output();
        }
    });
    Ok(())
}

fn reply(req: tiny_http::Request, status: u16, body: Option<Value>) {
    let mut res = tiny_http::Response::from_string(body.map(|b| b.to_string()).unwrap_or_default()).with_status_code(status);
    res.add_header(tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap());
    let _ = req.respond(res);
}

fn handle(app: &AppHandle, mut req: tiny_http::Request, token: &str) {
    // Browsers always send Origin; local CLIs don't. Blocks DNS-rebinding / CSRF from web pages.
    if req.headers().iter().any(|h| h.field.equiv("Origin")) {
        return reply(req, 403, None);
    }
    let authorized = url::Url::parse(&format!("http://x{}", req.url()))
        .ok()
        .filter(|u| u.path() == "/mcp")
        .is_some_and(|u| u.query_pairs().any(|(k, v)| k == "k" && v == token));
    if !authorized {
        return reply(req, 401, None);
    }
    if *req.method() != tiny_http::Method::Post {
        return reply(req, 405, None); // no server-initiated SSE stream
    }
    let mut body = String::new();
    if req.as_reader().read_to_string(&mut body).is_err() {
        return reply(req, 400, None);
    }
    let Ok(msg) = serde_json::from_str::<Value>(&body) else {
        return reply(req, 400, Some(json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"parse error"}})));
    };
    if msg.get("id").is_none() {
        return reply(req, 202, None); // notification
    }
    let id = msg["id"].clone();
    let params = &msg["params"];
    let result = match msg["method"].as_str().unwrap_or_default() {
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "dark-hub", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Ferramentas do Dark Hub. Comece por hub_status para saber o que falta. Em ideias, recomende apenas vídeos virais lançados há no máximo 2 meses (max_age_days=60, padrão), ampliando o período só se o usuário pedir. Você também pode listar/criar playlists e adicionar vídeos com list_playlists, create_playlist e add_to_playlist. Confirme com o usuário antes de schedule_video e de create_videos com count > 1."
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_list() })),
        "tools/call" => {
            let tool_name = params["name"].as_str().unwrap_or_default();
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            chat::mcp_tool_start(app, tool_name, &args);
            let out = call(app, tool_name, args);
            chat::mcp_tool_finish(app, tool_name, out.is_ok());
            Ok(match out {
                Ok(v) => json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap() }] }),
                Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
            })
        }
        m => Err(json!({ "code": -32601, "message": format!("método desconhecido: {m}") })),
    };
    let body = match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
    };
    reply(req, 200, Some(body));
}

fn tool(name: &str, description: &str, props: Value, required: &[&str]) -> Value {
    json!({ "name": name, "description": description, "inputSchema": { "type": "object", "properties": props, "required": required } })
}

fn tool_list() -> Vec<Value> {
    let id = json!({ "type": "integer" });
    vec![
        tool("hub_status", "Checklist do que está pronto e do que falta para produzir e publicar (CLIs, FFmpeg, chaves, canais conectados, moldes, vídeos por status).", json!({}), &[]),
        tool("list_channels", "Canais do Hub com identidade, conexão ao YouTube e inscritos.", json!({}), &[]),
        tool("create_channel", "Cria um canal no Hub (só o registro local; a criação no YouTube é feita pelo usuário na tela Canais).", json!({ "name": { "type": "string" } }), &["name"]),
        tool("list_molds", "Moldes de produção (perfil por canal: nicho, idioma, tom, voz, formato, estilo, regras).", json!({}), &[]),
        tool(
            "save_mold",
            "Cria (sem id) ou atualiza (com id) um molde. format: long|short|both. style: dinamico|documental|legendado. voice: voz Edge TTS, ex. pt-BR-AntonioNeural.",
            json!({
                "id": id, "channel_id": id, "name": {"type":"string"}, "niche": {"type":"string"}, "language": {"type":"string"},
                "tone": {"type":"string"}, "voice": {"type":"string"}, "format": {"type":"string","enum":["long","short","both"]},
                "style": {"type":"string","enum":["dinamico","documental","legendado"]}, "base_prompt": {"type":"string"},
                "title_rules": {"type":"string"}, "thumb_rules": {"type":"string"}
            }),
            &[],
        ),
        tool(
            "hunt_ideas",
            "Busca vídeos virais do nicho no YouTube (≥ 10 mil views por padrão OU outlier ≥ 1.5x da mediana do canal). Por padrão limita a vídeos lançados há no máximo 60 dias (2 meses); aumente max_age_days (ou use 0 para sem limite) apenas se o usuário pedir para ampliar o período. Demora ~20 s.",
            json!({
                "niche": {"type":"string"},
                "count": {"type":"integer","minimum":5,"maximum":60},
                "max_age_days": {"type":"integer","minimum":0,"maximum":3650,"description":"Idade máxima do vídeo em dias (padrão 60 = 2 meses; 0 = sem limite)."},
                "min_views": {"type":"integer","minimum":0,"description":"Mínimo de views para considerar viral (padrão 10000; 0 = qualquer contagem)."}
            }),
            &["niche"],
        ),
        tool(
            "list_ideas",
            "Lista ideias virais já caçadas (≥ 10 mil views ou outlier ≥ 1.5x). Por padrão retorna apenas vídeos lançados há no máximo 60 dias (2 meses); passe max_age_days maior (ou 0 para sem limite) se o usuário quiser ampliar o período.",
            json!({
                "niche": {"type":"string"},
                "max_age_days": {"type":"integer","minimum":0,"maximum":3650,"description":"Idade máxima do vídeo em dias (padrão 60 = 2 meses; 0 = sem limite)."},
                "min_views": {"type":"integer","minimum":0,"description":"Mínimo de views (padrão 10000)."}
            }),
            &[],
        ),
        tool("list_videos", "Vídeos do Hub. Filtro opcional por status: idea|script|voice|visuals|render|thumb|ready|scheduled|published|failed.", json!({ "status": {"type":"string"} }), &[]),
        tool(
            "list_playlists",
            "Lista as playlists existentes de um canal conectado ao YouTube.",
            json!({ "channel_id": id }),
            &["channel_id"],
        ),
        tool(
            "create_playlist",
            "Cria uma playlist em um canal conectado ao YouTube e opcionalmente já adiciona vídeos enviados (via video_ids do Hub ou youtube_video_ids). privacy_status: public|unlisted|private (padrão public).",
            json!({
                "channel_id": id,
                "title": {"type":"string"},
                "description": {"type":"string"},
                "privacy_status": {"type":"string","enum":["public","unlisted","private"]},
                "default_language": {"type":"string"},
                "video_ids": {"type":"array","items":{"type":"integer"},"description":"IDs de vídeos do Hub já enviados ao YouTube."},
                "youtube_video_ids": {"type":"array","items":{"type":"string"},"description":"IDs de vídeos do YouTube (ex.: dQw4w9WgXcQ)."}
            }),
            &["channel_id", "title"],
        ),
        tool(
            "add_to_playlist",
            "Adiciona um ou mais vídeos (via video_ids do Hub já enviados ao YouTube ou youtube_video_ids) a uma playlist existente do canal.",
            json!({
                "channel_id": id,
                "playlist_id": {"type":"string"},
                "video_ids": {"type":"array","items":{"type":"integer"}},
                "youtube_video_ids": {"type":"array","items":{"type":"string"}},
                "position": {"type":"integer","minimum":0}
            }),
            &["channel_id", "playlist_id"],
        ),
        tool(
            "create_videos",
            "Cria vídeos a partir de um molde e coloca na fila de produção (roteiro, narração, imagens, render, thumb). Use topic OU idea_id. count = quantos vídeos por formato.",
            json!({ "mold_id": id, "topic": {"type":"string"}, "idea_id": id, "count": {"type":"integer","minimum":1,"maximum":20} }),
            &["mold_id"],
        ),
        tool("update_video", "Edita título, descrição e/ou tags de um vídeo.", json!({ "id": id, "title": {"type":"string"}, "description": {"type":"string"}, "tags": {"type":"array","items":{"type":"string"}} }), &["id"]),
        tool("retry_video", "Retoma a produção de um vídeo que falhou, do passo onde parou.", json!({ "id": id }), &["id"]),
        tool(
            "schedule_video",
            "Envia um vídeo pronto ao YouTube. publish_at (RFC 3339 com fuso, ≥15 min no futuro) agenda; omitido publica agora como público. CONFIRME com o usuário antes.",
            json!({ "id": id, "publish_at": {"type":"string"} }),
            &["id"],
        ),
        tool("analytics", "Views, horas, inscritos e receita dos últimos 28 dias por canal. sync=true baixa dados novos do YouTube antes.", json!({ "sync": {"type":"boolean"} }), &[]),
    ]
}

fn block<F: std::future::Future>(f: F) -> F::Output {
    tauri::async_runtime::block_on(f)
}

fn val<T: serde::Serialize>(r: Result<T, String>) -> Result<Value, String> {
    r.map(|v| serde_json::to_value(v).unwrap())
}

fn call(app: &AppHandle, name: &str, a: Value) -> Result<Value, String> {
    let int = |k: &str| a[k].as_i64();
    let text = |k: &str| a[k].as_str().map(str::to_owned);
    match name {
        "hub_status" => status(app),
        "list_channels" => {
            let mut v = val(library::list_channels(app.clone(), app.state()))?;
            for ch in v.as_array_mut().into_iter().flatten() {
                ch.as_object_mut().map(|o| { o.remove("banner"); o.remove("avatar") });
            }
            Ok(v)
        }
        "create_channel" => val(library::create_channel(app.clone(), app.state(), text("name").unwrap_or_default(), None)).map(|id| json!({ "id": id })),
        "list_molds" => val(library::list_molds(app.state())),
        "save_mold" => {
            let mut base = match int("id").filter(|&i| i > 0) {
                Some(i) => serde_json::to_value(library::mold(&app.state::<Db>().0.lock().unwrap(), i).map_err(|_| "molde não encontrado")?).unwrap(),
                None => json!({ "id": 0, "channel_id": null, "name": "", "niche": "", "language": "pt-BR", "tone": "", "voice": "pt-BR-AntonioNeural",
                                "format": "both", "style": "dinamico", "base_prompt": "", "title_rules": "", "thumb_rules": "" }),
            };
            for (k, v) in a.as_object().into_iter().flatten() {
                base[k] = v.clone();
            }
            let mold: library::Mold = serde_json::from_value(base).map_err(|e| e.to_string())?;
            val(library::save_mold(app.clone(), app.state(), mold)).map(|id| json!({ "id": id }))
        }
        "hunt_ideas" => {
            let max_age = a["max_age_days"].as_u64().map(|d| d as u32);
            let min_views = a["min_views"].as_i64();
            let list = block(ideas::hunt_ideas(app.clone(), text("niche").unwrap_or_default(), a["count"].as_u64().map(|c| c as u32), max_age, min_views))?;
            Ok(json!(list.into_iter().take(20).collect::<Vec<_>>()))
        }
        "list_ideas" => {
            let max_age = a["max_age_days"].as_u64().map(|d| d as u32);
            let min_views = a["min_views"].as_i64();
            Ok(json!(ideas::list_ideas(app.state(), text("niche"), max_age, min_views)?.into_iter().take(40).collect::<Vec<_>>()))
        }
        "list_videos" => {
            let status = text("status");
            let v = val(pipeline::list_videos(app.clone(), app.state()))?;
            let compact: Vec<Value> = v
                .as_array()
                .into_iter()
                .flatten()
                .filter(|x| status.as_deref().is_none_or(|s| x["status"] == s))
                .map(|x| json!({ "id": x["id"], "title": x["title"], "format": x["format"], "status": x["status"], "channel": x["channel_name"],
                                 "mold": x["mold_name"], "progress": x["progress"], "error": x["error"], "publish_at": x["publish_at"],
                                 "youtube_video_id": x["youtube_video_id"] }))
                .collect();
            Ok(json!(compact))
        }
        "list_playlists" => {
            let channel_id = int("channel_id").ok_or("channel_id obrigatório")?;
            val(block(publish::list_playlists(app.clone(), channel_id)))
        }
        "create_playlist" => {
            let channel_id = int("channel_id").ok_or("channel_id obrigatório")?;
            let title = text("title").ok_or("title obrigatório")?;
            let video_ids = a.get("video_ids").and_then(|v| serde_json::from_value::<Vec<i64>>(v.clone()).ok());
            let youtube_video_ids = a.get("youtube_video_ids").and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok());
            val(block(publish::create_playlist(
                app.clone(),
                channel_id,
                title,
                text("description"),
                text("privacy_status"),
                text("default_language"),
                video_ids,
                youtube_video_ids,
            )))
        }
        "add_to_playlist" => {
            let channel_id = int("channel_id").ok_or("channel_id obrigatório")?;
            let playlist_id = text("playlist_id").ok_or("playlist_id obrigatório")?;
            let video_ids = a.get("video_ids").and_then(|v| serde_json::from_value::<Vec<i64>>(v.clone()).ok());
            let youtube_video_ids = a.get("youtube_video_ids").and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok());
            let position = a["position"].as_u64().map(|p| p as u32);
            val(block(publish::add_to_playlist(
                app.clone(),
                channel_id,
                playlist_id,
                video_ids,
                youtube_video_ids,
                position,
            )))
        }
        "create_videos" => val(pipeline::create_videos(app.clone(), int("mold_id").ok_or("mold_id obrigatório")?, int("idea_id"), text("topic"), a["count"].as_u64().map(|c| c as u32)))
            .map(|ids| json!({ "queued_video_ids": ids })),
        "update_video" => {
            let id = int("id").ok_or("id obrigatório")?;
            let cur: (Option<String>, Option<String>, String) = app
                .state::<Db>()
                .0
                .lock()
                .unwrap()
                .query_row("SELECT title, description, tags FROM videos WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(|_| "vídeo não encontrado")?;
            let tags = match a.get("tags") {
                Some(t) => serde_json::from_value(t.clone()).map_err(|e| e.to_string())?,
                None => serde_json::from_str(&cur.2).unwrap_or_default(),
            };
            pipeline::update_video_meta(app.clone(), app.state(), id, text("title").or(cur.0).unwrap_or_default(), text("description").or(cur.1).unwrap_or_default(), tags)?;
            Ok(json!({ "ok": true }))
        }
        "retry_video" => {
            pipeline::retry_video(app.clone(), int("id").ok_or("id obrigatório")?);
            Ok(json!({ "ok": true }))
        }
        "schedule_video" => {
            publish::publish_video(app.clone(), int("id").ok_or("id obrigatório")?, text("publish_at"))?;
            Ok(json!({ "ok": true, "note": "Upload iniciado em segundo plano; acompanhe com list_videos." }))
        }
        "analytics" => {
            let errors = if a["sync"].as_bool() == Some(true) { block(publish::sync_analytics(app.clone()))? } else { vec![] };
            Ok(json!({ "channels": publish::dashboard(app.state())?, "sync_errors": errors }))
        }
        _ => Err(format!("ferramenta desconhecida: {name}")),
    }
}

/// What is ready and what is missing, in the order the user has to fix it.
fn status(app: &AppHandle) -> Result<Value, String> {
    let tools = block(tools::detect_tools_cached(false));
    let tools = serde_json::to_value(tools).unwrap();
    let db = app.state::<Db>();
    let c = db.0.lock().unwrap();
    let count = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0);
    let channels = count("SELECT count(*) FROM channels");
    let connected = count("SELECT count(*) FROM secrets WHERE key LIKE 'yt_refresh:%'");
    let molds = count("SELECT count(*) FROM molds");
    let molds_without_channel = count("SELECT count(*) FROM molds WHERE channel_id IS NULL");
    let has = |k: &str| secrets::has(&c, k);
    let oauth = secrets::setting(&c, "google_client_id").is_some_and(|s| !s.is_empty()) && has("google_client_secret");

    let mut missing = vec![];
    let ok = |id: &str| tools.as_array().into_iter().flatten().any(|t| t["id"] == id && !t["path"].is_null() && t["logged_in"] != json!(false));
    if !["antigravity", "claude", "codex"].iter().any(|i| ok(i)) { missing.push("Nenhuma IA logada (Config)"); }
    if !ok("ffmpeg") { missing.push("FFmpeg com libx264 (winget install Gyan.FFmpeg)"); }
    if !ok("ytdlp") { missing.push("yt-dlp (winget install yt-dlp.yt-dlp)"); }
    if !has("pixabay_key") && !has("pexels_key") { missing.push("Opcional: chave grátis do Pixabay em Config (sem ela, as imagens vêm do Wikimedia Commons, com menos variedade)"); }
    if !oauth { missing.push("Client ID/Secret do Google em Config (para conectar canais)"); }
    if channels == 0 { missing.push("Criar um canal (tela Canais)"); }
    if connected == 0 { missing.push("Conectar um canal ao YouTube (tela Canais, passo 4)"); }
    if molds == 0 { missing.push("Criar um molde (tela Moldes ou save_mold)"); }
    if molds_without_channel > 0 { missing.push("Há moldes sem canal: vídeos deles não podem ser publicados"); }

    let mut st = c.prepare("SELECT status, count(*) FROM videos GROUP BY status").map_err(|e| e.to_string())?;
    let videos: serde_json::Map<String, Value> = st.query_map([], |r| Ok((r.get::<_, String>(0)?, json!(r.get::<_, i64>(1)?)))).map_err(|e| e.to_string())?.filter_map(Result::ok).collect();
    Ok(json!({
        "missing": missing,
        "tools": tools.as_array().into_iter().flatten().map(|t| json!({ "id": t["id"], "installed": !t["path"].is_null(), "logged_in": t["logged_in"] })).collect::<Vec<_>>(),
        "image_keys": { "pixabay": has("pixabay_key"), "pexels": has("pexels_key") }, "google_oauth": oauth,
        "channels": channels, "channels_connected": connected, "molds": molds, "videos_by_status": videos,
    }))
}
