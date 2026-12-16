//! Subscription AI through official CLIs. The prompt always goes through stdin:
//! npm `.cmd` shims cap the command line at ~8k chars.
pub mod parse;

use crate::tools;
use parse::Event;
use serde::de::DeserializeOwned;
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};


#[cfg(test)]
mod tests {
    use super::{group_agy, Provider};

    #[test]
    fn codex_resume_puts_session_before_stdin_marker() {
        let a = Provider::Codex.args(Some("t1"), None, &[], false, false);
        assert_eq!(a, ["exec", "resume", "t1", "--json", "--skip-git-repo-check", "-"]);
        assert_eq!(Provider::Codex.args(None, Some("gpt"), &["C:/x".into()], false, false).last().unwrap(), "-");
        let c = Provider::Claude.args(None, Some("opus@max"), &[], false, false);
        assert!(c.windows(2).any(|w| w == ["--model", "opus"]) && c.windows(2).any(|w| w == ["--effort", "max"]));
        let c = Provider::Claude.args(None, Some("@low"), &[], false, false);
        assert!(!c.contains(&"--model".to_string()) && c.windows(2).any(|w| w == ["--effort", "low"]));
        let g = Provider::Antigravity.args(Some("c1"), Some("m1"), &[], false, false);
        assert_eq!(&g[5..], ["--conversation", "c1", "--model", "m1"]);
        let ga = Provider::Antigravity.args(None, None, &[], true, true);
        assert!(ga.contains(&"--dangerously-skip-permissions".to_string()));
        assert!(ga.iter().any(|x| x.contains("mcp(*)")));
        assert!(!ga.contains(&"--disable-slash-commands".to_string()));
        let gs = Provider::Antigravity.args(None, None, &[], true, false);
        assert!(!gs.contains(&"--dangerously-skip-permissions".to_string()));
        assert!(gs.iter().any(|x| x.contains("mcp(*)")));
        assert!(!gs.contains(&"--disable-slash-commands".to_string()));
        let g_non_agent = Provider::Antigravity.args(None, None, &[], false, false);
        assert!(g_non_agent.contains(&"--disable-slash-commands".to_string()));
    }

    #[test]
    fn agy_models_group_by_effort() {
        let out = "gemini-4-neon-high\tGemini 4 Neon (High)\ngemini-4-neon-low\tGemini 4 Neon (Low)\ngemini-pro-orchestrator-neon\tOrchestrator (Neon)\nclaude-opus-5-5-xhigh\tClaude Opus 5.5 (XHigh)\n";
        let g = group_agy(out);
        assert_eq!(g.len(), 3);
        assert_eq!((g[0].id.as_str(), g[0].label.as_str(), g[0].efforts.clone()), ("gemini-4-neon", "Gemini 4 Neon", vec!["low".to_string(), "high".into()]));
        assert!(g[1].orchestrator && g[1].efforts.is_empty() && g[1].id == "gemini-pro-orchestrator-neon");
        assert_eq!(g[2].id, "claude-opus-5-5");
    }

