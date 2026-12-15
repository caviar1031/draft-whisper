use dw_core::DraftWhisperEngine;
use serde_json::{json, Value};

use crate::protocol::{negotiate_protocol_version, JsonRpcResponse, SERVER_NAME, SERVER_VERSION};
use crate::{resources, tools};

const SERVER_INSTRUCTIONS: &str = "\
DraftWhisper is a local AI voiceover workbench (available via `draft-whisper` CLI and `draft-whisper mcp` stdio MCP). All TTS API keys, providers (MiMo, Fish Audio, custom OpenAI-compatible), voice-design presets, voice-clone samples, and 5-version audio histories are managed inside DraftWhisper.

Standard workflow for AI Agents:
1. Never ask the user for raw API keys or write ad-hoc Python TTS scripts. Call `list_api_configs` and `list_voice_resources` first to inspect available providers, enabled modes, models, and voices.
2. Call `create_project` (or `list_projects` / `get_project`) to prepare a project for the video/script.
3. Call `configure_project` if you need to select a specific `apiConfigId`, `mode` (basic / voice-design / voice-clone), `voice`, preset, clone sample, or `performancePrompt`.
4. Call `import_script` with one concise spoken take per non-empty line (or use `add_sentence` / `update_sentence` / `delete_sentence` / `reorder_sentences`). For MiMo basic mode, you can set per-sentence director instructions via `styleInstruction` in `update_sentence`.
5. Call `generate_audio` (and `retry_failed` if needed). Use the returned absolute `audioPath` values directly in downstream video editing pipelines.
6. Users can also open the DraftWhisper desktop app at any time to audition, tweak individual lines, or switch among the last 5 audio versions (`get_audio_versions` / `switch_audio_version`).";

pub struct McpServer {
    engine: DraftWhisperEngine,
}

impl McpServer {
    pub fn new(engine: DraftWhisperEngine) -> Self {
        Self { engine }
    }

    pub async fn handle_message(&self, raw: &str) -> Option<Value> {
        let value: Value = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(err) => {
                let resp = JsonRpcResponse::err(Value::Null, -32700, format!("Parse error: {err}"));
                return serde_json::to_value(resp).ok();
            }
        };

        let Some(obj) = value.as_object() else {
            let resp =
                JsonRpcResponse::err(Value::Null, -32600, "Invalid Request: expected JSON object");
            return serde_json::to_value(resp).ok();
        };

        let id_field = obj.get("id");

        match obj.get("jsonrpc").and_then(Value::as_str) {
            Some("2.0") => {}
            Some(other) => {
                let id = id_field.cloned().unwrap_or(Value::Null);
                let resp = JsonRpcResponse::err(
                    id,
                    -32600,
                    format!("Unsupported JSON-RPC version: {other}"),
                );
                return serde_json::to_value(resp).ok();
            }
            None => {
                let id = id_field.cloned().unwrap_or(Value::Null);
                let resp =
                    JsonRpcResponse::err(id, -32600, "Invalid Request: missing `jsonrpc: \"2.0\"`");
                return serde_json::to_value(resp).ok();
            }
        }

