//! Agent conversations: stored in SQLite, run in background tasks so several chats (and providers)
//! can work at once, can be stopped, and accept queued messages while busy.
use crate::ai::{self, parse::Event, Provider};
use crate::db::Db;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Step {
    #[serde(default)]
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// "running" | "done" | "error"
    pub state: String,
}

/// A turn in progress: the AI message being written and its task.
struct Live {
    ai_id: i64,
    text: String,
    thinking: String,
    status: String,
    started_at: i64,
    last_activity_at: i64,
    last_log: Option<String>,
    steps: Vec<Step>,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
}

static LIVE: LazyLock<Mutex<HashMap<i64, Live>>> = LazyLock::new(Default::default);
const HISTORY_CHARS: usize = 12_000;

#[derive(Serialize)]
pub struct ChatRow {
    id: i64,
    title: String,
    provider: String,
    model: Option<String>,
    updated_at: String,
    running: bool,
    context_tokens: i64,
    has_session: bool,
}

#[derive(Serialize)]
pub struct MsgRow {
    id: i64,
    role: String,
    text: String,
    thinking: String,
    status: String,
    started_at: Option<i64>,
    last_activity_at: Option<i64>,
    last_log: Option<String>,
    steps: Vec<Step>,
    files: Vec<String>,
    error: Option<String>,
    queued: bool,
}

/// Marks empty AI messages left behind if the app crashed or closed mid-turn.
pub fn cleanup_orphaned(app: &AppHandle) {
    let db = app.state::<Db>();
    let c = db.0.lock().unwrap();
    let _ = c.execute(
        "UPDATE chat_messages SET error = 'Interrompido (o aplicativo foi fechado durante a resposta)'
         WHERE role = 'ai' AND text = '' AND error IS NULL",
        [],
    );
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn err(e: impl ToString) -> String {
    e.to_string()
}

fn changed(app: &AppHandle, chat_id: i64) {
    let _ = app.emit("chats", chat_id);
}

fn is_running(chat_id: i64) -> bool {
    LIVE.lock().unwrap().contains_key(&chat_id)
}

fn normalize_tool_key(raw: &str) -> (&str, Option<&str>) {
    let trimmed = raw.trim();
    let (head, tail) = match trimmed.split_once(' ') {
        Some((h, t)) => (h, Some(t.trim()).filter(|s| !s.is_empty())),
        None => (trimmed, None),
    };
    let clean = head
        .strip_prefix("mcp__darkhub__")
        .or_else(|| head.strip_prefix("darkhub/"))
        .or_else(|| head.strip_prefix("darkhub:"))
        .or_else(|| head.strip_prefix("default_api:"))
        .unwrap_or(head);
    (clean, tail)
}

pub fn humanize_tool_label(key: &str) -> String {
    match key {
        "hub_status" => "Verificando status do Hub".into(),
        "list_channels" => "Listando canais".into(),
        "create_channel" => "Criando canal".into(),
        "list_molds" => "Listando moldes".into(),
        "save_mold" => "Salvando molde".into(),
        "hunt_ideas" => "Caçando vídeos virais".into(),
        "list_ideas" => "Consultando ideias virais".into(),
        "list_videos" => "Listando vídeos".into(),
        "create_videos" => "Enviando vídeo para produção".into(),
        "update_video" => "Atualizando metadados do vídeo".into(),
        "retry_video" => "Retomando produção do vídeo".into(),
        "schedule_video" => "Publicando/agendando no YouTube".into(),
        "list_playlists" => "Listando playlists do canal".into(),
        "create_playlist" => "Criando playlist no YouTube".into(),
        "add_to_playlist" => "Adicionando vídeos à playlist".into(),
        "analytics" => "Consultando analytics dos canais".into(),
        "Read" | "read_file" | "view_file" => "Lendo arquivo".into(),
        "write_file" | "Write" | "write_to_file" => "Criando arquivo".into(),
        "edit_file" | "Edit" | "replace_file_content" => "Editando arquivo".into(),
        "run_command" | "Bash" | "command_execution" => "Executando comando".into(),
        "list_dir" | "LS" => "Listando pasta".into(),
        "Glob" | "Grep" | "find_by_name" | "grep_search" => "Pesquisando arquivos".into(),
        "WebSearch" | "search_web" => "Pesquisando na web".into(),
        "WebFetch" | "read_url_content" => "Lendo página web".into(),
        "call_mcp_tool" => "Consultando Dark Hub".into(),
        other => other.replace('_', " "),
    }
}

fn summarize_mcp_args(name: &str, args: &Value) -> Option<String> {
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty());
    match name {
        "hunt_ideas" => {
            let niche = s("niche")?;
            let period = match args.get("max_age_days").and_then(Value::as_u64) {
                Some(0) => "qualquer período".to_owned(),
                Some(d) => format!("até {d} dias"),
                None => "até 2 meses".to_owned(),
            };
            Some(format!("{niche} · {period}"))
        }
        "list_ideas" => s("niche").map(str::to_owned),
        "create_playlist" => s("title").map(str::to_owned),
        "save_mold" | "create_channel" => s("name").map(str::to_owned),
        "create_videos" => s("topic").map(str::to_owned),
        "list_videos" => s("status").map(str::to_owned),
        "analytics" if args.get("sync").and_then(Value::as_bool) == Some(true) => Some("sincronizando YouTube".into()),
        _ => None,
    }
}

