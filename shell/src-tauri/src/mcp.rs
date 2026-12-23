//! Read-only local context MCP server (RFC-0020).
//!
//! The `mcp` subcommand of the shell binary speaks MCP JSON-RPC 2.0 over
//! newline-delimited stdio and exposes the local capture, memory and meeting
//! note stores to an external agent the user explicitly configured. It never
//! opens a window or a port, and every diagnostic goes to stderr so stdout
//! stays a clean protocol stream.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use serde_json::{json, Value};

/// The one MCP protocol revision this server is built and tested against.
pub const PROTOCOL_VERSION: &str = "2025-06-18";
pub const SERVER_NAME: &str = "ruoxi-local-context";

pub struct Server {
    data_dir: Option<PathBuf>,
}

impl Server {
    pub fn new(data_dir: Option<PathBuf>) -> Self {
        Self { data_dir }
    }

    /// Serves newline-delimited JSON-RPC until input reaches EOF.
    pub fn serve<R: BufRead, W: Write>(&self, mut input: R, mut output: W) -> io::Result<()> {
        let _ = &self.data_dir;
        let mut line = String::new();
        loop {
            line.clear();
            if input.read_line(&mut line)? == 0 {
                return Ok(());
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(response) = self.handle_line(trimmed) {
                serde_json::to_writer(&mut output, &response)
                    .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
                output.write_all(b"\n")?;
                output.flush()?;
            }
        }
    }

    fn handle_line(&self, line: &str) -> Option<Value> {
        let request: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(e) => {
                eprintln!("ruoxi mcp: malformed JSON-RPC line: {e}");
                return Some(json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": {"code": -32700, "message": "parse error"}
                }));
            }
        };
        let method = request.get("method").and_then(Value::as_str).unwrap_or("");
        let id = request.get("id").cloned();

        // Notifications carry no id and must not produce a response.
        let Some(id) = id else {
            return None;
        };

        match method {
            "initialize" => Some(ok_response(
                id,
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {"tools": {}},
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )),
            "ping" => Some(ok_response(id, json!({}))),
            "tools/list" => Some(ok_response(id, json!({"tools": tool_definitions()}))),
            other => {
                eprintln!("ruoxi mcp: unknown method {other:?}");
                Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {"code": -32601, "message": format!("method not found: {other}")}
                }))
            }
        }
    }
}

fn ok_response(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn tool_definitions() -> Vec<Value> {
    let read_only = json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "openWorldHint": false
    });
    vec![
        json!({
            "name": "search_captures",
            "description": "Search capture metadata (never image bytes), newest first, filtering by a case-insensitive substring over capture_id, app and window_title plus optional day, app and limit.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string"},
                    "day": {"type": "string", "pattern": "^\\d{4}-\\d{2}-\\d{2}$"},
                    "app": {"type": "string"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 50}
                }
            },
            "annotations": read_only.clone()
        }),
        json!({
            "name": "get_capture",
            "description": "Look up one capture record by capture_id, including the absolute image path.",
            "inputSchema": {
                "type": "object",
                "properties": {"capture_id": {"type": "string"}},
                "required": ["capture_id"]
            },
            "annotations": read_only.clone()
        }),
        json!({
            "name": "search_memory",
            "description": "Search remembered notes with ranked, cited hits; archived notes are excluded.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string"},
                    "types": {
                        "type": "array",
                        "items": {"type": "string", "enum": ["episodic", "semantic", "procedural"]}
                    },
                    "k": {"type": "integer", "minimum": 1, "maximum": 10}
                },
                "required": ["query"]
            },
            "annotations": read_only.clone()
        }),
        json!({
            "name": "list_meeting_notes",
            "description": "List meeting note sections from the configured vault, newest first.",
            "inputSchema": {
                "type": "object",
                "properties": {"limit": {"type": "integer", "minimum": 1, "maximum": 100}}
            },
            "annotations": read_only.clone()
        }),
        json!({
            "name": "get_meeting_note",
            "description": "Read one day's meeting note markdown or one named section from the configured vault.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "date": {"type": "string", "pattern": "^\\d{4}-\\d{2}-\\d{2}$"},
                    "title": {"type": "string"}
                },
                "required": ["date"]
            },
            "annotations": read_only
        }),
    ]
}

/// Whether the process arguments ask for the headless MCP subcommand.
pub fn is_mcp_command(args: &[String]) -> bool {
    args.first().map(String::as_str) == Some("mcp")
}

/// Entry point for `nova-shell mcp [--data-dir <path>]`. Returns the exit code.
pub fn run_cli(args: &[String]) -> i32 {
    let mut data_dir = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--data-dir" => {
                let Some(path) = args.get(i + 1) else {
                    eprintln!("ruoxi mcp: --data-dir needs a path");
                    return 2;
                };
                data_dir = Some(PathBuf::from(path));
                i += 2;
            }
            other => {
                eprintln!("ruoxi mcp: unknown argument {other:?}");
                return 2;
            }
        }
    }
    let stdin = io::stdin();
    let stdout = io::stdout();
    match Server::new(data_dir).serve(stdin.lock(), stdout.lock()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("ruoxi mcp: stdio error: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn parse_lines(out: &[u8]) -> Vec<Value> {
        String::from_utf8(out.to_vec())
            .expect("stdout is utf8")
            .lines()
            .map(|line| serde_json::from_str(line).expect("every stdout line is JSON"))
            .collect()
    }

    #[test]
    fn serves_initialize_and_tools_list() {
        let input = [
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": {"name": "test", "version": "0.1"}
                }
            })
            .to_string(),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
            json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}).to_string(),
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}).to_string(),
            json!({"jsonrpc": "2.0", "id": 4, "method": "does/not-exist"}).to_string(),
        ]
        .join("\n")
            + "\n";

        let mut out = Vec::new();
        Server::new(None)
            .serve(Cursor::new(input), &mut out)
            .expect("stdin EOF exits cleanly");

        let responses = parse_lines(&out);
        assert_eq!(
            responses.len(),
            4,
            "the initialized notification produces no response"
        );

        let init = &responses[0];
        assert_eq!(init["id"], 1);
        assert_eq!(init["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert!(init["result"]["capabilities"]["tools"].is_object());
        assert_eq!(init["result"]["serverInfo"]["name"], SERVER_NAME);
        assert!(init["result"]["serverInfo"]["version"].is_string());

        let ping = &responses[1];
        assert_eq!(ping["id"], 2);
        assert_eq!(ping["result"], json!({}));

        let list = &responses[2];
        assert_eq!(list["id"], 3);
        let tools = list["result"]["tools"]
            .as_array()
            .expect("tools is an array");
        let names: Vec<&str> = tools
            .iter()
            .map(|tool| tool["name"].as_str().expect("tool name"))
            .collect();
        assert_eq!(
            names,
            vec![
                "search_captures",
                "get_capture",
                "search_memory",
                "list_meeting_notes",
                "get_meeting_note"
            ]
        );
        for tool in tools {
            assert!(tool["description"].is_string());
            assert_eq!(tool["inputSchema"]["type"], "object");
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
        }

        let unknown = &responses[3];
        assert_eq!(unknown["id"], 4);
        assert_eq!(unknown["error"]["code"], -32601);
        assert!(unknown.get("result").is_none());

        assert!(is_mcp_command(&[
            "mcp".to_string(),
            "--data-dir".to_string(),
            "/tmp/x".to_string(),
        ]));
        assert!(!is_mcp_command(&[]));
    }
}
