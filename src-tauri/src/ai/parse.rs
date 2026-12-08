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

/// Antigravity CLI (`agy --output-format stream-json`).
pub fn antigravity(line: &str) -> Vec<Event> {
    let Some(v) = json(line) else { return vec![] };
    match v["event"].as_str() {
        Some("init") => s(&v["conversation_id"]).map(Event::Session).into_iter().collect(),
        Some("step_update") => {
            let st = &v["step_update"];
            match st["step_type"].as_str() {
                Some("agent_response") => s(&st["text_delta"]).map(Event::Delta).into_iter().collect(),
                Some("user_input" | "system_message") | None => vec![],
                Some(other) if st["state"] == "DONE" => {
                    let p = &st["tool_info"]["parameters"];
                    let name = s(&p["ToolName"]).or_else(|| s(&st["tool_name"])).unwrap_or_else(|| other.to_owned());
                    let target = s(&p["Path"]).map(|x| format!(" {x}")).unwrap_or_default();
                    vec![Event::Tool(name + &target)]
                }
                _ => vec![],
            }
        }
        Some("result") => {
            let r = &v["result"];
            let mut out: Vec<Event> = s(&r["conversation_id"]).map(Event::Session).into_iter().collect();
            if r["status"] == "SUCCESS" {
                out.extend(s(&r["response"]).map(Event::Final));
            } else {
                out.push(Event::Error(s(&r["error"]).unwrap_or_else(|| "erro do Antigravity".into())));
            }
            out
        }
        _ => vec![],
    }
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
    fn antigravity_events() {
        assert_eq!(antigravity(r#"{"event":"init","conversation_id":"c1","init":{}}"#), vec![Event::Session("c1".into())]);
        let d = r#"{"event":"step_update","step_update":{"conversation_id":"c1","step_index":2,"state":"ACTIVE","step_type":"agent_response","text_delta":"ok"}}"#;
        assert_eq!(antigravity(d), vec![Event::Delta("ok".into())]);
        let t = r#"{"event":"step_update","step_update":{"state":"DONE","step_type":"tool","tool_name":"call_mcp_tool","tool_info":{"parameters":{"ServerName":"darkhub","ToolName":"hub_status"}}}}"#;
        assert_eq!(antigravity(t), vec![Event::Tool("hub_status".into())]);
        let u = r#"{"event":"step_update","step_update":{"state":"DONE","step_type":"user_input"}}"#;
        assert!(antigravity(u).is_empty());
        let ok = r#"{"event":"result","result":{"conversation_id":"c1","status":"SUCCESS","response":"ok\n"}}"#;
        assert_eq!(antigravity(ok), vec![Event::Session("c1".into()), Event::Final("ok\n".into())]);
        let err = r#"{"event":"result","result":{"conversation_id":"","status":"ERROR","response":"","error":"quota"}}"#;
        assert_eq!(antigravity(err), vec![Event::Error("quota".into())]);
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
