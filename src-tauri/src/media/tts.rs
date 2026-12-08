//! Free narration via Microsoft Edge neural voices, with per-word timings for captions.
use msedge_tts::tts::{client::connect, SpeechConfig};
use std::path::Path;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Word {
    pub text: String,
    /// Seconds from the start of this audio clip.
    pub start: f64,
    pub end: f64,
}

/// Synthesizes `text` to an mp3 at `out`. Blocking network call: run inside `spawn_blocking`.
pub fn synthesize(text: &str, voice: &str, out: &Path) -> Result<Vec<Word>, String> {
    let config = SpeechConfig {
        voice_name: voice.to_owned(),
        audio_format: "audio-24khz-48kbitrate-mono-mp3".into(),
        pitch: 0,
        rate: 0,
        volume: 0,
    };
    let mut last = String::new();
    // The free endpoint drops connections now and then; retry a few times.
    for _ in 0..3 {
        match connect().and_then(|mut c| c.synthesize(text, &config)) {
            Ok(audio) if !audio.audio_bytes.is_empty() => {
                std::fs::write(out, &audio.audio_bytes).map_err(|e| e.to_string())?;
                // Offsets/durations come in 100 ns ticks.
                return Ok(audio
                    .audio_metadata
                    .iter()
                    .filter(|m| m.metadata_type.as_deref() == Some("WordBoundary"))
                    .filter_map(|m| {
                        let start = m.offset as f64 / 1e7;
                        Some(Word { text: m.text.clone()?, start, end: start + m.duration as f64 / 1e7 })
                    })
                    .collect());
            }
            Ok(_) => last = "áudio vazio".into(),
            Err(e) => last = e.to_string(),
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    Err(format!("TTS falhou ({voice}): {last}"))
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "network"]
    fn edge_tts_returns_audio_and_words() {
        let out = std::env::temp_dir().join("dark-hub-tts-test.mp3");
        let words = super::synthesize("Olá, este é um teste de narração.", "pt-BR-AntonioNeural", &out).unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 1000);
        assert!(words.len() >= 5, "{words:?}");
        assert!(words.windows(2).all(|w| w[0].start <= w[1].start));
    }
}
