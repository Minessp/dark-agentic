//! External connectors for TTS (voice), Video/Visuals, and Free LLM Routers (script/production).
//! Keys are stored encrypted via Windows DPAPI in `secrets.rs`.
use crate::{db, media::{render, tts::Word}, secrets};
use serde::{Deserialize, Serialize};
use std::{path::Path, time::Duration};
use tauri::{AppHandle, Manager};

#[derive(Clone, Serialize, Deserialize)]
pub struct ConnectorDef {
    pub id: &'static str,
    pub area: &'static str, // "tts" | "video" | "llm"
    pub name: &'static str,
    pub badge: &'static str,
    pub description: &'static str,
    pub secret_key: Option<&'static str>,
    pub default_model: &'static str,
    pub docs_url: &'static str,
}

#[derive(Clone, Serialize)]
pub struct ConnectorStatus {
    pub id: &'static str,
    pub area: &'static str,
    pub name: &'static str,
    pub badge: &'static str,
    pub description: &'static str,
    pub requires_key: bool,
    pub has_key: bool,
    pub default_model: &'static str,
    pub docs_url: &'static str,
}

pub const CONNECTORS: &[ConnectorDef] = &[
    // --- Voz (TTS): 6 opções ---
    ConnectorDef {
        id: "edge",
        area: "tts",
        name: "Edge TTS",
        badge: "Grátis · Nativo",
        description: "Vozes neurais da Microsoft sem chave de API, com legenda palavra por palavra.",
        secret_key: None,
        default_model: "pt-BR-AntonioNeural",
        docs_url: "https://speech.microsoft.com/portal/voicegallery",
    },
    ConnectorDef {
        id: "gemini_tts",
        area: "tts",
        name: "Google Gemini TTS",
        badge: "Google AI Studio",
        description: "Vozes expressivas do Gemini TTS usando a mesma chave do Google AI Studio.",
        secret_key: Some("conn_google_ai_studio_key"),
        default_model: "",
        docs_url: "https://aistudio.google.com/apikey",
    },
    ConnectorDef {
        id: "elevenlabs",
        area: "tts",
        name: "ElevenLabs",
        badge: "Ultra realista",
        description: "Vozes cinematográficas e clonagem com alta expressividade para canais dark.",
        secret_key: Some("conn_elevenlabs_key"),
        default_model: "",
        docs_url: "https://elevenlabs.io/app/settings/api-keys",
    },
    ConnectorDef {
        id: "openai_tts",
        area: "tts",
        name: "OpenAI TTS",
        badge: "API",
        description: "Modelos de áudio da OpenAI com ótima prosódia em português.",
        secret_key: Some("conn_openai_tts_key"),
        default_model: "",
        docs_url: "https://platform.openai.com/api-keys",
    },
    ConnectorDef {
        id: "fish_audio",
        area: "tts",
        name: "Fish Audio",
        badge: "Clonagem",
        description: "TTS rápido e acessível com suporte a vozes multilíngues e emoção.",
        secret_key: Some("conn_fish_audio_key"),
        default_model: "",
        docs_url: "https://fish.audio/go-api/",
    },
    ConnectorDef {
        id: "cartesia",
        area: "tts",
        name: "Cartesia Sonic",
        badge: "Baixa latência",
        description: "Síntese neural ultra rápida com controle de ritmo.",
        secret_key: Some("conn_cartesia_key"),
        default_model: "",
        docs_url: "https://play.cartesia.ai/keys",
    },
    ConnectorDef {
        id: "playht",
        area: "tts",
        name: "PlayHT",
        badge: "Narração",
        description: "Vozes otimizadas para narração longa, documentários e storytelling.",
        secret_key: Some("conn_playht_key"),
        default_model: "",
        docs_url: "https://play.ht/studio/api-access",
    },

    // --- Vídeo / Visuais: 6 opções ---
    ConnectorDef {
        id: "stock",
        area: "video",
        name: "Stock (Pixabay / Pexels)",
        badge: "Grátis · Nativo",
        description: "Banco de imagens/vídeos livre de direitos com efeito Ken Burns local.",
        secret_key: None,
        default_model: "",
        docs_url: "https://pixabay.com/api/docs/",
    },
    ConnectorDef {
        id: "higgsfield",
        area: "video",
        name: "Higgsfield",
        badge: "Vídeo IA",
        description: "Geração de cenas cinematográficas com controle de câmera e movimento.",
        secret_key: Some("conn_higgsfield_key"),
        default_model: "",
        docs_url: "https://higgsfield.ai",
    },
    ConnectorDef {
        id: "google_veo",
        area: "video",
        name: "Google AI Studio (Veo / Imagen)",
        badge: "Mídia IA",
        description: "Gera imagens e cenas de vídeo direto pela API do Google AI Studio.",
        secret_key: Some("conn_google_ai_studio_key"),
        default_model: "",
        docs_url: "https://aistudio.google.com/apikey",
    },
    ConnectorDef {
        id: "kling",
        area: "video",
        name: "Kling AI",
        badge: "Vídeo IA",
        description: "Geração de clipes em alta definição com física realista para B-roll.",
        secret_key: Some("conn_kling_key"),
        default_model: "",
        docs_url: "https://klingai.com",
    },
    ConnectorDef {
        id: "runway",
        area: "video",
        name: "Runway",
        badge: "Vídeo IA",
        description: "Clipes estilizados e consistentes via Runway API.",
        secret_key: Some("conn_runway_key"),
        default_model: "",
        docs_url: "https://dev.runwayml.com",
    },
    ConnectorDef {
        id: "luma",
        area: "video",
        name: "Luma Dream Machine",
        badge: "Vídeo IA",
        description: "Geração rápida de cenas fluidas e keyframes.",
        secret_key: Some("conn_luma_key"),
        default_model: "",
        docs_url: "https://lumalabs.ai/dream-machine/api",
    },

    // --- Roteiro / Produção (Router Free & APIs): 6 opções ---
    ConnectorDef {
        id: "cli",
        area: "llm",
        name: "CLI por assinatura (Padrão)",
        badge: "Nativo",
        description: "Usa Antigravity, Claude Code ou Codex logados no seu plano sem custo extra.",
        secret_key: None,
        default_model: "",
        docs_url: "",
    },
    ConnectorDef {
        id: "openrouter",
        area: "llm",
        name: "OpenRouter (Free Router)",
        badge: "Router Free",
        description: "Roteia modelos gratuitos (:free) e pagos escolhidos por você via API.",
        secret_key: Some("conn_openrouter_key"),
        default_model: "",
        docs_url: "https://openrouter.ai/keys",
    },
    ConnectorDef {
        id: "groq",
        area: "llm",
        name: "Groq",
        badge: "Free · Ultra rápido",
        description: "Inferência gratuita em altíssima velocidade com modelos abertos.",
        secret_key: Some("conn_groq_key"),
        default_model: "",
        docs_url: "https://console.groq.com/keys",
    },
    ConnectorDef {
        id: "google_ai_studio",
        area: "llm",
        name: "Google AI Studio (Gemini)",
        badge: "Free Tier",
        description: "Modelos Gemini direto pela API do Google AI Studio.",
        secret_key: Some("conn_google_ai_studio_key"),
        default_model: "",
        docs_url: "https://aistudio.google.com/apikey",
    },
    ConnectorDef {
        id: "cerebras",
        area: "llm",
        name: "Cerebras",
        badge: "Free · Rápido",
        description: "Tier gratuito com altíssima taxa de tokens/s para roteiros longos.",
        secret_key: Some("conn_cerebras_key"),
        default_model: "",
        docs_url: "https://cloud.cerebras.ai",
    },
    ConnectorDef {
        id: "mistral",
        area: "llm",
        name: "Mistral AI",
        badge: "Free Tier",
        description: "Plano La Plateforme gratuito com modelos Mistral.",
        secret_key: Some("conn_mistral_key"),
        default_model: "",
        docs_url: "https://console.mistral.ai/api-keys/",
    },
];

