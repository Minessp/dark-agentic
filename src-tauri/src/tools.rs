//! Detects the external programs the Hub drives: subscription AI CLIs and media sidecars.
use serde::Serialize;
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::process::Command;

#[derive(Serialize)]
pub struct ToolStatus {
    id: &'static str,
    label: &'static str,
    kind: &'static str,
    path: Option<String>,
    version: Option<String>,
    /// `None` when the tool has no login concept or is not installed.
    logged_in: Option<bool>,
    install_hint: &'static str,
    login_hint: Option<&'static str>,
}

struct Spec {
    id: &'static str,
    label: &'static str,
    kind: &'static str,
    bin: &'static str,
    version_args: &'static [&'static str],
    install_hint: &'static str,
    login_hint: Option<&'static str>,
}

const SPECS: &[Spec] = &[
    Spec { id: "gemini", label: "Gemini CLI", kind: "ai", bin: "gemini", version_args: &["--version"],
        install_hint: "npm i -g @google/gemini-cli", login_hint: Some("Rode `gemini` no terminal e escolha Login with Google") },
    Spec { id: "claude", label: "Claude Code", kind: "ai", bin: "claude", version_args: &["--version"],
        install_hint: "npm i -g @anthropic-ai/claude-code", login_hint: Some("Rode `claude` no terminal e faça /login") },
    Spec { id: "codex", label: "Codex CLI (ChatGPT)", kind: "ai", bin: "codex", version_args: &["--version"],
        install_hint: "npm i -g @openai/codex", login_hint: Some("Rode `codex login` no terminal") },
    Spec { id: "ffmpeg", label: "FFmpeg", kind: "media", bin: "ffmpeg", version_args: &["-version"],
        install_hint: "winget install Gyan.FFmpeg", login_hint: None },
    Spec { id: "ytdlp", label: "yt-dlp", kind: "media", bin: "yt-dlp", version_args: &["--version"],
        install_hint: "winget install yt-dlp.yt-dlp", login_hint: None },
    Spec { id: "whisper", label: "whisper.cpp", kind: "media", bin: "whisper-cli", version_args: &["--help"],
        install_hint: "Baixe em github.com/ggml-org/whisper.cpp/releases e coloque whisper-cli no PATH", login_hint: None },
];

/// Builds a command that never flashes a console window on Windows.
pub fn command(program: &PathBuf) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd
}

/// Runs to completion; returns (success, stdout + stderr), or None on spawn failure / timeout.
pub async fn run(program: &PathBuf, args: &[&str], timeout: Duration) -> Option<(bool, String)> {
    let out = tokio::time::timeout(timeout, command(program).args(args).output()).await.ok()?.ok()?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Some((out.status.success(), text))
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default()
}

async fn logged_in(id: &str, path: &PathBuf) -> Option<bool> {
    let t = Duration::from_secs(20);
    match id {
        "gemini" => Some(home().join(".gemini").join("oauth_creds.json").exists()),
        "claude" => {
            let (_, out) = run(path, &["auth", "status"], t).await?;
            let json: serde_json::Value = serde_json::from_str(out.trim()).ok()?;
            json["loggedIn"].as_bool()
        }
        "codex" => {
            let (ok, out) = run(path, &["login", "status"], t).await?;
            Some(ok && out.contains("Logged in"))
        }
        _ => None,
    }
}

async fn check(spec: &Spec) -> ToolStatus {
    let path = which::which(spec.bin).ok();
    let (mut version, mut logged) = (None, None);
    if let Some(p) = &path {
        if let Some((_, out)) = run(p, spec.version_args, Duration::from_secs(15)).await {
            version = out.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(80).collect());
        }
        logged = logged_in(spec.id, p).await;
    }
    ToolStatus {
        id: spec.id, label: spec.label, kind: spec.kind,
        path: path.map(|p| p.display().to_string()),
        version, logged_in: logged,
        install_hint: spec.install_hint, login_hint: spec.login_hint,
    }
}

#[tauri::command]
pub async fn detect_tools() -> Vec<ToolStatus> {
    futures::future::join_all(SPECS.iter().map(check)).await
}
