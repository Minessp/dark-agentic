//! Channel studio: AI identity, visual kit, YouTube connection, branding and credential vault.
use crate::{ai, data_dir, db::Db, google, ideas, media::kit, secrets};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::PathBuf, time::Duration};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Serialize, Deserialize)]
pub struct Identity {
    pub name: String,
    pub handle: String,
    pub description: String,
    pub keywords: Vec<String>,
    pub tagline: String,
    /// Two hex colors: dark base, accent.
    pub colors: [String; 2],
    /// ISO 3166 code, e.g. "BR".
    pub country: String,
    /// BCP-47, e.g. "pt-BR".
    pub language: String,
    /// Background pattern of the visual kit: grid | rings | diagonal | dots | rays.
    #[serde(default)]
    pub motif: String,
    /// One or two letters used by the avatar and watermark.
    #[serde(default)]
    pub monogram: String,
}

#[derive(Deserialize, Clone)]
struct NameOption {
    name: String,
    handle: String,
}

#[derive(Deserialize)]
struct NameList {
    names: Vec<NameOption>,
}

pub(crate) fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// How crowded a name already is on YouTube (0 = nobody relevant uses it).
async fn name_conflicts(name: &str) -> Result<i32, String> {
    let n = norm(name);
    if n.len() < 3 {
        return Err("Nome curto demais".into());
    }
    let chan_url = url::Url::parse_with_params("https://www.youtube.com/results", [("search_query", name), ("sp", "EgIQAg==")]).unwrap().to_string();
    let vid_query = format!("ytsearch15:\"{name}\"");
    let chan_args = [chan_url.as_str(), "-I", "1:15"];
    let vid_args = [vid_query.as_str()];
    let (chans, vids) = futures::join!(ideas::ytdlp(&chan_args), ideas::ytdlp(&vid_args));
    let text = |v: &Value, keys: &[&str]| keys.iter().filter_map(|k| v[*k].as_str()).map(norm).collect::<Vec<_>>();
    let mut score = 0;
    for item in chans? {
        let names = text(&item, &["title", "channel", "uploader"]);
        if names.iter().any(|t| *t == n) {
            score += 5;
        } else if names.iter().any(|t| t.contains(&n)) {
            score += 3;
        }
    }
    for item in vids? {
        if text(&item, &["channel", "uploader"]).iter().any(|t| t.contains(&n)) {
            score += 2;
        } else if text(&item, &["title"]).iter().any(|t| t.contains(&n)) {
            score += 1;
        }
    }
    Ok(score)
}

