//! Free stock photos (Pexels API key, free tier: 200 requests/hour).
use crate::google::HTTP;
use std::path::Path;

/// Up to `n` photo URLs for `query`, sized for 1080p frames.
pub async fn search(key: &str, query: &str, portrait: bool, n: usize) -> Result<Vec<String>, String> {
    let res = HTTP
        .get("https://api.pexels.com/v1/search")
        .header("Authorization", key)
        .query(&[("query", query), ("per_page", &n.clamp(1, 40).to_string()), ("orientation", if portrait { "portrait" } else { "landscape" })])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("Pexels respondeu {} (verifique a chave em Config)", res.status()));
    }
    let v: serde_json::Value = res.json().await.map_err(|e| e.to_string())?;
    Ok(v["photos"]
        .as_array()
        .map(|a| a.iter().filter_map(|p| p["src"]["large2x"].as_str().map(str::to_owned)).collect())
        .unwrap_or_default())
}

pub async fn download(url: &str, out: &Path) -> Result<(), String> {
    let bytes = HTTP.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?.bytes().await.map_err(|e| e.to_string())?;
    tokio::fs::write(out, bytes).await.map_err(|e| e.to_string())
}