        // JSON-RPC notifications omit the `id` property altogether.
        let id_val = id_field?;
        if id_val.is_null() {
            let resp = JsonRpcResponse::err(
                Value::Null,
                -32600,
                "Invalid Request: `id` must not be null",
            );
            return serde_json::to_value(resp).ok();
        }
        let id = id_val.clone();

        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            let resp = JsonRpcResponse::err(id, -32600, "Invalid Request: missing `method`");
            return serde_json::to_value(resp).ok();
        };
        let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

        let response = match method {
            "initialize" => {
                let requested = params.get("protocolVersion").and_then(Value::as_str);
                let negotiated = negotiate_protocol_version(requested);
                JsonRpcResponse::ok(
                    id,
                    json!({
                        "protocolVersion": negotiated,
                        "capabilities": {
                            "tools": { "listChanged": false },
                            "resources": { "subscribe": false, "listChanged": false },
                            "prompts": { "listChanged": false }
                        },
                        "serverInfo": {
                            "name": SERVER_NAME,
                            "version": SERVER_VERSION
                        },
                        "instructions": SERVER_INSTRUCTIONS
                    }),
                )
            }
            "prompts/list" => JsonRpcResponse::ok(
                id,
                json!({
                    "prompts": [
                        {
                            "name": "voiceover_workflow",
                            "description": "Step-by-step guide for producing line-by-line video voiceovers with DraftWhisper (including pacing and MiMo director instructions).",
                            "arguments": [
                                {
                                    "name": "project",
                                    "description": "Optional target project name.",
                                    "required": false
                                }
                            ]
                        }
                    ]
                }),
            ),
            "prompts/get" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if name == "voiceover_workflow" {
                    let project_hint = params
                        .get("arguments")
                        .and_then(|a| a.get("project"))
                        .and_then(Value::as_str)
                        .map(|p| format!("Target project: `{p}`.\n\n"))
                        .unwrap_or_default();
                    JsonRpcResponse::ok(
                        id,
                        json!({
                            "description": "DraftWhisper voiceover workflow instructions",
                            "messages": [
                                {
                                    "role": "user",
                                    "content": {
                                        "type": "text",
                                        "text": format!("{project_hint}{SERVER_INSTRUCTIONS}")
                                    }
                                }
                            ]
                        }),
                    )
                } else {
                    JsonRpcResponse::err(id, -32602, format!("Unknown prompt: {name}"))
                }
            }
            "ping" => JsonRpcResponse::ok(id, json!({})),
            "tools/list" => JsonRpcResponse::ok(id, tools::list_tools()),
            "tools/call" => {
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return serde_json::to_value(JsonRpcResponse::err(
                        id,
                        -32602,
                        "Invalid params: missing tool `name`",
                    ))
                    .ok();
                };
                if !tools::is_known_tool(name) {
                    return serde_json::to_value(JsonRpcResponse::err(
                        id,
                        -32602,
                        format!("Unknown tool: {name}"),
                    ))
                    .ok();
                }
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let result = tools::call_tool(&self.engine, name, &args).await;
                JsonRpcResponse::ok(id, result)
            }
            "resources/list" => match resources::list_resources(&self.engine) {
                Ok(result) => JsonRpcResponse::ok(id, result),
                Err(err) => JsonRpcResponse::err(id, -32603, err),
            },
            "resources/templates/list" => {
                JsonRpcResponse::ok(id, resources::list_resource_templates())
            }
            "resources/read" => {
                let uri = params
                    .get("uri")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                match resources::read_resource(&self.engine, uri) {
                    Ok(result) => JsonRpcResponse::ok(id, result),
                    Err(err) => JsonRpcResponse::err(id, -32002, err),
                }
            }
            other => JsonRpcResponse::err(id, -32601, format!("Method not found: {other}")),
        };

        serde_json::to_value(response).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dw_core::models::{
        ApiConfig, ApiVoice, CapabilityMapping, CapabilityMappings, ProviderId, Settings,
    };
    use dw_core::StoragePaths;
    use std::collections::HashMap;

    fn test_server(label: &str) -> (McpServer, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "dw-mcp-test-{label}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = StoragePaths::with_dirs(dir.join("data"), Some(dir.join("audio")));
        let engine = DraftWhisperEngine::new(paths);
        (McpServer::new(engine), dir)
    }

    #[test]
    fn validates_jsonrpc_version_null_id_and_protocol_negotiation() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (server, dir) = test_server("jsonrpc");
            let missing = server
                .handle_message(r#"{"id":1,"method":"ping"}"#)
                .await
                .unwrap();
            assert_eq!(missing["error"]["code"], -32600);

            let null_id = server
                .handle_message(r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#)
                .await
                .unwrap();
            assert_eq!(null_id["error"]["code"], -32600);

            let rejected = server
                .handle_message(r#"{"jsonrpc":"1.0","id":1,"method":"initialize","params":{}}"#)
                .await
                .unwrap();
            assert_eq!(rejected["error"]["code"], -32600);

            let accepted = server
                .handle_message(
                    r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
                )
                .await
                .unwrap();
            assert_eq!(accepted["result"]["protocolVersion"], "2024-11-05");

            let unknown_tool = server
                .handle_message(
                    r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#,
                )
                .await
                .unwrap();
            assert_eq!(unknown_tool["error"]["code"], -32602);

            let missing_res = server
                .handle_message(
                    r#"{"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"draftwhisper://projects/Typo"}}"#,
                )
                .await
                .unwrap();
            assert_eq!(missing_res["error"]["code"], -32002);

            let _ = std::fs::remove_dir_all(dir);
        });
    }

    #[test]
    fn handles_mcp_initialize_tools_and_resources_end_to_end() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (server, dir) = test_server("e2e");

            server
                .engine
                .save_settings(Settings {
                    api_configs: vec![ApiConfig {
                        id: "cfg-mimo".into(),
                        name: "MiMo".into(),
                        provider: ProviderId::Mimo,
                        base_url: "https://api.xiaomimimo.com/v1".into(),
                        created_at: 1,
                        capabilities: CapabilityMappings {
                            basic: CapabilityMapping {
                                enabled: true,
                                model_id: "mimo-v2.5-tts".into(),
                                format_tests: HashMap::new(),
                            },
                            voice_design: CapabilityMapping {
                                enabled: true,
                                model_id: "mimo-v2.5-tts-voicedesign".into(),
                                format_tests: HashMap::new(),
                            },
                            voice_clone: CapabilityMapping {
                                enabled: false,
                                model_id: String::new(),
                                format_tests: HashMap::new(),
                            },
                        },
                        voices: vec![ApiVoice {
                            id: "冰糖".into(),
                            name: "冰糖".into(),
                        }],
                    }],
                    default_api_config_id: Some("cfg-mimo".into()),
                    ..Settings::default()
                })
                .await
                .unwrap();

            // 1. Initialize
            let init_resp = server
                .handle_message(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
                .await
                .unwrap();
            assert_eq!(init_resp["result"]["serverInfo"]["name"], "draft-whisper");
            assert_eq!(init_resp["result"]["protocolVersion"], "2025-03-26");

            // 2. Notification returns None
            assert!(server
                .handle_message(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .await
                .is_none());

            // 3. List tools
            let tools_resp = server
                .handle_message(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
                .await
                .unwrap();
            let tool_list = tools_resp["result"]["tools"].as_array().unwrap();
            assert!(tool_list.len() >= 15);

            // 4. Create project with spaces/non-ASCII + import script + update director instruction
            let create_resp = server
                .handle_message(
                    r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"create_project","arguments":{"name":"Demo 视频","voice":"冰糖"}}}"#,
                )
                .await
                .unwrap();
            assert_eq!(create_resp["result"]["isError"], false);

            let import_resp = server
                .handle_message(
                    r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"import_script","arguments":{"project":"Demo 视频","script":"大家好，欢迎来到本期视频。\n今天我们聊聊 AI 配音。"}}}"#,
                )
                .await
                .unwrap();
            let import_payload: Value =
                serde_json::from_str(import_resp["result"]["content"][0]["text"].as_str().unwrap())
                    .unwrap();
            assert_eq!(import_payload["sentenceCount"], 2);
            let first_id = import_payload["sentences"][0]["id"].as_str().unwrap();

            let update_req = json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "update_sentence",
                    "arguments": {
                        "project": "Demo 视频",
                        "sentenceId": first_id,
                        "styleInstruction": "语速轻快，充满活力"
                    }
                }
            });
            let update_resp = server
                .handle_message(&update_req.to_string())
                .await
                .unwrap();
            assert_eq!(update_resp["result"]["isError"], false);

            // 5. List resources returns percent-encoded URI, and reading it decodes properly
            let list_res = server
                .handle_message(r#"{"jsonrpc":"2.0","id":6,"method":"resources/list"}"#)
                .await
                .unwrap();
            let demo_uri = list_res["result"]["resources"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["name"] == "Project: Demo 视频")
                .unwrap()["uri"]
                .as_str()
                .unwrap()
                .to_string();
            assert!(demo_uri.contains("Demo%20%E8%A7%86%E9%A2%91"), "{demo_uri}");

            let read_resp = server
                .handle_message(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 7,
                        "method": "resources/read",
                        "params": { "uri": demo_uri }
                    })
                    .to_string(),
                )
                .await
                .unwrap();
            let project_json: Value =
                serde_json::from_str(read_resp["result"]["contents"][0]["text"].as_str().unwrap())
                    .unwrap();
            assert_eq!(
                project_json["sentences"][0]["styleInstruction"],
                "语速轻快，充满活力"
            );

            // 6. API configs never leak apiKey
            let cfg_resp = server
                .handle_message(
                    r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"list_api_configs","arguments":{}}}"#,
                )
                .await
                .unwrap();
            let cfg_text = cfg_resp["result"]["content"][0]["text"].as_str().unwrap();
            assert!(cfg_text.contains("\"hasApiKey\""));
            assert!(!cfg_text.contains("\"apiKey\""));

            let _ = std::fs::remove_dir_all(dir);
        });
    }
}
