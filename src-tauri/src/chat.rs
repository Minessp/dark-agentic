//! Agent conversations: stored in SQLite, run in background tasks so several chats — and
//! multiple turns within the same chat — can work in parallel, can be stopped individually or
//! together, run without a hard wall-clock timeout, and support slash commands & skills.
use crate::ai::{self, parse::Event, Provider};
use crate::db::Db;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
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

/// A turn in progress: one AI message being written and its background task.
struct Live {
    chat_id: i64,
    ai_id: i64,
    user_text: String,
    owns_session: bool,
    text: String,
    thinking: String,
    status: String,
    started_at: i64,
    last_activity_at: i64,
    last_log: Option<String>,
    steps: Vec<Step>,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
}

/// Snapshot of a sibling turn currently running in the same chat, injected into parallel turns
/// so the user can ask what a long-running task is currently doing.
#[derive(Clone, Debug)]
struct ActiveSibling {
    user_text: String,
    status: String,
    started_at: i64,
    last_activity_at: i64,
    last_log: Option<String>,
    steps: Vec<Step>,
    text_tail: String,
}

/// Keyed by `ai_id` so multiple turns can run concurrently even inside the same chat.
static LIVE: LazyLock<Mutex<HashMap<i64, Live>>> = LazyLock::new(Default::default);
/// Parallel `(user_msg_id, ai_id)` exchanges completed while a primary session turn was running,
/// merged into the next session-resuming turn so the session stays aware of what was discussed.
static PARALLEL_NOTES: LazyLock<Mutex<HashMap<i64, Vec<(i64, i64)>>>> = LazyLock::new(Default::default);
/// Runtime context window reported by a CLI for a chat, overriding the model heuristic when present.
static CONTEXT_WINDOWS: LazyLock<Mutex<HashMap<i64, u64>>> = LazyLock::new(Default::default);
const HISTORY_CHARS: usize = 12_000;

