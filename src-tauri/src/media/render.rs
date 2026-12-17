//! FFmpeg rendering: Ken Burns shots, karaoke ASS captions, final mux.
use super::tts::Word;
use crate::tools;
use std::{path::{Path, PathBuf}, time::{Duration, Instant}};
use tokio::io::{AsyncBufReadExt, BufReader};

pub struct Frame {
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderMode {
    Auto,
    Gpu,
    Cpu,
}

impl RenderMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "gpu" => Self::Gpu,
            "cpu" => Self::Cpu,
            _ => Self::Auto,
        }
    }
}

/// Returns the preferred encoder (GPU if available and allowed) and whether CPU fallback should run on failure.
fn pick_encoder(mode: RenderMode) -> (&'static str, bool) {
    match mode {
        RenderMode::Cpu => ("libx264", false),
        RenderMode::Auto | RenderMode::Gpu => match tools::detect_gpu_encoder() {
            Some(gpu) => (gpu, true),
            None => ("libx264", false),
        },
    }
}

fn encoder_args(codec: &str, final_pass: bool) -> &'static [&'static str] {
    match codec {
        "h264_nvenc" if final_pass => &["-c:v", "h264_nvenc", "-preset", "p4", "-rc", "vbr", "-cq", "23", "-b:v", "0"],
        "h264_nvenc" => &["-c:v", "h264_nvenc", "-preset", "p4", "-rc", "vbr", "-cq", "21", "-b:v", "0"],
        "h264_qsv" if final_pass => &["-c:v", "h264_qsv", "-preset", "medium", "-global_quality", "23"],
        "h264_qsv" => &["-c:v", "h264_qsv", "-preset", "medium", "-global_quality", "21"],
        "h264_amf" if final_pass => &["-c:v", "h264_amf", "-quality", "balanced", "-rc", "cqp", "-qp_i", "22", "-qp_p", "22"],
        "h264_amf" => &["-c:v", "h264_amf", "-quality", "balanced", "-rc", "cqp", "-qp_i", "20", "-qp_p", "20"],
        _ if final_pass => &["-c:v", "libx264", "-preset", "veryfast", "-crf", "21"],
        _ => &["-c:v", "libx264", "-preset", "veryfast", "-crf", "20"],
    }
}

impl Frame {
    pub fn for_format(short: bool) -> Self {
        if short { Frame { w: 1080, h: 1920 } } else { Frame { w: 1920, h: 1080 } }
    }
}

fn bin(name: &str) -> Result<PathBuf, String> {
    tools::resolve(name).ok_or_else(|| format!("{name} com libx264 não encontrado. Instale: winget install Gyan.FFmpeg"))
}

async fn ffmpeg(dir: &Path, args: &[&str]) -> Result<(), String> {
    let out = tools::command(&bin("ffmpeg")?)
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .current_dir(dir)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!("ffmpeg falhou: {}", err.lines().rev().take(3).collect::<Vec<_>>().join(" | ")))
    }
}

/// Parses an FFmpeg `-progress pipe:1` `out_time_us=...` / `out_time_ms=...` line into seconds.
fn parse_progress_secs(line: &str) -> Option<f64> {
    let raw = line.trim();
    if let Some(v) = raw.strip_prefix("out_time_us=").or_else(|| raw.strip_prefix("out_time_ms=")) {
        let us: i64 = v.trim().parse().ok()?;
        return (us >= 0).then_some(us as f64 / 1_000_000.0);
    }
    None
}

