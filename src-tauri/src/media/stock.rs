//! Stock stills for scenes. Chain: Pixabay (free key) -> Pexels (key, issuance paused) -> Wikimedia Commons (no key).
use super::pexels;
use crate::google::HTTP;
use serde_json::Value;

pub struct Photo {
    pub url: String,
    /// Attribution required by the license; `None` when the license needs none.
    pub credit: Option<String>,
}

pub struct Keys {
    pub pixabay: Option<String>,
    pub pexels: Option<String>,
}

pub async fn search(keys: &Keys, query: &str, portrait: bool, n: usize) -> Result<Vec<Photo>, String> {
    if let Some(k) = &keys.pixabay {
        // A provider hiccup must not sink the video: fall through to the next source.
        if let Ok(found) = pixabay(k, query, portrait, n).await {
            if !found.is_empty() {
                return Ok(found);
            }
        }
    }
    if let Some(k) = &keys.pexels {
        if let Ok(found) = pexels::search(k, query, portrait, n).await {
            if !found.is_empty() {
                return Ok(found.into_iter().map(|url| Photo { url, credit: None }).collect());
            }
        }
    }
    wikimedia(query, portrait, n).await
}

async fn pixabay(key: &str, query: &str, portrait: bool, n: usize) -> Result<Vec<Photo>, String> {
    let q: String = query.chars().take(100).collect(); // API limit
    let res = HTTP
        .get("https://pixabay.com/api/")
        .query(&[
            ("key", key), ("q", q.as_str()), ("image_type", "photo"), ("safesearch", "true"),
            ("orientation", if portrait { "vertical" } else { "horizontal" }), ("per_page", &n.clamp(3, 50).to_string()),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("Pixabay respondeu {} (verifique a chave em Config)", res.status()));
    }
    let v: Value = res.json().await.map_err(|e| e.to_string())?;
    Ok(v["hits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| h["largeImageURL"].as_str().map(|u| Photo { url: u.to_owned(), credit: None }))
        .collect())
}

/// Only licenses that allow commercial use and edits without share-alike: public domain, CC0, CC BY.
fn usable(license: &str) -> bool {
    let l = license.to_lowercase();
    (l.contains("public domain") || l.starts_with("pd") || l.contains("cc0") || l.starts_with("cc by"))
        && !["-sa", "-nc", "-nd", "sharealike", "noncommercial", "noderiv"].iter().any(|x| l.contains(x))
}

fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for ch in html.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub async fn wikimedia(query: &str, portrait: bool, n: usize) -> Result<Vec<Photo>, String> {
    let res = HTTP
        .get("https://commons.wikimedia.org/w/api.php")
        .query(&[
            ("action", "query"), ("format", "json"), ("generator", "search"), ("gsrnamespace", "6"),
            ("gsrsearch", &format!("filetype:bitmap {query}")), ("gsrlimit", &(n * 4).clamp(10, 50).to_string()),
            ("prop", "imageinfo"), ("iiprop", "url|size|extmetadata"), ("iiextmetadatafilter", "Artist|LicenseShortName"),
            ("iiurlwidth", if portrait { "1080" } else { "1920" }),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let v: Value = res.json().await.map_err(|e| format!("Wikimedia: {e}"))?;
    let mut out = vec![];
    for page in v["query"]["pages"].as_object().into_iter().flat_map(|m| m.values()) {
        let info = &page["imageinfo"][0];
        let (w, h) = (info["width"].as_f64().unwrap_or(0.0), info["height"].as_f64().unwrap_or(0.0));
        let license = info["extmetadata"]["LicenseShortName"]["value"].as_str().unwrap_or_default();
        let shape_ok = if portrait { h >= w * 0.9 } else { w >= h * 1.2 };
        let Some(url) = info["thumburl"].as_str() else { continue };
        if !usable(license) || !shape_ok || w.max(h) < 1000.0 {
            continue;
        }
        let needs_credit = license.to_lowercase().starts_with("cc by");
        let artist = strip_tags(info["extmetadata"]["Artist"]["value"].as_str().unwrap_or("autor desconhecido"));
        out.push(Photo { url: url.to_owned(), credit: needs_credit.then(|| format!("{artist} ({license}), via Wikimedia Commons")) });
        if out.len() >= n {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn license_filter_keeps_only_safe_licenses() {
        for ok in ["Public domain", "CC0", "CC BY 4.0", "CC BY 2.0", "PD-US", "PD-USGov-NASA"] {
            assert!(usable(ok), "{ok}");
        }
        for bad in ["CC BY-SA 4.0", "CC BY-NC 2.0", "CC BY-ND 3.0", "GFDL", ""] {
            assert!(!usable(bad), "{bad}");
        }
        assert_eq!(strip_tags("<a href=\"x\">Jane  Doe</a>\n"), "Jane Doe");
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn wikimedia_returns_landscape_photos() {
        let p = wikimedia("ancient ruins", false, 3).await.unwrap();
        assert!(!p.is_empty());
    }
}