/// Brainstorms invented names, checks each on YouTube and keeps the least crowded one.
async fn pick_name(app: &AppHandle, channel_id: i64, niche: &str, language: &str) -> Result<NameOption, String> {
    let (provider, model) = ai::choice(app);
    let mut taken: Vec<String> = {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        let mut st = c.prepare("SELECT name FROM channels WHERE id != ?1").map_err(|e| e.to_string())?;
        st.query_map([channel_id], |r| r.get(0)).and_then(|r| r.collect()).map_err(|e| e.to_string())?
    };
    let mut best: Option<(i32, NameOption)> = None;
    for _ in 0..3 {
        let avoid = if taken.is_empty() { String::new() } else { format!("\nJá usados ou rejeitados por já existirem (não repita nem parecidos): {}.\n", taken.join(", ")) };
        let prompt = format!(
            "Você é estrategista de branding para YouTube. Nicho: {niche}. Idioma do público: {language}.\n\
Propose 8 candidatos a nome para um canal dark (faceless). O grande problema é o nome genérico: 'Mistérios Ocultos', 'Segredos do Universo', \
'Fatos Sombrios' ou 'Curiosidades X' já existem em dezenas de canais.\n\n\
Regras:\n\
1. Invente: palavra cunhada, composto inesperado, metáfora, ou termo de outra língua (latim, grego, japonês...) com sentido ligado ao nicho.\n\
2. 1 a 3 palavras, até 22 caracteres, fácil de pronunciar, escrever e lembrar.\n\
3. PROIBIDO como palavra principal: mistério(s), segredo(s), curiosidade(s), fatos, oculto(s), sombrio, dark, universo, mundo, verdade, incrível, \
insólito, história(s), documentário, enigma e equivalentes em inglês (mystery, secrets, facts, hidden, dark, world, truth, stories).\n\
4. Nada de marcas, pessoas ou canais conhecidos.\n\
5. Misture ao menos 3 estilos diferentes entre os candidatos.\n\
6. handle: sem @, minúsculas, sem acento, letras e números, até 20 caracteres.\n\n\
Parta de objetos, práticas e expressões reconhecíveis por quem vive o nicho. Descarte variações da mesma raiz. Ordene por distinção, sonoridade e vínculo com o tema.{avoid}\n\
Formato JSON: {{\"names\":[{{\"name\":\"\",\"handle\":\"\"}}]}}"
        );
        let list: NameList = ai::run_json(provider, model.as_deref(), &prompt, Duration::from_secs(600), |_| Ok(())).await?;
        let mut seen: std::collections::HashSet<_> = taken.iter().map(|t| norm(t)).collect();
        let cands: Vec<NameOption> = list
            .names
            .into_iter()
            .filter(|c| {
                let key = norm(&c.name);
                key.len() >= 3 && c.name.trim().chars().count() <= 22
                    && c.name.split_whitespace().count() <= 3
                    && (3..=20).contains(&c.handle.len())
                    && c.handle.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                    && seen.insert(key)
            })
            .take(8)
            .collect();
        let mut failed = None;
        for chunk in cands.chunks(4) {
            let scores = futures::future::join_all(chunk.iter().map(|c| name_conflicts(&c.name))).await;
            for (candidate, result) in chunk.iter().zip(scores) {
                match result {
                    Ok(0) => return Ok(candidate.clone()),
                    Ok(score) => {
                        taken.push(candidate.name.clone());
                        if best.as_ref().is_none_or(|(b, _)| score < *b) {
                            best = Some((score, candidate.clone()));
                        }
                    }
                    Err(error) => failed = Some(error),
                }
            }
        }
        if let (None, Some(error)) = (&best, failed) {
            return Err(format!("Não foi possível verificar os nomes no YouTube: {error}"));
        }
    }
    best.map(|(_, c)| c).ok_or_else(|| "A IA não sugeriu nomes utilizáveis".into())
}

pub fn channel_dir(app: &AppHandle, id: i64) -> PathBuf {
    let d = data_dir(app).join("channels").join(id.to_string());
    let _ = std::fs::create_dir_all(&d);
    d
}