/// Runs FFmpeg with `-progress pipe:1`, draining stdout and stderr concurrently so pipes never
/// deadlock on Windows and invoking `on_pct(0..=99)` as encoding advances.
async fn ffmpeg_with_progress(
    dir: &Path,
    args: &[&str],
    total_secs: f64,
    mut on_pct: impl FnMut(u8),
) -> Result<(), String> {
    let mut child = tools::command(&bin("ffmpeg")?)
        .args(["-hide_banner", "-loglevel", "error", "-nostats", "-progress", "pipe:1", "-y"])
        .args(args)
        .current_dir(dir)
        .spawn()
        .map_err(|e| e.to_string())?;

    let mut out_lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut err_lines = BufReader::new(child.stderr.take().unwrap()).lines();
    let mut stdout_done = false;
    let mut stderr_done = false;
    let mut stderr_tail: Vec<String> = vec![];
    let mut last_pct: Option<u8> = None;
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    while !stdout_done || !stderr_done {
        tokio::select! {
            res = out_lines.next_line(), if !stdout_done => match res {
                Ok(Some(line)) => {
                    if total_secs > 0.0 {
                        if let Some(sec) = parse_progress_secs(&line) {
                            let pct = ((sec / total_secs) * 100.0).floor().clamp(0.0, 99.0) as u8;
                            if last_pct != Some(pct) && (last_emit.elapsed() >= Duration::from_millis(400) || pct >= last_pct.unwrap_or(0).saturating_add(5)) {
                                last_pct = Some(pct);
                                last_emit = Instant::now();
                                on_pct(pct);
                            }
                        }
                    }
                }
                _ => stdout_done = true,
            },
            res = err_lines.next_line(), if !stderr_done => match res {
                Ok(Some(line)) => {
                    let t = line.trim();
                    if !t.is_empty() {
                        stderr_tail.push(t.to_owned());
                        if stderr_tail.len() > 6 {
                            stderr_tail.remove(0);
                        }
                    }
                }
                _ => stderr_done = true,
            },
        }
    }

    let status = child.wait().await.map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("ffmpeg falhou: {}", stderr_tail.into_iter().rev().take(3).collect::<Vec<_>>().join(" | ")))
    }
}

pub async fn duration(file: &Path) -> Result<f64, String> {
    let (_, out) = tools::run(&bin("ffprobe")?, &["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", &file.to_string_lossy()], Duration::from_secs(30))
        .await
        .ok_or("ffprobe falhou")?;
    out.trim().parse().map_err(|_| format!("duração inválida: {}", out.trim()))
}

/// Concatenates per-scene mp3s into one AAC track.
pub async fn join_audio(dir: &Path, files: &[String], out: &str) -> Result<(), String> {
    let list: String = files.iter().map(|f| format!("file '{f}'\n")).collect();
    std::fs::write(dir.join("audio.txt"), list).map_err(|e| e.to_string())?;
    ffmpeg(dir, &["-f", "concat", "-safe", "0", "-i", "audio.txt", "-c:a", "aac", "-b:a", "160k", out]).await
}

/// One still image turned into a `dur`-second moving shot, using GPU when available with CPU fallback.
pub async fn shot(
    dir: &Path,
    img: &str,
    dur: f64,
    f: &Frame,
    zoom_in: bool,
    strength: f64,
    out: &str,
    mode: RenderMode,
) -> Result<(), String> {
    let frames = (dur * 30.0).ceil().max(1.0) as u32;
    let frames_s = frames.to_string();
    let (bw, bh) = (f.w * 3 / 2, f.h * 3 / 2); // oversample: smooth sub-pixel zoom
    let z = if zoom_in { format!("1+{strength}*on/{frames}") } else { format!("1+{strength}-{strength}*on/{frames}") };
    let vf = format!(
        "scale={bw}:{bh}:force_original_aspect_ratio=increase,crop={bw}:{bh},\
zoompan=z='{z}':x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':d=1:s={w}x{h}:fps=30,format=yuv420p",
        w = f.w,
        h = f.h
    );
    let build_args = |codec: &str| {
        let mut args = vec!["-loop", "1", "-framerate", "30", "-i", img, "-vf", &vf, "-frames:v", &frames_s];
        args.extend_from_slice(encoder_args(codec, false));
        args.push(out);
        args
    };
    let (codec, fallback_cpu) = pick_encoder(mode);
    match ffmpeg(dir, &build_args(codec)).await {
        Ok(()) => Ok(()),
        Err(_) if fallback_cpu => ffmpeg(dir, &build_args("libx264")).await,
        Err(e) => Err(e),
    }
}

/// Concats shots, burns captions and adds narration in a single encode, reporting live percentage.
/// Uses GPU when available and automatically falls back to CPU (`libx264`) if hardware encoding fails.
pub async fn finish(
    dir: &Path,
    shots: &[String],
    audio: &str,
    ass: &str,
    out: &str,
    total_secs: f64,
    mode: RenderMode,
    mut on_pct: impl FnMut(u8),
) -> Result<(), String> {
    let list: String = shots.iter().map(|s| format!("file '{s}'\n")).collect();
    std::fs::write(dir.join("shots.txt"), list).map_err(|e| e.to_string())?;
    let vf = format!("subtitles={ass}");
    let build_args = |codec: &str| {
        let mut args = vec![
            "-f", "concat", "-safe", "0", "-i", "shots.txt", "-i", audio, "-vf", &vf,
            "-map", "0:v", "-map", "1:a",
        ];
        args.extend_from_slice(encoder_args(codec, true));
        args.extend_from_slice(&["-c:a", "copy", "-shortest", "-movflags", "+faststart", out]);
        args
    };
    let (codec, fallback_cpu) = pick_encoder(mode);
    match ffmpeg_with_progress(dir, &build_args(codec), total_secs, &mut on_pct).await {
        Ok(()) => Ok(()),
        Err(_) if fallback_cpu => ffmpeg_with_progress(dir, &build_args("libx264"), total_secs, &mut on_pct).await,
        Err(e) => Err(e),
    }
}

