//! Detects the external programs the Hub drives: subscription AI CLIs and media sidecars.
use serde::Serialize;
use std::{
    path::PathBuf,
    process::Stdio,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use tokio::process::Command;

#[derive(Clone, Serialize)]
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
    Spec { id: "antigravity", label: "Antigravity CLI (Gemini, Claude, GPT)", kind: "ai", bin: "agy", version_args: &["--version"],
        install_hint: "Instale o Antigravity em antigravity.google", login_hint: Some("Abra o Antigravity e entre com sua conta Google") },
    Spec { id: "claude", label: "Claude Code", kind: "ai", bin: "claude", version_args: &["--version"],
        install_hint: "npm i -g @anthropic-ai/claude-code", login_hint: Some("Rode `claude` no terminal e faça /login") },
    Spec { id: "codex", label: "Codex CLI (ChatGPT)", kind: "ai", bin: "codex", version_args: &["--version"],
        install_hint: "npm i -g @openai/codex", login_hint: Some("Rode `codex login` no terminal") },
    Spec { id: "ffmpeg", label: "FFmpeg", kind: "media", bin: "ffmpeg", version_args: &["-version"],
        install_hint: "winget install Gyan.FFmpeg (precisa de libx264)", login_hint: None },
    Spec { id: "ytdlp", label: "yt-dlp", kind: "media", bin: "yt-dlp", version_args: &["--version"],
        install_hint: "winget install yt-dlp.yt-dlp", login_hint: None },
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

/// First ffmpeg with libx264 (minimal builds lack it): PATH entries, then the winget package.
fn best_ffmpeg() -> Option<PathBuf> {
    static BEST: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    BEST.get_or_init(|| {
        let mut candidates: Vec<PathBuf> = which::which_all("ffmpeg").map(|i| i.collect()).unwrap_or_default();
        let packages = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("Microsoft").join("WinGet").join("Packages");
        for pkg in std::fs::read_dir(&packages).into_iter().flatten().flatten() {
            if pkg.file_name().to_string_lossy().starts_with("Gyan.FFmpeg") {
                for build in std::fs::read_dir(pkg.path()).into_iter().flatten().flatten() {
                    candidates.push(build.path().join("bin").join("ffmpeg.exe"));
                }
            }
        }
        candidates.into_iter().filter(|p| p.exists()).find(|p| {
            let mut cmd = std::process::Command::new(p);
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
            cmd.args(["-hide_banner", "-encoders"]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("libx264"))
        })
    })
    .clone()
}

/// Probes hardware H.264 encoders (NVENC, QSV, AMF) with a 1-frame test encode so drivers/GPUs
/// are verified for real. Cached for the process lifetime.
pub fn detect_gpu_encoder() -> Option<&'static str> {
    static GPU: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    *GPU.get_or_init(|| {
        let ffmpeg = best_ffmpeg()?;
        let mut list_cmd = std::process::Command::new(&ffmpeg);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut list_cmd, 0x0800_0000);
        let encoders = list_cmd
            .args(["-hide_banner", "-encoders"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();

        for enc in ["h264_nvenc", "h264_qsv", "h264_amf"] {
            if !encoders.contains(enc) {
                continue;
            }
            let mut probe = std::process::Command::new(&ffmpeg);
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut probe, 0x0800_0000);
            let ok = probe
                .args([
                    "-hide_banner", "-loglevel", "error",
                    "-f", "lavfi", "-i", "color=c=black:s=256x256:d=0.04",
                    "-frames:v", "1", "-c:v", enc, "-f", "null", "-",
                ])
                .output()
                .is_ok_and(|o| o.status.success());
            if ok {
                return Some(enc);
            }
        }
        None
    })
}

/// Finds a tool by id: PATH first, then known install locations.
pub fn resolve(id: &str) -> Option<PathBuf> {
    match id {
        "ffmpeg" => return best_ffmpeg(),
        "ffprobe" => return best_ffmpeg().map(|p| p.with_file_name("ffprobe.exe")).filter(|p| p.exists()),
        _ => {}
    }
    let spec = SPECS.iter().find(|s| s.id == id)?;
    which::which(spec.bin).ok().or_else(|| {
        let p = home().join(".gemini").join("bin").join("agy.exe");
        (id == "antigravity" && p.exists()).then_some(p)
    })
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default()
}

async fn logged_in(id: &str, path: &PathBuf) -> Option<bool> {
    let t = Duration::from_secs(20);
    match id {
        "antigravity" => {
            let (ok, out) = run(path, &["usage"], t).await?;
            Some(ok && out.contains("Limit"))
        }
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
    let path = resolve(spec.id);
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

static DETECT_CACHE: LazyLock<Mutex<Option<(Instant, Vec<ToolStatus>)>>> = LazyLock::new(Default::default);
const DETECT_TTL: Duration = Duration::from_secs(120);

pub async fn detect_tools_cached(force: bool) -> Vec<ToolStatus> {
    if !force {
        if let Some((at, list)) = DETECT_CACHE.lock().unwrap().as_ref() {
            if at.elapsed() < DETECT_TTL {
                return list.clone();
            }
        }
    }
    let list = futures::future::join_all(SPECS.iter().map(check)).await;
    *DETECT_CACHE.lock().unwrap() = Some((Instant::now(), list.clone()));
    list
}

#[tauri::command]
pub async fn detect_tools(force: Option<bool>) -> Vec<ToolStatus> {
    detect_tools_cached(force.unwrap_or(false)).await
}