#[derive(Serialize)]
pub struct ChatRow {
    id: i64,
    title: String,
    provider: String,
    model: Option<String>,
    updated_at: String,
    running: bool,
    running_count: usize,
    context_tokens: i64,
    context_window: i64,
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
    running: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    pub category: String,
    pub immediate: bool,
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
    let _ = c.execute("UPDATE chat_messages SET queued = 0 WHERE queued = 1", []);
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

fn running_count(chat_id: i64) -> usize {
    LIVE.lock().unwrap().values().filter(|l| l.chat_id == chat_id).count()
}

fn is_running(chat_id: i64) -> bool {
    running_count(chat_id) > 0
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
/// When multiple turns are running simultaneously we avoid guessing which turn made the HTTP call
/// and let each CLI's own JSON stream report its tool steps accurately.
pub fn mcp_tool_start(app: &AppHandle, name: &str, args: &Value) {
    let detail = summarize_mcp_args(name, args);
    let label = humanize_tool_label(name);
    let status = format!("{label}…");
    let ts = now_ms();
    let updates: Vec<(i64, i64, Vec<Step>, String, Option<String>)> = {
        let mut live = LIVE.lock().unwrap();
        if live.len() != 1 {
            return;
        }
        live.values_mut()
            .filter(|l| l.ai_id > 0)
            .map(|l| {
                upsert_step(&mut l.steps, name, detail.clone(), "running");
                l.status = status.clone();
                l.last_activity_at = ts;
                (l.chat_id, l.ai_id, l.steps.clone(), l.status.clone(), l.last_log.clone())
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
        let single = live.len() == 1;
        live.values_mut()
            .filter(|l| l.ai_id > 0 && (single || l.steps.iter().any(|s| s.key == name && s.state == "running")))
            .map(|l| {
                upsert_step(&mut l.steps, name, None, state);
                l.status = "Analisando resultado…".into();
                l.last_activity_at = ts;
                (l.chat_id, l.ai_id, l.steps.clone(), l.status.clone(), l.last_log.clone())
            })
            .collect()
    };
    for (chat_id, ai_id, steps, st, log) in updates {
        emit_activity(app, chat_id, ai_id, &steps, &st, ts, log.as_deref());
    }
}

#[tauri::command]
pub fn chat_list(db: State<Db>) -> Result<Vec<ChatRow>, String> {
    let counts: HashMap<i64, usize> = {
        let live = LIVE.lock().unwrap();
        let mut map = HashMap::new();
        for l in live.values() {
            *map.entry(l.chat_id).or_insert(0) += 1;
        }
        map
    };
    let windows = CONTEXT_WINDOWS.lock().unwrap().clone();
    let c = db.0.lock().unwrap();
    let mut st = c
        .prepare("SELECT id, title, provider, model, updated_at, context_tokens, session IS NOT NULL FROM chats ORDER BY updated_at DESC, id DESC")
        .map_err(err)?;
    let rows = st
        .query_map([], |r| {
            let id: i64 = r.get(0)?;
            let provider: String = r.get(2)?;
            let model: Option<String> = r.get(3)?;
            let count = counts.get(&id).copied().unwrap_or(0);
            let parsed_provider: Provider = serde_json::from_value(json!(&provider)).unwrap_or(Provider::Antigravity);
            let context_window = windows
                .get(&id)
                .copied()
                .unwrap_or_else(|| ai::model_context_window(parsed_provider, model.as_deref())) as i64;
            Ok(ChatRow {
                id,
                title: r.get(1)?,
                provider,
                model,
                updated_at: r.get(4)?,
                running: count > 0,
                running_count: count,
                context_tokens: r.get(5)?,
                context_window,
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
        return Err("Pare as respostas em andamento antes de compactar a conversa".into());
    }
    PARALLEL_NOTES.lock().unwrap().remove(&id);
    CONTEXT_WINDOWS.lock().unwrap().remove(&id);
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
        return Err("Pare as respostas em andamento antes de trocar o modelo".into());
    }
    CONTEXT_WINDOWS.lock().unwrap().remove(&id);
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
    let stopped: Vec<Live> = {
        let mut live = LIVE.lock().unwrap();
        let keys: Vec<i64> = live.iter().filter(|(_, l)| l.chat_id == id).map(|(&k, _)| k).collect();
        keys.into_iter().filter_map(|k| live.remove(&k)).collect()
    };
    for l in stopped {
        if let Some(task) = l.task {
            task.abort();
        }
    }
    PARALLEL_NOTES.lock().unwrap().remove(&id);
    CONTEXT_WINDOWS.lock().unwrap().remove(&id);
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
                    running: false,
                })
            })
            .map_err(err)?;
        mapped.collect::<Result<_, _>>().map_err(err)?
    };
    // Overlay every turn currently in progress for this chat.
    let live = LIVE.lock().unwrap();
    for l in live.values().filter(|l| l.chat_id == id) {
        if let Some(m) = rows.iter_mut().find(|m| m.id == l.ai_id) {
            m.text = l.text.clone();
            m.thinking = l.thinking.clone();
            m.status = l.status.clone();
            m.started_at = Some(l.started_at);
            m.last_activity_at = Some(l.last_activity_at);
            m.last_log = l.last_log.clone();
            m.steps = l.steps.clone();
            m.running = true;
        }
    }
    Ok(rows)
}

/// Stores the message and starts a turn immediately — even if another turn is already running
/// in this chat (parallel execution with live context of what the other turn is doing).
#[tauri::command]
pub fn chat_send(app: AppHandle, id: i64, message: String, files: Vec<String>) -> Result<(), String> {
    let ts = now_ms();
    let (user_msg_id, ai_id, provider, model, db_session): (i64, i64, Provider, Option<String>, Option<String>) = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        c.execute(
            "INSERT INTO chat_messages (chat_id, role, text, files, queued) VALUES (?1, 'user', ?2, ?3, 0)",
            params![id, message, serde_json::to_string(&files).unwrap()],
        )
        .map_err(err)?;
        let user_msg_id = c.last_insert_rowid();
        let title: String = message.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
        c.execute(
            "UPDATE chats SET updated_at = datetime('now'), title = CASE WHEN title = 'Nova conversa' THEN ?2 ELSE title END WHERE id = ?1",
            params![id, title],
        )
        .map_err(err)?;
        let (provider_s, model, session): (String, Option<String>, Option<String>) =
            c.query_row("SELECT provider, model, session FROM chats WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
        let provider: Provider = serde_json::from_value(json!(provider_s)).map_err(err)?;
        c.execute("INSERT INTO chat_messages (chat_id, role) VALUES (?1, 'ai')", [id]).map_err(err)?;
        let ai_id = c.last_insert_rowid();
        (user_msg_id, ai_id, provider, model, session)
    };

    // Atomically claim session ownership (if idle) and capture live snapshots of any sibling runs.
    let (owns_session, active_siblings): (bool, Vec<ActiveSibling>) = {
        let mut live = LIVE.lock().unwrap();
        let owns_session = !live.values().any(|l| l.chat_id == id && l.owns_session);
        let siblings = live
            .values()
            .filter(|l| l.chat_id == id)
            .map(|l| ActiveSibling {
                user_text: l.user_text.clone(),
                status: l.status.clone(),
                started_at: l.started_at,
                last_activity_at: l.last_activity_at,
                last_log: l.last_log.clone(),
                steps: l.steps.clone(),
                text_tail: l.text.chars().rev().take(600).collect::<Vec<_>>().into_iter().rev().collect(),
            })
            .collect();
        live.insert(
            ai_id,
            Live {
                chat_id: id,
                ai_id,
                user_text: message.clone(),
                owns_session,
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
        (owns_session, siblings)
    };

    let turn_session = if owns_session { db_session } else { None };
    let pending_notes: Vec<(i64, i64)> = if owns_session {
        PARALLEL_NOTES.lock().unwrap().remove(&id).unwrap_or_default()
    } else {
        vec![]
    };

    let (history_block, parallel_notes_block) = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        let h = if turn_session.is_none() {
            history(&c, id, user_msg_id)?
        } else {
            String::new()
        };
        let notes = if turn_session.is_some() && !pending_notes.is_empty() {
            format_parallel_notes(&c, &pending_notes)?
        } else {
            String::new()
        };
        (h, notes)
    };

    let siblings_block = format_active_siblings(&active_siblings, ts);
    let expanded_msg = expand_hub_shortcut(&message);
    let prompt = assemble_prompt(&expanded_msg, &history_block, &parallel_notes_block, &siblings_block, &files);

    let mut dirs: Vec<String> = files
        .iter()
        .filter_map(|f| Path::new(f).parent().map(|d| d.display().to_string()))
        .collect();
    dirs.sort();
    dirs.dedup();

    let turn = Turn {
        ai_id,
        user_msg_id,
        owns_session,
        provider,
        model,
        session: turn_session,
        prompt,
        dirs,
    };

    changed(&app, id);

    let app2 = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        run_turn(&app2, id, turn).await;
    });
    if let Some(l) = LIVE.lock().unwrap().get_mut(&ai_id) {
        l.task = Some(task);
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

fn save_attachment_bytes(dir: &Path, data_base64: &str, mime: Option<&str>) -> Result<String, String> {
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

/// Removes a legacy queued message if any exists.
#[tauri::command]
pub fn chat_unqueue(app: AppHandle, message_id: i64) -> Result<(), String> {
    let db = app.state::<Db>();
    let c = db.0.lock().unwrap();
    let chat: Option<i64> = c
        .query_row("SELECT chat_id FROM chat_messages WHERE id = ?1 AND queued = 1", [message_id], |r| r.get(0))
        .optional()
        .map_err(err)?;
    c.execute("DELETE FROM chat_messages WHERE id = ?1 AND queued = 1", [message_id]).map_err(err)?;
    drop(c);
    if let Some(chat) = chat {
        changed(&app, chat);
    }
    Ok(())
}

/// Stops one running answer (`ai_id: Some(...)`) or every running answer in the chat (`ai_id: None`).
#[tauri::command]
pub fn chat_stop(app: AppHandle, id: i64, ai_id: Option<i64>) -> Result<(), String> {
    let stopped: Vec<Live> = {
        let mut live = LIVE.lock().unwrap();
        match ai_id {
            Some(target) => {
                if live.get(&target).is_some_and(|l| l.chat_id == id) {
                    live.remove(&target).into_iter().collect()
                } else {
                    vec![]
                }
            }
            None => {
                let keys: Vec<i64> = live.iter().filter(|(_, l)| l.chat_id == id).map(|(&k, _)| k).collect();
                keys.into_iter().filter_map(|k| live.remove(&k)).collect()
            }
        }
    };
    if stopped.is_empty() {
        return Ok(());
    }
    for mut item in stopped {
        if let Some(task) = item.task.take() {
            task.abort();
        }
        for s in &mut item.steps {
            if s.state == "running" {
                s.state = "error".into();
            }
        }
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        c.execute(
            "UPDATE chat_messages SET text = ?2, tools = ?3, error = 'Interrompido' WHERE id = ?1",
            params![item.ai_id, item.text, serde_json::to_string(&item.steps).unwrap()],
        )
        .map_err(err)?;
    }
    changed(&app, id);
    Ok(())
}

struct Turn {
    ai_id: i64,
    user_msg_id: i64,
    owns_session: bool,
    provider: Provider,
    model: Option<String>,
    session: Option<String>,
    prompt: String,
    dirs: Vec<String>,
}

/// Expands Dark Hub shortcut slash commands into clear prompts for any provider while leaving
/// CLI-native slash commands (`/plan`, `/goal`, `/boost`, skills, etc.) untouched.
fn expand_hub_shortcut(message: &str) -> String {
    let trimmed = message.trim();
    if !trimmed.starts_with('/') {
        return message.to_owned();
    }
    let (cmd, rest) = match trimmed.split_once(char::is_whitespace) {
        Some((c, r)) => (c, r.trim()),
        None => (trimmed, ""),
    };
    match cmd.to_ascii_lowercase().as_str() {
        "/status" => {
            if rest.is_empty() {
                "Verifique o status atual do Dark Hub (use hub_status) e resuma o que já está configurado e o que falta.".into()
            } else {
                format!("Verifique o status atual do Dark Hub (use hub_status) considerando: {rest}")
            }
        }
        "/ideias" => {
            if rest.is_empty() {
                "Liste as ideias virais recentes já salvas no Dark Hub (use list_ideas) e destaque as mais promissoras.".into()
            } else {
                format!("Cace ideias virais recentes (últimos 2 meses, ≥ 10k views) no nicho: {rest}. Use hunt_ideas e destaque as 3 melhores oportunidades.")
            }
        }
        "/moldes" => {
            if rest.is_empty() {
                "Liste todos os moldes de produção cadastrados no Dark Hub (use list_molds) e faça um resumo prático.".into()
            } else {
                format!("Trabalhe nos moldes de produção do Dark Hub (list_molds / save_mold): {rest}")
            }
        }
        "/videos" => {
            if rest.is_empty() {
                "Liste os vídeos atuais do Dark Hub (use list_videos) agrupados por status.".into()
            } else {
                format!("Consulte os vídeos do Dark Hub (use list_videos) com foco em: {rest}")
            }
        }
        "/playlists" => {
            if rest.is_empty() {
                "Liste as playlists dos canais conectados no Dark Hub (use list_playlists).".into()
            } else {
                format!("Gerencie playlists no YouTube (use list_playlists / create_playlist / add_to_playlist): {rest}")
            }
        }
        "/analytics" => {
            if rest.is_empty() {
                "Consulte o analytics dos canais conectados no Dark Hub (use analytics) e apresente um resumo de desempenho.".into()
            } else {
                format!("Consulte o analytics dos canais do Dark Hub (use analytics) considerando: {rest}")
            }
        }
        _ => message.to_owned(),
    }
}

/// Assembles the final prompt sent to the CLI.
/// When the user invokes a CLI slash command (`/plan`, `/goal`, `/skill`, etc.), keeps the slash
/// command at byte 0 so the CLI recognizes and expands it, placing context blocks right after.
fn assemble_prompt(message: &str, history_block: &str, parallel_notes_block: &str, siblings_block: &str, files: &[String]) -> String {
    let mut context_parts: Vec<&str> = vec![];
    if !history_block.is_empty() {
        context_parts.push(history_block);
    }
    if !parallel_notes_block.is_empty() {
        context_parts.push(parallel_notes_block);
    }
    if !siblings_block.is_empty() {
        context_parts.push(siblings_block);
    }

    let files_block = if files.is_empty() {
        String::new()
    } else {
        let list: Vec<String> = files.iter().map(|f| format!("- {f}")).collect();
        format!("Arquivos anexados (leia-os com sua ferramenta de leitura de arquivos):\n{}", list.join("\n"))
    };

    let mut prompt = String::new();
    let is_slash = message.trim_start().starts_with('/');
    if is_slash {
        prompt.push_str(message.trim_start());
        for part in context_parts {
            prompt.push_str("\n\n");
            prompt.push_str(part);
        }
    } else {
        for part in context_parts {
            if !prompt.is_empty() {
                prompt.push_str("\n\n");
            }
            prompt.push_str(part);
        }
        if !prompt.is_empty() {
            prompt.push_str("\n\nNova mensagem do usuário:\n");
        }
        prompt.push_str(message);
    }
    if !files_block.is_empty() {
        prompt.push_str("\n\n");
        prompt.push_str(&files_block);
    }
    prompt
}

fn format_duration_pt(sec: i64) -> String {
    let s = sec.max(0);
    let m = s / 60;
    let r = s % 60;
    if m > 0 {
        format!("{m}m{r:02}s")
    } else {
        format!("{r}s")
    }
}

fn format_active_siblings(siblings: &[ActiveSibling], now: i64) -> String {
    if siblings.is_empty() {
        return String::new();
    }
    let mut out = String::from("[Tarefa(s) em execução em paralelo nesta conversa agora]\n");
    for s in siblings {
        let elapsed = format_duration_pt((now - s.started_at) / 1000);
        let idle = format_duration_pt((now - s.last_activity_at) / 1000);
        let req_preview: String = s.user_text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(180).collect();
        out.push_str(&format!("- Pedido em andamento (há {elapsed}, último sinal há {idle}): \"{req_preview}\"\n"));
        out.push_str(&format!("  Status atual: {}\n", s.status));
        if !s.steps.is_empty() {
            let summary: Vec<String> = s
                .steps
                .iter()
                .rev()
                .take(8)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .map(|st| match &st.detail {
                    Some(d) => format!("[{}] {} ({d})", st.state, st.label),
                    None => format!("[{}] {}", st.state, st.label),
                })
                .collect();
            out.push_str(&format!("  Etapas: {}\n", summary.join("; ")));
        }
        if let Some(log) = &s.last_log {
            out.push_str(&format!("  Último log do CLI: {log}\n"));
        }
        if !s.text_tail.trim().is_empty() {
            out.push_str(&format!("  Trecho já gerado: {}\n", s.text_tail.trim()));
        }
    }
    out.push_str(
        "[Fim do status ao vivo — a tarefa acima continua rodando em paralelo. Responda à nova mensagem do usuário agora com base no histórico e no status ao vivo acima, sem refazer o trabalho que já está em andamento a menos que o usuário peça.]",
    );
    out
}

fn format_parallel_notes(c: &Connection, pairs: &[(i64, i64)]) -> Result<String, String> {
    let mut lines = vec![];
    for &(u_id, a_id) in pairs {
        let u: Option<String> = c
            .query_row("SELECT text FROM chat_messages WHERE id = ?1", [u_id], |r| r.get(0))
            .optional()
            .map_err(err)?;
        let a: Option<String> = c
            .query_row("SELECT text FROM chat_messages WHERE id = ?1", [a_id], |r| r.get(0))
            .optional()
            .map_err(err)?;
        if let Some(ut) = u.filter(|s| !s.trim().is_empty()) {
            lines.push(format!("Usuário: {ut}"));
        }
        if let Some(at) = a.filter(|s| !s.trim().is_empty()) {
            let clipped: String = at.chars().take(1200).collect();
            lines.push(format!("Você (em paralelo): {clipped}"));
        }
    }
    if lines.is_empty() {
        return Ok(String::new());
    }
    Ok(format!(
        "[Conversa paralela ocorrida enquanto o turno anterior rodava]\n{}\n[Fim da conversa paralela]",
        lines.join("\n\n")
    ))
}

/// Earlier messages as plain text, for a turn that cannot resume a CLI session
/// (first turn after switching provider, compaction, or parallel turn). Keeps the most recent part.
fn history(c: &Connection, id: i64, before: i64) -> Result<String, String> {
    let mut st = c.prepare("SELECT role, text FROM chat_messages WHERE chat_id = ?1 AND id < ?2 AND text != '' ORDER BY id").map_err(err)?;
    let lines: Vec<String> = st
        .query_map(params![id, before], |r| {
            Ok(format!("{}: {}", if r.get::<_, String>(0)? == "user" { "Usuário" } else { "Você" }, r.get::<_, String>(1)?))
        })
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    if lines.is_empty() {
        return Ok(String::new());
    }
    let all = lines.join("\n\n");
    let tail: String = all.chars().rev().take(HISTORY_CHARS).collect::<Vec<_>>().into_iter().rev().collect();
    Ok(format!("[Histórico desta conversa, para contexto]\n{tail}\n[Fim do histórico]"))
}

async fn run_turn(app: &AppHandle, id: i64, t: Turn) {
    let ai_id = t.ai_id;
    let owns_session = t.owns_session;
    let push = |ev: &Event| {
        let ts = now_ms();
        let mut activity_snapshot: Option<(Vec<Step>, String, Option<String>)> = None;
        let mut forward = true;
        if let Some(l) = LIVE.lock().unwrap().get_mut(&ai_id) {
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
        if owns_session {
            if let Event::Session(sid) = ev {
                let db = app.state::<Db>();
                let _ = db.0.lock().unwrap().execute("UPDATE chats SET session = ?2 WHERE id = ?1", params![id, sid]);
            }
            if let Event::Usage(tokens) = ev {
                let db = app.state::<Db>();
                let _ = db.0.lock().unwrap().execute("UPDATE chats SET context_tokens = ?2 WHERE id = ?1", params![id, *tokens as i64]);
                changed(app, id);
            }
            if let Event::ContextWindow(win) = ev {
                CONTEXT_WINDOWS.lock().unwrap().insert(id, *win);
                changed(app, id);
            }
        }
        if let Some((steps, status, last_log)) = activity_snapshot {
            emit_activity(app, id, ai_id, &steps, &status, ts, last_log.as_deref());
        }
        if forward {
            let _ = app.emit("chat", json!({ "chat_id": id, "ai_id": ai_id, "event": ev }));
        }
    };

    let auto_approve = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        crate::secrets::setting(&c, "chat_auto_approve").map(|v| v != "false").unwrap_or(true)
    };

    // No wall-clock timeout: the user decides when to stop via the Stop button.
    let res = ai::run(t.provider, t.model.as_deref(), &t.prompt, t.session.as_deref(), &t.dirs, true, auto_approve, None, push).await;

    // Atomically remove from LIVE; if `chat_stop` already removed it, do not overwrite 'Interrompido'.
    let Some(live_entry) = LIVE.lock().unwrap().remove(&ai_id) else {
        return;
    };
    let mut steps = live_entry.steps;
    let final_step_state = if res.is_ok() { "done" } else { "error" };
    for st in &mut steps {
        if st.state == "running" {
            st.state = final_step_state.into();
        }
    }
    let (text, error) = match res {
        Ok((full, _)) => (full, None),
        Err(e) => (live_entry.text, Some(e)),
    };
    {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        let _ = c.execute(
            "UPDATE chat_messages SET text = ?2, tools = ?3, error = ?4 WHERE id = ?1",
            params![ai_id, text, serde_json::to_string(&steps).unwrap(), error],
        );
        let _ = c.execute("UPDATE chats SET updated_at = datetime('now') WHERE id = ?1", [id]);
    }
    if !owns_session {
        PARALLEL_NOTES.lock().unwrap().entry(id).or_default().push((t.user_msg_id, ai_id));
    }
    changed(app, id);
}

// ---------------------------------------------------------------------------
// Slash commands discovery (Dark Hub built-ins + CLI commands + local skills)
// ---------------------------------------------------------------------------

static SLASH_CACHE: LazyLock<Mutex<HashMap<String, (Instant, Vec<SlashCommand>)>>> = LazyLock::new(Default::default);
const SLASH_CACHE_TTL: Duration = Duration::from_secs(60);

const INTERNAL_SKILLS: &[&str] = &[
    "swarm_monitor",
    "swarm_pane",
    "swarm_narrator",
    "native_swarm",
    "native_swarm_coordination",
];

fn user_home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

fn hub_builtin_commands() -> Vec<SlashCommand> {
    let item = |name: &str, description: &str, hint: Option<&str>, immediate: bool| SlashCommand {
        name: name.into(),
        description: description.into(),
        hint: hint.map(str::to_owned),
        category: "Dark Hub".into(),
        immediate,
    };
    vec![
        item("status", "Verificar status do Hub (canais, ferramentas e fila)", None, true),
        item("ideias", "Caçar ideias virais recentes (últimos 2 meses, ≥ 10k views)", Some("[nicho]"), false),
        item("moldes", "Listar ou criar moldes de produção", Some("[descrição]"), false),
        item("videos", "Listar vídeos em produção e fila de publicação", Some("[filtro]"), true),
        item("playlists", "Listar ou criar playlists nos canais conectados", Some("[detalhes]"), false),
        item("analytics", "Consultar métricas e analytics dos canais conectados", None, true),
        item("compact", "Compactar o contexto da conversa atual", None, true),
        item("nova", "Iniciar uma nova conversa limpa", None, true),
        item("parar", "Parar resposta(s) em andamento nesta conversa", None, true),
    ]
}

fn cli_builtin_commands(provider: Provider) -> Vec<SlashCommand> {
    let item = |name: &str, description: &str, hint: Option<&str>, immediate: bool| SlashCommand {
        name: name.into(),
        description: description.into(),
        hint: hint.map(str::to_owned),
        category: "CLI".into(),
        immediate,
    };
    match provider {
        Provider::Antigravity => vec![
            item("plan", "Planejar passo a passo antes de executar", Some("[tarefa]"), false),
            item("goal", "Continuar trabalhando de forma autônoma até concluir o objetivo", Some("[objetivo]"), false),
            item("boost", "Ativar raciocínio profundo multi-perspectiva", Some("[tarefa]"), false),
            item("grill-me", "Entrevista rápida para alinhar decisões antes de agir", Some("[tema]"), false),
            item("browser", "Delegar navegação e interação web ao subagente de navegador", Some("[tarefa]"), false),
            item("teamwork", "Orquestrar múltiplos agentes em paralelo", Some("[projeto]"), false),
            item("learn", "Transformar aprendizados da conversa em regras ou skills", Some("[lição]"), false),
            item("schedule", "Agendar tarefa recorrente ou temporizador", Some("[instrução]"), false),
            item("antigravity-guide", "Consultar documentação e recursos do Antigravity", Some("[pergunta]"), false),
            item("agy-customizations", "Criar ou configurar skills, regras, plugins, hooks ou MCPs", Some("[pedido]"), false),
        ],
        Provider::Claude => vec![
            item("review", "Revisar alterações, roteiro ou código em detalhe", Some("[alvo]"), false),
            item("init", "Analisar contexto e instruções do workspace", None, true),
        ],
        Provider::Codex => vec![
            item("review", "Revisar alterações ou conteúdo em detalhe", Some("[alvo]"), false),
        ],
    }
}

/// Reads the first 2 KB of a Markdown skill/workflow file and extracts `(name, description)` from
/// YAML frontmatter or the first heading/body line.
fn parse_markdown_command(path: &Path, fallback_name: &str) -> (String, String) {
    let mut buf = [0u8; 2048];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut buf)).unwrap_or(0);
    let head = String::from_utf8_lossy(&buf[..n]);

    let mut name: Option<String> = None;
    let mut desc: Option<String> = None;

    let mut lines = head.lines();
    if lines.next().is_some_and(|l| l.trim() == "---") {
        for line in lines.by_ref() {
            let t = line.trim();
            if t == "---" {
                break;
            }
            if let Some(v) = t.strip_prefix("name:") {
                let clean = v.trim().trim_matches(|c| c == '"' || c == '\'').trim();
                if !clean.is_empty() && !clean.contains(char::is_whitespace) {
                    name = Some(clean.to_owned());
                }
            } else if let Some(v) = t.strip_prefix("description:") {
                let clean = v.trim().trim_matches(|c| c == '"' || c == '\'').trim();
                if !clean.is_empty() {
                    desc = Some(clean.chars().take(140).collect());
                }
            }
        }
    }
    if desc.is_none() {
        for line in head.lines() {
            let t = line.trim();
            if t.is_empty() || t == "---" || t.starts_with("name:") || t.starts_with("description:") {
                continue;
            }
            let clean = t.trim_start_matches('#').trim();
            if !clean.is_empty() {
                desc = Some(clean.chars().take(140).collect());
                break;
            }
        }
    }
    (
        name.unwrap_or_else(|| fallback_name.to_owned()),
        desc.unwrap_or_else(|| "Comando / skill instalada".into()),
    )
}

fn scan_markdown_files(dir: &Path, category: &str) -> Vec<SlashCommand> {
    let mut out = vec![];
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        if stem.starts_with('.') || stem.eq_ignore_ascii_case("readme") {
            continue;
        }
        let (name, description) = parse_markdown_command(&path, stem);
        if INTERNAL_SKILLS.contains(&name.as_str()) {
            continue;
        }
        out.push(SlashCommand {
            name,
            description,
            hint: None,
            category: category.into(),
            immediate: false,
        });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

fn scan_skill_dirs(dir: &Path, category: &str) -> Vec<SlashCommand> {
    let mut out = vec![];
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(folder) = path.file_name().and_then(|s| s.to_str()) else { continue };
        if folder.starts_with('.') {
            continue;
        }
        let skill_md = path.join("SKILL.md");
        if !skill_md.is_file() {
            continue;
        }
        let (name, description) = parse_markdown_command(&skill_md, folder);
        if INTERNAL_SKILLS.contains(&name.as_str()) || INTERNAL_SKILLS.contains(&folder) {
            continue;
        }
        out.push(SlashCommand {
            name,
            description,
            hint: None,
            category: category.into(),
            immediate: false,
        });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

fn discover_slash_commands(provider: Provider) -> Vec<SlashCommand> {
    let home = user_home();
    let mut seen: HashSet<String> = HashSet::new();
    let mut result: Vec<SlashCommand> = vec![];
    let mut push_unique = |list: Vec<SlashCommand>| {
        for cmd in list {
            let key = cmd.name.trim_start_matches('/').to_ascii_lowercase();
            if !key.is_empty() && seen.insert(key) {
                result.push(cmd);
            }
        }
    };

    push_unique(hub_builtin_commands());
    push_unique(cli_builtin_commands(provider));

    match provider {
        Provider::Antigravity => {
            push_unique(scan_markdown_files(&home.join(".gemini").join("antigravity").join("global_workflows"), "Workflow"));
            push_unique(scan_skill_dirs(&home.join(".gemini").join("antigravity").join("skills"), "Skill"));
            push_unique(scan_skill_dirs(&home.join(".agents").join("skills"), "Skill"));
            push_unique(scan_skill_dirs(&home.join(".gemini").join("antigravity").join("builtin").join("skills"), "Skill"));
        }
        Provider::Claude => {
            push_unique(scan_markdown_files(&home.join(".claude").join("commands"), "Workflow"));
            push_unique(scan_skill_dirs(&home.join(".claude").join("skills"), "Skill"));
            push_unique(scan_skill_dirs(&home.join(".agents").join("skills"), "Skill"));
        }
        Provider::Codex => {
            push_unique(scan_markdown_files(&home.join(".codex").join("prompts"), "Workflow"));
            push_unique(scan_skill_dirs(&home.join(".codex").join("skills"), "Skill"));
            push_unique(scan_skill_dirs(&home.join(".agents").join("skills"), "Skill"));
        }
    }

    result
}

#[tauri::command]
pub async fn chat_slash_commands(provider: Provider) -> Vec<SlashCommand> {
    let key = provider.tool_id().to_owned();
    {
        let cache = SLASH_CACHE.lock().unwrap();
        if let Some((at, list)) = cache.get(&key) {
            if at.elapsed() < SLASH_CACHE_TTL {
                return list.clone();
            }
        }
    }
    let list = tauri::async_runtime::spawn_blocking(move || discover_slash_commands(provider))
        .await
        .unwrap_or_default();
    SLASH_CACHE.lock().unwrap().insert(key, (Instant::now(), list.clone()));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_recent_messages_before_the_pending_ones() {
        let c = crate::db::open(Path::new(":memory:")).unwrap();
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

    #[test]
    fn slash_command_stays_at_byte_zero_even_with_context() {
        let prompt = assemble_prompt("/plan criar canal", "[Histórico]", "", "[Sibling]", &[]);
        assert!(prompt.starts_with("/plan criar canal"));
        assert!(prompt.contains("[Histórico]") && prompt.contains("[Sibling]"));

        let normal = assemble_prompt("por que está demorando?", "[Histórico]", "", "[Sibling]", &[]);
        assert!(normal.starts_with("[Histórico]"));
        assert!(normal.ends_with("Nova mensagem do usuário:\npor que está demorando?"));
    }

    #[test]
    fn hub_shortcuts_expand_and_cli_commands_pass_through() {
        assert!(expand_hub_shortcut("/status").contains("hub_status"));
        assert!(expand_hub_shortcut("/ideias mistérios").contains("mistérios"));
        assert_eq!(expand_hub_shortcut("/plan fazer algo"), "/plan fazer algo");
    }

    #[test]
    fn parses_skill_frontmatter_and_formats_siblings() {
        let dir = std::env::temp_dir().join(format!("dark-hub-skill-test-{}", now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let md = dir.join("SKILL.md");
        std::fs::write(&md, "---\nname: meu-skill\ndescription: Faz algo incrível\n---\n# Corpo\n").unwrap();
        let (name, desc) = parse_markdown_command(&md, "fallback");
        assert_eq!(name, "meu-skill");
        assert_eq!(desc, "Faz algo incrível");
        let _ = std::fs::remove_dir_all(&dir);

        let now = 1_000_000;
        let block = format_active_siblings(
            &[ActiveSibling {
                user_text: "Crie um vídeo longo".into(),
                status: "Caçando vídeos virais…".into(),
                started_at: now - 125_000,
                last_activity_at: now - 5_000,
                last_log: Some("fetching".into()),
                steps: vec![Step { key: "hunt_ideas".into(), label: "Caçando vídeos virais".into(), detail: Some("espaço".into()), state: "running".into() }],
                text_tail: String::new(),
            }],
            now,
        );
        assert!(block.contains("2m05s") && block.contains("Caçando vídeos virais (espaço)") && block.contains("fetching"));
    }
}