fn parse_stored_steps(raw: &str) -> Vec<Step> {
    if let Ok(steps) = serde_json::from_str::<Vec<Step>>(raw) {
        return steps;
    }
    // Backwards compatibility with older rows storing `["hub_status", ...]`.
    if let Ok(legacy) = serde_json::from_str::<Vec<String>>(raw) {
        return legacy
            .into_iter()
            .map(|entry| {
                let (key, detail) = normalize_tool_key(&entry);
                Step {
                    key: key.to_owned(),
                    label: humanize_tool_label(key),
                    detail: detail.map(str::to_owned),
                    state: "done".into(),
                }
            })
            .collect();
    }
    vec![]
}

fn upsert_step(steps: &mut Vec<Step>, key: &str, detail: Option<String>, state: &str) {
    // Avoid adding generic `call_mcp_tool` noise when a concrete Hub MCP tool already appeared.
    if key == "call_mcp_tool" && steps.iter().any(|s| s.key != "call_mcp_tool") {
        return;
    }
    let label = humanize_tool_label(key);
    // Match an active step with the same key, or an already-finished step with the same detail
    // (avoiding duplicates across CLI + MCP hooks without collapsing distinct file reads).
    if let Some(existing) = steps.iter_mut().rev().find(|s| {
        s.key == key
            && (s.state == "running"
                || (state != "running" && (detail.is_none() || existing_matches_detail(s.detail.as_deref(), detail.as_deref()))))
    }) {
        if let Some(d) = detail {
            if existing.detail.is_none() || d.len() > existing.detail.as_deref().unwrap_or("").len() {
                existing.detail = Some(d);
            }
        }
        if state == "done" || state == "error" || existing.state == "running" {
            existing.state = state.to_owned();
        }
        return;
    }
    steps.push(Step { key: key.to_owned(), label, detail, state: state.to_owned() });
}

fn existing_matches_detail(existing: Option<&str>, incoming: Option<&str>) -> bool {
    match (existing, incoming) {
        (_, None) | (None, _) => true,
        (Some(a), Some(b)) => a == b || a.starts_with(b) || b.starts_with(a),
    }
}

fn finish_latest_running(steps: &mut [Step], final_state: &str) {
    if let Some(s) = steps.iter_mut().rev().find(|s| s.state == "running") {
        s.state = final_state.to_owned();
    }
}

