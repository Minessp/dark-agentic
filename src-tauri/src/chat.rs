//! Agent conversations: stored in SQLite, run in background tasks so several chats (and providers)
//! can work at once, can be stopped, and accept queued messages while busy.
use crate::ai::{self, parse::Event, Provider};
use crate::db::Db;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

/// A turn in progress: the AI message being written and its task.
struct Live {
    ai_id: i64,
    text: String,
    tools: Vec<String>,
    task: tauri::async_runtime::JoinHandle<()>,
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
}

#[derive(Serialize)]
pub struct MsgRow {
    id: i64,
    role: String,
    text: String,
    tools: Vec<String>,
    files: Vec<String>,
    error: Option<String>,
    queued: bool,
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

#[tauri::command]
pub fn chat_list(db: State<Db>) -> Result<Vec<ChatRow>, String> {
    let c = db.0.lock().unwrap();
    let mut st = c.prepare("SELECT id, title, provider, model, updated_at FROM chats ORDER BY updated_at DESC, id DESC").map_err(err)?;
    let rows = st
        .query_map([], |r| {
            let id: i64 = r.get(0)?;
            Ok(ChatRow { id, title: r.get(1)?, provider: r.get(2)?, model: r.get(3)?, updated_at: r.get(4)?, running: is_running(id) })
        })
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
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
        "UPDATE chats SET session = CASE WHEN provider = ?2 THEN session END, provider = ?2, model = ?3 WHERE id = ?1",
        params![id, provider.tool_id(), model.filter(|m| !m.is_empty())],
    )
    .map_err(err)?;
    Ok(())
}

#[tauri::command]
pub fn chat_delete(app: AppHandle, id: i64) -> Result<(), String> {
    if let Some(live) = LIVE.lock().unwrap().remove(&id) {
        live.task.abort();
    }
    let db = app.state::<Db>();
    db.0.lock().unwrap().execute("DELETE FROM chats WHERE id = ?1", [id]).map_err(err)?;
    changed(&app, id);
    Ok(())
}

#[tauri::command]
pub fn chat_messages(db: State<Db>, id: i64) -> Result<Vec<MsgRow>, String> {
    let c = db.0.lock().unwrap();
    let mut st = c.prepare("SELECT id, role, text, tools, files, error, queued FROM chat_messages WHERE chat_id = ?1 ORDER BY id").map_err(err)?;
    let mut rows: Vec<MsgRow> = st
        .query_map([id], |r| {
            Ok(MsgRow {
                id: r.get(0)?,
                role: r.get(1)?,
                text: r.get(2)?,
                tools: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
                files: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                error: r.get(5)?,
                queued: r.get(6)?,
            })
        })
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    // The turn in progress lives in memory until it ends.
    if let Some(live) = LIVE.lock().unwrap().get(&id) {
        if let Some(m) = rows.iter_mut().find(|m| m.id == live.ai_id) {
            m.text = live.text.clone();
            m.tools = live.tools.clone();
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
    start(&app, id);
    changed(&app, id);
    Ok(())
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
    let Some(live) = LIVE.lock().unwrap().remove(&id) else { return Ok(()) };
    live.task.abort();
    {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        c.execute(
            "UPDATE chat_messages SET text = ?2, tools = ?3, error = 'Interrompido' WHERE id = ?1",
            params![live.ai_id, live.text, serde_json::to_string(&live.tools).unwrap()],
        )
        .map_err(err)?;
    }
    start(&app, id);
    changed(&app, id);
    Ok(())
}

/// Spawns the worker for a chat unless one is running. The worker answers every queued message,
/// one turn at a time, until the queue is empty.
fn start(app: &AppHandle, id: i64) {
    let mut live = LIVE.lock().unwrap();
    if live.contains_key(&id) {
        return;
    }
    let app2 = app.clone();
    // The lock is held while spawning so the task cannot look itself up before it is registered.
    let task = tauri::async_runtime::spawn(async move {
        loop {
            match next_turn(&app2, id) {
                Ok(Some(turn)) => run_turn(&app2, id, turn).await,
                Ok(None) => break,
                Err(e) => {
                    eprintln!("chat {id}: {e}");
                    break;
                }
            }
        }
        LIVE.lock().unwrap().remove(&id);
        changed(&app2, id);
    });
    live.insert(id, Live { ai_id: 0, text: String::new(), tools: vec![], task });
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
    if let Some(l) = LIVE.lock().unwrap().get_mut(&id) {
        (l.ai_id, l.text, l.tools) = (ai_id, String::new(), vec![]);
    }
    drop(c);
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
        if let Some(l) = LIVE.lock().unwrap().get_mut(&id) {
            match ev {
                Event::Delta(s) => l.text.push_str(s),
                Event::Final(s) if l.text.is_empty() => l.text.push_str(s),
                Event::Tool(s) => l.tools.push(s.clone()),
                _ => {}
            }
        }
        if let Event::Session(sid) = ev {
            let db = app.state::<Db>();
            let _ = db.0.lock().unwrap().execute("UPDATE chats SET session = ?2 WHERE id = ?1", params![id, sid]);
        }
        let _ = app.emit("chat", json!({ "chat_id": id, "event": ev }));
    };
    let res = ai::run(t.provider, t.model.as_deref(), &t.prompt, t.session.as_deref(), &t.dirs, true, Duration::from_secs(1800), push).await;
    let (text, tools) = LIVE.lock().unwrap().get(&id).map(|l| (l.text.clone(), l.tools.clone())).unwrap_or_default();
    let db = app.state::<Db>();
    let c = db.0.lock().unwrap();
    let (text, error) = match res {
        Ok((full, _)) => (full, None),
        Err(e) => (text, Some(e)),
    };
    let _ = c.execute(
        "UPDATE chat_messages SET text = ?2, tools = ?3, error = ?4 WHERE id = ?1",
        params![t.ai_id, text, serde_json::to_string(&tools).unwrap(), error],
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
}
