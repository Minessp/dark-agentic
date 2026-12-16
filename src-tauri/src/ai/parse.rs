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
    /// Live model reasoning / thinking trace.
    Thinking(String),
    /// High-level phase status (e.g. "Raciocinando…").
    Status(String),
    /// Tool call started (running).
    Tool(String),
    /// Tool call finished (empty string closes the latest running tool).
    ToolDone(String),
    /// Non-empty stdout activity that didn't map to another event (proves CLI is alive).
    Heartbeat,
    /// Meaningful stderr line from the CLI (retries, warnings, permission notes).
    CliLog(String),
    /// Total context tokens observed on the latest model turn (input + cached).
    Usage(u64),
    /// Model's context window size in tokens when reported by the CLI.
    ContextWindow(u64),
    Error(String),
}

fn json(line: &str) -> Option<Value> {
    serde_json::from_str(line.trim()).ok()
}

fn s(v: &Value) -> Option<String> {
    v.as_str().filter(|x| !x.is_empty()).map(str::to_owned)
}

fn context_tokens(usage: &Value) -> Option<u64> {
    let input = usage["input_tokens"].as_u64().unwrap_or(0);
    let cache_read = usage["cache_read_tokens"]
        .as_u64()
        .or_else(|| usage["cache_read_input_tokens"].as_u64())
        .or_else(|| usage["cached_input_tokens"].as_u64())
        .unwrap_or(0);
    let cache_create = usage["cache_creation_input_tokens"].as_u64().unwrap_or(0);
    let total = input + cache_read + cache_create;
    (total > 0).then_some(total)
}

fn context_window_from(v: &Value) -> Option<u64> {
    for key in ["context_window", "contextWindow", "max_context_tokens", "model_context_window", "context_limit", "max_input_tokens"] {
        if let Some(n) = v[key].as_u64().filter(|&n| n > 0) {
            return Some(n);
        }
    }
    if let Some(map) = v["modelUsage"].as_object() {
        if let Some(max_w) = map.values().filter_map(|m| m["contextWindow"].as_u64().filter(|&n| n > 0)).max() {
            return Some(max_w);
        }
    }
    None
}

fn short_path(p: &str) -> String {
    let base = p.rsplit(['\\', '/']).find(|seg| !seg.is_empty()).unwrap_or(p);
    base.chars().take(60).collect()
}

/// Extracts a concise, human-useful argument summary from a tool parameter object.
fn tool_detail(params: &Value) -> Option<String> {
    let obj = params.as_object()?;
    for key in ["toolSummary", "focus", "niche", "title", "topic", "query", "Query", "CommandLine", "command", "name", "status"] {
        if let Some(val) = obj.get(key).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty()) {
            let short: String = val.chars().take(60).collect();
            return Some(short);
        }
    }
    for key in ["Path", "path", "TargetFile", "file_path", "DirectoryPath"] {
        if let Some(val) = obj.get(key).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty()) {
            return Some(short_path(val));
        }
    }
    None
}

fn format_tool_call(name: String, detail: Option<String>) -> String {
    match detail {
        Some(d) => format!("{name} {d}"),
        None => name,
    }
}