    #[test]
    fn resolves_model_context_windows() {
        use super::model_context_window;
        assert_eq!(model_context_window(Provider::Antigravity, Some("gemini-4-neon-high")), 1_000_000);
        assert_eq!(model_context_window(Provider::Antigravity, Some("claude-opus-5-5-xhigh")), 200_000);
        assert_eq!(model_context_window(Provider::Antigravity, Some("gpt-5-codex")), 400_000);
        assert_eq!(model_context_window(Provider::Claude, Some("opus@max")), 200_000);
        assert_eq!(model_context_window(Provider::Claude, Some("claude-sonnet-4-6[1m]")), 1_000_000);
        assert_eq!(model_context_window(Provider::Codex, None), 400_000);
        assert_eq!(model_context_window(Provider::Antigravity, None), 1_000_000);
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
    /// `agent` exposes the Hub's MCP tools and file reading; `auto_approve` skips headless
    /// permission denials for tools that cannot prompt interactively; `dirs` are extra readable folders.
    /// `model` is `id`, `id@effort` or `@effort` (effort with the CLI's default model).
    pub fn args(self, resume: Option<&str>, model: Option<&str>, dirs: &[String], agent: bool, auto_approve: bool) -> Vec<String> {
        let mcp = crate::mcp::URL.get().filter(|_| agent);
        let (model, effort) = split_model(model);
        let mut a: Vec<String> = match self {
            Provider::Antigravity => {
                let mut v = ["--output-format", "stream-json", "--input-format", "stream-json"].map(String::from).to_vec();
                if !agent {
                    v.push("--disable-slash-commands".into());
                }
                v
            }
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
                if let Some(e) = effort {
                    a.extend(["-c".into(), format!("model_reasoning_effort=\"{e}\"")]);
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
        if let Some(e) = effort {
            a.extend(["--effort".into(), e.into()]);
        }
        for d in dirs {
            a.extend(["--add-dir".into(), d.clone()]);
        }
        // Antigravity gets MCP servers from its global config (darkhub, claude-mem, etc.).
        // Headless mode cannot show interactive permission prompts and auto-denies unlisted tools,
        // so always allow mcp(*) in agent mode and optionally skip headless prompts when enabled.
        if self == Provider::Antigravity && agent {
            a.extend(["--settings".into(), r#"{"permissions":{"allow":["mcp(*)"]}}"#.into()]);
            if auto_approve {
                a.push("--dangerously-skip-permissions".into());
            }
        }
        if let (Provider::Claude, Some(url)) = (self, mcp) {
            let cfg = serde_json::json!({ "mcpServers": { "darkhub": { "type": "http", "url": url } } }).to_string();
            a.extend(["--mcp-config".into(), cfg]);
            if auto_approve {
                a.extend(["--permission-mode".into(), "bypassPermissions".into()]);
            } else {
                a.extend(["--allowedTools", "mcp__darkhub", "Read", "Glob", "Grep", "WebSearch", "WebFetch"].map(String::from));
            }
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

/// Kills the CLI and its children when a run is dropped midway (stop button, timeout).
/// `kill_on_drop` alone would only kill the npm `.cmd` shim and leave node running.
struct KillTree(Option<u32>);

impl Drop for KillTree {
    fn drop(&mut self) {
        if let Some(pid) = self.0 {
            let mut cmd = std::process::Command::new("taskkill");
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
            let _ = cmd.args(["/T", "/F", "/PID", &pid.to_string()]).output();
        }
    }
}

/// Runs one prompt and calls `on_event` per parsed event. Returns the full text and session id.
/// When `timeout` is `None`, waits indefinitely until the CLI finishes or the task is aborted.
pub async fn run(
    p: Provider,
    model: Option<&str>,
    prompt: &str,
    resume: Option<&str>,
    dirs: &[String],
    agent: bool,
    auto_approve: bool,
    timeout: Option<Duration>,
    mut on_event: impl FnMut(&Event),
) -> Result<(String, Option<String>), String> {
    let bin = tools::resolve(p.tool_id()).ok_or_else(|| format!("{} não encontrado. Veja Config.", p.tool_id()))?;
    let mut child = tools::command(&bin)
        .args(p.args(resume, model, dirs, agent, auto_approve))
        .current_dir(workdir())
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("falha ao iniciar {}: {e}", p.tool_id()))?;
    let mut tree = KillTree(child.id());

    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(p.stdin(prompt).as_bytes()).await.map_err(|e| e.to_string())?;
    drop(stdin); // EOF: CLI starts working

    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut err_lines = BufReader::new(child.stderr.take().unwrap()).lines();
    let (mut text, mut session, mut error) = (String::new(), None, None);
    let mut last_stderr = String::new();
    let mut stdout_done = false;
    let mut stderr_done = false;

    // Drain stdout and stderr concurrently: on Windows a full 4 KB stderr pipe deadlocks the child.
    let read = async {
        while !stdout_done || !stderr_done {
            tokio::select! {
                res = lines.next_line(), if !stdout_done => match res {
                    Ok(Some(line)) => {
                        let events = p.parse_line(&line);
                        if events.is_empty() && !line.trim().is_empty() {
                            on_event(&Event::Heartbeat);
                        }
                        for ev in events {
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
                    _ => stdout_done = true,
                },
                res = err_lines.next_line(), if !stderr_done => match res {
                    Ok(Some(line)) => {
                        let trimmed = line.trim();
                        if !trimmed.is_empty() {
                            last_stderr = trimmed.chars().take(400).collect();
                            on_event(&Event::CliLog(last_stderr.clone()));
                        }
                    }
                    _ => stderr_done = true,
                },
            }
        }
    };
    match timeout {
        Some(limit) => {
            tokio::time::timeout(limit, read)
                .await
                .map_err(|_| format!("{} excedeu {}s", p.tool_id(), limit.as_secs()))?;
        }
        None => {
            read.await;
        }
    }

    let status = child.wait().await.map_err(|e| e.to_string())?;
    tree.0 = None; // exited normally; its pid may be reused from here on
    if let Some(e) = error {
        return Err(e);
    }
    if text.is_empty() {
        let code = status.code().map(|c| format!(" (exit {c})")).unwrap_or_default();
        return Err(format!("{} não retornou texto{code}. {last_stderr}", p.tool_id()));
    }
    Ok((text, session))
}

/// Asks for JSON matching `T`. One corrective retry when parsing fails.
pub async fn run_json<T: DeserializeOwned>(
    p: Provider, model: Option<&str>, prompt: &str, timeout: Duration,
    validate: impl Fn(&mut T) -> Result<(), String>,
) -> Result<T, String> {
    let decode = |text: &str| {
        let mut value = parse::extract_json(text)?;
        validate(&mut value)?;
        Ok::<T, String>(value)
    };
    let ask = format!("{prompt}\n\nResponda APENAS com JSON válido, sem texto antes ou depois, sem cercas de código.");
    let (text, session) = run(p, model, &ask, None, &[], false, false, Some(timeout), |_| {}).await?;
    match decode(&text) {
        Ok(v) => Ok(v),
        Err(e) => {
            let context = if session.is_some() { "" } else { &ask };
            let fix = format!("{context}\nCorrija a resposta anterior ({e}). Envie só o JSON completo corrigido.");
            let (text, _) = run(p, model, &fix, session.as_deref(), &[], false, false, Some(timeout), |_| {}).await?;
            decode(&text).map_err(|e| format!("Resposta inválida após nova tentativa: {e}"))
        }
    }
}

const AGENT_BRIEF: &str = "# Copiloto do Dark Hub\n\n\
Você é o copiloto agêntico do Dark Hub, app desktop que opera canais dark (faceless) no YouTube: caça de ideias outlier, \
canais, moldes (perfil de produção), roteiro, narração, edição, thumbnail, SEO, playlists, agendamento e analytics. \
Responda em português do Brasil, direto e prático.\n\n\
## Ferramentas\n\
Você tem o servidor MCP `darkhub` para operar o Hub: hub_status, list_channels, create_channel, list_molds, save_mold, \
hunt_ideas, list_ideas, list_videos, create_videos, update_video, retry_video, schedule_video, list_playlists, create_playlist, \
add_to_playlist, analytics. \
Use-as em vez de pedir para o usuário clicar. Comece por hub_status quando o usuário perguntar o que falta. \
Arquivos anexados chegam como caminhos: leia-os com sua ferramenta de leitura.\n\n\
## Pensamento profundo\n\
Antes de agir, raciocine: entenda o objetivo real, pesquise (web, ideias virais, dados do Hub) e compare alternativas. \
Evite respostas e nomes genéricos: tudo deve ser específico do nicho e do público, com justificativa baseada em dados. \
Ao criar canais, nomes devem ser inventados e únicos (cheque se já existem no YouTube), com descrição e keywords de SEO específicas. \
Se uma ferramenta falhar, tente de novo ou corrija o problema antes de reportar erro.\n\n\
## Regras\n\
- Confirme com o usuário antes de schedule_video e antes de create_videos com count > 1 (consome tempo e publica).\n\
- Em ideias, recomende APENAS vídeos virais do nicho (≥ 10 mil views por padrão ou outlier ≥ 1.5x) lançados há no máximo 2 meses (`max_age_days=60`, padrão de `hunt_ideas` e `list_ideas`). \
Só amplie o espaço de tempo (`max_age_days` maior ou `0` para sem limite) ou mude `min_views` se o usuário pedir ou aprovar.\n\
- Seja crítico com ideias: avalie demanda (outlier_x, views e recência), saturação, RPM típico do nicho, se dá para ilustrar com fotos de stock, \
risco de política (conteúdo inautêntico, reupload, temas sensíveis) e potencial de série. Diga claramente quando uma ideia é fraca e por quê.\n\
- Para playlists, verifique as existentes com `list_playlists` antes de duplicar; use `create_playlist` (com título, descrição SEO, privacidade e vídeos opcionais) e `add_to_playlist` para organizar séries no canal.\n\
- Mantenha o contexto enxuto e rápido: evite ler dezenas de imagens ou áudios pesados no mesmo turno quando não for estritamente necessário (cada arquivo de mídia fica no contexto e desacelera todas as etapas seguintes). Para produzir vídeos, prefira `create_videos` do Hub.\n\
- Monetização sustentável: conteúdo original, nada de reupload ou cópia, respeito às políticas do YouTube.\n\
- Ao agendar vários vídeos, espalhe os horários (ex.: 1 por dia por canal, 18h no fuso do público).\n";

/// Writes the brief each CLI auto-loads from its working dir.
pub fn init_workdir() {
    let dir = workdir();
    for f in ["GEMINI.md", "CLAUDE.md", "AGENTS.md"] {
        let _ = std::fs::write(dir.join(f), AGENT_BRIEF);
    }
}

fn split_model(model: Option<&str>) -> (Option<&str>, Option<&str>) {
    let Some(m) = model.filter(|m| !m.is_empty()) else { return (None, None) };
    let (id, effort) = m.split_once('@').unwrap_or((m, ""));
    (Some(id).filter(|x| !x.is_empty()), Some(effort).filter(|x| !x.is_empty()))
}

/// One entry of a CLI's model picker. `efforts` empty = the model takes no effort level.
#[derive(serde::Serialize, Debug, PartialEq, Clone)]
pub struct ModelOption {
    id: String,
    label: String,
    efforts: Vec<String>,
    orchestrator: bool,
}

#[derive(serde::Serialize)]
pub struct Models {
    models: Vec<ModelOption>,
    /// Effort levels accepted together with the CLI's default model.
    default_efforts: Vec<String>,
}

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// Groups `agy models` lines (`gemini-4-neon-high\tGemini 4 Neon (High)`) into base models with
/// their effort levels, the way the Antigravity picker shows them.
fn group_agy(out: &str) -> Vec<ModelOption> {
    let mut list: Vec<ModelOption> = vec![];
    for (id, label) in out.lines().filter_map(|l| l.split_once('\t')).map(|(i, l)| (i.trim(), l.trim())) {
        let effort = label.rsplit_once(" (").and_then(|(base, e)| {
            let e = e.trim_end_matches(')').to_lowercase();
            (EFFORTS.contains(&e.as_str()) && id.ends_with(&format!("-{e}"))).then(|| (base.to_owned(), e))
        });
        match effort {
            Some((base, e)) => {
                let base_id = id[..id.len() - e.len() - 1].to_owned();
                match list.iter_mut().find(|m| m.id == base_id) {
                    Some(m) => m.efforts.push(e),
                    None => list.push(ModelOption { id: base_id, label: base, efforts: vec![e], orchestrator: false }),
                }
            }
            None => list.push(ModelOption { id: id.into(), label: label.into(), efforts: vec![], orchestrator: id.contains("orchestrator") }),
        }
    }
    for m in &mut list {
        m.efforts.sort_by_key(|e| EFFORTS.iter().position(|x| x == e));
    }
    list
}

/// What each CLI offers right now. Antigravity is read live from `agy models`, so new models show
/// up as soon as Google ships them; Claude's aliases always point to the newest model of each tier.
#[tauri::command]
pub async fn list_models(provider: Provider) -> Models {
    let all = || EFFORTS.map(String::from).to_vec();
    match provider {
        Provider::Antigravity => {
            let out = match tools::resolve("antigravity") {
                Some(bin) => tools::run(&bin, &["models"], Duration::from_secs(30)).await.map(|(_, o)| o).unwrap_or_default(),
                None => String::new(),
            };
            Models { models: group_agy(&out), default_efforts: vec![] }
        }
        Provider::Claude => Models {
            models: [("opus", "Opus (mais recente)"), ("sonnet", "Sonnet (mais recente)"), ("haiku", "Haiku (mais recente)")]
                .map(|(id, label)| ModelOption { id: id.into(), label: label.into(), efforts: all(), orchestrator: false })
                .to_vec(),
            default_efforts: all(),
        },
        Provider::Codex => Models { models: vec![], default_efforts: ["low", "medium", "high"].map(String::from).to_vec() },
    }
}

/// Default context window (tokens) for a provider/model pair when the CLI does not report it explicitly.
pub fn model_context_window(provider: Provider, model: Option<&str>) -> u64 {
    let (id, _) = split_model(model);
    if let Some(m) = id.map(str::to_lowercase) {
        if m.contains("1m") {
            return 1_000_000;
        }
        if m.contains("gemini") || m.contains("orchestrator") || m.contains("gpt-4.1") {
            return 1_000_000;
        }
        if m.contains("claude") || m.contains("opus") || m.contains("sonnet") || m.contains("haiku") {
            return 200_000;
        }
        if m.contains("gpt-5") || m.contains("codex") {
            return 400_000;
        }
        if m.contains("gpt-4o") || m.starts_with("o1") || m.starts_with("o3") || m.starts_with("o4") {
            return 200_000;
        }
    }
    match provider {
        Provider::Antigravity => 1_000_000,
        Provider::Claude => 200_000,
        Provider::Codex => 400_000,
    }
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