fn emit_activity(app: &AppHandle, chat_id: i64, ai_id: i64, steps: &[Step], status: &str, last_activity_at: i64, last_log: Option<&str>) {
    let _ = app.emit(
        "chat",
        json!({
            "chat_id": chat_id,
            "ai_id": ai_id,
            "event": {
                "type": "activity",
                "data": {
                    "steps": steps,
                    "status": status,
                    "last_activity_at": last_activity_at,
                    "last_log": last_log,
                }
            }
        }),
    );
}

/// Called directly by `mcp.rs` the instant the AI invokes a Dark Hub tool (before CLI stream may flush).
pub fn mcp_tool_start(app: &AppHandle, name: &str, args: &Value) {
    let detail = summarize_mcp_args(name, args);
    let label = humanize_tool_label(name);
    let status = format!("{label}…");
    let ts = now_ms();
    let updates: Vec<(i64, i64, Vec<Step>, String, Option<String>)> = {
        let mut live = LIVE.lock().unwrap();
        live.iter_mut()
            .filter(|(_, l)| l.ai_id > 0)
            .map(|(&chat_id, l)| {
                upsert_step(&mut l.steps, name, detail.clone(), "running");
                l.status = status.clone();
                l.last_activity_at = ts;
                (chat_id, l.ai_id, l.steps.clone(), l.status.clone(), l.last_log.clone())
            })
            .collect()
    };
    for (chat_id, ai_id, steps, st, log) in updates {
        emit_activity(app, chat_id, ai_id, &steps, &st, ts, log.as_deref());
    }
}

/// Called directly by `mcp.rs` the instant a Dark Hub tool finishes.
pub fn mcp_tool_finish(app: &AppHandle, name: &str, ok: bool) {
    let state = if ok { "done" } else { "error" };
    let ts = now_ms();
    let updates: Vec<(i64, i64, Vec<Step>, String, Option<String>)> = {
        let mut live = LIVE.lock().unwrap();
        live.iter_mut()
            .filter(|(_, l)| l.ai_id > 0)
            .map(|(&chat_id, l)| {
                upsert_step(&mut l.steps, name, None, state);
                l.status = "Analisando resultado…".into();
                l.last_activity_at = ts;
                (chat_id, l.ai_id, l.steps.clone(), l.status.clone(), l.last_log.clone())
            })
            .collect()
    };
    for (chat_id, ai_id, steps, st, log) in updates {
        emit_activity(app, chat_id, ai_id, &steps, &st, ts, log.as_deref());
    }
}