fn ts(t: f64) -> String {
    let cs = (t.max(0.0) * 100.0).round() as u64;
    format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
}

/// Karaoke captions: words fill yellow as they are spoken. `words` use absolute times.
pub fn ass(words: &[Word], f: &Frame, short: bool) -> String {
    let (size, align, margin, per_line) = if short { (88, 5, 0, 3) } else { (58, 2, 70, 7) };
    let mut s = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\nWrapStyle: 0\n\n\
[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
Style: Cap,Arial Black,{size},&H0000D7FF,&H00FFFFFF,&H00000000,&H64000000,-1,0,0,0,100,100,0,0,1,5,2,{align},60,60,{margin},1\n\n\
[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        w = f.w,
        h = f.h
    );
    for chunk in words.chunks(per_line) {
        let (start, end) = (chunk[0].start, chunk[chunk.len() - 1].end);
        let mut text = String::new();
        for (i, w) in chunk.iter().enumerate() {
            let next = chunk.get(i + 1).map_or(w.end, |n| n.start);
            let k = ((next - w.start) * 100.0).round().max(1.0) as u64;
            let word = w.text.replace(['{', '}', '\\'], "");
            let word = if short { word.to_uppercase() } else { word };
            text.push_str(&format!("{{\\k{k}}}{word} "));
        }
        s.push_str(&format!("Dialogue: 0,{},{},Cap,,0,0,0,,{}\n", ts(start), ts(end + 0.15), text.trim_end()));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "network + ffmpeg, ~20s"]
    async fn renders_a_captioned_short_end_to_end() {
        let dir = std::env::temp_dir().join("dark-hub-render-test");
        std::fs::create_dir_all(&dir).unwrap();
        crate::media::kit::banner("Teste", "render", "#101020", "#e8743b", "grid", &dir.join("img.png")).unwrap();
        let words = crate::media::tts::synthesize("Este é um teste curto de renderização com legendas.", "pt-BR-AntonioNeural", &dir.join("s0.mp3")).unwrap();
        join_audio(&dir, &["s0.mp3".into()], "narration.m4a").await.unwrap();
        let d = duration(&dir.join("s0.mp3")).await.unwrap();
        let f = Frame::for_format(true);
        shot(&dir, "img.png", d / 2.0, &f, true, 0.14, "a.mp4").await.unwrap();
        shot(&dir, "img.png", d / 2.0, &f, false, 0.14, "b.mp4").await.unwrap();
        std::fs::write(dir.join("subs.ass"), ass(&words, &f, true)).unwrap();
        finish(&dir, &["a.mp4".into(), "b.mp4".into()], "narration.m4a", "subs.ass", "final.mp4", d, |_| {}).await.unwrap();
        let total = duration(&dir.join("final.mp4")).await.unwrap();
        assert!((total - d).abs() < 0.5, "final {total}s vs narration {d}s");
    }

    #[test]
    fn parses_ffmpeg_progress_microseconds() {
        assert_eq!(parse_progress_secs("out_time_us=12500000"), Some(12.5));
        assert_eq!(parse_progress_secs("out_time_ms=5000000"), Some(5.0));
        assert_eq!(parse_progress_secs("out_time_us=N/A"), None);
        assert_eq!(parse_progress_secs("frame=42"), None);
    }

    #[test]
    fn ass_groups_words_and_formats_time() {
        assert_eq!(ts(3723.456), "1:02:03.46");
        let w = |t: &str, s: f64| Word { text: t.into(), start: s, end: s + 0.4 };
        let words = [w("um", 0.0), w("dois", 0.5), w("três", 1.0), w("quatro", 1.5)];
        let out = ass(&words, &Frame::for_format(true), true);
        let lines: Vec<_> = out.lines().filter(|l| l.starts_with("Dialogue")).collect();
        assert_eq!(lines.len(), 2, "3 words per line in shorts");
        assert!(lines[0].contains("{\\k50}UM {\\k50}DOIS {\\k40}TRÊS"), "{}", lines[0]);
        assert!(lines[1].starts_with("Dialogue: 0,0:00:01.50,0:00:02.05"));
    }
}