pub fn find(id: &str) -> Option<&'static ConnectorDef> {
    CONNECTORS.iter().find(|c| c.id == id)
}

#[tauri::command]
pub fn list_connectors(app: AppHandle) -> Result<Vec<ConnectorStatus>, String> {
    list_status(&app)
}

#[tauri::command]
pub async fn list_connector_models(app: AppHandle, connector_id: String) -> Result<Vec<String>, String> {
    let def = find(&connector_id).ok_or_else(|| format!("Conector desconhecido: {connector_id}"))?;
    let key = get_key(&app, def)?;
    if key.is_empty() {
        return Ok(vec![]);
    }

    match connector_id.as_str() {
        "google_ai_studio" | "google_veo" | "gemini_tts" => {
            let url = format!("https://generativelanguage.googleapis.com/v1beta/models?key={key}");
            let resp = http().get(&url).send().await.map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("Google AI Studio erro {}", resp.status()));
            }
            let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
            let mut models: Vec<String> = val["models"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| m["name"].as_str().map(|s| s.trim_start_matches("models/").to_owned()))
                .filter(|name| {
                    let low = name.to_ascii_lowercase();
                    match connector_id.as_str() {
                        "gemini_tts" => low.contains("tts"),
                        "google_veo" => low.contains("veo") || low.contains("imagen"),
                        _ => low.contains("gemini") && !low.contains("embedding"),
                    }
                })
                .collect();
            models.sort();
            models.reverse();
            Ok(models)
        }
        "openrouter" | "groq" | "cerebras" | "mistral" | "openai_tts" => {
            let url = match connector_id.as_str() {
                "openrouter" => "https://openrouter.ai/api/v1/models",
                "groq" => "https://api.groq.com/openai/v1/models",
                "cerebras" => "https://api.cerebras.ai/v1/models",
                "mistral" => "https://api.mistral.ai/v1/models",
                _ => "https://api.openai.com/v1/models",
            };
            let resp = http().get(url).bearer_auth(&key).send().await.map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("{} erro {}", def.name, resp.status()));
            }
            let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
            let mut models: Vec<String> = val["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| m["id"].as_str().map(str::to_owned))
                .filter(|id| {
                    if connector_id == "openai_tts" {
                        let low = id.to_ascii_lowercase();
                        low.contains("tts") || low.contains("audio")
                    } else {
                        true
                    }
                })
                .collect();
            if connector_id == "openrouter" {
                models.sort_by_key(|m| (!m.ends_with(":free"), m.clone()));
            } else {
                models.sort();
            }
            Ok(models)
        }
        "elevenlabs" => {
            let resp = http()
                .get("https://api.elevenlabs.io/v1/voices")
                .header("xi-api-key", &key)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("ElevenLabs erro {}", resp.status()));
            }
            let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
            let voices = val["voices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| {
                    let id = v["voice_id"].as_str()?;
                    let name = v["name"].as_str().unwrap_or("");
                    if name.is_empty() { Some(id.to_owned()) } else { Some(format!("{id} ({name})")) }
                })
                .collect();
            Ok(voices)
        }
        _ => Ok(vec![]),
    }
}