#[tauri::command]
pub fn chat_list(db: State<Db>) -> Result<Vec<ChatRow>, String> {
    let c = db.0.lock().unwrap();
    let mut st = c
        .prepare("SELECT id, title, provider, model, updated_at, context_tokens, session IS NOT NULL FROM chats ORDER BY updated_at DESC, id DESC")
        .map_err(err)?;
    let rows = st
        .query_map([], |r| {
            let id: i64 = r.get(0)?;
            Ok(ChatRow {
                id,
                title: r.get(1)?,
                provider: r.get(2)?,
                model: r.get(3)?,
                updated_at: r.get(4)?,
                running: is_running(id),
                context_tokens: r.get(5)?,
                has_session: r.get(6)?,
            })
        })
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// Resets the CLI session so the next turn starts with a fresh lightweight context seeded only from
/// the recent text transcript (dropping accumulated media blobs and stale tool outputs).
#[tauri::command]
pub fn chat_compact(app: AppHandle, id: i64) -> Result<(), String> {
    if is_running(id) {
        return Err("Pare a resposta atual antes de compactar a conversa".into());
    }
    let (provider, session): (String, Option<String>) = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        let row = c
            .query_row("SELECT provider, session FROM chats WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(err)?;
        c.execute("UPDATE chats SET session = NULL, context_tokens = 0 WHERE id = ?1", [id]).map_err(err)?;
        row
    };
    if provider == "antigravity" {
        if let Some(sid) = session.filter(|s| !s.is_empty()) {
            std::thread::spawn(move || {
                if let Some(agy) = crate::tools::resolve("antigravity") {
                    let mut cmd = std::process::Command::new(agy);
                    #[cfg(windows)]
                    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
                    let _ = cmd.args(["conversations", "compact", "--yes", &sid]).output();
                }
            });
        }
    }
    changed(&app, id);
    Ok(())
}

#[tauri::command]
pub fn chat_create(db: State<Db>, provider: Provider, model: Option<String>) -> Result<i64, String> {
    let c = db.0.lock().unwrap();
    c.execute("INSERT INTO chats (provider, model) VALUES (?1, ?2)", params![provider.tool_id(), model.filter(|m| !m.is_empty())]).map_err(err)?;
    Ok(c.last_insert_rowid())
}

/// Changes the conversation's AI. A different provider cannot resume the old session, so the
/// next turn carries the transcript instead.
#[tauri::command]
pub fn chat_set_model(db: State<Db>, id: i64, provider: Provider, model: Option<String>) -> Result<(), String> {
    if is_running(id) {
        return Err("Pare a resposta atual antes de trocar o modelo".into());
    }
    let c = db.0.lock().unwrap();
    c.execute(
        "UPDATE chats SET session = CASE WHEN provider = ?2 THEN session END, context_tokens = CASE WHEN provider = ?2 THEN context_tokens ELSE 0 END, provider = ?2, model = ?3 WHERE id = ?1",
        params![id, provider.tool_id(), model.filter(|m| !m.is_empty())],
    )
    .map_err(err)?;
    Ok(())
}

#[tauri::command]
pub fn chat_delete(app: AppHandle, id: i64) -> Result<(), String> {
    if let Some(live) = LIVE.lock().unwrap().remove(&id) {
        if let Some(task) = live.task {
            task.abort();
        }
    }
    let db = app.state::<Db>();
    db.0.lock().unwrap().execute("DELETE FROM chats WHERE id = ?1", [id]).map_err(err)?;
    changed(&app, id);
    Ok(())
}

#[tauri::command]
pub fn chat_messages(db: State<Db>, id: i64) -> Result<Vec<MsgRow>, String> {
    let mut rows: Vec<MsgRow> = {
        let c = db.0.lock().unwrap();
        let mut st = c.prepare("SELECT id, role, text, tools, files, error, queued FROM chat_messages WHERE chat_id = ?1 ORDER BY id").map_err(err)?;
        let mapped = st
            .query_map([id], |r| {
                let raw_tools: String = r.get(3)?;
                Ok(MsgRow {
                    id: r.get(0)?,
                    role: r.get(1)?,
                    text: r.get(2)?,
                    thinking: String::new(),
                    status: String::new(),
                    started_at: None,
                    last_activity_at: None,
                    last_log: None,
                    steps: parse_stored_steps(&raw_tools),
                    files: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                    error: r.get(5)?,
                    queued: r.get(6)?,
                })
            })
            .map_err(err)?;
        mapped.collect::<Result<_, _>>().map_err(err)?
    };
    // The turn in progress lives in memory until it ends.
    if let Some(live) = LIVE.lock().unwrap().get(&id) {
        if let Some(m) = rows.iter_mut().find(|m| m.id == live.ai_id) {
            m.text = live.text.clone();
            m.thinking = live.thinking.clone();
            m.status = live.status.clone();
            m.started_at = Some(live.started_at);
            m.last_activity_at = Some(live.last_activity_at);
            m.last_log = live.last_log.clone();
            m.steps = live.steps.clone();
        }
    }
    Ok(rows)
}

/// Stores the message; starts a turn when the agent is idle, else it waits in the queue.
#[tauri::command]
pub fn chat_send(app: AppHandle, id: i64, message: String, files: Vec<String>) -> Result<(), String> {
    {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        c.execute(
            "INSERT INTO chat_messages (chat_id, role, text, files, queued) VALUES (?1, 'user', ?2, ?3, 1)",
            params![id, message, serde_json::to_string(&files).unwrap()],
        )
        .map_err(err)?;
        let title: String = message.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
        c.execute(
            "UPDATE chats SET updated_at = datetime('now'), title = CASE WHEN title = 'Nova conversa' THEN ?2 ELSE title END WHERE id = ?1",
            params![id, title],
        )
        .map_err(err)?;
    }
    if !start(&app, id) {
        // Worker was already running; notify UI so the newly queued message appears immediately.
        changed(&app, id);
    }
    Ok(())
}

#[tauri::command]
pub fn chat_save_attachment(app: AppHandle, data_base64: String, mime: Option<String>) -> Result<String, String> {
    let dir = crate::data_dir(&app).join("attachments");
    save_attachment_bytes(&dir, &data_base64, mime.as_deref())
}

fn extension_for_mime(mime: Option<&str>) -> &'static str {
    match mime.map(str::trim).unwrap_or_default().to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        _ => "png",
    }
}