pub fn claude(line: &str) -> Vec<Event> {
    let Some(v) = json(line) else { return vec![] };
    let mut out = vec![];
    match v["type"].as_str() {
        Some("system") => out.extend(s(&v["session_id"]).map(Event::Session)),
        Some("stream_event") => {
            let ev = &v["event"];
            match ev["type"].as_str() {
                Some("content_block_start") => match ev["content_block"]["type"].as_str() {
                    Some("thinking") => out.push(Event::Status("Raciocinando…".into())),
                    Some("tool_use") => {
                        if let Some(name) = s(&ev["content_block"]["name"]) {
                            out.push(Event::Tool(name));
                        }
                    }
                    _ => {}
                },
                Some("content_block_delta") => match ev["delta"]["type"].as_str() {
                    Some("text_delta") => out.extend(s(&ev["delta"]["text"]).map(Event::Delta)),
                    Some("thinking_delta") => out.extend(s(&ev["delta"]["thinking"]).map(Event::Thinking)),
                    _ => {}
                },
                _ => {}
            }
        }
        Some("assistant") => {
            if let Some(tok) = context_tokens(&v["message"]["usage"]) {
                out.push(Event::Usage(tok));
            }
            // Full assistant message snapshots carry tool_use inputs (e.g. niche, path).
            if let Some(blocks) = v["message"]["content"].as_array() {
                for b in blocks {
                    if b["type"] == "tool_use" {
                        if let Some(name) = s(&b["name"]) {
                            out.push(Event::Tool(format_tool_call(name, tool_detail(&b["input"]))));
                        }
                    }
                }
            }
        }
        Some("user") => {
            // Tool results arrive as user turns in Claude's stream-json.
            if v["message"]["content"].as_array().is_some_and(|a| a.iter().any(|b| b["type"] == "tool_result")) {
                out.push(Event::ToolDone(String::new()));
            }
        }
        _ => {
            // Final result line (`type: result`, or untyped in newer builds).
            if let Some(tok) = context_tokens(&v["usage"]) {
                out.push(Event::Usage(tok));
            }
            if let Some(win) = context_window_from(&v).or_else(|| context_window_from(&v["usage"])) {
                out.push(Event::ContextWindow(win));
            }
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
            let step_type = st["step_type"].as_str();
            let state = st["state"].as_str().unwrap_or_default();
            match step_type {
                Some("agent_response") => {
                    let mut out = vec![];
                    if let Some(th) = s(&st["thought_delta"]).or_else(|| s(&st["thinking_delta"])) {
                        out.push(Event::Thinking(th));
                    }
                    if let Some(d) = s(&st["text_delta"]) {
                        out.push(Event::Delta(d));
                    }
                    if let Some(tok) = context_tokens(&st["usage"]) {
                        out.push(Event::Usage(tok));
                    }
                    if let Some(win) = context_window_from(&st["usage"]).or_else(|| context_window_from(st)) {
                        out.push(Event::ContextWindow(win));
                    }
                    out
                }
                Some("thought" | "thinking" | "reasoning" | "planner_response") => {
                    if let Some(th) = s(&st["thought_delta"])
                        .or_else(|| s(&st["thinking_delta"]))
                        .or_else(|| s(&st["text_delta"]))
                        .or_else(|| s(&st["thought"]))
                        .or_else(|| s(&st["summary"]))
                    {
                        vec![Event::Thinking(th)]
                    } else if matches!(state, "ACTIVE" | "RUNNING" | "IN_PROGRESS") {
                        vec![Event::Status("Raciocinando…".into())]
                    } else {
                        vec![]
                    }
                }
                Some("user_input" | "system_message") | None => vec![],
                Some(_) if matches!(state, "WAITING" | "BLOCKED" | "PENDING_APPROVAL") => {
                    vec![Event::Status("Aguardando permissão ou resposta do CLI…".into())]
                }
                Some(other) if matches!(state, "ACTIVE" | "RUNNING" | "IN_PROGRESS" | "DONE" | "COMPLETED") => {
                    let p = &st["tool_info"]["parameters"];
                    let explicit_tool = s(&p["ToolName"]).or_else(|| s(&st["tool_name"]));
                    if explicit_tool.as_deref() == Some("update_focus") {
                        return s(&p["focus"]).map(Event::Status).into_iter().collect();
                    }
                    let done = matches!(state, "DONE" | "COMPLETED");
                    if !done && explicit_tool.is_none() {
                        return vec![];
                    }
                    let name = explicit_tool.unwrap_or_else(|| other.to_owned());
                    let label = format_tool_call(name, tool_detail(p));
                    if done {
                        vec![Event::ToolDone(label)]
                    } else {
                        vec![Event::Tool(label)]
                    }
                }
                _ => vec![],
            }
        }
        Some("result") => {
            let r = &v["result"];
            let mut out: Vec<Event> = s(&r["conversation_id"]).map(Event::Session).into_iter().collect();
            if let Some(tok) = context_tokens(&r["usage"]) {
                out.push(Event::Usage(tok));
            }
            if let Some(win) = context_window_from(&r["usage"]).or_else(|| context_window_from(r)) {
                out.push(Event::ContextWindow(win));
            }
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
        Some("item.started") if item["type"] == "reasoning" => vec![Event::Status("Raciocinando…".into())],
        Some("item.completed") if item["type"] == "reasoning" => s(&item["text"])
            .or_else(|| s(&item["summary"]))
            .map(Event::Thinking)
            .into_iter()
            .collect(),
        Some("item.completed") if item["type"] == "agent_message" => s(&item["text"]).map(Event::Delta).into_iter().collect(),
        Some("item.started") if item["type"] == "mcp_tool_call" || item["type"] == "command_execution" => s(&item["tool"])
            .or_else(|| s(&item["command"]))
            .map(|name| Event::Tool(format_tool_call(name, tool_detail(&item["arguments"]))))
            .into_iter()
            .collect(),
        Some("item.completed") if item["type"] == "mcp_tool_call" || item["type"] == "command_execution" => s(&item["tool"])
            .or_else(|| s(&item["command"]))
            .map(|name| Event::ToolDone(format_tool_call(name, tool_detail(&item["arguments"]))))
            .into_iter()
            .collect(),
        Some("turn.completed") => {
            let mut out = vec![];
            if let Some(tok) = context_tokens(&v["usage"]) {
                out.push(Event::Usage(tok));
            }
            if let Some(win) = context_window_from(&v["usage"]).or_else(|| context_window_from(&v)) {
                out.push(Event::ContextWindow(win));
            }
            out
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
        let thinking = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"avaliando nicho"}}}"#;
        assert_eq!(claude(thinking), vec![Event::Thinking("avaliando nicho".into())]);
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
        let th = r#"{"event":"step_update","step_update":{"state":"ACTIVE","step_type":"thought","thought_delta":"verificando canais"}}"#;
        assert_eq!(antigravity(th), vec![Event::Thinking("verificando canais".into())]);
        let d = r#"{"event":"step_update","step_update":{"conversation_id":"c1","step_index":2,"state":"ACTIVE","step_type":"agent_response","text_delta":"ok"}}"#;
        assert_eq!(antigravity(d), vec![Event::Delta("ok".into())]);
        let t_active = r#"{"event":"step_update","step_update":{"state":"ACTIVE","step_type":"tool","tool_name":"call_mcp_tool","tool_info":{"parameters":{"ServerName":"darkhub","ToolName":"hunt_ideas","niche":"misterios"}}}}"#;
        assert_eq!(antigravity(t_active), vec![Event::Tool("hunt_ideas misterios".into())]);
        let t = r#"{"event":"step_update","step_update":{"state":"DONE","step_type":"tool","tool_name":"call_mcp_tool","tool_info":{"parameters":{"ServerName":"darkhub","ToolName":"hub_status"}}}}"#;
        assert_eq!(antigravity(t), vec![Event::ToolDone("hub_status".into())]);
        let cmd = r#"{"event":"step_update","step_update":{"state":"ACTIVE","step_type":"tool","tool_name":"run_command","tool_info":{"parameters":{"toolSummary":"Render watermark preview","CommandLine":"python render.py"}}}}"#;
        assert_eq!(antigravity(cmd), vec![Event::Tool("run_command Render watermark preview".into())]);
        let focus = r#"{"event":"step_update","step_update":{"state":"ACTIVE","step_type":"tool","tool_name":"update_focus","tool_info":{"parameters":{"focus":"Gerando nova marca d'água"}}}}"#;
        assert_eq!(antigravity(focus), vec![Event::Status("Gerando nova marca d'água".into())]);
        let file = r#"{"event":"step_update","step_update":{"state":"DONE","step_type":"tool","tool_name":"read_file","tool_info":{"parameters":{"Path":"C:\\Users\\User\\Downloads\\watermark-150x150.png"}}}}"#;
        assert_eq!(antigravity(file), vec![Event::ToolDone("read_file watermark-150x150.png".into())]);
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
        let r = r#"{"type":"item.completed","item":{"id":"r1","type":"reasoning","text":"checando ideias"}}"#;
        assert_eq!(codex(r), vec![Event::Thinking("checando ideias".into())]);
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

    #[test]
    fn extracts_context_window_from_cli_events() {
        let cl = r#"{"type":"result","result":"ok","usage":{"input_tokens":5000},"modelUsage":{"claude-opus-4-6":{"contextWindow":1000000}}}"#;
        let evs = claude(cl);
        assert!(evs.contains(&Event::Usage(5000)));
        assert!(evs.contains(&Event::ContextWindow(1_000_000)));

        let ag = r#"{"event":"result","result":{"conversation_id":"c1","status":"SUCCESS","response":"ok","usage":{"input_tokens":2000,"context_window":1048576}}}"#;
        let aevs = antigravity(ag);
        assert!(aevs.contains(&Event::Usage(2000)));
        assert!(aevs.contains(&Event::ContextWindow(1_048_576)));
    }
}