#[tauri::command]
pub async fn test_connector(app: AppHandle, connector_id: String) -> Result<String, String> {
    let def = find(&connector_id).ok_or_else(|| format!("Conector desconhecido: {connector_id}"))?;
    let key = get_key(&app, def)?;
    if key.is_empty() {
        return Ok(format!("{} não exige chave de API.", def.name));
    }
    match connector_id.as_str() {
        "google_ai_studio" | "google_veo" | "gemini_tts" | "openrouter" | "groq" | "cerebras" | "mistral" | "openai_tts" | "elevenlabs" => {
            let models = list_connector_models(app, connector_id).await?;
            Ok(format!("Conexão OK ({} disponíveis na API)", models.len()))
        }
        _ => Ok(format!("Chave salva para {}.", def.name)),
    }
}

pub fn list_status(app: &AppHandle) -> Result<Vec<ConnectorStatus>, String> {
    let db = app.state::<db::Db>();
    let conn = db.0.lock().unwrap();
    let mut out = Vec::with_capacity(CONNECTORS.len());
    for c in CONNECTORS {
        let has_key = match c.secret_key {
            Some(k) => secrets::has(&conn, k),
            None => true,
        };
        out.push(ConnectorStatus {
            id: c.id,
            area: c.area,
            name: c.name,
            badge: c.badge,
            description: c.description,
            requires_key: c.secret_key.is_some(),
            has_key,
            default_model: c.default_model,
            docs_url: c.docs_url,
        });
    }
    Ok(out)
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

fn get_key(app: &AppHandle, def: &ConnectorDef) -> Result<String, String> {
    let Some(secret_key) = def.secret_key else {
        return Ok(String::new());
    };
    let db = app.state::<db::Db>();
    let conn = db.0.lock().unwrap();
    secrets::get(&conn, secret_key)?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("Chave da API não configurada para {}. Adicione em Configuração → Conectores.", def.name))
}