fn identity_of(app: &AppHandle, id: i64) -> Result<(String, Value, bool), String> {
    let db = app.state::<Db>();
    let c = db.0.lock().unwrap();
    let (name, identity, yt): (String, String, Option<String>) = c
        .query_row("SELECT name, identity, youtube_channel_id FROM channels WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|e| e.to_string())?;
    Ok((name, serde_json::from_str(&identity).unwrap_or(Value::Null), yt.is_some()))
}

fn prev_identity_key(channel_id: i64) -> String {
    format!("channel_prev_identity:{channel_id}")
}

fn save_previous_snapshot(c: &rusqlite::Connection, channel_id: i64) -> Result<(), String> {
    let (name, identity): (String, String) = c
        .query_row("SELECT name, identity FROM channels WHERE id = ?1", [channel_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?;
    let parsed: Value = serde_json::from_str(&identity).unwrap_or(Value::Null);
    if parsed.get("description").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()) {
        let snap = serde_json::json!({ "name": name, "identity": parsed }).to_string();
        c.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![prev_identity_key(channel_id), snap],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn apply_identity_update(c: &rusqlite::Connection, channel_id: i64, new_identity: &Value, new_name: Option<&str>, connected: bool) -> Result<(), String> {
    let json = serde_json::to_string(new_identity).map_err(|e| e.to_string())?;
    // A connected channel keeps its real YouTube name.
    if connected {
        c.execute("UPDATE channels SET identity = ?1 WHERE id = ?2", rusqlite::params![json, channel_id])
            .map_err(|e| e.to_string())?;
    } else if let Some(n) = new_name.map(str::trim).filter(|s| !s.is_empty()) {
        c.execute("UPDATE channels SET identity = ?1, name = ?2 WHERE id = ?3", rusqlite::params![json, n, channel_id])
            .map_err(|e| e.to_string())?;
    } else {
        c.execute("UPDATE channels SET identity = ?1 WHERE id = ?2", rusqlite::params![json, channel_id])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn validate_identity(id: &mut Identity) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    id.keywords.retain_mut(|term| {
        *term = term.trim().to_owned();
        let key = norm(term);
        !matches!(key.as_str(), "" | "video" | "youtube" | "canal") && seen.insert(key)
    });
    if !(12..=15).contains(&id.keywords.len()) || !(700..=950).contains(&id.description.trim().chars().count())
        || id.tagline.trim().is_empty() {
        return Err("Use 12 a 15 palavras-chave distintas e específicas, descrição de 700 a 950 caracteres e uma frase de marca".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn generate_identity(app: AppHandle, channel_id: i64, niche: String, language: String) -> Result<(), String> {
    let (provider, model) = ai::choice(&app);
    let chosen = pick_name(&app, channel_id, &niche, &language).await?;
    let prompt = format!(
        "Você é estrategista de canais dark (faceless) no YouTube e vai definir a identidade completa de um canal.\n\
Nicho: {niche}\nIdioma do público: {language}\nNome já escolhido (não altere): {name}\nHandle já escolhido (não altere): {handle}\n\n\
Pense antes de escrever: quem é o público exato, qual promessa específica o canal faz, o que o diferencia dos concorrentes do nicho e quais são os 3 pilares de conteúdo.\n\n\
Regras:\n\
- description: 700 a 950 caracteres, sem emojis. Os primeiros 150 caracteres aparecem na busca: coloque ali as palavras que o público realmente digita e a promessa concreta. \
Mostre três perguntas pouco exploradas, uma por pilar, e como o canal vai investigá-las. Não invente frequência, credenciais ou exclusividade. Escreva no idioma do público. \
Proibido clichês como 'bem-vindo ao canal', 'o melhor canal', 'conteúdo incrível' e frases que serviriam para qualquer canal.\n\
- keywords: 12 a 15, no idioma do público, sem repetir: 3 amplas do nicho, 6 de cauda longa (frases que as pessoas buscam), 3 de subnichos específicos. \
Cada expressão deve representar uma intenção de busca distinta ligada aos pilares. Evite permutações, plurais redundantes e termos isolados como 'vídeo', 'youtube', 'canal'.\n\
- tagline: até 6 palavras, específica, que diga o que o canal entrega (não um slogan vazio).\n\
- colors: [base, acento]. Base muito escura (quase preta) com matiz ligado ao clima do nicho; acento vibrante e luminoso com forte contraste sobre a base. Evite o laranja padrão a menos que o nicho peça.\n\
- motif: um entre grid, rings, diagonal, dots, rays, o que combina com o clima do nicho (grid=tecnologia/finanças, rings=espaço/ciência, diagonal=crime/tensão, dots=dados/psicologia, rays=épico/história).\n\
- monogram: 1 ou 2 letras maiúsculas tiradas do nome.\n\
- country: código ISO de 2 letras do público principal. language: código BCP-47.\n\n\
Formato JSON: {{\"name\":\"\",\"handle\":\"\",\"description\":\"\",\"keywords\":[\"\"],\"tagline\":\"\",\"colors\":[\"#000000\",\"#ffffff\"],\"motif\":\"rings\",\"monogram\":\"\",\"country\":\"BR\",\"language\":\"pt-BR\"}}",
        name = chosen.name.trim(),
        handle = chosen.handle.trim().trim_start_matches('@'),
    );
    let mut id = ai::run_json(provider, model.as_deref(), &prompt, Duration::from_secs(600), validate_identity).await?;
    id.name = chosen.name.trim().to_owned();
    id.handle = chosen.handle.trim().trim_start_matches('@').to_owned();
    if id.monogram.trim().is_empty() {
        id.monogram = id.name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
    }
    let (_, _, connected) = identity_of(&app, channel_id)?;
    {
        let db = app.state::<Db>();
        let c = db.0.lock().unwrap();
        save_previous_snapshot(&c, channel_id)?;
        let val = serde_json::to_value(&id).map_err(|e| e.to_string())?;
        apply_identity_update(&c, channel_id, &val, Some(&id.name), connected)?;
    }
    let _ = app.emit("channels", channel_id);
    Ok(())
}

/// Restores the previous identity snapshot (swapping current <-> previous so the user can also redo).
#[tauri::command]
pub fn undo_identity(app: AppHandle, db: State<Db>, channel_id: i64) -> Result<(), String> {
    {
        let c = db.0.lock().unwrap();
        undo_identity_inner(&c, channel_id)?;
    }
    let _ = app.emit("channels", channel_id);
    Ok(())
}

fn undo_identity_inner(c: &rusqlite::Connection, channel_id: i64) -> Result<(), String> {
    let key = prev_identity_key(channel_id);
    let raw = secrets::setting(c, &key).ok_or("Nenhuma versão anterior da identidade para desfazer")?;
    let prev: Value = serde_json::from_str(&raw).map_err(|_| "Snapshot anterior inválido")?;
    let prev_identity = prev.get("identity").cloned().ok_or("Snapshot anterior incompleto")?;
    let prev_name = prev.get("name").and_then(Value::as_str).map(str::to_owned);
    let connected: bool = c
        .query_row("SELECT youtube_channel_id IS NOT NULL FROM channels WHERE id = ?1", [channel_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    save_previous_snapshot(c, channel_id)?;
    apply_identity_update(c, channel_id, &prev_identity, prev_name.as_deref(), connected)?;
    Ok(())
}

/// Saves manual edits to a channel's identity (keeping a snapshot of the prior identity for undo).
#[tauri::command]
pub fn save_identity(app: AppHandle, db: State<Db>, channel_id: i64, identity: Value) -> Result<(), String> {
    {
        let c = db.0.lock().unwrap();
        save_identity_inner(&c, channel_id, identity)?;
    }
    let _ = app.emit("channels", channel_id);
    Ok(())
}

fn save_identity_inner(c: &rusqlite::Connection, channel_id: i64, identity: Value) -> Result<(), String> {
    if !identity.is_object() {
        return Err("Identidade inválida".into());
    }
    let connected: bool = c
        .query_row("SELECT youtube_channel_id IS NOT NULL FROM channels WHERE id = ?1", [channel_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    save_previous_snapshot(c, channel_id)?;
    let new_name = identity.get("name").and_then(Value::as_str);
    apply_identity_update(c, channel_id, &identity, new_name, connected)?;
    Ok(())
}

#[tauri::command]
pub async fn generate_kit(app: AppHandle, channel_id: i64) -> Result<(), String> {
    let (name, identity, _) = identity_of(&app, channel_id)?;
    let dir = channel_dir(&app, channel_id);
    let s = |k: &str| identity[k].as_str().unwrap_or_default().to_owned();
    let a = identity["colors"][0].as_str().unwrap_or("#15121f").to_owned();
    let b = identity["colors"][1].as_str().unwrap_or("#e8743b").to_owned();
    let tagline = s("tagline");
    let motif = s("motif");
    let monogram = {
        let m = s("monogram");
        if m.trim().is_empty() { name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>() } else { m }
    };
    tauri::async_runtime::spawn_blocking(move || {
        kit::banner(&name, &tagline, &a, &b, &motif, &dir.join("banner.png"))?;
        kit::avatar(&monogram, &a, &b, &motif, &dir.join("avatar.png"))?;
        kit::watermark(&monogram, &a, &b, &dir.join("watermark.png"))
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("channels", channel_id);
    Ok(())
}

#[tauri::command]
pub async fn connect_channel(app: AppHandle, channel_id: i64) -> Result<(), String> {
    google::connect(&app, channel_id).await?;
    let _ = app.emit("channels", channel_id);
    let _ = app.emit("dashboard", channel_id);
    Ok(())
}

#[tauri::command]
pub async fn apply_branding(app: AppHandle, channel_id: i64) -> Result<(), String> {
    let (_, identity, connected) = identity_of(&app, channel_id)?;
    if !connected {
        return Err("Conecte o canal ao YouTube primeiro".into());
    }
    let banner = channel_dir(&app, channel_id).join("banner.png");
    if !banner.exists() {
        return Err("Gere o kit visual primeiro".into());
    }
    google::apply_branding(&app, channel_id, &banner, &identity).await?;
    let _ = app.emit("channels", channel_id);
    Ok(())
}

/// Vault entries are a JSON object chosen by the UI (email, password, recovery, 2FA codes, notes).
#[tauri::command]
pub fn get_vault(db: State<Db>, channel_id: i64) -> Result<String, String> {
    Ok(secrets::get(&db.0.lock().unwrap(), &format!("vault:{channel_id}"))?.unwrap_or_else(|| "{}".into()))
}

#[tauri::command]
pub fn save_vault(app: AppHandle, db: State<Db>, channel_id: i64, data: String) -> Result<(), String> {
    serde_json::from_str::<Value>(&data).map_err(|e| format!("cofre inválido: {e}"))?;
    secrets::set(&db.0.lock().unwrap(), &format!("vault:{channel_id}"), &data)?;
    let _ = app.emit("vault", channel_id);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn identity_requires_distinct_keywords() {
        let mut id: super::Identity = serde_json::from_value(serde_json::json!({
            "name":"Teste", "handle":"teste", "description":"a".repeat(700),
            "tagline":"Órbitas", "colors":["#000000","#ffffff"], "country":"BR",
            "language":"pt-BR", "keywords": []
        })).unwrap();
        id.keywords = (1..=11).map(|n| format!("órbita {n}")).collect();
        id.keywords.extend(["Orbita 1".into(), "YouTube".into()]);
        assert!(super::validate_identity(&mut id).is_err());
        id.keywords.push("rotação de Vênus".into());
        assert!(super::validate_identity(&mut id).is_ok());
    }
    use super::*;

    #[test]
    fn identity_save_and_undo_roundtrip() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute("INSERT INTO channels (id, name, identity) VALUES (1, 'Além do Visível', ?1)", [
            r#"{"name":"Além do Visível","handle":"alemdovisivel","description":"Desc A","keywords":["ciência"]}"#,
        ])
        .unwrap();

        save_identity_inner(
            &c,
            1,
            serde_json::json!({"name":"Escala Infinita","handle":"escalainfinita","description":"Desc B","keywords":["universo"]}),
        )
        .unwrap();
        let after_save: (String, String) = c.query_row("SELECT name, identity FROM channels WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(after_save.0, "Escala Infinita");
        assert!(after_save.1.contains("escalainfinita"));

        undo_identity_inner(&c, 1).unwrap();
        let after_undo: (String, String) = c.query_row("SELECT name, identity FROM channels WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(after_undo.0, "Além do Visível");
        assert!(after_undo.1.contains("alemdovisivel"));
    }
}