fn save_attachment_bytes(dir: &std::path::Path, data_base64: &str, mime: Option<&str>) -> Result<String, String> {
    use base64::Engine;
    const MAX_BYTES: usize = 25 * 1024 * 1024;
    let payload = data_base64
        .trim()
        .split_once("base64,")
        .map(|(_, b)| b)
        .unwrap_or_else(|| data_base64.trim());
    if payload.is_empty() {
        return Err("Imagem colada está vazia".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|e| format!("Falha ao decodificar imagem colada: {e}"))?;
    if bytes.is_empty() {
        return Err("Imagem colada está vazia".into());
    }
    if bytes.len() > MAX_BYTES {
        return Err("Imagem colada excede o limite de 25 MB".into());
    }
    std::fs::create_dir_all(dir).map_err(err)?;
    let ext = extension_for_mime(mime);
    let suffix: u16 = rand::random();
    let path = dir.join(format!("paste-{}-{:04x}.{ext}", now_ms(), suffix));
    std::fs::write(&path, &bytes).map_err(err)?;
    Ok(path.display().to_string())
}

/// Removes a message that is still waiting in the queue.
#[tauri::command]
pub fn chat_unqueue(app: AppHandle, message_id: i64) -> Result<(), String> {
    let db = app.state::<Db>();
    let c = db.0.lock().unwrap();
    let chat: Option<i64> = c.query_row("SELECT chat_id FROM chat_messages WHERE id = ?1 AND queued = 1", [message_id], |r| r.get(0)).optional().map_err(err)?;
    c.execute("DELETE FROM chat_messages WHERE id = ?1 AND queued = 1", [message_id]).map_err(err)?;
    drop(c);
    if let Some(chat) = chat {
        changed(&app, chat);
    }
    Ok(())
}

/// Stops the current answer (the CLI process is killed). Queued messages are sent next.
#[tauri::command]
pub fn chat_stop(app: AppHandle, id: i64) -> Result<(), String> {
    let Some(mut live) = LIVE.lock().unwrap().remove(&id) else { return Ok(()) };
    if let Some(task) = live.task {
        task.abort();
    }
    for s in &mut live.steps {
        if s.state == "running" {
            s.state = "error".into();
        }
    }
    {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        c.execute(
            "UPDATE chat_messages SET text = ?2, tools = ?3, error = 'Interrompido' WHERE id = ?1",
            params![live.ai_id, live.text, serde_json::to_string(&live.steps).unwrap()],
        )
        .map_err(err)?;
    }
    if !start(&app, id) {
        changed(&app, id);
    }
    Ok(())
}

/// Spawns the worker for a chat unless one is running. Prepares the first turn synchronously so the
/// AI message row already exists in SQLite before `chat_send` returns and emits `"chats"`.
/// Returns true if a new worker was started (and already emitted `changed`).
fn start(app: &AppHandle, id: i64) -> bool {
    {
        let mut live = LIVE.lock().unwrap();
        if live.contains_key(&id) {
            return false;
        }
        let ts = now_ms();
        live.insert(
            id,
            Live {
                ai_id: 0,
                text: String::new(),
                thinking: String::new(),
                status: "Iniciando agente…".into(),
                started_at: ts,
                last_activity_at: ts,
                last_log: None,
                steps: vec![],
                task: None,
            },
        );
    }
    let first = match next_turn(app, id) {
        Ok(Some(turn)) => turn,
        Ok(None) => {
            LIVE.lock().unwrap().remove(&id);
            return false;
        }
        Err(e) => {
            eprintln!("chat {id}: {e}");
            LIVE.lock().unwrap().remove(&id);
            return false;
        }
    };
    let app2 = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        let mut current = Some(first);
        while let Some(turn) = current {
            run_turn(&app2, id, turn).await;
            changed(&app2, id);
            current = match next_turn(&app2, id) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("chat {id}: {e}");
                    None
                }
            };
        }
        LIVE.lock().unwrap().remove(&id);
        changed(&app2, id);
    });
    if let Some(l) = LIVE.lock().unwrap().get_mut(&id) {
        l.task = Some(task);
    }
    true
}