/// Calls an external LLM router/API (OpenRouter, Groq, Google AI Studio, Cerebras, Mistral).
pub async fn run_llm(app: &AppHandle, connector_id: &str, model_override: &str, prompt: &str) -> Result<String, String> {
    let def = find(connector_id).ok_or_else(|| format!("Conector LLM desconhecido: {connector_id}"))?;
    let key = get_key(app, def)?;
    let model = model_override.trim();
    if model.is_empty() {
        return Err(format!("Nenhum modelo selecionado para {}. Escolha um modelo em Configuração → Conectores.", def.name));
    }

    if connector_id == "google_ai_studio" {
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={key}"
        );
        let body = serde_json::json!({
            "contents": [{ "parts": [{ "text": prompt }] }]
        });
        let resp = http().post(&url).json(&body).send().await.map_err(|e| e.to_string())?;
        let status = resp.status();
        let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(format!("Google AI Studio ({status}): {}", val["error"]["message"].as_str().unwrap_or("erro")));
        }
        return val["candidates"][0]["content"]["parts"][0]["text"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "Resposta vazia do Google AI Studio".to_owned());
    }

    let endpoint = match connector_id {
        "openrouter" => "https://openrouter.ai/api/v1/chat/completions",
        "groq" => "https://api.groq.com/openai/v1/chat/completions",
        "cerebras" => "https://api.cerebras.ai/v1/chat/completions",
        "mistral" => "https://api.mistral.ai/v1/chat/completions",
        _ => return Err(format!("Endpoint não suportado para {connector_id}")),
    };

    let mut req = http()
        .post(endpoint)
        .bearer_auth(&key)
        .json(&serde_json::json!({
            "model": model,
            "messages": [{ "role": "user", "content": prompt }],
            "temperature": 0.7
        }));

    if connector_id == "openrouter" {
        req = req
            .header("HTTP-Referer", "https://darkhub.local")
            .header("X-Title", "Dark Hub");
    }

    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        let msg = val["error"]["message"].as_str().unwrap_or("erro na API");
        return Err(format!("{} ({status}): {msg}", def.name));
    }
    val["choices"][0]["message"]["content"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("Resposta vazia de {}", def.name))
}

