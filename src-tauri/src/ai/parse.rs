//! Line parsers for each CLI's JSON / JSONL output.
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "lowercase")]
pub enum Event {
    /// Incremental assistant text.
    Delta(String),
    /// Complete assistant text, used only when no deltas arrived.
    Final(String),
    Session(String),
    /// Tool call by the agent, shown in the chat as an activity line.
    Tool(String),
    Error(String),
}

fn json(line: &str) -> Option<Value> {
    serde_json::from_str(line.trim()).ok()
}

fn s(v: &Value) -> Option<String> {
    v.as_str().filter(|x| !x.is_empty()).map(str::to_owned)
}

pub fn claude(line: &str) -> Vec<Event> {
    let Some(v) = json(line) else { return vec![] };
    let mut out = vec![];
    match v["type"].as_str() {
        Some("system") => out.extend(s(&v["session_id"]).map(Event::Session)),
        Some("stream_event") => {
            let ev = &v["event"];
            if ev["type"] == "content_block_delta" && ev["delta"]["type"] == "text_delta" {
                out.extend(s(&ev["delta"]["text"]).map(Event::Delta));
            }
            if ev["type"] == "content_block_start" && ev["content_block"]["type"] == "tool_use" {
                out.extend(s(&ev["content_block"]["name"]).map(Event::Tool));
            }
        }
        _ => {
            // Final result line (`type: result`, or untyped in newer builds).
            if let Some(r) = s(&v["result"]) {
                if v["is_error"].as_bool() == Some(true) {
                    out.push(Event::Error(r));
                } else {
                    out.push(Event::Final(r));
                }
            }
            out.extend(s(&v["session_id"]).map(Event::Session));
        }
    }
    out
}

pub fn gemini(line: &str) -> Vec<Event> {
    let Some(v) = json(line) else { return vec![] };
    let mut out = vec![];
    out.extend(s(&v["session_id"]).map(Event::Session));
    match v["type"].as_str() {
        Some("message") if v["role"] == "assistant" => out.extend(s(&v["content"]).map(Event::Delta)),
        Some("tool_use") => out.extend(s(&v["tool_name"]).map(Event::Tool)),
        Some("error") => out.extend(s(&v["message"]).map(Event::Error)),
        Some("result") if v["status"] == "error" => {
            out.push(Event::Error(s(&v["error"]["message"]).unwrap_or_else(|| "erro do Gemini".into())))
        }
        // Non-stream `-o json`: {"response": "...", "error": {...}}
        None => {
            out.extend(s(&v["response"]).map(Event::Final));
            out.extend(s(&v["error"]["message"]).map(Event::Error));
        }
        _ => {}
    }
    out
}

pub fn codex(line: &str) -> Vec<Event> {
    let Some(v) = json(line) else { return vec![] };
    let item = &v["item"];
    match v["type"].as_str() {
        Some("thread.started") => s(&v["thread_id"]).map(Event::Session).into_iter().collect(),
        Some("item.completed") if item["type"] == "agent_message" => s(&item["text"]).map(Event::Delta).into_iter().collect(),
        Some("item.started") if item["type"] == "mcp_tool_call" || item["type"] == "command_execution" => {
            s(&item["tool"]).or_else(|| s(&item["command"])).map(Event::Tool).into_iter().collect()
        }
        Some("turn.failed") | Some("error") => {
            vec![Event::Error(s(&v["error"]["message"]).or_else(|| s(&v["message"])).unwrap_or_else(|| "erro do Codex".into()))]
        }
        _ => vec![],
    }
}

/// Parses the first JSON object/array in `text`, tolerating code fences and chatter.
pub fn extract_json<T: DeserializeOwned>(text: &str) -> Result<T, String> {
    let start = text.find(['{', '[']).ok_or("nenhum JSON na resposta")?;
    let end = text.rfind(['}', ']']).filter(|&e| e > start).ok_or("JSON incompleto")?;
    serde_json::from_str(&text[start..=end]).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_stream_and_result() {
        let delta = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ok"}},"session_id":"abc"}"#;
        assert_eq!(claude(delta), vec![Event::Delta("ok".into())]);
        let result = r#"{"type":"result","is_error":false,"result":"ok","session_id":"abc"}"#;
        assert_eq!(claude(result), vec![Event::Final("ok".into()), Event::Session("abc".into())]);
        let err = r#"{"type":"result","is_error":true,"result":"limit","session_id":"abc"}"#;
        assert_eq!(claude(err)[0], Event::Error("limit".into()));
        assert!(claude("not json").is_empty());
    }

    #[test]
    fn gemini_stream_and_plain_json() {
        assert_eq!(gemini(r#"{"type":"init","session_id":"s1"}"#), vec![Event::Session("s1".into())]);
        let msg = r#"{"type":"message","role":"assistant","content":"oi","delta":true}"#;
        assert_eq!(gemini(msg), vec![Event::Delta("oi".into())]);
        assert!(gemini(r#"{"type":"message","role":"user","content":"x"}"#).is_empty());
        assert_eq!(gemini(r#"{"response":"pronto"}"#), vec![Event::Final("pronto".into())]);
    }

    #[test]
    fn codex_events() {
        assert_eq!(codex(r#"{"type":"thread.started","thread_id":"t1"}"#), vec![Event::Session("t1".into())]);
        let msg = r#"{"type":"item.completed","item":{"id":"i","type":"agent_message","text":"feito"}}"#;
        assert_eq!(codex(msg), vec![Event::Delta("feito".into())]);
        assert_eq!(codex(r#"{"type":"turn.failed","error":{"message":"quota"}}"#), vec![Event::Error("quota".into())]);
    }

    #[test]
    fn extract_json_tolerates_fences() {
        #[derive(serde::Deserialize)]
        struct T {
            a: i32,
        }
        let t: T = extract_json("Aqui:\n```json\n{\"a\": 3}\n```").unwrap();
        assert_eq!(t.a, 3);
        assert!(extract_json::<T>("sem json").is_err());
    }
}