struct Turn {
    ai_id: i64,
    provider: Provider,
    model: Option<String>,
    session: Option<String>,
    prompt: String,
    dirs: Vec<String>,
}

/// Takes the queued messages and creates the empty AI message they will be answered in.
fn next_turn(app: &AppHandle, id: i64) -> Result<Option<Turn>, String> {
    let db = app.state::<Db>();
    let c = db.0.lock().unwrap();
    let mut st = c.prepare("SELECT id, text, files FROM chat_messages WHERE chat_id = ?1 AND queued = 1 ORDER BY id").map_err(err)?;
    let pending: Vec<(i64, String, String)> = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    drop(st);
    if pending.is_empty() {
        return Ok(None);
    }
    let (provider, model, session): (String, Option<String>, Option<String>) =
        c.query_row("SELECT provider, model, session FROM chats WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
    let provider: Provider = serde_json::from_value(json!(provider)).map_err(err)?;

    let first = pending[0].0;
    let mut prompt = String::new();
    if session.is_none() {
        prompt = history(&c, id, first)?;
    }
    let mut files: Vec<String> = vec![];
    for (_, text, f) in &pending {
        if !prompt.is_empty() {
            prompt.push_str("\n\n");
        }
        prompt.push_str(text);
        files.extend(serde_json::from_str::<Vec<String>>(f).unwrap_or_default());
    }
    if !files.is_empty() {
        let list: Vec<String> = files.iter().map(|f| format!("- {f}")).collect();
        prompt.push_str(&format!("\n\nArquivos anexados (leia-os com sua ferramenta de leitura de arquivos):\n{}", list.join("\n")));
    }
    let mut dirs: Vec<String> = files.iter().filter_map(|f| std::path::Path::new(f).parent().map(|d| d.display().to_string())).collect();
    dirs.sort();
    dirs.dedup();

    c.execute("UPDATE chat_messages SET queued = 0 WHERE chat_id = ?1 AND queued = 1 AND id <= ?2", params![id, pending.last().unwrap().0]).map_err(err)?;
    c.execute("INSERT INTO chat_messages (chat_id, role) VALUES (?1, 'ai')", [id]).map_err(err)?;
    let ai_id = c.last_insert_rowid();
    drop(c);
    if let Some(l) = LIVE.lock().unwrap().get_mut(&id) {
        let ts = now_ms();
        l.ai_id = ai_id;
        l.text.clear();
        l.thinking.clear();
        l.status = "Iniciando agente…".into();
        l.started_at = ts;
        l.last_activity_at = ts;
        l.last_log = None;
        l.steps.clear();
    }
    changed(app, id);
    Ok(Some(Turn { ai_id, provider, model, session, prompt, dirs }))
}

/// Earlier messages as plain text, for a turn that cannot resume a CLI session
/// (first turn after switching provider). Keeps the most recent part.
fn history(c: &Connection, id: i64, before: i64) -> Result<String, String> {
    let mut st = c.prepare("SELECT role, text FROM chat_messages WHERE chat_id = ?1 AND id < ?2 AND text != '' ORDER BY id").map_err(err)?;
    let lines: Vec<String> = st
        .query_map(params![id, before], |r| Ok(format!("{}: {}", if r.get::<_, String>(0)? == "user" { "Usuário" } else { "Você" }, r.get::<_, String>(1)?)))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    if lines.is_empty() {
        return Ok(String::new());
    }
    let all = lines.join("\n\n");
    let tail: String = all.chars().rev().take(HISTORY_CHARS).collect::<Vec<_>>().into_iter().rev().collect();
    Ok(format!("[Histórico desta conversa, para contexto]\n{tail}\n[Fim do histórico]\n\nNova mensagem do usuário:"))
}

async fn run_turn(app: &AppHandle, id: i64, t: Turn) {
    let push = |ev: &Event| {
        let ts = now_ms();
        let mut activity_snapshot: Option<(Vec<Step>, String, Option<String>)> = None;
        let mut forward = true;
        if let Some(l) = LIVE.lock().unwrap().get_mut(&id) {
            l.last_activity_at = ts;
            match ev {
                Event::Delta(s) => {
                    l.text.push_str(s);
                    let had_running = l.steps.iter().any(|st| st.state == "running");
                    if had_running {
                        for st in &mut l.steps {
                            if st.state == "running" {
                                st.state = "done".into();
                            }
                        }
                    }
                    if had_running || l.status != "Escrevendo resposta…" {
                        l.status = "Escrevendo resposta…".into();
                        activity_snapshot = Some((l.steps.clone(), l.status.clone(), l.last_log.clone()));
                    }
                }
                Event::Final(s) if l.text.is_empty() => l.text.push_str(s),
                Event::Thinking(s) => {
                    l.thinking.push_str(s);
                    if l.status != "Raciocinando…" {
                        l.status = "Raciocinando…".into();
                        activity_snapshot = Some((l.steps.clone(), l.status.clone(), l.last_log.clone()));
                    }
                }
                Event::Status(s) => {
                    if l.status != *s {
                        l.status = s.clone();
                        activity_snapshot = Some((l.steps.clone(), l.status.clone(), l.last_log.clone()));
                    }
                    forward = false;
                }
                Event::Tool(raw) => {
                    let (key, detail) = normalize_tool_key(raw);
                    upsert_step(&mut l.steps, key, detail.map(str::to_owned), "running");
                    l.status = format!("{}…", humanize_tool_label(key));
                    activity_snapshot = Some((l.steps.clone(), l.status.clone(), l.last_log.clone()));
                    forward = false;
                }
                Event::ToolDone(raw) => {
                    if raw.trim().is_empty() {
                        finish_latest_running(&mut l.steps, "done");
                    } else {
                        let (key, detail) = normalize_tool_key(raw);
                        upsert_step(&mut l.steps, key, detail.map(str::to_owned), "done");
                    }
                    l.status = "Analisando resultado…".into();
                    activity_snapshot = Some((l.steps.clone(), l.status.clone(), l.last_log.clone()));
                    forward = false;
                }
                Event::Heartbeat => {
                    activity_snapshot = Some((l.steps.clone(), l.status.clone(), l.last_log.clone()));
                    forward = false;
                }
                Event::CliLog(line) => {
                    l.last_log = Some(line.clone());
                    activity_snapshot = Some((l.steps.clone(), l.status.clone(), l.last_log.clone()));
                    forward = false;
                }
                Event::Session(_) => {
                    if l.status == "Iniciando agente…" {
                        l.status = "Analisando pedido…".into();
                        activity_snapshot = Some((l.steps.clone(), l.status.clone(), l.last_log.clone()));
                    }
                    forward = false;
                }
                Event::Usage(_) => {
                    forward = false;
                }
                _ => {}
            }
        }
        if let Event::Session(sid) = ev {
            let db = app.state::<Db>();
            let _ = db.0.lock().unwrap().execute("UPDATE chats SET session = ?2 WHERE id = ?1", params![id, sid]);
        }
        if let Event::Usage(tokens) = ev {
            let db = app.state::<Db>();
            let _ = db.0.lock().unwrap().execute("UPDATE chats SET context_tokens = ?2 WHERE id = ?1", params![id, *tokens as i64]);
            changed(app, id);
        }
        if let Some((steps, status, last_log)) = activity_snapshot {
            emit_activity(app, id, t.ai_id, &steps, &status, ts, last_log.as_deref());
        }
        if forward {
            let _ = app.emit("chat", json!({ "chat_id": id, "ai_id": t.ai_id, "event": ev }));
        }
    };
    let auto_approve = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        crate::secrets::setting(&c, "chat_auto_approve").map(|v| v != "false").unwrap_or(true)
    };
    let res = ai::run(t.provider, t.model.as_deref(), &t.prompt, t.session.as_deref(), &t.dirs, true, auto_approve, Duration::from_secs(1800), push).await;
    let (text, mut steps) = LIVE.lock().unwrap().get(&id).map(|l| (l.text.clone(), l.steps.clone())).unwrap_or_default();
    let final_step_state = if res.is_ok() { "done" } else { "error" };
    for st in &mut steps {
        if st.state == "running" {
            st.state = final_step_state.into();
        }
    }
    let db = app.state::<Db>();
    let c = db.0.lock().unwrap();
    let (text, error) = match res {
        Ok((full, _)) => (full, None),
        Err(e) => (text, Some(e)),
    };
    let _ = c.execute(
        "UPDATE chat_messages SET text = ?2, tools = ?3, error = ?4 WHERE id = ?1",
        params![t.ai_id, text, serde_json::to_string(&steps).unwrap(), error],
    );
    let _ = c.execute("UPDATE chats SET updated_at = datetime('now') WHERE id = ?1", [id]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_recent_messages_before_the_pending_ones() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute("INSERT INTO chats (id, provider) VALUES (1, 'claude')", []).unwrap();
        for (role, text) in [("user", "oi"), ("ai", "olá"), ("user", "nova")] {
            c.execute("INSERT INTO chat_messages (chat_id, role, text) VALUES (1, ?1, ?2)", [role, text]).unwrap();
        }
        let h = history(&c, 1, 3).unwrap();
        assert!(h.contains("Usuário: oi") && h.contains("Você: olá") && !h.contains("nova"));
        assert_eq!(history(&c, 1, 1).unwrap(), "");
    }

    #[test]
    fn steps_humanize_deduplicate_and_parse_legacy_rows() {
        let legacy = parse_stored_steps(r#"["hub_status","mcp__darkhub__hunt_ideas misterios"]"#);
        assert_eq!(legacy.len(), 2);
        assert_eq!(legacy[0].label, "Verificando status do Hub");
        assert_eq!(legacy[1].label, "Caçando vídeos virais");
        assert_eq!(legacy[1].detail.as_deref(), Some("misterios"));

        let mut steps = vec![];
        upsert_step(&mut steps, "hunt_ideas", Some("misterios · até 2 meses".into()), "running");
        upsert_step(&mut steps, "call_mcp_tool", None, "running"); // suppressed generic wrapper
        upsert_step(&mut steps, "hunt_ideas", None, "done");
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].state, "done");
        assert_eq!(steps[0].detail.as_deref(), Some("misterios · até 2 meses"));
    }

    #[test]
    fn saves_pasted_image_attachments_safely() {
        let dir = std::env::temp_dir().join(format!("dark-hub-attach-test-{}", now_ms()));
        let saved = save_attachment_bytes(&dir, "data:image/jpeg;base64,aGVsbG8=", Some("image/jpeg")).unwrap();
        assert!(saved.ends_with(".jpg"));
        assert_eq!(std::fs::read(&saved).unwrap(), b"hello");
        assert!(save_attachment_bytes(&dir, "", Some("image/png")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