/// Synthesizes audio using an external TTS connector and generates approximate word timings
/// from the resulting audio duration so karaoke captions continue working seamlessly.
pub async fn synthesize_tts(
    app: &AppHandle,
    connector_id: &str,
    voice_override: &str,
    text: &str,
    out: &Path,
) -> Result<Vec<Word>, String> {
    let def = find(connector_id).ok_or_else(|| format!("Conector TTS desconhecido: {connector_id}"))?;
    let key = get_key(app, def)?;
    let raw_voice = voice_override.trim();
    if raw_voice.is_empty() {
        return Err(format!("Nenhum modelo/voz selecionado para {}. Escolha em Configuração → Conectores.", def.name));
    }
    let voice = raw_voice.split_whitespace().next().unwrap_or(raw_voice);

    let bytes = match connector_id {
        "gemini_tts" => {
            let (tts_model, tts_voice) = match voice.split_once(':') {
                Some((m, v)) if !m.is_empty() && !v.is_empty() => (m, v),
                _ => (voice, "Kore"),
            };
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{tts_model}:generateContent?key={key}"
            );
            let resp = http()
                .post(&url)
                .json(&serde_json::json!({
                    "contents": [{ "parts": [{ "text": text }] }],
                    "generationConfig": {
                        "responseModalities": ["AUDIO"],
                        "speechConfig": {
                            "voiceConfig": {
                                "prebuiltVoiceConfig": { "voiceName": tts_voice }
                            }
                        }
                    }
                }))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            let status = resp.status();
            let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
            if !status.is_success() {
                return Err(format!("Gemini TTS ({status}): {}", val["error"]["message"].as_str().unwrap_or("erro")));
            }
            let inline = &val["candidates"][0]["content"]["parts"][0]["inlineData"];
            let b64 = inline["data"].as_str().ok_or("Gemini TTS não retornou áudio")?;
            let mime = inline["mimeType"].as_str().unwrap_or("audio/L16;codec=pcm;rate=24000");
            use base64::Engine;
            let raw = base64::engine::general_purpose::STANDARD
                .decode(b64)
                .map_err(|e| format!("base64 Gemini TTS inválido: {e}"))?;
            if mime.contains("L16") || mime.contains("pcm") {
                let pcm_path = out.with_extension("pcm");
                std::fs::write(&pcm_path, &raw).map_err(|e| e.to_string())?;
                let ffmpeg = crate::tools::resolve("ffmpeg").ok_or("ffmpeg não encontrado para converter áudio Gemini TTS")?;
                let conv = crate::tools::command(&ffmpeg)
                    .args([
                        "-hide_banner", "-loglevel", "error", "-y",
                        "-f", "s16le", "-ar", "24000", "-ac", "1",
                        "-i", &pcm_path.to_string_lossy(),
                        "-c:a", "libmp3lame", "-b:a", "160k",
                        &out.to_string_lossy(),
                    ])
                    .output()
                    .await
                    .map_err(|e| e.to_string())?;
                let _ = std::fs::remove_file(&pcm_path);
                if !conv.status.success() {
                    return Err(format!("ffmpeg falhou ao converter Gemini TTS: {}", String::from_utf8_lossy(&conv.stderr)));
                }
                let dur = render::duration(out).await.unwrap_or(5.0).max(0.2);
                return Ok(approx_words(text, dur));
            }
            raw.into()
        }
        "elevenlabs" => {
            let url = format!("https://api.elevenlabs.io/v1/text-to-speech/{voice}");
            let resp = http()
                .post(&url)
                .header("xi-api-key", &key)
                .header("accept", "audio/mpeg")
                .json(&serde_json::json!({
                    "text": text,
                    "model_id": "eleven_multilingual_v2"
                }))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("ElevenLabs erro {}: {}", resp.status(), resp.text().await.unwrap_or_default()));
            }
            resp.bytes().await.map_err(|e| e.to_string())?
        }
        "openai_tts" => {
            let resp = http()
                .post("https://api.openai.com/v1/audio/speech")
                .bearer_auth(&key)
                .json(&serde_json::json!({
                    "model": "gpt-4o-mini-tts",
                    "voice": voice,
                    "input": text,
                    "response_format": "mp3"
                }))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("OpenAI TTS erro {}: {}", resp.status(), resp.text().await.unwrap_or_default()));
            }
            resp.bytes().await.map_err(|e| e.to_string())?
        }
        "fish_audio" => {
            let mut body = serde_json::json!({ "text": text, "format": "mp3" });
            if voice != "default" {
                body["reference_id"] = serde_json::json!(voice);
            }
            let resp = http()
                .post("https://api.fish.audio/v1/tts")
                .bearer_auth(&key)
                .json(&body)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("Fish Audio erro {}: {}", resp.status(), resp.text().await.unwrap_or_default()));
            }
            resp.bytes().await.map_err(|e| e.to_string())?
        }
        "cartesia" => {
            let resp = http()
                .post("https://api.cartesia.ai/tts/bytes")
                .header("X-API-Key", &key)
                .header("Cartesia-Version", "2024-06-10")
                .json(&serde_json::json!({
                    "model_id": "sonic-multilingual",
                    "transcript": text,
                    "voice": { "mode": "id", "id": voice },
                    "output_format": { "container": "mp3", "bit_rate": 128000, "sample_rate": 44100 }
                }))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("Cartesia erro {}: {}", resp.status(), resp.text().await.unwrap_or_default()));
            }
            resp.bytes().await.map_err(|e| e.to_string())?
        }
        "playht" => {
            let resp = http()
                .post("https://api.play.ht/api/v2/tts/stream")
                .header("Authorization", format!("Bearer {key}"))
                .header("accept", "audio/mpeg")
                .json(&serde_json::json!({
                    "text": text,
                    "voice": voice,
                    "output_format": "mp3"
                }))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("PlayHT erro {}: {}", resp.status(), resp.text().await.unwrap_or_default()));
            }
            resp.bytes().await.map_err(|e| e.to_string())?
        }
        _ => return Err(format!("TTS externo não implementado: {connector_id}")),
    };

    std::fs::write(out, &bytes).map_err(|e| e.to_string())?;
    let dur = render::duration(out).await.unwrap_or(5.0).max(0.2);
    Ok(approx_words(text, dur))
}

