//! Subscription AI through official CLIs. The prompt always goes through stdin:
//! npm `.cmd` shims cap the command line at ~8k chars.
mod parse;

use crate::tools;
use parse::Event;
use serde::de::DeserializeOwned;
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};


#[cfg(test)]
mod tests {
    use super::Provider;

    #[test]
    fn codex_resume_puts_session_before_stdin_marker() {
        let a = Provider::Codex.args(Some("t1"), None, &[], false);
        assert_eq!(a, ["exec", "resume", "t1", "--json", "--skip-git-repo-check", "-"]);
        assert_eq!(Provider::Codex.args(None, Some("gpt"), &["C:/x".into()], false).last().unwrap(), "-");
        let g = Provider::Antigravity.args(Some("c1"), Some("m1"), &[], false);
        assert_eq!(&g[4..], ["--conversation", "c1", "--model", "m1"]);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// Google Antigravity CLI (`agy`): Gemini, Claude and GPT models on the Google AI plan.
    Antigravity,
    Claude,
    Codex,
}

impl Provider {
    pub fn tool_id(self) -> &'static str {
        match self {
            Provider::Antigravity => "antigravity",
            Provider::Claude => "claude",
            Provider::Codex => "codex",
        }
    }

    /// Arguments for a headless streaming run reading the prompt from stdin.
    /// `agent` exposes the Hub's MCP tools and file reading; `dirs` are extra readable folders.
    pub fn args(self, resume: Option<&str>, model: Option<&str>, dirs: &[String], agent: bool) -> Vec<String> {
        let mcp = crate::mcp::URL.get().filter(|_| agent);
        let mut a: Vec<String> = match self {
            Provider::Antigravity => ["--output-format", "stream-json", "--input-format", "stream-json"].map(String::from).to_vec(),
            Provider::Claude => ["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages"].map(String::from).to_vec(),
            // codex always emits JSONL events; `-` = read prompt from stdin.
            Provider::Codex => {
                let mut a: Vec<String> = vec!["exec".into()];
                if let Some(id) = resume {
                    a.extend(["resume".into(), id.into()]);
                }
                a.extend(["--json".into(), "--skip-git-repo-check".into()]);
                if let Some(m) = model {
                    a.extend(["-m".into(), m.into()]);
                }
                if let Some(url) = mcp {
                    a.extend(["-c".into(), format!("mcp_servers.darkhub.url=\"{url}\"")]);
                }
                for d in dirs {
                    a.extend(["--add-dir".into(), d.clone()]);
                }
                a.push("-".into());
                return a;
            }
        };
        if let Some(id) = resume {
            a.extend([if self == Provider::Antigravity { "--conversation" } else { "--resume" }.into(), id.into()]);
        }
        if let Some(m) = model {
            a.extend(["--model".into(), m.into()]);
        }
        for d in dirs {
            a.extend(["--add-dir".into(), d.clone()]);
        }
        // Antigravity gets the server through its global MCP config (see mcp::start);
        // headless mode denies MCP calls unless this session allows them.
        if self == Provider::Antigravity && mcp.is_some() {
            a.extend(["--settings".into(), r#"{"permissions":{"allow":["mcp(darkhub/*)"]}}"#.into()]);
        }
        if let (Provider::Claude, Some(url)) = (self, mcp) {
            let cfg = serde_json::json!({ "mcpServers": { "darkhub": { "type": "http", "url": url } } }).to_string();
            a.extend(["--mcp-config".into(), cfg]);
            a.extend(["--allowedTools", "mcp__darkhub", "Read", "Glob", "Grep", "WebSearch", "WebFetch"].map(String::from));
        }
        a
    }

    /// What goes to stdin. `agy` wants one NDJSON message per turn.
    fn stdin(self, prompt: &str) -> String {
        match self {
            Provider::Antigravity => serde_json::json!({ "event": "user", "message": { "content": prompt } }).to_string() + "\n",
            _ => prompt.to_owned(),
        }
    }

    fn parse_line(self, line: &str) -> Vec<Event> {
        match self {
            Provider::Antigravity => parse::antigravity(line),
            Provider::Claude => parse::claude(line),
            Provider::Codex => parse::codex(line),
        }
    }
}

/// Where the CLIs run. Keeps them out of the user's folders.
pub fn workdir() -> PathBuf {
    let dir = std::env::temp_dir().join("dark-hub-agent");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Runs one prompt and calls `on_event` per parsed event. Returns the full text and session id.
pub async fn run(
    p: Provider,
    model: Option<&str>,
    prompt: &str,
    resume: Option<&str>,
    dirs: &[String],
    agent: bool,
    timeout: Duration,
    mut on_event: impl FnMut(&Event),
) -> Result<(String, Option<String>), String> {
    let bin = tools::resolve(p.tool_id()).ok_or_else(|| format!("{} não encontrado. Veja Config.", p.tool_id()))?;
    let mut child = tools::command(&bin)
        .args(p.args(resume, model, dirs, agent))
        .current_dir(workdir())
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("falha ao iniciar {}: {e}", p.tool_id()))?;

    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(p.stdin(prompt).as_bytes()).await.map_err(|e| e.to_string())?;
    drop(stdin); // EOF: CLI starts working

    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let (mut text, mut session, mut error) = (String::new(), None, None);
    let read = async {
        while let Ok(Some(line)) = lines.next_line().await {
            for ev in p.parse_line(&line) {
                match &ev {
                    Event::Delta(t) => text.push_str(t),
                    Event::Final(t) if text.is_empty() => text.push_str(t),
                    Event::Session(id) => session = Some(id.clone()),
                    Event::Error(e) => error = Some(e.clone()),
                    _ => {}
                }
                on_event(&ev);
            }
        }
    };
    tokio::time::timeout(timeout, read).await.map_err(|_| format!("{} excedeu {}s", p.tool_id(), timeout.as_secs()))?;

    let out = child.wait_with_output().await.map_err(|e| e.to_string())?;
    if let Some(e) = error {
        return Err(e);
    }
    if text.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{} não retornou texto. {}", p.tool_id(), err.lines().last().unwrap_or("")));
    }
    Ok((text, session))
}

/// Asks for JSON matching `T`. One corrective retry when parsing fails.
pub async fn run_json<T: DeserializeOwned>(p: Provider, model: Option<&str>, prompt: &str, timeout: Duration) -> Result<T, String> {
    let ask = format!("{prompt}\n\nResponda APENAS com JSON válido, sem texto antes ou depois, sem cercas de código.");
    let (text, session) = run(p, model, &ask, None, &[], false, timeout, |_| {}).await?;
    match parse::extract_json(&text) {
        Ok(v) => Ok(v),
        Err(e) => {
            let fix = format!("Seu JSON é inválido ({e}). Reenvie só o JSON corrigido.");
            let (text, _) = run(p, model, &fix, session.as_deref(), &[], false, timeout, |_| {}).await?;
            parse::extract_json(&text).map_err(|e| format!("JSON inválido após retry: {e}"))
        }
    }
}

const AGENT_BRIEF: &str = "# Copiloto do Dark Hub\n\n\
Você é o copiloto agêntico do Dark Hub, app desktop que opera canais dark (faceless) no YouTube: caça de ideias outlier, \
canais, moldes (perfil de produção), roteiro, narração, edição, thumbnail, SEO, agendamento e analytics. \
Responda em português do Brasil, direto e prático.\n\n\
## Ferramentas\n\
Você tem o servidor MCP `darkhub` para operar o Hub: hub_status, list_channels, create_channel, list_molds, save_mold, \
hunt_ideas, list_ideas, list_videos, create_videos, update_video, retry_video, schedule_video, analytics. \
Use-as em vez de pedir para o usuário clicar. Comece por hub_status quando o usuário perguntar o que falta. \
Arquivos anexados chegam como caminhos: leia-os com sua ferramenta de leitura.\n\n\
## Regras\n\
- Confirme com o usuário antes de schedule_video e antes de create_videos com count > 1 (consome tempo e publica).\n\
- Seja crítico com ideias: avalie demanda (outlier_x e views), saturação, RPM típico do nicho, se dá para ilustrar com fotos de stock, \
risco de política (conteúdo inautêntico, reupload, temas sensíveis) e potencial de série. Diga claramente quando uma ideia é fraca e por quê.\n\
- Monetização sustentável: conteúdo original, nada de reupload ou cópia, respeito às políticas do YouTube.\n\
- Ao agendar vários vídeos, espalhe os horários (ex.: 1 por dia por canal, 18h no fuso do público).\n";

/// Writes the brief each CLI auto-loads from its working dir.
pub fn init_workdir() {
    let dir = workdir();
    for f in ["GEMINI.md", "CLAUDE.md", "AGENTS.md"] {
        let _ = std::fs::write(dir.join(f), AGENT_BRIEF);
    }
}

/// Sends one chat turn; streams events to the frontend as `chat` and returns the session id.
#[tauri::command]
pub async fn chat_send(
    app: tauri::AppHandle,
    provider: Provider,
    model: Option<String>,
    message: String,
    session: Option<String>,
    files: Vec<String>,
) -> Result<Option<String>, String> {
    use tauri::Emitter;
    let mut prompt = message;
    if !files.is_empty() {
        let list: Vec<String> = files.iter().map(|f| format!("- {f}")).collect();
        prompt = format!("{prompt}\n\nArquivos anexados (leia-os com sua ferramenta de leitura de arquivos):\n{}", list.join("\n"));
    }
    let mut dirs: Vec<String> = files.iter().filter_map(|f| std::path::Path::new(f).parent().map(|d| d.display().to_string())).collect();
    dirs.sort();
    dirs.dedup();
    let (_, sid) = run(provider, model.as_deref(), &prompt, session.as_deref(), &dirs, true, Duration::from_secs(1800), |ev| {
        let _ = app.emit("chat", ev);
    })
    .await?;
    Ok(sid)
}

/// Models the Antigravity plan offers, as (id, label). Empty for other providers.
#[tauri::command]
pub async fn list_models(provider: Provider) -> Vec<(String, String)> {
    if provider != Provider::Antigravity {
        return vec![];
    }
    let Some(bin) = tools::resolve("antigravity") else { return vec![] };
    let Some((_, out)) = tools::run(&bin, &["models"], Duration::from_secs(30)).await else { return vec![] };
    out.lines().filter_map(|l| l.split_once('\t')).map(|(id, label)| (id.trim().to_owned(), label.trim().to_owned())).collect()
}

/// Provider and model picked in Config, used by background jobs.
pub fn choice(app: &tauri::AppHandle) -> (Provider, Option<String>) {
    use tauri::Manager;
    let db = app.state::<crate::db::Db>();
    let c = db.0.lock().unwrap();
    let provider = crate::secrets::setting(&c, "default_llm")
        .and_then(|p| serde_json::from_value(serde_json::Value::String(p)).ok())
        .unwrap_or(Provider::Antigravity);
    (provider, crate::secrets::setting(&c, "default_model").filter(|m| !m.is_empty()))
}