fn approx_words(text: &str, total_secs: f64) -> Vec<Word> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return vec![];
    }
    let total_chars: usize = tokens.iter().map(|w| w.chars().count().max(1)).sum();
    let mut cursor = 0.0;
    tokens
        .into_iter()
        .map(|w| {
            let weight = w.chars().count().max(1) as f64 / total_chars as f64;
            let d = (total_secs * weight).max(0.05);
            let start = cursor;
            cursor += d;
            Word { text: w.to_owned(), start, end: cursor.min(total_secs) }
        })
        .collect()
}

/// Generates a visual image using Google AI Studio (Imagen 3) when configured; returns Ok(true) if saved.
/// Other async video providers can fall back cleanly to Stock when unavailable.
pub async fn generate_visual(
    app: &AppHandle,
    connector_id: &str,
    model_override: &str,
    prompt: &str,
    short: bool,
    out: &Path,
) -> Result<bool, String> {
    let Some(def) = find(connector_id) else { return Ok(false); };
    if connector_id == "stock" {
        return Ok(false);
    }
    let key = get_key(app, def)?;
    let model = if model_override.trim().is_empty() { def.default_model } else { model_override.trim() };

    if connector_id == "google_veo" {
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{model}:predict?key={key}"
        );
        let aspect = if short { "9:16" } else { "16:9" };
        let resp = http()
            .post(&url)
            .json(&serde_json::json!({
                "instances": [{ "prompt": prompt }],
                "parameters": { "sampleCount": 1, "aspectRatio": aspect }
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Ok(false);
        }
        let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
        if let Some(b64) = val["predictions"][0]["bytesBase64Encoded"].as_str() {
            use base64::Engine;
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
                std::fs::write(out, bytes).map_err(|e| e.to_string())?;
                return Ok(true);
            }
        }
    }
    Ok(false)
}
